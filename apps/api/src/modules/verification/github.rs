//! GitHub verification.
//!
//! Two ways to answer a question, and the order matters. If the contributor
//! submitted a link to a pull request or an issue, that artefact is checked: one
//! request, unambiguous about *which* pull request is meant. If they submitted
//! nothing to point at, the account's recent activity is searched instead. The
//! second is less precise, so it is the fallback rather than the default.
//!
//! The distinction that carries the most weight here is between "this does not
//! exist" and "we cannot see this". A 404 from a public repository means the pull
//! request is not there, which is a fact about the contributor's work. A 404 from
//! a repository we cannot read is the same status code for a completely different
//! reason, and reporting it as a failed condition would punish somebody for a
//! private repository. The two are separated by asking about the repository
//! first.

use serde_json::{Value, json};

use crate::domain::{EvidenceKind, VerificationFailure, VerificationProvider};
use crate::modules::verification::{
    Evidence, Outcome, Requirement, VerificationContext, VerificationProvider as Provider,
};

const API: &str = "https://api.github.com";

pub struct GithubProvider;

#[async_trait::async_trait]
impl Provider for GithubProvider {
    fn provider(&self) -> VerificationProvider {
        VerificationProvider::Github
    }

    fn supports(&self, method: &str) -> bool {
        matches!(
            method,
            "pr_merged" | "pr_opened" | "issue_opened" | "pr_reviewed"
        )
    }

    async fn verify(
        &self,
        ctx: &VerificationContext<'_>,
        requirement: &Requirement,
        evidence: &[Evidence],
    ) -> Outcome {
        let Some(token) = ctx.access_token else {
            return Outcome::inconclusive(
                VerificationFailure::MissingAuthorization,
                "Connect your GitHub account so this can be checked.",
            );
        };

        let repository = requirement
            .params
            .get("repository")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        if repository.is_empty() {
            // Cannot happen for a stored requirement, because creation validates
            // it. Reaching here means the row was written by something other than
            // the service, which is worth knowing about rather than guessing.
            return Outcome::inconclusive(
                VerificationFailure::Misconfigured,
                "This condition is missing its repository.",
            );
        }

        // Establish that the repository is readable before concluding anything
        // about what is or is not inside it.
        match self
            .repository_state(ctx, token.expose(), &repository)
            .await
        {
            RepositoryState::Visible => {}
            RepositoryState::NotVisible => {
                return Outcome::inconclusive(
                    VerificationFailure::MissingAuthorization,
                    format!(
                        "We cannot see {repository}. If it is private, reconnect GitHub and allow access to private repositories."
                    ),
                );
            }
            RepositoryState::RateLimited => {
                return Outcome::pending(
                    VerificationFailure::Transient,
                    "GitHub is rate limiting us. This will be checked again shortly.",
                );
            }
            RepositoryState::Unreachable => {
                return Outcome::inconclusive(
                    VerificationFailure::Transient,
                    "We could not reach GitHub just now. This will be tried again.",
                );
            }
        }

        if let Some(target) = find_reference(requirement, evidence) {
            return self
                .check_reference(ctx, token.expose(), requirement, &repository, &target)
                .await;
        }

        self.search_activity(ctx, token.expose(), requirement, &repository)
            .await
    }
}

enum RepositoryState {
    Visible,
    /// A 404 or a 403 on a repository that exists: private, or the token cannot
    /// reach it.
    NotVisible,
    RateLimited,
    Unreachable,
}

/// A pull request or issue the contributor pointed at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub owner: String,
    pub repository: String,
    pub kind: ReferenceKind,
    pub number: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceKind {
    PullRequest,
    Issue,
}

