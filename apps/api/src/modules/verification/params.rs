//! Requirement parameters: what a condition on a Stryde actually asks for.
//!
//! Every `(provider, method)` pair has a schema, and a requirement whose params do
//! not validate against it is refused at Stryde creation with a field-level error.
//! That is what keeps an unverifiable Stryde from being published: a creator
//! cannot configure a condition that nothing can check, because there is no
//! vocabulary for one.
//!
//! The schemas are hand-written rather than derived from a JSON Schema library.
//! Two providers and six methods do not justify a dependency, and hand-written
//! validation produces the error messages a creator actually sees. What matters is
//! that the *shape* of each condition exists in one place, and that adding a
//! condition is adding an entry here — not a branch in Stryde logic.
//!
//! The same table drives the creator-facing form: [`catalog`] describes each
//! condition in the words the interface uses, so the guided fields and the
//! validation cannot disagree.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::{ConnectionProvider, VerificationProvider};
use crate::error::{AppError, AppResult};

/// How a condition's field should be presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    /// A URL or a reference such as `owner/repo`.
    Reference,
    /// One of a closed set, given in `choices`.
    Choice,
    /// A whole number.
    Number,
    /// A list of words.
    Words,
    /// A time window in hours.
    Hours,
}

/// One field of one condition.
#[derive(Debug, Clone, Serialize)]
pub struct Field {
    pub name: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    pub required: bool,
    pub help: &'static str,
    /// Present for [`FieldKind::Choice`].
    pub choices: &'static [&'static str],
}

/// A condition a creator can configure.
#[derive(Debug, Clone, Serialize)]
pub struct Condition {
    pub provider: VerificationProvider,
    pub method: &'static str,
    /// The one-line description shown when choosing.
    pub label: &'static str,
    /// A sentence of explanation under the label.
    pub help: &'static str,
    /// Whether the interface offers this at all. Unsupported methods are absent
    /// from the catalog rather than present and refused.
    pub fields: &'static [Field],
    /// The extra provider scopes this condition needs, so the contributor's
    /// connection can be widened rather than failing.
    pub required_scopes: &'static [&'static str],
    /// The connection this needs, when it needs one.
    pub requires_connection: Option<ConnectionProvider>,
}

const fn field(
    name: &'static str,
    label: &'static str,
    kind: FieldKind,
    required: bool,
    help: &'static str,
) -> Field {
    Field {
        name,
        label,
        kind,
        required,
        help,
        choices: &[],
    }
}

const fn choice(
    name: &'static str,
    label: &'static str,
    help: &'static str,
    choices: &'static [&'static str],
) -> Field {
    Field {
        name,
        label,
        kind: FieldKind::Choice,
        required: true,
        help,
        choices,
    }
}

// ─── The catalog ──────────────────────────────────────────────────────────────

