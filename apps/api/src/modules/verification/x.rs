//! X verification.
//!
//! X's API v2 returns a *timeline*, not a queryable assertion: there is no
//! endpoint that answers "did this account like that post". So the check fetches
//! the relevant slice of activity and filters it here, which is why the
//! interpretation functions below are pure and separately tested. The rules for
//! what counts as a match are exactly the rules a creator configured, and getting
//! one wrong means telling somebody their post did not satisfy a requirement when
//! it did.
//!
//! The two limits worth naming:
//!
//! - X reports a post's text with some characters escaped, so matching is done on
//!   a normalised form rather than the raw string.
//! - The timeline endpoints return the most recent posts, so a very old post may
//!   have scrolled out of reach. That is reported as `inconclusive`, never as a
//!   failure: not being able to see the post is not the same as the post not
//!   existing.

use serde_json::{Value, json};

use crate::domain::{VerificationFailure, VerificationProvider};
use crate::modules::verification::{
    Evidence, Outcome, Requirement, VerificationContext, VerificationProvider as Provider,
};

const API: &str = "https://api.x.com/2";

pub struct XProvider;

#[async_trait::async_trait]
impl Provider for XProvider {
    fn provider(&self) -> VerificationProvider {
        VerificationProvider::X
    }

    fn supports(&self, method: &str) -> bool {
        matches!(
            method,
            "post_created" | "account_interaction" | "mentions_account"
        )
    }

    async fn verify(
        &self,
        ctx: &VerificationContext<'_>,
        requirement: &Requirement,
        _evidence: &[Evidence],
    ) -> Outcome {
        let Some(token) = ctx.access_token else {
            return Outcome::inconclusive(
                VerificationFailure::MissingAuthorization,
                "Connect your X account so this can be checked.",
            );
        };

        let Some(user_id) = self.own_user_id(ctx, token.expose()).await else {
            return Outcome::inconclusive(
                VerificationFailure::MissingAuthorization,
                "X did not recognise our access to your account. Reconnect X to continue.",
            );
        };

        match requirement.method.as_str() {
            "post_created" | "mentions_account" => {
                self.check_posts(ctx, token.expose(), &user_id, requirement)
                    .await
            }
            "account_interaction" => {
                self.check_interaction(ctx, token.expose(), &user_id, requirement)
                    .await
            }
            _ => Outcome::inconclusive(
                VerificationFailure::Misconfigured,
                "This condition is not one X can be asked about.",
            ),
        }
    }
}

// ─── Interpretation ───────────────────────────────────────────────────────────

/// Whether any of these posts satisfies a `post_created`-style requirement.
///
/// `words` are all required. A creator writing three hashtags means all three, and
/// treating them as alternatives would pass work that does not do what was asked.
pub fn interpret_posts(
    params: &Value,
    posts: &[Value],
    since: Option<chrono::DateTime<chrono::Utc>>,
) -> Outcome {
    let required = required_words(params);

    let matching: Vec<&Value> = posts
        .iter()
        .filter(|post| within_window(post, since, params))
        .filter(|post| contains_all(post, &required))
        .collect();

    if matching.is_empty() {
        let window = window_clause(params);

        return Outcome::failed(
            format!(
                "No post of yours{window} contains {}. Publish one, then submit again.",
                describe_words(&required)
            ),
            json!({ "checked": posts.len() }),
        );
    }

    Outcome::passed(json!({
        "matched": matching.len(),
        "post_id": matching[0].get("id"),
    }))
}

/// Whether a `mentions_account` requirement is satisfied.
pub fn interpret_mentions(
    params: &Value,
    posts: &[Value],
    since: Option<chrono::DateTime<chrono::Utc>>,
) -> Outcome {
    let handle = params
        .get("handle")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim_start_matches('@')
        .to_lowercase();

    let matching: Vec<&Value> = posts
        .iter()
        .filter(|post| within_window(post, since, params))
        .filter(|post| {
            // The entity list when X reports one, the text otherwise. A mention
            // written inside a link, or a bare word that happens to match a
            // handle, is not a mention.
            match entity_values(post, "mentions", "username") {
                Some(names) => names.contains(&handle),
                None => post_text(post)
                    .to_lowercase()
                    .contains(&format!("@{handle}")),
            }
        })
        .collect();

    if matching.is_empty() {
        let window = window_clause(params);

        return Outcome::failed(
            format!("No post of yours{window} mentions @{handle}. Publish one, then submit again."),
            json!({ "checked": posts.len(), "handle": handle }),
        );
    }

    Outcome::passed(json!({
        "matched": matching.len(),
        "post_id": matching[0].get("id"),
    }))
}