/// Read a GitHub reference out of the submitted evidence.
///
/// Accepts a URL or a payload that carries the parts, because the interface offers
/// a link box and a pasted `owner/repo#12` are both things a person types.
pub fn read_reference(raw: &str) -> Option<Reference> {
    let text = raw.trim();

    // `https://github.com/owner/repo/pull/12` and `/issues/12`.
    if let Some(rest) = text
        .split("github.com/")
        .nth(1)
        .or_else(|| text.strip_prefix('/'))
    {
        let parts: Vec<&str> = rest.trim_start_matches('/').split('/').collect();
        if parts.len() >= 4 {
            let kind = match parts[2] {
                "pull" => Some(ReferenceKind::PullRequest),
                "issues" => Some(ReferenceKind::Issue),
                _ => None,
            };
            if let (Some(kind), Ok(number)) = (kind, parts[3].parse::<i64>()) {
                return Some(Reference {
                    owner: parts[0].to_string(),
                    repository: parts[1].to_string(),
                    kind,
                    number,
                });
            }
        }
    }

    // `owner/repo#12`.
    if let Some((path, number)) = text.split_once('#')
        && let Ok(number) = number.trim().parse::<i64>()
    {
        let parts: Vec<&str> = path.trim().split('/').collect();
        if parts.len() == 2 {
            return Some(Reference {
                owner: parts[0].to_string(),
                repository: parts[1].to_string(),
                // A bare reference is almost always a pull request, and the
                // checks that read one are the checks a link is submitted for.
                kind: ReferenceKind::PullRequest,
                number,
            });
        }
    }

    None
}

/// The reference this requirement's evidence points at.
pub fn find_reference(requirement: &Requirement, evidence: &[Evidence]) -> Option<Reference> {
    let wants_pr = requirement.method.starts_with("pr_");
    let wants_issue = requirement.method.starts_with("issue_");

    evidence
        .iter()
        .filter(|piece| {
            // Evidence tagged for a different requirement is not this one's.
            piece.requirement_id.is_none() || piece.requirement_id == Some(requirement.id)
        })
        .filter(|piece| {
            matches!(
                piece.kind,
                EvidenceKind::GithubPr | EvidenceKind::Url | EvidenceKind::ApiResponse
            )
        })
        .filter_map(|piece| {
            piece.uri.as_deref().and_then(read_reference).or_else(|| {
                piece
                    .payload
                    .get("url")
                    .and_then(Value::as_str)
                    .and_then(read_reference)
            })
        })
        .find(|reference| match reference.kind {
            ReferenceKind::PullRequest => wants_pr,
            ReferenceKind::Issue => wants_issue,
        })
}

// ─── Interpretation ───────────────────────────────────────────────────────────
//
// Everything below this line is pure. It takes what GitHub returned and says what
// it means, which is the part worth testing and the part that has to be right:
// a mistake here is a contributor told their work is wrong when it is not.

/// Whether a pull request satisfies a `pr_merged` requirement.
pub fn interpret_pr_merged(params: &Value, pull: &Value) -> Outcome {
    let merged = pull.get("merged").and_then(Value::as_bool).unwrap_or(false);

    if !merged {
        let state = pull.get("state").and_then(Value::as_str).unwrap_or("open");
        return Outcome::failed(
            format!(
                "That pull request is {state}, not merged. It has to be merged for this condition."
            ),
            json!({ "state": state, "merged": false }),
        );
    }

    if let Some(branch) = params.get("base_branch").and_then(Value::as_str)
        && let Some(actual) = pull
            .get("base")
            .and_then(|base| base.get("ref"))
            .and_then(Value::as_str)
        && actual != branch
    {
        return Outcome::failed(
            format!("That pull request targets {actual}, not {branch}."),
            json!({ "base_branch": actual, "expected": branch }),
        );
    }

    if let Some(expected) = params.get("title_contains").and_then(Value::as_str) {
        let title = pull
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !title.to_lowercase().contains(&expected.to_lowercase()) {
            return Outcome::failed(
                format!("That pull request's title does not contain `{expected}`."),
                json!({ "title": title, "expected": expected }),
            );
        }
    }

    if let Some(expected) = params.get("label").and_then(Value::as_str) {
        let labels: Vec<&str> = pull
            .get("labels")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|label| label.get("name").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();

        if !labels
            .iter()
            .any(|label| label.eq_ignore_ascii_case(expected))
        {
            return Outcome::failed(
                format!("That pull request does not carry the `{expected}` label."),
                json!({ "labels": labels }),
            );
        }
    }

    Outcome::passed(json!({
        "number": pull.get("number"),
        "title": pull.get("title"),
        "merged": true,
        "base_branch": pull.get("base").and_then(|base| base.get("ref")),
    }))
}

