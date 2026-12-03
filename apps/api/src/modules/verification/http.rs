//! Verification endpoints.
//!
//! Three: the catalog of conditions, which must come from the same table
//! creation validates against; a preview, so a creator reads the requirement in
//! the contributor's own words while they are still choosing it; and on-demand
//! re-running of a check whose provider was briefly unavailable.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::VerificationProvider;
use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::Authorized;
use crate::modules::submissions::SubmissionView;
use crate::modules::verification::engine::ConditionCatalog;
use crate::modules::verification::params;

/// One condition as it is being configured, before any Stryde exists.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PreviewCondition {
    pub provider: VerificationProvider,
    pub method: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PreviewRequest {
    pub conditions: Vec<PreviewCondition>,
}

/// What one configured condition reads as, and whether it could be stored.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PreviewedCondition {
    /// The sentence a contributor will be shown, with the creator's own values
    /// in it.
    pub summary: String,
    /// Whether the values are complete and well-formed enough to publish.
    pub valid: bool,
    /// Why not, when they are not. Written for a creator rather than a
    /// developer.
    pub problem: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct PreviewResponse {
    pub data: Vec<PreviewedCondition>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct GithubRepositoryRequest {
    pub repository: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct GithubRepositoryResponse {
    pub is_public: bool,
}

/// Every condition a creator can configure.
///
/// Public, because a contributor deciding whether to take work on needs to
/// understand what will be asked of them, and that question should not require an
/// account to answer. Nothing here is specific to a viewer.
#[utoipa::path(
    get,
    path = "/api/v1/verification/conditions",
    tag = "verification",
    responses(
        (status = 200, description = "The condition catalog", body = ConditionCatalog),
    ),
)]
pub async fn conditions() -> AppResult<Json<ConditionCatalog>> {
    Ok(Json(crate::modules::verification::catalog()))
}

/// What the conditions being configured will ask of a contributor.
///
/// The same `summarise` the requirement list uses, so a creator reads the
/// contributor's sentence while choosing the condition rather than a paraphrase
/// that has to be kept in step. Validation runs here too, so a condition that
/// cannot be stored is reported while it is being written instead of when the
/// Stryde is published.
#[utoipa::path(
    post,
    path = "/api/v1/verification/preview",
    tag = "verification",
    request_body = PreviewRequest,
    responses(
        (status = 200, description = "The conditions in the contributor's words", body = PreviewResponse),
    ),
)]
pub async fn preview(Json(request): Json<PreviewRequest>) -> AppResult<Json<PreviewResponse>> {
    let data = request
        .conditions
        .iter()
        .map(|condition| {
            // The catalog, not the request, decides whether a method exists, so
            // an unknown one is reported rather than summarised as if it were
            // real.
            if !params::is_supported(condition.provider, &condition.method) {
                return PreviewedCondition {
                    summary: "A condition this version cannot check.".to_string(),
                    valid: false,
                    problem: Some("That is not something StrydeSpot can check.".to_string()),
                };
            }

            match params::validate(condition.provider, &condition.method, &condition.params) {
                Ok(normalised) => PreviewedCondition {
                    summary: params::summarise(condition.provider, &condition.method, &normalised),
                    valid: true,
                    problem: None,
                },
                Err(error) => PreviewedCondition {
                    summary: params::summarise(
                        condition.provider,
                        &condition.method,
                        &condition.params,
                    ),
                    valid: false,
                    problem: Some(error.detail()),
                },
            }
        })
        .collect();

    Ok(Json(PreviewResponse { data }))
}

/// Confirm that a repository is public before a creator saves a GitHub condition.
#[utoipa::path(
    post,
    path = "/api/v1/verification/github-repository",
    tag = "verification",
    request_body = GithubRepositoryRequest,
    responses(
        (status = 200, description = "The repository is public", body = GithubRepositoryResponse),
        (status = 422, description = "The repository is private or unavailable", body = crate::error::ProblemDetails),
        (status = 503, description = "GitHub could not be reached", body = crate::error::ProblemDetails),
    ),
)]
pub async fn check_github_repository(
    State(state): State<AppState>,
    _authorized: Authorized,
    Json(request): Json<GithubRepositoryRequest>,
) -> AppResult<Json<GithubRepositoryResponse>> {
    state
        .strydes
        .check_github_repository(&request.repository)
        .await?;

    Ok(Json(GithubRepositoryResponse { is_public: true }))
}

/// Run a submission's checks again.
///
/// For a condition that was `inconclusive` because a provider was briefly
/// unavailable, which is the case a contributor can do something about by
/// waiting and trying again. A `failed` condition is not re-run into a pass: the
/// work itself has to change.
#[utoipa::path(
    post,
    path = "/api/v1/submissions/{submission_id}/verify",
    tag = "verification",
    params(("submission_id" = Uuid, Path, description = "The submission to check again")),
    responses(
        (status = 200, description = "The new results", body = SubmissionView),
        (status = 403, description = "Not permitted to see this work", body = crate::error::ProblemDetails),
        (status = 409, description = "The submission has already been decided", body = crate::error::ProblemDetails),
    ),
)]
pub async fn reverify(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(submission_id): Path<Uuid>,
) -> AppResult<Json<SubmissionView>> {
    state
        .verification
        .reverify(&authorized.actor, submission_id)
        .await?;

    // The whole submission is returned rather than just the results, so the client
    // renders one consistent document instead of merging a partial answer into
    // state it already had.
    Ok(Json(
        state
            .submissions
            .view_one(&authorized.actor, submission_id)
            .await?,
    ))
}
