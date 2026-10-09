//! Verification endpoints.
//!
//! Two, and both are about information the interface cannot derive itself: the
//! catalog of conditions, which must come from the same table creation validates
//! against, and on-demand re-running of a check whose provider was briefly
//! unavailable.

use axum::Json;
use axum::extract::{Path, State};
use uuid::Uuid;

use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::Authorized;
use crate::modules::submissions::SubmissionView;
use crate::modules::verification::engine::ConditionCatalog;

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

/// Run a submission's checks again.
///
/// For a condition that was `inconclusive` because a provider was briefly
/// unavailable, which is the case a contributor can do something about by
/// waiting and trying again. A `failed` condition is not re-run into a pass: the
/// work itself has to change, which means a new revision.
#[utoipa::path(
    post,
    path = "/api/v1/submissions/{submission_id}/verify",
    tag = "verification",
    params(("submission_id" = Uuid, Path, description = "The revision to check again")),
    responses(
        (status = 200, description = "The new results", body = SubmissionView),
        (status = 403, description = "Not permitted to see this work", body = crate::error::ProblemDetails),
        (status = 409, description = "The revision has already been decided", body = crate::error::ProblemDetails),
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

    // The whole revision is returned rather than just the results, so the client
    // renders one consistent document instead of merging a partial answer into
    // state it already had.
    Ok(Json(
        state
            .submissions
            .view_one(&authorized.actor, submission_id)
            .await?,
    ))
}