/// Whether a pull request satisfies a `pr_opened` requirement.
pub fn interpret_pr_opened(params: &Value, pull: &Value) -> Outcome {
    if let Some(branch) = params.get("base_branch").and_then(Value::as_str)
        && let Some(actual) = pull
            .get("base")
            .and_then(|base| base.get("ref"))
            .and_then(Value::as_str)
        && actual != branch
    {
        return Outcome::failed(
            format!("That pull request targets {actual}, not {branch}."),
            json!({ "base_branch": actual, "expected": branch }),
        );
    }

    if let Some(expected) = params.get("title_contains").and_then(Value::as_str) {
        let title = pull
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !title.to_lowercase().contains(&expected.to_lowercase()) {
            return Outcome::failed(
                format!("That pull request's title does not contain `{expected}`."),
                json!({ "title": title, "expected": expected }),
            );
        }
    }

    Outcome::passed(json!({
        "number": pull.get("number"),
        "title": pull.get("title"),
        "state": pull.get("state"),
    }))
}

/// Whether an issue satisfies an `issue_opened` requirement.
pub fn interpret_issue(params: &Value, issue: &Value) -> Outcome {
    // GitHub returns pull requests from the issues endpoint too, and a pull
    // request is not an issue for the purpose of this condition.
    if issue.get("pull_request").is_some() {
        return Outcome::failed(
            "That link is a pull request, not an issue.",
            json!({ "kind": "pull_request" }),
        );
    }

    if let Some(expected) = params.get("title_contains").and_then(Value::as_str) {
        let title = issue
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !title.to_lowercase().contains(&expected.to_lowercase()) {
            return Outcome::failed(
                format!("That issue's title does not contain `{expected}`."),
                json!({ "title": title }),
            );
        }
    }

    if let Some(expected) = params.get("label").and_then(Value::as_str) {
        let labels: Vec<&str> = issue
            .get("labels")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|label| label.get("name").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();

        if !labels
            .iter()
            .any(|label| label.eq_ignore_ascii_case(expected))
        {
            return Outcome::failed(
                format!("That issue does not carry the `{expected}` label."),
                json!({ "labels": labels }),
            );
        }
    }

    Outcome::passed(json!({
        "number": issue.get("number"),
        "title": issue.get("title"),
        "state": issue.get("state"),
    }))
}

/// Whether a search result satisfies a requirement.
///
/// Used for the fallback path, where the contributor submitted no link and the
/// check has looked at their recent activity instead. The filtering that GitHub's
/// search did not do is done here.
pub fn interpret_search(
    method: &str,
    params: &Value,
    items: &[Value],
    since: Option<chrono::DateTime<chrono::Utc>>,
) -> Outcome {
    let matching: Vec<&Value> = items
        .iter()
        .filter(|item| {
            if let Some(since) = since
                && let Some(created) = item
                    .get("created_at")
                    .and_then(Value::as_str)
                    .and_then(|raw| raw.parse::<chrono::DateTime<chrono::Utc>>().ok())
                && created < since
            {
                return false;
            }

            if let Some(expected) = params.get("title_contains").and_then(Value::as_str) {
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !title.to_lowercase().contains(&expected.to_lowercase()) {
                    return false;
                }
            }

            if let Some(expected) = params.get("label").and_then(Value::as_str) {
                let carries = item
                    .get("labels")
                    .and_then(Value::as_array)
                    .map(|labels| {
                        labels.iter().any(|label| {
                            label
                                .get("name")
                                .and_then(Value::as_str)
                                .is_some_and(|name| name.eq_ignore_ascii_case(expected))
                        })
                    })
                    .unwrap_or(false);

                if !carries {
                    return false;
                }
            }

            true
        })
        .collect();

    if matching.is_empty() {
        let what = if method.starts_with("issue_") {
            "an issue"
        } else {
            "a pull request"
        };

        return Outcome::failed(
            format!(
                "No matching {what} was found in your recent GitHub activity. Submit a link to it, and this will be checked again."
            ),
            json!({ "searched": items.len() }),
        );
    }

    Outcome::passed(json!({
        "matched": matching.len(),
        "first": matching[0].get("html_url"),
        "title": matching[0].get("title"),
    }))
}

