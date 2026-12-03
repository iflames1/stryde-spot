//! GitHub verification.
//!
//! Contributors submit the exact pull request or issue URL they want checked.
//! This keeps the check bounded to one artifact and avoids an expensive search
//! through the linked account's activity.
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
use crate::error::{AppError, AppResult, codes};
use crate::modules::verification::{
    Evidence, Outcome, Requirement, VerificationContext, VerificationProvider as Provider,
};

const API: &str = "https://api.github.com";

/// Refuse repositories the OAuth app cannot reliably read.
pub async fn ensure_public_repository(http: &reqwest::Client, repository: &str) -> AppResult<()> {
    if !super::params::is_valid_repository(repository) {
        return Err(AppError::field(
            "repository",
            "Use owner/name, for example acme/core.",
        ));
    }

    let response = http
        .get(format!("{API}/repos/{repository}"))
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(%repository, ?error, "could not check GitHub repository visibility");
            AppError::unavailable(
                codes::UNAVAILABLE,
                "GitHub could not be reached to check repository visibility. Try again shortly.",
            )
        })?;

    let status = response.status();
    if status.is_success() {
        let payload: Value = response.json().await.map_err(|error| {
            tracing::warn!(%repository, ?error, "GitHub repository response was unreadable");
            AppError::unavailable(
                codes::UNAVAILABLE,
                "GitHub's repository visibility could not be confirmed. Try again shortly.",
            )
        })?;

        return match payload.get("private").and_then(Value::as_bool) {
            Some(false) => Ok(()),
            Some(true) => Err(private_repository_error()),
            None => Err(AppError::unavailable(
                codes::UNAVAILABLE,
                "GitHub's repository visibility could not be confirmed. Try again shortly.",
            )),
        };
    }

    if status.as_u16() == 403 && is_rate_limited(&response) {
        return Err(AppError::unavailable(
            codes::UNAVAILABLE,
            "GitHub is rate limiting repository checks. Try again shortly.",
        ));
    }

    if status.as_u16() == 404 {
        return Err(private_repository_error());
    }

    tracing::warn!(%repository, %status, "GitHub repository visibility check failed");
    Err(AppError::unavailable(
        codes::UNAVAILABLE,
        "GitHub could not confirm repository visibility. Try again shortly.",
    ))
}

fn private_repository_error() -> AppError {
    AppError::unprocessable(
        codes::VALIDATION_FAILED,
        "This repository isn't publicly accessible. Private repositories aren't currently supported; check the owner and repository name.",
    )
}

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
                        "{repository} is not publicly accessible. Private repositories are not currently supported."
                    ),
                );
            }
            RepositoryState::AuthorizationRejected => {
                return Outcome::inconclusive(
                    VerificationFailure::MissingAuthorization,
                    "GitHub rejected access to your account. Reconnect GitHub and try again.",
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
                    "GitHub could not confirm access to this repository. Check the connection and try again.",
                );
            }
        }

        let Some(target) = find_reference(requirement, evidence) else {
            let artifact = if requirement.method.starts_with("issue_") {
                "issue"
            } else {
                "pull request"
            };
            return Outcome::failed(
                format!("Add the full GitHub URL to the {artifact} you want checked."),
                json!({ "evidence_required": true }),
            );
        };

        self.check_reference(ctx, token.expose(), requirement, &repository, &target)
            .await
    }
}

enum RepositoryState {
    Visible,
    /// The repository is missing or isn't accessible to this connection.
    NotVisible,
    AuthorizationRejected,
    RateLimited,
    Unreachable,
}

