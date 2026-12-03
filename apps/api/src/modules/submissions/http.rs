//! Submission and review endpoints.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use uuid::Uuid;

use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::{Authorized, MaybeActor};
use crate::modules::escrow::service::PayoutInstruction;
use crate::modules::submissions::service::{ReviewRequest, SubmissionQuery, SubmitRequest};
use crate::modules::submissions::{SubmissionPage, SubmissionView};

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct ParticipationRequestInput {
    pub message: Option<String>,
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct ParticipationDecisionInput {
    pub approved: bool,
    pub note: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/participation-requests",
    tag = "submissions",
    request_body = ParticipationRequestInput,
    responses(
        (status = 201, description = "Participation request created"),
        (status = 422, description = "This Stryde does not accept participation requests"),
    ),
)]
pub async fn request_participation(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<ParticipationRequestInput>,
) -> AppResult<StatusCode> {
    state
        .submissions
        .request_participation(&authorized.actor, stryde_id, request.message)
        .await?;
    Ok(StatusCode::CREATED)
}

#[utoipa::path(
    get,
    path = "/api/v1/strydes/{stryde_id}/participation-requests",
    tag = "submissions",
    responses(
        (status = 200, description = "Participation requests", body = [crate::modules::submissions::service::ParticipationRequestView]),
        (status = 403, description = "Not permitted to review this Stryde"),
    ),
)]
pub async fn list_participation_requests(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<Vec<crate::modules::submissions::service::ParticipationRequestView>>> {
    Ok(Json(
        state
            .submissions
            .list_participation_requests(&authorized.actor, stryde_id)
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/strydes/{stryde_id}/participation",
    tag = "submissions",
    responses((status = 200, description = "The requesting user's participation state")),
)]
pub async fn participation_status(
    State(state): State<AppState>,
    actor: MaybeActor,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<Option<String>>> {
    Ok(Json(
        state
            .submissions
            .participation_status(&actor.0, stryde_id)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/participation-requests/{request_id}",
    tag = "submissions",
    request_body = ParticipationDecisionInput,
    responses(
        (status = 200, description = "Participation request decided"),
        (status = 403, description = "Not permitted to review this Stryde"),
        (status = 409, description = "Request already decided"),
    ),
)]
pub async fn decide_participation(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(request_id): Path<Uuid>,
    Json(request): Json<ParticipationDecisionInput>,
) -> AppResult<StatusCode> {
    state
        .submissions
        .decide_participation(
            &authorized.actor,
            request_id,
            request.approved,
            request.note,
        )
        .await?;
    Ok(StatusCode::OK)
}

/// Deliver work against a Stryde.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/submissions",
    tag = "submissions",
    request_body = SubmitRequest,
    params(("stryde_id" = Uuid, Path, description = "The Stryde being delivered")),
    responses(
        (status = 201, description = "Submission recorded", body = SubmissionView),
        (status = 403, description = "No linked wallet, or signed out", body = crate::error::ProblemDetails),
        (status = 409, description = "Already deciding your last submission, or full", body = crate::error::ProblemDetails),
        (status = 422, description = "Validation failed, or evidence missing", body = crate::error::ProblemDetails),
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

/// Every submission the viewer may read.
#[utoipa::path(
    get,
    path = "/api/v1/strydes/{stryde_id}/submissions",
    tag = "submissions",
    params(
        ("stryde_id" = Uuid, Path, description = "The Stryde whose submissions are read"),
        SubmissionQuery
    ),
    responses(
        (status = 200, description = "A page of submissions, newest first", body = SubmissionPage),
        (status = 404, description = "No such Stryde, or not visible", body = crate::error::ProblemDetails),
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

/// One submission.
pub async fn get(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(submission_id): Path<Uuid>,
) -> AppResult<Json<SubmissionView>> {
    Ok(Json(
        state
            .submissions
            .view_one(&authorized.actor, submission_id)
            .await?,
    ))
}

/// Approve a submission and get the instruction that pays it.
///
/// The approval is recorded, a place is allocated, and the response names the
/// exact `paySlot` call the organization signs. The money moves when that
/// transaction is confirmed through `/escrow/payout`.
#[utoipa::path(
    post,
    path = "/api/v1/submissions/{submission_id}/approve",
    tag = "submissions",
    params(("submission_id" = Uuid, Path, description = "The submission being accepted")),
    responses(
        (status = 200, description = "Approved; sign the returned call to pay", body = PayoutInstruction),
        (status = 403, description = "Not permitted to review this work", body = crate::error::ProblemDetails),
        (status = 409, description = "Already decided, or no place left", body = crate::error::ProblemDetails),
    ),
)]
pub async fn approve(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(submission_id): Path<Uuid>,
) -> AppResult<Json<PayoutInstruction>> {
    Ok(Json(
        state
            .escrow
            .approve(&authorized.actor, submission_id)
            .await?,
    ))
}

/// Reject a submission.
#[utoipa::path(
    post,
    path = "/api/v1/submissions/{submission_id}/reject",
    tag = "submissions",
    request_body = ReviewRequest,
    params(("submission_id" = Uuid, Path, description = "The submission being declined")),
    responses(
        (status = 200, description = "Decision recorded", body = SubmissionView),
        (status = 422, description = "A rejection has to say why", body = crate::error::ProblemDetails),
    ),
)]
pub async fn reject(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(submission_id): Path<Uuid>,
    Json(request): Json<ReviewRequest>,
) -> AppResult<Json<SubmissionView>> {
    Ok(Json(
        state
            .submissions
            .reject(&authorized.actor, submission_id, request.comment)
            .await?,
    ))
}

/// Queue or retry the contributor's automatic payout.
#[utoipa::path(
    post,
    path = "/api/v1/submissions/{submission_id}/payout",
    tag = "submissions",
    params(("submission_id" = Uuid, Path, description = "The submission to pay")),
    responses(
        (status = 202, description = "Payout queued or already in progress", body = SubmissionView),
        (status = 403, description = "Only the contributor may request this payout", body = crate::error::ProblemDetails),
        (status = 422, description = "The submission is not eligible for automatic payout", body = crate::error::ProblemDetails),
    ),
)]
pub async fn request_payout(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(submission_id): Path<Uuid>,
) -> AppResult<(StatusCode, Json<SubmissionView>)> {
    let view = state
        .submissions
        .request_payout(&authorized.actor, submission_id)
        .await?;

    Ok((StatusCode::ACCEPTED, Json(view)))
}