/// Interpret a GitHub API failure.
///
/// The classification is the point: 401 means the credential is gone and the user
/// has to reconnect, 403 with no remaining quota means wait, and anything else is
/// either a fact about the request or a provider problem.
pub fn classify(status: u16, rate_limited: bool, body: &str) -> Outcome {
    match status {
        401 => Outcome::inconclusive(
            VerificationFailure::MissingAuthorization,
            "GitHub rejected our access to your account. Reconnect GitHub to continue.",
        ),
        403 if rate_limited => Outcome::pending(
            VerificationFailure::Transient,
            "GitHub is rate limiting us. This will be checked again shortly.",
        ),
        403 => Outcome::inconclusive(
            VerificationFailure::MissingAuthorization,
            "We do not have permission to read that on GitHub. Reconnect GitHub and allow access to it.",
        ),
        404 => Outcome::inconclusive(
            VerificationFailure::MissingAuthorization,
            "That could not be found. If it is private, reconnect GitHub and allow access to it.",
        ),
        422 => Outcome::inconclusive(
            VerificationFailure::Misconfigured,
            "GitHub rejected the way this condition is configured.",
        ),
        _ => {
            tracing::warn!(status, body = %truncate(body), "GitHub answered unexpectedly");
            Outcome::inconclusive(
                VerificationFailure::Transient,
                "GitHub did not answer as expected. This will be tried again.",
            )
        }
    }
}

fn truncate(body: &str) -> &str {
    let limit = 300;
    match body.char_indices().nth(limit) {
        Some((index, _)) => &body[..index],
        None => body,
    }
}

// ─── The network side ─────────────────────────────────────────────────────────
//
// Thin by design. Everything decided is decided in the functions above; these
// fetch, classify transport failures, and hand the payload over. A change to how
// a condition is judged should never require reading this block.

impl GithubProvider {
    /// Whether the repository can be read at all.
    ///
    /// Asked before anything else, because a 404 later is ambiguous and this is
    /// what removes the ambiguity.
    async fn repository_state(
        &self,
        ctx: &VerificationContext<'_>,
        token: &str,
        repository: &str,
    ) -> RepositoryState {
        let response = ctx
            .http
            .get(format!("{API}/repos/{repository}"))
            .bearer_auth(token)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await;

        match response {
            Ok(response) if response.status().is_success() => RepositoryState::Visible,
            Ok(response) => match response.status().as_u16() {
                404 | 403 => {
                    if is_rate_limited(&response) {
                        RepositoryState::RateLimited
                    } else {
                        RepositoryState::NotVisible
                    }
                }
                401 => RepositoryState::NotVisible,
                429 => RepositoryState::RateLimited,
                _ => RepositoryState::Unreachable,
            },
            Err(error) => {
                tracing::warn!(?error, "could not reach GitHub");
                RepositoryState::Unreachable
            }
        }
    }