/// Every condition StrydeSpot can check.
///
/// Grouped by the provider a creator picks first, which is how the creation flow
/// presents it: choose manual review, GitHub or X, then choose what to require.
pub const CONDITIONS: &[Condition] = &[
    // ── GitHub ────────────────────────────────────────────────────────────────
    Condition {
        provider: VerificationProvider::Github,
        method: "pr_merged",
        label: "A pull request is merged",
        help: "The contributor opens a pull request and it gets merged into the branch you name.",
        fields: &[
            field(
                "repository",
                "Repository",
                FieldKind::Reference,
                true,
                "A public repository, written as owner/name, for example acme/core.",
            ),
            field(
                "base_branch",
                "Merged into",
                FieldKind::Text,
                false,
                "Leave empty for any branch.",
            ),
            field(
                "title_contains",
                "Title contains",
                FieldKind::Text,
                false,
                "Optional. Useful when a repository has other work going on.",
            ),
            field(
                "label",
                "Carries the label",
                FieldKind::Text,
                false,
                "Optional. Only counts pull requests with this label.",
            ),
        ],
        required_scopes: &["public_repo"],
        requires_connection: Some(ConnectionProvider::Github),
    },
    Condition {
        provider: VerificationProvider::Github,
        method: "pr_opened",
        label: "A pull request is opened",
        help: "The contributor opens a pull request, whether or not it is merged.",
        fields: &[
            field(
                "repository",
                "Repository",
                FieldKind::Reference,
                true,
                "A public repository, written as owner/name.",
            ),
            field(
                "base_branch",
                "Targets the branch",
                FieldKind::Text,
                false,
                "Leave empty for any branch.",
            ),
            field(
                "title_contains",
                "Title contains",
                FieldKind::Text,
                false,
                "Optional.",
            ),
        ],
        required_scopes: &["public_repo"],
        requires_connection: Some(ConnectionProvider::Github),
    },
    Condition {
        provider: VerificationProvider::Github,
        method: "issue_opened",
        label: "An issue is opened",
        help: "The contributor opens an issue in your repository.",
        fields: &[
            field(
                "repository",
                "Repository",
                FieldKind::Reference,
                true,
                "A public repository, written as owner/name.",
            ),
            field(
                "title_contains",
                "Title contains",
                FieldKind::Text,
                false,
                "Optional. Useful for a template such as a bug report.",
            ),
            field(
                "label",
                "Carries the label",
                FieldKind::Text,
                false,
                "Optional.",
            ),
        ],
        required_scopes: &["public_repo"],
        requires_connection: Some(ConnectionProvider::Github),
    },
    Condition {
        provider: VerificationProvider::Github,
        method: "pr_reviewed",
        label: "A pull request is reviewed",
        help: "The contributor reviews the pull request they link, using their connected GitHub account.",
        fields: &[field(
            "repository",
            "Repository",
            FieldKind::Reference,
            true,
            "A public repository, written as owner/name.",
        )],
        required_scopes: &["public_repo"],
        requires_connection: Some(ConnectionProvider::Github),
    },
    // ── X ─────────────────────────────────────────────────────────────────────
    Condition {
        provider: VerificationProvider::X,
        method: "post_created",
        label: "A post is published",
        help: "The contributor posts on X with the words or tags you require.",
        fields: &[
            field(
                "must_contain",
                "Must contain",
                FieldKind::Words,
                true,
                "Words, hashtags or a mention. All of them have to appear.",
            ),
            field(
                "within_hours",
                "Published within",
                FieldKind::Hours,
                false,
                "How recent the post has to be. Leave empty for any time after you published this Stryde.",
            ),
        ],
        required_scopes: &["tweet.read"],
        requires_connection: Some(ConnectionProvider::X),
    },
    Condition {
        provider: VerificationProvider::X,
        method: "account_interaction",
        label: "A post is liked or reposted",
        help: "The contributor interacts with a post you name.",
        fields: &[
            field(
                "post_url",
                "Post",
                FieldKind::Reference,
                true,
                "The link to the post they have to interact with.",
            ),
            choice(
                "interaction",
                "Interaction",
                "What counts.",
                &["like", "repost", "either"],
            ),
        ],
        required_scopes: &["like.read", "tweet.read"],
        requires_connection: Some(ConnectionProvider::X),
    },
    Condition {
        provider: VerificationProvider::X,
        method: "mentions_account",
        label: "Your account is mentioned",
        help: "The contributor posts something that mentions the account you name.",
        fields: &[
            field(
                "handle",
                "Account",
                FieldKind::Text,
                true,
                "Without the @, for example acme.",
            ),
            field(
                "within_hours",
                "Posted within",
                FieldKind::Hours,
                false,
                "Leave empty for any time after you published this Stryde.",
            ),
        ],
        required_scopes: &["tweet.read"],
        requires_connection: Some(ConnectionProvider::X),
    },
    // ── Custom ────────────────────────────────────────────────────────────────
    Condition {
        provider: VerificationProvider::Human,
        method: "manual_approval",
        label: "Someone reviews it",
        help: "You decide by hand. Use this for anything a provider cannot check, or as a final check on top of one that can.",
        fields: &[field(
            "expectation",
            "What you are looking for",
            FieldKind::Text,
            false,
            "Shown to the contributor so they know what you will check. For example: a deployed page, described in their submission.",
        )],
        required_scopes: &[],
        requires_connection: None,
    },
];