fn classify_repository_status(status: u16, rate_limited: bool) -> RepositoryState {
    match status {
        200..=299 => RepositoryState::Visible,
        401 => RepositoryState::AuthorizationRejected,
        404 => RepositoryState::NotVisible,
        403 if rate_limited => RepositoryState::RateLimited,
        429 => RepositoryState::RateLimited,
        _ => RepositoryState::Unreachable,
    }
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

/// Read a full GitHub pull request or issue URL out of submitted evidence.
pub fn read_reference(raw: &str) -> Option<Reference> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }

    let path = url.path().strip_prefix('/')?;
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 4
        || parts.iter().any(|part| part.is_empty())
        || !valid_repository_part(parts[0])
        || !valid_repository_part(parts[1])
    {
        return None;
    }

    let kind = match parts[2] {
        "pull" => ReferenceKind::PullRequest,
        "issues" => ReferenceKind::Issue,
        _ => return None,
    };
    let number = parts[3].parse::<i64>().ok()?;
    if number <= 0 {
        return None;
    }

    Some(Reference {
        owner: parts[0].to_string(),
        repository: parts[1].to_string(),
        kind,
        number,
    })
}

fn valid_repository_part(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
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

/// Interpret a GitHub API failure.
///
/// The classification is the point: 401 means the credential is gone and the user
/// has to reconnect, rate-limited 403s should retry, and other 403s are ambiguous.
pub fn classify(status: u16, rate_limited: bool, body: &str) -> Outcome {
    match status {
        401 => Outcome::inconclusive(
            VerificationFailure::MissingAuthorization,
            "GitHub rejected our access to your account. Reconnect GitHub to continue.",
        ),
        403 if rate_limited || is_secondary_rate_limit_body(body) => Outcome::pending(
            VerificationFailure::Transient,
            "GitHub is rate limiting us. This will be checked again shortly.",
        ),
        429 => Outcome::pending(
            VerificationFailure::Transient,
            "GitHub is rate limiting us. This will be checked again shortly.",
        ),
        403 => Outcome::inconclusive(
            VerificationFailure::Transient,
            "GitHub could not confirm access to this repository. Check the connection and try again.",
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
            Ok(response) => {
                classify_repository_status(response.status().as_u16(), is_rate_limited(&response))
            }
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

        if requirement.method == "pr_reviewed" {
            if target.kind != ReferenceKind::PullRequest {
                return Outcome::failed(
                    "That link is not a pull request.",
                    json!({ "kind": "issue" }),
                );
            }

            return self
                .check_pull_request_review(ctx, token, repository, target)
                .await;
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

        let rate_limited = response.as_ref().ok().is_some_and(is_rate_limited);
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
            return classify(status, rate_limited, &body);
        }

        let outcome = match (target.kind, requirement.method.as_str()) {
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
        };

        if outcome.status == crate::domain::VerificationStatus::Passed
            && let Err(outcome) = verify_artifact_author(ctx.account_handle, &payload, target.kind)
        {
            return outcome;
        }

        outcome
    }

    /// Check whether the connected account reviewed the exact pull request.
    async fn check_pull_request_review(
        &self,
        ctx: &VerificationContext<'_>,
        token: &str,
        repository: &str,
        target: &Reference,
    ) -> Outcome {
        let Some(expected_handle) = ctx
            .account_handle
            .filter(|handle| !handle.trim().is_empty())
        else {
            return Outcome::inconclusive(
                VerificationFailure::MissingAuthorization,
                "We could not confirm the username on your connected GitHub account. Reconnect GitHub and try again.",
            );
        };

        // GitHub paginates at 100 reviews. Bound the total provider work; a PR
        // with more than 1,000 reviews is unusual and can be retried after review.
        for page in 1..=10 {
            let response = ctx
                .http
                .get(format!(
                    "{API}/repos/{repository}/pulls/{}/reviews",
                    target.number
                ))
                .query(&[("per_page", "100"), ("page", &page.to_string())])
                .bearer_auth(token)
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .header(reqwest::header::USER_AGENT, USER_AGENT)
                .send()
                .await;

            let rate_limited = response.as_ref().ok().is_some_and(is_rate_limited);
            let (status, body) = match read_body(response).await {
                Ok(pair) => pair,
                Err(outcome) => return outcome,
            };

            if !(200..300).contains(&status) {
                return classify(status, rate_limited, &body);
            }

            let reviews: Vec<Value> = match serde_json::from_str(&body) {
                Ok(reviews) => reviews,
                Err(error) => {
                    tracing::warn!(?error, "unreadable GitHub reviews reply");
                    return Outcome::inconclusive(
                        VerificationFailure::Transient,
                        "GitHub's reply was unreadable. This will be tried again.",
                    );
                }
            };

            if let Some(review) = reviews.iter().find(|review| {
                review
                    .get("user")
                    .and_then(|user| user.get("login"))
                    .and_then(Value::as_str)
                    .is_some_and(|login| login.eq_ignore_ascii_case(expected_handle))
            }) {
                return Outcome::passed(json!({
                    "number": target.number,
                    "reviewer": expected_handle,
                    "review_state": review.get("state"),
                }));
            }

            if reviews.len() < 100 {
                return Outcome::failed(
                    format!(
                        "No review by your connected GitHub account was found on pull request #{}.",
                        target.number
                    ),
                    json!({ "number": target.number, "reviewer": expected_handle }),
                );
            }
        }

        Outcome::pending(
            VerificationFailure::Transient,
            "This pull request has an unusually large review history. GitHub will be checked again shortly.",
        )
    }
}

fn verify_artifact_author(
    expected_handle: Option<&str>,
    payload: &Value,
    kind: ReferenceKind,
) -> Result<(), Outcome> {
    let Some(expected_handle) = expected_handle.filter(|handle| !handle.trim().is_empty()) else {
        return Err(Outcome::inconclusive(
            VerificationFailure::MissingAuthorization,
            "We could not confirm the username on your connected GitHub account. Reconnect GitHub and try again.",
        ));
    };

    let Some(actual_handle) = payload
        .get("user")
        .and_then(|user| user.get("login"))
        .and_then(Value::as_str)
    else {
        return Err(Outcome::inconclusive(
            VerificationFailure::Transient,
            "GitHub did not include the author for that link. This will be checked again.",
        ));
    };

    if !actual_handle.eq_ignore_ascii_case(expected_handle) {
        let artifact = match kind {
            ReferenceKind::PullRequest => "pull request",
            ReferenceKind::Issue => "issue",
        };
        return Err(Outcome::failed(
            format!(
                "That {artifact} was opened by @{actual_handle}, not your connected GitHub account @{expected_handle}."
            ),
            json!({ "author": actual_handle, "connected_account": expected_handle }),
        ));
    }

    Ok(())
}

/// Whether a GitHub response says we are out of quota.
///
/// Use provider rate-limit headers; 403 bodies are also checked after reading.
fn is_rate_limited(response: &reqwest::Response) -> bool {
    response.headers().contains_key("retry-after")
        || response
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|remaining| remaining.trim() == "0")
}

fn is_secondary_rate_limit_body(body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    body.contains("secondary rate limit") || body.contains("abuse detection")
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
        let reference = read_reference("https://github.com/acme/core/pull/42").expect("read");

        assert_eq!(reference.owner, "acme");
        assert_eq!(reference.repository, "core");
        assert_eq!(reference.number, 42);
        assert_eq!(reference.kind, ReferenceKind::PullRequest);
    }

    #[test]
    fn an_issue_url_is_read_as_an_issue() {
        let reference = read_reference("https://github.com/acme/core/issues/7").expect("read");

        assert_eq!(reference.kind, ReferenceKind::Issue);
        assert_eq!(reference.number, 7);
    }

    #[test]
    fn a_shorthand_reference_is_not_a_full_github_link() {
        assert!(read_reference("acme/core#12").is_none());
    }

    #[test]
    fn a_url_that_is_not_a_reference_is_not_read_as_one() {
        for candidate in [
            "https://example.com/docs",
            "https://github.com/acme/core",
            "https://github.com/acme/core/tree/dev",
            "https://example.com/github.com/acme/core/pull/12",
            "http://github.com/acme/core/pull/12",
            "not a url at all",
            "https://github.com/acme/core/pull/not-a-number",
            "https://github.com/acme/core/pull/0",
        ] {
            assert!(
                read_reference(candidate).is_none(),
                "`{candidate}` should not parse as a reference"
            );
        }
    }

    #[test]
    fn evidence_is_matched_to_the_condition_that_asked_for_it() {
        let pr = requirement("pr_merged", json!({ "repository": "acme/core" }));
        let issue = requirement("issue_opened", json!({ "repository": "acme/core" }));

        let items = vec![evidence("https://github.com/acme/core/issues/7")];

        assert!(
            find_reference(&pr, &items).is_none(),
            "an issue link must not satisfy a pull request condition"
        );
        assert!(find_reference(&issue, &items).is_some());
    }

    #[test]
    fn a_merged_pull_request_passes() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "acme/core" }),
            &json!({ "number": 42, "state": "closed", "merged": true, "title": "Add a thing", "base": { "ref": "dev" } }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn an_unmerged_pull_request_fails_and_says_so() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "acme/core" }),
            &json!({ "number": 42, "state": "open", "merged": false, "title": "Add a thing" }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
        // A failure has to be actionable, so it names the actual state.
        assert!(outcome.reason.as_deref().unwrap().contains("open"));
    }

    #[test]
    fn the_wrong_base_branch_fails_and_names_both_branches() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "acme/core", "base_branch": "dev" }),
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
            &json!({ "repository": "acme/core", "label": "bounty" }),
            &json!({ "merged": true, "state": "closed", "labels": [{ "name": "docs" }] }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn a_label_matches_regardless_of_case() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "acme/core", "label": "Bounty" }),
            &json!({ "merged": true, "state": "closed", "labels": [{ "name": "bounty" }] }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn an_ambiguous_github_forbidden_response_is_not_misreported_as_private() {
        assert!(matches!(
            classify_repository_status(403, false),
            RepositoryState::Unreachable
        ));
        assert!(matches!(
            classify_repository_status(403, true),
            RepositoryState::RateLimited
        ));
        assert!(matches!(
            classify_repository_status(404, false),
            RepositoryState::NotVisible
        ));
        assert!(matches!(
            classify_repository_status(401, false),
            RepositoryState::AuthorizationRejected
        ));
    }

    #[test]
    fn a_title_match_is_case_insensitive() {
        let outcome = interpret_pr_merged(
            &json!({ "repository": "acme/core", "title_contains": "SETTLEMENT" }),
            &json!({ "merged": true, "state": "closed", "title": "Document the Settlement flow" }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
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
        assert_eq!(
            classify(403, false, r#"{"message":"secondary rate limit"}"#).status,
            crate::domain::VerificationStatus::Pending
        );
        assert_eq!(
            classify(429, false, "").status,
            crate::domain::VerificationStatus::Pending
        );
        assert_eq!(
            classify(403, false, "").failure,
            Some(VerificationFailure::Transient)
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
            &json!({ "repository": "acme/core" }),
            &json!({ "number": 3, "title": "Fix it", "pull_request": { "url": "..." } }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Failed);
    }

    #[test]
    fn an_issue_with_the_expected_label_and_title_passes() {
        let outcome = interpret_issue(
            &json!({ "repository": "acme/core", "title_contains": "bug", "label": "triage" }),
            &json!({ "number": 3, "title": "A bug report", "labels": [{ "name": "triage" }] }),
        );

        assert_eq!(outcome.status, crate::domain::VerificationStatus::Passed);
    }

    #[test]
    fn the_reference_is_chosen_from_the_evidence_that_matches() {
        let pr = requirement("pr_merged", json!({ "repository": "acme/core" }));

        let items = vec![
            evidence("https://example.com/notes"),
            evidence("https://github.com/acme/core/pull/9"),
        ];

        assert_eq!(find_reference(&pr, &items).unwrap().number, 9);
    }
}