    /// Check the thing the contributor pointed at.
    async fn check_reference(
        &self,
        ctx: &VerificationContext<'_>,
        token: &str,
        requirement: &Requirement,
        repository: &str,
        target: &Reference,
    ) -> Outcome {
        // A review is not a property of the pull request, so it is answered by
        // asking who reviewed it rather than by reading it.
        if requirement.method == "pr_reviewed" {
            return self
                .search(ctx, token, "pr_reviewed", repository, &requirement.params)
                .await;
        }

        // A reference in a different repository than the condition names is not
        // the thing this condition is about.
        let expected = repository.to_lowercase();
        let actual = format!("{}/{}", target.owner, target.repository).to_lowercase();
        if actual != expected {
            return Outcome::failed(
                format!("That is in {actual}, but this condition is about {repository}."),
                json!({ "found": actual, "expected": expected }),
            );
        }

        let endpoint = match target.kind {
            ReferenceKind::PullRequest => {
                format!("{API}/repos/{repository}/pulls/{}", target.number)
            }
            ReferenceKind::Issue => {
                format!("{API}/repos/{repository}/issues/{}", target.number)
            }
        };

        let response = ctx
            .http
            .get(&endpoint)
            .bearer_auth(token)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await;

        let (status, body) = match read_body(response).await {
            Ok(pair) => pair,
            Err(outcome) => return outcome,
        };

        let payload: Value = match serde_json::from_str(&body) {
            Ok(payload) => payload,
            Err(error) => {
                tracing::warn!(?error, "unreadable GitHub payload");
                return Outcome::inconclusive(
                    VerificationFailure::Transient,
                    "GitHub's reply was unreadable. This will be tried again.",
                );
            }
        };

        if !(200..300).contains(&status) {
            // The repository was readable a moment ago, so a 404 here really does
            // mean the artefact is not there.
            if status == 404 {
                return Outcome::failed(
                    format!("GitHub has nothing at {} in {repository}.", target.number),
                    json!({ "number": target.number, "status": status }),
                );
            }
            return classify(status, false, &body);
        }

        match (target.kind, requirement.method.as_str()) {
            (ReferenceKind::PullRequest, "pr_merged") => {
                interpret_pr_merged(&requirement.params, &payload)
            }
            (ReferenceKind::PullRequest, "pr_opened") => {
                interpret_pr_opened(&requirement.params, &payload)
            }
            (ReferenceKind::Issue, "issue_opened") => {
                interpret_issue(&requirement.params, &payload)
            }
            _ => Outcome::inconclusive(
                VerificationFailure::Misconfigured,
                "This condition cannot be checked against that kind of link.",
            ),
        }
    }

    /// Look at the account's recent activity.
    async fn search_activity(
        &self,
        ctx: &VerificationContext<'_>,
        token: &str,
        requirement: &Requirement,
        repository: &str,
    ) -> Outcome {
        self.search(
            ctx,
            token,
            &requirement.method,
            repository,
            &requirement.params,
        )
        .await
    }

    async fn search(
        &self,
        ctx: &VerificationContext<'_>,
        token: &str,
        method: &str,
        repository: &str,
        params: &Value,
    ) -> Outcome {
        // `@me` rather than the stored handle: the token already identifies the
        // account, and a handle a user has since changed would search for
        // somebody else's work.
        let qualifier = match method {
            "pr_merged" => "author:@me type:pr is:merged",
            "pr_opened" => "author:@me type:pr",
            "issue_opened" => "author:@me type:issue",
            "pr_reviewed" => "reviewed-by:@me type:pr",
            _ => {
                return Outcome::inconclusive(
                    VerificationFailure::Misconfigured,
                    "This condition is not one GitHub can be asked about.",
                );
            }
        };

        let query = format!("repo:{repository} {qualifier}");

        let response = ctx
            .http
            .get(format!("{API}/search/issues"))
            .query(&[("q", query.as_str()), ("per_page", "20")])
            .bearer_auth(token)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header(reqwest::header::USER_AGENT, USER_AGENT)
            .send()
            .await;

        let (status, body) = match read_body(response).await {
            Ok(pair) => pair,
            Err(outcome) => return outcome,
        };

        if !(200..300).contains(&status) {
            let limited = status == 403 && body.contains("rate limit");
            return classify(status, limited, &body);
        }

        let payload: Value = match serde_json::from_str(&body) {
            Ok(payload) => payload,
            Err(error) => {
                tracing::warn!(?error, "unreadable GitHub search reply");
                return Outcome::inconclusive(
                    VerificationFailure::Transient,
                    "GitHub's reply was unreadable. This will be tried again.",
                );
            }
        };

        let items: Vec<Value> = payload
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        interpret_search(method, params, &items, None)
    }
}