/// The conditions, for the creator-facing form.
pub fn catalog() -> &'static [Condition] {
    CONDITIONS
}

pub fn find(provider: VerificationProvider, method: &str) -> Option<&'static Condition> {
    CONDITIONS
        .iter()
        .find(|condition| condition.provider == provider && condition.method == method)
}

/// The scopes a condition needs, so a connection can be widened before it fails.
pub fn required_scopes(provider: VerificationProvider, method: &str) -> &'static [&'static str] {
    find(provider, method)
        .map(|condition| condition.required_scopes)
        .unwrap_or(&[])
}

/// The connection a condition needs, if any.
pub fn requires_connection(
    provider: VerificationProvider,
    method: &str,
) -> Option<ConnectionProvider> {
    find(provider, method).and_then(|condition| condition.requires_connection)
}

/// Whether this build can check this condition at all.
pub fn is_supported(provider: VerificationProvider, method: &str) -> bool {
    find(provider, method).is_some()
}

// ─── Validation ───────────────────────────────────────────────────────────────

/// Validate a requirement's params, returning them normalised.
///
/// Unknown keys are dropped rather than refused. A creator editing a Stryde whose
/// condition changed shape should not be blocked by a field that no longer means
/// anything, and keeping it would make the stored params disagree with the
/// schema that is supposed to describe them.
pub fn validate(provider: VerificationProvider, method: &str, params: &Value) -> AppResult<Value> {
    let condition = find(provider, method).ok_or_else(|| {
        AppError::unprocessable(
            crate::error::codes::REQUIREMENT_UNSUPPORTED,
            format!("StrydeSpot does not know how to check `{method}` with `{provider}`."),
        )
    })?;

    let object = match params {
        Value::Null => serde_json::Map::new(),
        Value::Object(map) => map.clone(),
        _ => {
            return Err(AppError::field(
                "params",
                "A condition's settings must be an object.",
            ));
        }
    };

    let mut cleaned = serde_json::Map::new();

    for field in condition.fields {
        let raw = object.get(field.name);

        let value = match field.kind {
            FieldKind::Number | FieldKind::Hours => match raw.and_then(Value::as_i64) {
                Some(number) if number > 0 => Value::from(number),
                Some(_) => {
                    return Err(AppError::field(
                        "params",
                        format!("{} must be a positive number.", field.label),
                    ));
                }
                None if field.required => {
                    return Err(AppError::field(
                        "params",
                        format!("{} is required for this condition.", field.label),
                    ));
                }
                None => continue,
            },
            FieldKind::Choice => match raw.and_then(Value::as_str) {
                Some(chosen) if field.choices.contains(&chosen) => Value::from(chosen),
                Some(chosen) => {
                    return Err(AppError::field(
                        "params",
                        format!(
                            "`{chosen}` is not one of the allowed values for {}.",
                            field.label
                        ),
                    ));
                }
                None if field.required => {
                    return Err(AppError::field(
                        "params",
                        format!("Choose a value for {}.", field.label),
                    ));
                }
                None => continue,
            },
            FieldKind::Words => {
                let words = match raw {
                    Some(Value::Array(items)) => items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|word| word.trim().to_string())
                        .filter(|word| !word.is_empty())
                        .collect::<Vec<_>>(),
                    // A single string is accepted and split on commas or spaces,
                    // because that is how somebody types a list into a text box.
                    Some(Value::String(text)) => text
                        .split([',', ' '])
                        .map(|word| word.trim().to_string())
                        .filter(|word| !word.is_empty())
                        .collect(),
                    _ => Vec::new(),
                };

                if words.is_empty() {
                    if field.required {
                        return Err(AppError::field(
                            "params",
                            format!("{} needs at least one word.", field.label),
                        ));
                    }
                    continue;
                }

                if words.len() > 20 {
                    return Err(AppError::field(
                        "params",
                        format!("{} can hold at most 20 words.", field.label),
                    ));
                }

                Value::Array(words.into_iter().map(Value::from).collect())
            }
            FieldKind::Text | FieldKind::Reference => {
                match raw.and_then(Value::as_str).map(str::trim) {
                    Some(text) if !text.is_empty() => {
                        if text.chars().count() > 200 {
                            return Err(AppError::field(
                                "params",
                                format!("{} is too long.", field.label),
                            ));
                        }
                        Value::from(text)
                    }
                    _ if field.required => {
                        return Err(AppError::field(
                            "params",
                            format!("{} is required for this condition.", field.label),
                        ));
                    }
                    _ => continue,
                }
            }
        };

        // The one shape check that has to be done here rather than by a provider:
        // a repository reference that is not `owner/name` would send a request to
        // a URL that cannot exist, and the resulting 404 looks to a contributor
        // like their work is missing.
        if field.kind == FieldKind::Reference && field.name == "repository" {
            let text = value.as_str().unwrap_or_default();
            if !is_valid_repository(text) {
                return Err(AppError::field(
                    "params",
                    "A repository has to be written as owner/name, for example acme/core.",
                ));
            }
        }

        cleaned.insert(field.name.to_string(), value);
    }

    Ok(Value::Object(cleaned))
}

