//! Submission and review endpoints.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use uuid::Uuid;

use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::{Authorized, MaybeActor};
use crate::modules::submissions::service::{ReviewRequest, SubmissionQuery, SubmitRequest};
use crate::modules::submissions::{SubmissionPage, SubmissionView};

/// Deliver work against a Stryde.
///
/// The same call serves a first submission and a resubmission: the status the
/// Stryde is in decides which, so a client cannot ask for the wrong one.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/submissions",
    tag = "submissions",
    request_body = SubmitRequest,
    params(("stryde_id" = Uuid, Path, description = "The Stryde being delivered")),
    responses(
        (status = 201, description = "Revision recorded", body = SubmissionView),
        (status = 403, description = "Not the assigned contributor", body = crate::error::ProblemDetails),
        (status = 409, description = "A revision is already awaiting a decision", body = crate::error::ProblemDetails),
        (status = 422, description = "Validation failed", body = crate::error::ProblemDetails),
    ),
)]
pub async fn submit(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<SubmitRequest>,
) -> AppResult<(StatusCode, Json<SubmissionView>)> {
    let view = state
        .submissions
        .submit(&authorized.actor, stryde_id, request)
        .await?;

    Ok((StatusCode::CREATED, Json(view)))
}

/// Every revision delivered against a Stryde.
///
/// Refused rather than emptied for anyone who is neither the contributor nor a
/// reviewer: an empty list would suggest there is nothing to see, when the truth
/// is that it is not theirs to see.
#[utoipa::path(
    get,
    path = "/api/v1/strydes/{stryde_id}/submissions",
    tag = "submissions",
    params(
        ("stryde_id" = Uuid, Path, description = "The Stryde whose history is read"),
        SubmissionQuery
    ),
    responses(
        (status = 200, description = "A page of revisions, newest first", body = SubmissionPage),
        (status = 404, description = "No such Stryde, or not visible to this viewer", body = crate::error::ProblemDetails),
    ),
)]
pub async fn list(
    State(state): State<AppState>,
    MaybeActor(actor): MaybeActor,
    Path(stryde_id): Path<Uuid>,
    Query(query): Query<SubmissionQuery>,
) -> AppResult<Json<SubmissionPage>> {
    Ok(Json(
        state.submissions.list(&actor, stryde_id, query).await?,
    ))
}

/// Decide a revision: approve it, reject it, or ask for changes.
///
/// Approval is not payment. It records that the work is accepted, and the reward
/// is settled in a later phase.
#[utoipa::path(
    post,
    path = "/api/v1/submissions/{submission_id}/review",
    tag = "submissions",
    request_body = ReviewRequest,
    params(("submission_id" = Uuid, Path, description = "The revision being decided")),
    responses(
        (status = 200, description = "Decision recorded", body = SubmissionView),
        (status = 403, description = "Not permitted to review this work", body = crate::error::ProblemDetails),
        (status = 409, description = "Already decided", body = crate::error::ProblemDetails),
        (status = 422, description = "A refusal has to say why", body = crate::error::ProblemDetails),
    ),
)]
pub async fn review(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(submission_id): Path<Uuid>,
    Json(request): Json<ReviewRequest>,
) -> AppResult<Json<SubmissionView>> {
    Ok(Json(
        state
            .submissions
            .review(&authorized.actor, submission_id, request)
            .await?,
    ))
}