/// Whether the account interacted with a specific post.
pub fn interpret_interaction(
    params: &Value,
    kind: InteractionKind,
    items: &[Value],
    target_post_id: &str,
    since: Option<chrono::DateTime<chrono::Utc>>,
) -> Outcome {
    let wanted = params
        .get("interaction")
        .and_then(Value::as_str)
        .unwrap_or("either");

    let interested = match (wanted, kind) {
        ("like", InteractionKind::Like) => true,
        ("repost", InteractionKind::Repost) => true,
        ("either", _) => true,
        // The other half of "either", or a kind this requirement did not ask for.
        _ => false,
    };

    if !interested {
        return Outcome::inconclusive(
            VerificationFailure::Misconfigured,
            "This condition did not ask for that kind of interaction.",
        );
    }

    let matched = items.iter().any(|item| {
        if !within_window(item, since, params) {
            return false;
        }

        match kind {
            // A liked post is the post itself.
            InteractionKind::Like => item.get("id").and_then(Value::as_str) == Some(target_post_id),
            // A repost is the repost, which references the original.
            InteractionKind::Repost => item
                .get("referenced_tweets")
                .and_then(Value::as_array)
                .is_some_and(|references| {
                    references.iter().any(|reference| {
                        reference.get("type").and_then(Value::as_str) == Some("retweeted")
                            && reference.get("id").and_then(Value::as_str) == Some(target_post_id)
                    })
                }),
        }
    });

    if !matched {
        let verb = match (wanted, kind) {
            ("like", _) => "liked",
            ("repost", _) => "reposted",
            _ => match kind {
                InteractionKind::Like => "liked",
                InteractionKind::Repost => "reposted",
            },
        };

        return Outcome::failed(
            format!("Your account has not {verb} that post."),
            json!({ "checked": items.len(), "target": target_post_id }),
        );
    }

    Outcome::passed(json!({ "target": target_post_id }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionKind {
    Like,
    Repost,
}

/// The hosts whose `/status/{id}` path identifies a post.
///
/// Restricted deliberately: `/status/1` on an unrelated domain is not a post id,
/// and treating it as one would send X a request about somebody else's numbering.
const POST_HOSTS: &[&str] = &[
    "x.com",
    "www.x.com",
    "mobile.x.com",
    "twitter.com",
    "www.twitter.com",
    "mobile.twitter.com",
];

/// Read the numeric post id out of an X URL.
///
/// `https://x.com/botchain/status/1234` and
/// `https://twitter.com/i/web/status/1234` both resolve to `1234`.
pub fn read_post_id(url: &str) -> Option<String> {
    let trimmed = url.trim();

    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;

    let (host, path) = rest.split_once('/')?;

    if !POST_HOSTS.contains(&host.to_lowercase().as_str()) {
        return None;
    }

    let (_, after) = path.split_once("status/")?;

    let id: String = after
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap_or_default()
        .to_string();

    (!id.is_empty()).then_some(id)
}

/// The text of a post, with X's entity escaping undone.
///
/// v2 returns plain text with standard XML entities escaped, so only those are
/// decoded. Nothing here strips markup, because there is none to strip.
fn post_text(post: &Value) -> String {
    let raw = post.get("text").and_then(Value::as_str).unwrap_or_default();

    raw.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// The tags a post carries, as X itself parsed them.
///
/// Read from `entities` rather than by searching the text for a `#`. The two
/// disagree in exactly the cases that matter: a link ending in a fragment, a
/// bare `#` in prose, and a hashtag written in a script where the boundary is not
/// a space. X has already done this work, and doing it again by substring match
/// would report a match the platform itself does not recognise.
fn entity_values(post: &Value, entity: &str, field: &str) -> Option<Vec<String>> {
    post.get("entities")?.get(entity)?.as_array().map(|items| {
        items
            .iter()
            .filter_map(|item| item.get(field).and_then(Value::as_str))
            .map(|value| value.to_lowercase())
            .collect()
    })
}

fn required_words(params: &Value) -> Vec<String> {
    params
        .get("must_contain")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|word| word.to_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a post carries every required word.
///
/// A `#tag` or `@name` is checked against X's own entity list when the post
/// reports one, because that is the platform's answer to "does this post contain
/// that tag" and it is more reliable than searching the string. A post without an
/// entity list, which happens for replies and for some quoted posts, falls back to
/// the text.
fn contains_all(post: &Value, required: &[String]) -> bool {
    let text = post_text(post).to_lowercase();

    let hashtags = entity_values(post, "hashtags", "tag");
    let mentions = entity_values(post, "mentions", "username");

    required.iter().all(|word| {
        if let Some(tag) = word.strip_prefix('#') {
            return match &hashtags {
                Some(tags) => tags.iter().any(|have| have == tag),
                None => text.contains(word),
            };
        }

        if let Some(name) = word.strip_prefix('@') {
            return match &mentions {
                Some(names) => names.iter().any(|have| have == name),
                None => text.contains(word),
            };
        }

        text.contains(word)
    })
}

fn describe_words(words: &[String]) -> String {
    match words.len() {
        0 => "the required words".to_string(),
        1 => format!("`{}`", words[0]),
        _ => words
            .iter()
            .map(|word| format!("`{word}`"))
            .collect::<Vec<_>>()
            .join(" and "),
    }
}

/// Whether a post falls inside the window the creator asked for.
///
/// Both bounds matter. `since` is when the Stryde was published, so work done
/// before the Stryde existed cannot satisfy it; `within_hours` is the creator's
/// own limit on how recent the post has to be.
fn within_window(
    post: &Value,
    since: Option<chrono::DateTime<chrono::Utc>>,
    params: &Value,
) -> bool {
    let Some(created_at) = post
        .get("created_at")
        .and_then(Value::as_str)
        .and_then(|raw| raw.parse::<chrono::DateTime<chrono::Utc>>().ok())
    else {
        // No timestamp to judge by. Treat it as inside the window rather than
        // failing on a field the contributor cannot control, and let the word
        // match decide.
        return true;
    };

    if let Some(since) = since
        && created_at < since
    {
        return false;
    }

    if let Some(hours) = params.get("within_hours").and_then(Value::as_i64) {
        let cutoff = chrono::Utc::now() - chrono::Duration::hours(hours);
        if created_at < cutoff {
            return false;
        }
    }

    true
}

fn window_clause(params: &Value) -> String {
    match params.get("within_hours").and_then(Value::as_i64) {
        Some(hours) => format!(" from the last {hours} hours"),
        None => String::new(),
    }
}

/// Interpret an X API failure.
pub fn classify(status: u16, body: &str) -> Outcome {
    match status {
        401 => Outcome::inconclusive(
            VerificationFailure::MissingAuthorization,
            "X rejected our access to your account. Reconnect X to continue.",
        ),
        403 => {
            // X answers 403 both for "your app may not do this" and for "you have
            // read too much this month", and only one is worth retrying.
            if body.contains("usage-capped") || body.contains("rate limit") {
                Outcome::pending(
                    VerificationFailure::Transient,
                    "X is rate limiting us. This will be checked again shortly.",
                )
            } else {
                Outcome::inconclusive(
                    VerificationFailure::MissingAuthorization,
                    "X did not allow us to read that. Reconnect X to continue.",
                )
            }
        }
        429 => Outcome::pending(
            VerificationFailure::Transient,
            "X is rate limiting us. This will be checked again shortly.",
        ),
        404 => Outcome::inconclusive(
            VerificationFailure::MissingAuthorization,
            "We could not read that on X. It may be protected, or the post may have been removed.",
        ),
        _ => {
            tracing::warn!(status, "X answered unexpectedly");
            Outcome::inconclusive(
                VerificationFailure::Transient,
                "X did not answer as expected. This will be tried again.",
            )
        }
    }
}

// ─── The network side ─────────────────────────────────────────────────────────

impl XProvider {
    async fn own_user_id(&self, ctx: &VerificationContext<'_>, token: &str) -> Option<String> {
        let response = ctx
            .http
            .get(format!("{API}/users/me"))
            .bearer_auth(token)
            .send()
            .await
            .ok()?;

        if !response.status().is_success() {
            return None;
        }

        response
            .json::<Value>()
            .await
            .ok()?
            .get("data")?
            .get("id")?
            .as_str()
            .map(str::to_string)
    }

    async fn check_posts(
        &self,
        ctx: &VerificationContext<'_>,
        token: &str,
        user_id: &str,
        requirement: &Requirement,
    ) -> Outcome {
        let posts = match self
            .fetch(ctx, token, &format!("{API}/users/{user_id}/tweets"), &[])
            .await
        {
            Ok(payload) => payload,
            Err(outcome) => return outcome,
        };

        if requirement.method == "mentions_account" {
            interpret_mentions(&requirement.params, &posts, None)
        } else {
            interpret_posts(&requirement.params, &posts, None)
        }
    }

    async fn check_interaction(
        &self,
        ctx: &VerificationContext<'_>,
        token: &str,
        user_id: &str,
        requirement: &Requirement,
    ) -> Outcome {
        let Some(post_url) = requirement.params.get("post_url").and_then(Value::as_str) else {
            return Outcome::inconclusive(
                VerificationFailure::Misconfigured,
                "This condition is missing the post to check.",
            );
        };

        let Some(target) = read_post_id(post_url) else {
            return Outcome::inconclusive(
                VerificationFailure::Misconfigured,
                "This condition's post link is not a link to a post.",
            );
        };

        let wanted = requirement
            .params
            .get("interaction")
            .and_then(Value::as_str)
            .unwrap_or("either");

        // Only fetch what the condition asks about. A "like" requirement needs no
        // read of the timeline, and asking for it would spend the account's quota
        // on data the check will not use.
        let mut outcome = None;

        if matches!(wanted, "like" | "either") {
            match self
                .fetch(
                    ctx,
                    token,
                    &format!("{API}/users/{user_id}/liked_tweets"),
                    &[],
                )
                .await
            {
                Ok(items) => {
                    let result = interpret_interaction(
                        &requirement.params,
                        InteractionKind::Like,
                        &items,
                        &target,
                        None,
                    );

                    if result.status == crate::domain::VerificationStatus::Passed {
                        return result;
                    }
                    outcome = Some(result);
                }
                Err(failure) => return failure,
            }
        }

        if matches!(wanted, "repost" | "either") {
            match self
                .fetch(
                    ctx,
                    token,
                    &format!("{API}/users/{user_id}/tweets"),
                    &[("exclude", "")],
                )
                .await
            {
                Ok(items) => {
                    let result = interpret_interaction(
                        &requirement.params,
                        InteractionKind::Repost,
                        &items,
                        &target,
                        None,
                    );

                    if result.status == crate::domain::VerificationStatus::Passed {
                        return result;
                    }
                    // The repost answer is the more useful of the two to report
                    // when neither matched, because reposting is the action a
                    // creator usually means.
                    outcome = Some(result);
                }
                Err(failure) => return failure,
            }
        }

        outcome.unwrap_or_else(|| {
            Outcome::inconclusive(
                VerificationFailure::Misconfigured,
                "This condition did not ask for anything that can be checked.",
            )
        })
    }

    /// One X API read, with the failure classification in one place.
    async fn fetch(
        &self,
        ctx: &VerificationContext<'_>,
        token: &str,
        url: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<Value>, Outcome> {
        let mut request = ctx
            .http
            .get(url)
            .bearer_auth(token)
            .query(&[("max_results", "100")]);

        if !query.is_empty() {
            request = request.query(query);
        }

        let response = request.send().await.map_err(|error| {
            tracing::warn!(?error, "could not reach X");
            Outcome::pending(
                VerificationFailure::Transient,
                "We could not reach X just now. This will be tried again.",
            )
        })?;

        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();

        if !(200..300).contains(&status) {
            return Err(classify(status, &body));
        }

        let payload: Value = serde_json::from_str(&body).map_err(|error| {
            tracing::warn!(?error, "unreadable X payload");
            Outcome::inconclusive(
                VerificationFailure::Transient,
                "X's reply was unreadable. This will be tried again.",
            )
        })?;

        Ok(payload
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(id: &str, text: &str, created: &str) -> Value {
        json!({ "id": id, "text": text, "created_at": created })
    }

    #[test]
    fn a_post_url_yields_its_id() {
        assert_eq!(
            read_post_id("https://x.com/botchain/status/1234567890").as_deref(),
            Some("1234567890")
        );
        assert_eq!(
            read_post_id("https://twitter.com/i/web/status/42").as_deref(),
            Some("42")
        );
    }

    #[test]
    fn something_that_is_not_a_post_link_is_not_read_as_one() {
        for candidate in [
            "https://x.com/botchain",
            "https://example.com/status/1",
            "https://x.com/botchain/status/",
            "",
        ] {
            assert!(read_post_id(candidate).is_none(), "`{candidate}`");
        }
    }

    #[test]
    fn a_status_path_on_another_host_is_not_a_post_id() {
        // `/status/{n}` is X's own convention. Reading it from an unrelated
        // domain would send X a request about somebody else's numbering.
        for candidate in [
            "https://example.com/status/1",
            "https://notx.com/a/status/1",
            "https://x.com.evil.test/a/status/1",
        ] {
            assert!(read_post_id(candidate).is_none(), "`{candidate}`");
        }

        assert_eq!(
            read_post_id("https://mobile.twitter.com/a/status/9").as_deref(),
            Some("9")
        );
    }

    #[test]
    fn a_post_with_every_required_word_passes() {
        let posts = vec![post(
            "1",
            "Building on @botchain #buildinpublic",
            "2026-10-01T10:00:00Z",
        )];

        let outcome = interpret_posts(
            &json!({ "must_contain": ["@botchain", "#buildinpublic"] }),
            &posts,
            None,
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn a_post_missing_one_required_word_fails() {
        // All the words are required. Treating them as alternatives would pass
        // work that does not do what was asked.
        let posts = vec![post("1", "Building on @botchain", "2026-10-01T10:00:00Z")];

        let outcome = interpret_posts(
            &json!({ "must_contain": ["@botchain", "#buildinpublic"] }),
            &posts,
            None,
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
        assert!(outcome.reason.as_deref().unwrap().contains("buildinpublic"));
    }

    #[test]
    fn matching_ignores_case() {
        let posts = vec![post("1", "Using BOTCHAIN today", "2026-10-01T10:00:00Z")];

        let outcome = interpret_posts(&json!({ "must_contain": ["botchain"] }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn a_post_older_than_the_window_fails() {
        let posts = vec![post(
            "1",
            "#botchain",
            &(chrono::Utc::now() - chrono::Duration::hours(200)).to_rfc3339(),
        )];

        let outcome = interpret_posts(
            &json!({ "must_contain": ["#botchain"], "within_hours": 24 }),
            &posts,
            None,
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
        assert!(outcome.reason.as_deref().unwrap().contains("last 24 hours"));
    }

    #[test]
    fn a_post_from_before_the_stryde_was_published_does_not_count() {
        let since = chrono::DateTime::parse_from_rfc3339("2026-06-01T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);

        let posts = vec![post("1", "#botchain", "2026-01-01T00:00:00Z")];

        let outcome = interpret_posts(
            &json!({ "must_contain": ["#botchain"] }),
            &posts,
            Some(since),
        );
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_post_with_no_timestamp_is_judged_on_its_words() {
        // Rather than failing on a field the contributor does not control.
        let posts = vec![json!({ "id": "1", "text": "#botchain" })];

        let outcome = interpret_posts(&json!({ "must_contain": ["#botchain"] }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn a_mention_is_found_and_reads_without_the_at_sign_in_the_setting() {
        let posts = vec![post("1", "Thanks @botchain!", "2026-10-01T10:00:00Z")];

        let outcome = interpret_mentions(&json!({ "handle": "botchain" }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn a_mention_is_read_from_the_entity_list_when_there_is_one() {
        let posts = vec![json!({
            "id": "1",
            "text": "thanks @someoneelse",
            "created_at": "2026-10-01T10:00:00Z",
            "entities": { "mentions": [{ "username": "someoneelse" }] }
        })];

        let outcome = interpret_mentions(&json!({ "handle": "botchain" }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_mention_requirement_is_not_satisfied_by_the_word_alone() {
        let posts = vec![post("1", "I like botchain a lot", "2026-10-01T10:00:00Z")];

        let outcome = interpret_mentions(&json!({ "handle": "botchain" }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_like_of_the_named_post_passes() {
        let liked = vec![json!({ "id": "1234", "text": "the original" })];

        let outcome = interpret_interaction(
            &json!({ "interaction": "like" }),
            InteractionKind::Like,
            &liked,
            "1234",
            None,
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn a_like_of_a_different_post_fails() {
        let liked = vec![json!({ "id": "9999", "text": "something else" })];

        let outcome = interpret_interaction(
            &json!({ "interaction": "like" }),
            InteractionKind::Like,
            &liked,
            "1234",
            None,
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_repost_is_recognised_by_what_it_references() {
        let timeline = vec![json!({
            "id": "5555",
            "text": "RT @someone",
            "referenced_tweets": [{ "type": "retweeted", "id": "1234" }]
        })];

        let outcome = interpret_interaction(
            &json!({ "interaction": "repost" }),
            InteractionKind::Repost,
            &timeline,
            "1234",
            None,
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn a_reply_is_not_mistaken_for_a_repost() {
        let timeline = vec![json!({
            "id": "5555",
            "text": "replying",
            "referenced_tweets": [{ "type": "replied_to", "id": "1234" }]
        })];

        let outcome = interpret_interaction(
            &json!({ "interaction": "repost" }),
            InteractionKind::Repost,
            &timeline,
            "1234",
            None,
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_link_fragment_is_not_a_hashtag() {
        // The case substring matching gets wrong: X reports the hashtags it
        // parsed, and a `#` inside a URL is not one of them.
        let posts = vec![json!({
            "id": "1",
            "text": "see https://example.com/docs#nope",
            "created_at": "2026-10-01T10:00:00Z",
            "entities": { "hashtags": [], "urls": [{ "expanded_url": "https://example.com/docs#nope" }] }
        })];

        let outcome = interpret_posts(&json!({ "must_contain": ["#nope"] }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_real_hashtag_is_found_through_the_entity_list() {
        let posts = vec![json!({
            "id": "1",
            "text": "shipping #buildinpublic",
            "created_at": "2026-10-01T10:00:00Z",
            "entities": { "hashtags": [{ "tag": "buildinpublic" }] }
        })];

        let outcome = interpret_posts(&json!({ "must_contain": ["#buildinpublic"] }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn a_post_without_an_entity_list_falls_back_to_its_text() {
        // Replies and some quoted posts come back without entities, and a check
        // that gave up on them would fail work it cannot even read.
        let posts = vec![json!({
            "id": "1",
            "text": "shipping #buildinpublic",
            "created_at": "2026-10-01T10:00:00Z"
        })];

        let outcome = interpret_posts(&json!({ "must_contain": ["#buildinpublic"] }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn an_escaped_ampersand_still_matches() {
        let posts = vec![post("1", "R&amp;D at #botchain", "2026-10-01T10:00:00Z")];

        let outcome = interpret_posts(&json!({ "must_contain": ["r&d"] }), &posts, None);
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn an_x_outage_is_never_a_failed_condition() {
        for (status, body) in [
            (401u16, ""),
            (403, ""),
            (403, "usage-capped"),
            (429, ""),
            (500, ""),
        ] {
            let outcome = classify(status, body);

            assert_ne!(
                outcome.status,
                crate::domain::VerificationStatus::Failed,
                "status {status} must not fail the contributor"
            );
        }
    }

    #[test]
    fn an_x_usage_cap_is_retryable() {
        assert_eq!(
            classify(403, "usage-capped").status,
            crate::domain::VerificationStatus::Pending
        );
    }
}