/// Whether a repository name is safe to use as an owner/name GitHub API path.
pub fn is_valid_repository(value: &str) -> bool {
    let parts: Vec<&str> = value.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && *part != "."
                && *part != ".."
                && part.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
                })
        })
}

/// A one-line summary of a condition, for the contributor's requirement list and
/// for the creator's preview.
///
/// Written here rather than in the interface so that the preview a creator sees
/// and the requirement a contributor reads are the same sentence. A second
/// implementation in the client is a second thing to keep in step, and the client
/// is the one that would drift.
pub fn summarise(provider: VerificationProvider, method: &str, params: &Value) -> String {
    let Some(condition) = find(provider, method) else {
        return "A condition this version cannot check".to_string();
    };

    let text = |name: &str| -> Option<String> {
        params.get(name).and_then(Value::as_str).map(str::to_string)
    };
    let number = |name: &str| params.get(name).and_then(Value::as_i64);
    let words = |name: &str| -> Vec<String> {
        params
            .get(name)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };

    let window = |hours: Option<i64>| -> String {
        match hours {
            Some(1) => " within the last hour".to_string(),
            Some(hours) => format!(" within {hours} hours"),
            None => String::new(),
        }
    };

    match (provider, method) {
        (VerificationProvider::Github, "pr_merged") => {
            let mut sentence = format!(
                "Open a pull request in {}",
                text("repository").unwrap_or_else(|| "the repository".into())
            );
            if let Some(branch) = text("base_branch") {
                sentence.push_str(&format!(" against {branch}"));
            }
            if let Some(title) = text("title_contains") {
                sentence.push_str(&format!(" with `{title}` in the title"));
            }
            if let Some(label) = text("label") {
                sentence.push_str(&format!(" labelled {label}"));
            }
            sentence.push_str(", and have it merged.");
            sentence
        }
        (VerificationProvider::Github, "pr_opened") => {
            let mut sentence = format!(
                "Open a pull request in {}",
                text("repository").unwrap_or_else(|| "the repository".into())
            );
            if let Some(title) = text("title_contains") {
                sentence.push_str(&format!(" with `{title}` in the title"));
            }
            sentence.push('.');
            sentence
        }
        (VerificationProvider::Github, "issue_opened") => {
            let mut sentence = format!(
                "Open an issue in {}",
                text("repository").unwrap_or_else(|| "the repository".into())
            );
            if let Some(title) = text("title_contains") {
                sentence.push_str(&format!(" titled `{title}`"));
            }
            sentence.push('.');
            sentence
        }
        (VerificationProvider::Github, "pr_reviewed") => format!(
            "Review a pull request in {}.",
            text("repository").unwrap_or_else(|| "the repository".into())
        ),
        (VerificationProvider::X, "post_created") => {
            let required = words("must_contain");
            format!(
                "Publish a post containing {}{}{}.",
                required
                    .iter()
                    .map(|word| format!("`{word}`"))
                    .collect::<Vec<_>>()
                    .join(" and "),
                window(number("within_hours")),
                if number("within_hours").is_some() {
                    " of submitting"
                } else {
                    ""
                }
            )
        }
        (VerificationProvider::X, "account_interaction") => {
            let verb = match text("interaction").as_deref() {
                Some("like") => "Like",
                Some("repost") => "Repost",
                _ => "Like or repost",
            };
            format!(
                "{} {}.",
                verb,
                text("post_url").unwrap_or_else(|| "the post".into())
            )
        }
        (VerificationProvider::X, "mentions_account") => format!(
            "Publish a post mentioning @{}{}.",
            text("handle").unwrap_or_else(|| "the account".into()),
            window(number("within_hours"))
        ),
        (VerificationProvider::Human, "manual_approval") => match text("expectation") {
            Some(expectation) => format!("A person checks this: {expectation}"),
            None => "A person checks this by hand.".to_string(),
        },
        _ => condition.label.to_string(),
    }
}