/// Whether a GitHub response says we are out of quota.
///
/// Read from the headers rather than the body, because GitHub uses 403 for both
/// "you are rate limited" and "you may not read this", and the two need different
/// answers.
fn is_rate_limited(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|remaining| remaining.trim() == "0")
}

const USER_AGENT: &str = "StrydeSpot";

/// Read a response body, or return the outcome that explains why it could not be
/// read.
///
/// A transport failure is never a failed condition: the provider not answering is
/// a fact about us.
async fn read_body(
    response: Result<reqwest::Response, reqwest::Error>,
) -> Result<(u16, String), Outcome> {
    match response {
        Ok(response) => {
            let status = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            Ok((status, body))
        }
        Err(error) => {
            tracing::warn!(?error, "a GitHub request failed");
            Err(Outcome::pending(
                VerificationFailure::Transient,
                "We could not reach GitHub just now. This will be tried again.",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requirement(method: &str, params: Value) -> Requirement {
        Requirement {
            id: uuid::Uuid::now_v7(),
            provider: VerificationProvider::Github,
            method: method.to_string(),
            params,
            is_required: true,
            mode: crate::domain::RequirementMode::Automatic,
        }
    }

    fn evidence(uri: &str) -> Evidence {
        Evidence {
            id: uuid::Uuid::now_v7(),
            requirement_id: None,
            kind: EvidenceKind::GithubPr,
            uri: Some(uri.to_string()),
            payload: json!({}),
        }
    }

    #[test]
    fn a_pull_request_url_is_read() {
        let reference = read_reference("https://github.com/botchain/core/pull/42").expect("read");

        assert_eq!(reference.owner, "botchain");
        assert_eq!(reference.repository, "core");
        assert_eq!(reference.number, 42);
        assert_eq!(reference.kind, ReferenceKind::PullRequest);
    }

    #[test]
    fn an_issue_url_is_read_as_an_issue() {
        let reference = read_reference("https://github.com/botchain/core/issues/7").expect("read");

        assert_eq!(reference.kind, ReferenceKind::Issue);
        assert_eq!(reference.number, 7);
    }

    #[test]
    fn a_shorthand_reference_is_read() {
        let reference = read_reference("botchain/core#12").expect("read");

        assert_eq!(reference.owner, "botchain");
        assert_eq!(reference.number, 12);
    }

    #[test]
    fn a_url_that_is_not_a_reference_is_not_read_as_one() {
        for candidate in [
            "https://example.com/docs",
            "https://github.com/botchain/core",
            "https://github.com/botchain/core/tree/dev",
            "not a url at all",
            "https://github.com/botchain/core/pull/not-a-number",
        ] {
            assert!(
                read_reference(candidate).is_none(),
                "`{candidate}` should not parse as a reference"
            );
        }
    }

    #[test]
    fn evidence_is_matched_to_the_condition_that_asked_for_it() {
        let pr = requirement("pr_merged", json!({ "repository": "botchain/core" }));
        let issue = requirement("issue_opened", json!({ "repository": "botchain/core" }));

        let items = vec![evidence("https://github.com/botchain/core/issues/7")];

        assert!(
            find_reference(&pr, &items).is_none(),
            "an issue link must not satisfy a pull request condition"
        );
        assert!(find_reference(&issue, &items).is_some());
    }

    #[test]
    fn a_merged_pull_request_passes() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "botchain/core" }),
            &json!({ "number": 42, "state": "closed", "merged": true, "title": "Add a thing", "base": { "ref": "dev" } }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn an_unmerged_pull_request_fails_and_says_so() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "botchain/core" }),
            &json!({ "number": 42, "state": "open", "merged": false, "title": "Add a thing" }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
        // A failure has to be actionable, so it names the actual state.
        assert!(outcome.reason.as_deref().unwrap().contains("open"));
    }

    #[test]
    fn the_wrong_base_branch_fails_and_names_both_branches() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "botchain/core", "base_branch": "dev" }),
            &json!({ "merged": true, "state": "closed", "base": { "ref": "main" } }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
        let reason = outcome.reason.unwrap();
        assert!(reason.contains("main"), "the actual branch: {reason}");
        assert!(reason.contains("dev"), "the expected branch: {reason}");
    }

    #[test]
    fn a_missing_label_fails() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "botchain/core", "label": "bounty" }),
            &json!({ "merged": true, "state": "closed", "labels": [{ "name": "docs" }] }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_label_matches_regardless_of_case() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "botchain/core", "label": "Bounty" }),
            &json!({ "merged": true, "state": "closed", "labels": [{ "name": "bounty" }] }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn a_title_match_is_case_insensitive() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "botchain/core", "title_contains": "SETTLEMENT" }),
            &json!({ "merged": true, "state": "closed", "title": "Document the Settlement flow" }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn nothing_found_in_activity_is_a_failure_with_a_way_forward() {
        let outcome = interpret_search(
            "pr_merged",
            &json!({ "repository": "botchain/core" }),
            &[],
            None,
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
        let reason = outcome.reason.unwrap();
        assert!(
            reason.contains("Submit a link"),
            "a contributor with private activity needs to be told how to proceed: {reason}"
        );
    }

    #[test]
    fn activity_older_than_the_stryde_does_not_count() {
        let since = chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);

        let items = vec![json!({
            "number": 1,
            "title": "Old work",
            "created_at": "2025-06-01T00:00:00Z"
        })];

        let outcome = interpret_search("pr_merged", &json!({}), &items, Some(since));
        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_failure_to_reach_github_is_never_a_failed_condition() {
        // The whole point of the classification: an outage must not read as
        // "your work is wrong".
        for (status, limited) in [
            (401u16, false),
            (403, true),
            (403, false),
            (500, false),
            (502, false),
        ] {
            let outcome = classify(status, limited, "");

            assert_ne!(
                outcome.status,
                crate::domain::VerificationStatus::Failed,
                "status {status} (rate limited: {limited}) must not fail the contributor"
            );
        }
    }

    #[test]
    fn a_rate_limit_is_retryable_and_a_missing_credential_is_not() {
        assert_eq!(
            classify(403, true, "").status,
            crate::domain::VerificationStatus::Pending
        );
        assert_eq!(
            classify(401, false, "").status,
            crate::domain::VerificationStatus::Inconclusive
        );
        assert_eq!(
            classify(401, false, "").failure,
            Some(VerificationFailure::MissingAuthorization)
        );
    }

    #[test]
    fn a_configuration_error_is_ours_and_not_the_contributors() {
        let outcome = classify(422, false, "");
        assert_eq!(outcome.failure, Some(VerificationFailure::Misconfigured));
        assert_ne!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_pull_request_is_not_an_issue() {
        // GitHub's issues endpoint returns pull requests too, and counting one as
        // an issue would let an "open an issue" condition be satisfied by
        // something else entirely.
        let outcome = interpret_issue(
            &json!({ "repository": "botchain/core" }),
            &json!({ "number": 3, "title": "Fix it", "pull_request": { "url": "..." } }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn an_issue_with_the_expected_label_and_title_passes() {
        let outcome = interpret_issue(
            &json!({ "repository": "botchain/core", "title_contains": "bug", "label": "triage" }),
            &json!({ "number": 3, "title": "A bug report", "labels": [{ "name": "triage" }] }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn the_reference_is_chosen_from_the_evidence_that_matches() {
        let pr = requirement("pr_merged", json!({ "repository": "botchain/core" }));

        let items = vec![
            evidence("https://example.com/notes"),
            evidence("https://github.com/botchain/core/pull/9"),
        ];

        assert_eq!(find_reference(&pr, &items).unwrap().number, 9);
    }
}