/// Whether this condition is settled by a provider or needs a person.
///
/// Read from the catalog rather than decided here, so a condition cannot be
/// described as automatic in the interface while a person is the one who decides.
pub fn is_automatic(provider: VerificationProvider, method: &str) -> bool {
    find(provider, method)
        .map(|condition| condition.requires_connection.is_some())
        .unwrap_or(false)
}

/// Whether this condition is checked against something the contributor links.
///
/// GitHub pull request and issue checks can look up the exact reference; other
/// providers read the connected account's activity, and a person reads the
/// submission itself, so neither asks for a link.
pub fn requires_evidence(provider: VerificationProvider, method: &str) -> bool {
    provider == VerificationProvider::Github
        && (method.starts_with("pr_") || method.starts_with("issue_"))
}

/// The wire shape the creation request uses.
#[derive(Debug, Clone, Deserialize)]
pub struct RequirementParams(pub Value);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_repository_has_to_be_owner_slash_name() {
        // A malformed reference would produce a 404 from the provider, which a
        // contributor reads as "my work is missing".
        for bad in ["acme", "acme/", "/core", "a/b/c"] {
            let error = validate(
                VerificationProvider::Github,
                "pr_merged",
                &json!({ "repository": bad }),
            )
            .expect_err("must be refused");

            assert_eq!(error.code(), "validation_failed");
        }

        assert!(
            validate(
                VerificationProvider::Github,
                "pr_merged",
                &json!({ "repository": "acme/core" })
            )
            .is_ok()
        );
    }

    #[test]
    fn a_required_field_that_is_missing_is_refused_by_name() {
        let error = validate(VerificationProvider::Github, "pr_merged", &json!({}))
            .expect_err("repository is required");

        // Asserted on the field errors rather than the display string: the field
        // errors are what a client reads and what a form maps back to an input.
        let fields = error.field_errors();
        assert_eq!(fields.len(), 1);
        assert!(
            fields[0].message.contains("Repository"),
            "the refusal should name the field: {:?}",
            fields[0].message
        );
    }

    #[test]
    fn unknown_settings_are_dropped_rather_than_kept() {
        let cleaned = validate(
            VerificationProvider::Github,
            "pr_merged",
            &json!({ "repository": "acme/core", "nonsense": true }),
        )
        .expect("valid");

        assert_eq!(cleaned["repository"], "acme/core");
        assert!(cleaned.get("nonsense").is_none());
    }

    #[test]
    fn a_condition_the_catalog_does_not_know_is_refused() {
        let error = validate(VerificationProvider::Github, "star_repo", &json!({}))
            .expect_err("not a condition");

        assert_eq!(error.code(), crate::error::codes::REQUIREMENT_UNSUPPORTED);
    }

    #[test]
    fn a_choice_outside_its_closed_set_is_refused() {
        let error = validate(
            VerificationProvider::X,
            "account_interaction",
            &json!({ "post_url": "https://x.com/a/status/1", "interaction": "quote" }),
        )
        .expect_err("quote is not offered");

        let fields = error.field_errors();
        assert!(
            fields[0].message.contains("quote"),
            "the refusal should name the value that was wrong: {:?}",
            fields[0].message
        );
    }

    #[test]
    fn words_may_be_typed_as_a_list_or_as_a_sentence() {
        let from_text = validate(
            VerificationProvider::X,
            "post_created",
            &json!({ "must_contain": "@acme, #buildinpublic" }),
        )
        .expect("valid");

        assert_eq!(
            from_text["must_contain"],
            json!(["@acme", "#buildinpublic"])
        );

        let from_array = validate(
            VerificationProvider::X,
            "post_created",
            &json!({ "must_contain": ["@acme", "#buildinpublic"] }),
        )
        .expect("valid");

        assert_eq!(from_text["must_contain"], from_array["must_contain"]);
    }

    #[test]
    fn a_currently_supported_set_covers_every_condition() {
        // Every entry in the catalog must be resolvable by `find`, or the form
        // would offer a condition that creation then refuses.
        for condition in CONDITIONS {
            assert!(
                find(condition.provider, condition.method).is_some(),
                "{} {} is in the catalog but not findable",
                condition.provider,
                condition.method
            );
        }
    }

    #[test]
    fn the_catalog_covers_the_three_methods_the_brief_names() {
        let providers: Vec<VerificationProvider> = CONDITIONS
            .iter()
            .map(|condition| condition.provider)
            .collect();

        assert!(providers.contains(&VerificationProvider::Github));
        assert!(providers.contains(&VerificationProvider::X));
        assert!(providers.contains(&VerificationProvider::Human));
    }

    #[test]
    fn a_summary_says_what_to_do_not_which_parameters_were_set() {
        let summary = summarise(
            VerificationProvider::Github,
            "pr_merged",
            &json!({ "repository": "acme/core", "base_branch": "dev" }),
        );

        assert!(summary.contains("acme/core"));
        assert!(summary.contains("dev"));
        assert!(summary.contains("merged"));
        // The contributor should never read a parameter name.
        assert!(!summary.contains("base_branch"));
        assert!(!summary.contains("repository"));
    }

    #[test]
    fn a_time_window_reads_as_a_sentence() {
        assert_eq!(
            summarise(
                VerificationProvider::X,
                "post_created",
                &json!({ "must_contain": ["#acme"], "within_hours": 48 })
            ),
            "Publish a post containing `#acme` within 48 hours of submitting."
        );

        assert_eq!(
            summarise(
                VerificationProvider::X,
                "post_created",
                &json!({ "must_contain": ["#acme"] })
            ),
            "Publish a post containing `#acme`."
        );
    }

    #[test]
    fn a_like_and_a_repost_read_differently() {
        let like = summarise(
            VerificationProvider::X,
            "account_interaction",
            &json!({ "post_url": "https://x.com/a/status/1", "interaction": "like" }),
        );
        let either = summarise(
            VerificationProvider::X,
            "account_interaction",
            &json!({ "post_url": "https://x.com/a/status/1", "interaction": "either" }),
        );

        assert!(like.starts_with("Like "));
        assert!(either.starts_with("Like or repost "));
    }

    #[test]
    fn a_custom_condition_repeats_the_expectation_where_there_is_one() {
        let with = summarise(
            VerificationProvider::Human,
            "manual_approval",
            &json!({ "expectation": "a link to the deployed page" }),
        );
        assert!(with.contains("a link to the deployed page"));

        let without = summarise(VerificationProvider::Human, "manual_approval", &json!({}));
        assert!(without.contains("by hand"));
    }

    #[test]
    fn only_the_provider_conditions_are_automatic() {
        assert!(is_automatic(VerificationProvider::Github, "pr_merged"));
        assert!(is_automatic(VerificationProvider::X, "post_created"));
        assert!(!is_automatic(
            VerificationProvider::Human,
            "manual_approval"
        ));
    }

    #[test]
    fn only_reference_conditions_ask_for_a_link() {
        assert!(requires_evidence(VerificationProvider::Github, "pr_merged"));
        assert!(requires_evidence(
            VerificationProvider::Github,
            "issue_opened"
        ));
        assert!(requires_evidence(
            VerificationProvider::Github,
            "pr_reviewed"
        ));
        assert!(!requires_evidence(VerificationProvider::X, "post_created"));
        assert!(!requires_evidence(
            VerificationProvider::Human,
            "manual_approval"
        ));
    }
}
