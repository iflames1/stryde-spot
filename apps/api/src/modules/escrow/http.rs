//! Escrow endpoints.
//!
//! Every write takes a transaction hash, not an amount or a success flag. The
//! service verifies the transaction before it records anything, so a client
//! cannot pay a contributor by claiming to have done so.

use axum::Json;
use axum::extract::{Path, State};
use uuid::Uuid;

use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::{Authorized, MaybeActor};
use crate::modules::escrow::service::{EscrowConfigView, EscrowResponse};

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct PrepareRequest {
    /// The wallet the organization will fund from. It must already be linked to
    /// the signed-in account.
    pub funder_address: String,
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct TransactionRequest {
    /// The hash of the confirmed transaction to verify.
    pub tx_hash: String,
}

/// What the escrow rail is, and whether it is available.
#[utoipa::path(
    get,
    path = "/api/v1/escrow/config",
    tag = "escrow",
    responses((status = 200, description = "Escrow configuration", body = EscrowConfigView)),
)]
pub async fn config(State(state): State<AppState>) -> Json<EscrowConfigView> {
    Json(state.escrow.config_view())
}

/// The escrow for a Stryde.
#[utoipa::path(
    get,
    path = "/api/v1/strydes/{stryde_id}/escrow",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    responses(
        (status = 200, description = "Escrow state", body = EscrowResponse),
        (status = 404, description = "No such Stryde", body = crate::error::ProblemDetails),
    ),
)]
pub async fn view(
    State(state): State<AppState>,
    MaybeActor(actor): MaybeActor,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(state.escrow.view(&actor, stryde_id).await?))
}

/// Prepare a deterministic task key and record the intended funder.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/escrow",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    request_body = PrepareRequest,
    responses(
        (status = 200, description = "Prepared escrow", body = EscrowResponse),
        (status = 403, description = "Not an organization administrator", body = crate::error::ProblemDetails),
        (status = 422, description = "The Stryde cannot be escrowed", body = crate::error::ProblemDetails),
        (status = 503, description = "Escrow is not configured", body = crate::error::ProblemDetails),
    ),
)]
pub async fn prepare(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<PrepareRequest>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(
        state
            .escrow
            .prepare(&authorized.actor, stryde_id, &request.funder_address)
            .await?,
    ))
}

/// Confirm the funding transaction.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/escrow/funding",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    request_body = TransactionRequest,
    responses(
        (status = 200, description = "Funding verified", body = EscrowResponse),
        (status = 409, description = "A different funding transaction exists", body = crate::error::ProblemDetails),
        (status = 422, description = "The transaction is not the expected escrow event", body = crate::error::ProblemDetails),
    ),
)]
pub async fn confirm_funding(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<TransactionRequest>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(
        state
            .escrow
            .confirm_funding(&authorized.actor, stryde_id, &request.tx_hash)
            .await?,
    ))
}

/// Confirm the contributor assignment transaction.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/escrow/assignment",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    request_body = TransactionRequest,
    responses(
        (status = 200, description = "Assignment verified", body = EscrowResponse),
        (status = 422, description = "The transaction or state is not what was expected", body = crate::error::ProblemDetails),
    ),
)]
pub async fn confirm_assignment(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<TransactionRequest>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(
        state
            .escrow
            .confirm_assignment(&authorized.actor, stryde_id, &request.tx_hash)
            .await?,
    ))
}

/// Confirm that the contributor anchored the evidence hash.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/escrow/evidence",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    request_body = TransactionRequest,
    responses(
        (status = 200, description = "Evidence verified", body = EscrowResponse),
        (status = 422, description = "The hash does not match the submission", body = crate::error::ProblemDetails),
    ),
)]
pub async fn confirm_evidence(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<TransactionRequest>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(
        state
            .escrow
            .confirm_evidence(&authorized.actor, stryde_id, &request.tx_hash)
            .await?,
    ))
}

/// Approve the submitted revision. The first half of approve-and-pay.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/escrow/approve",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    responses(
        (status = 200, description = "Review recorded; settlement is next", body = EscrowResponse),
        (status = 403, description = "Not an organization administrator", body = crate::error::ProblemDetails),
        (status = 422, description = "Nothing to approve, or already decided", body = crate::error::ProblemDetails),
    ),
)]
pub async fn approve(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(
        state.escrow.approve(&authorized.actor, stryde_id).await?,
    ))
}

/// Confirm that the funder released the funds.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/escrow/settlement",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    request_body = TransactionRequest,
    responses(
        (status = 200, description = "Settlement verified", body = EscrowResponse),
        (status = 422, description = "The work was not approved or the transaction is wrong", body = crate::error::ProblemDetails),
    ),
)]
pub async fn confirm_settlement(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<TransactionRequest>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(
        state
            .escrow
            .confirm_settlement(&authorized.actor, stryde_id, &request.tx_hash)
            .await?,
    ))
}

/// Confirm that the funder reclaimed the funds.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/escrow/refund",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    request_body = TransactionRequest,
    responses(
        (status = 200, description = "Refund verified", body = EscrowResponse),
        (status = 422, description = "The transaction is not a refund", body = crate::error::ProblemDetails),
    ),
)]
pub async fn confirm_refund(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<TransactionRequest>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(
        state
            .escrow
            .confirm_refund(&authorized.actor, stryde_id, &request.tx_hash)
            .await?,
    ))
}

/// Re-read the chain and repair the stored escrow state.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/escrow/reconcile",
    tag = "escrow",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    responses(
        (status = 200, description = "Reconciled escrow", body = EscrowResponse),
        (status = 404, description = "No escrow task", body = crate::error::ProblemDetails),
        (status = 503, description = "The escrow network is unavailable", body = crate::error::ProblemDetails),
    ),
)]
pub async fn reconcile(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<EscrowResponse>> {
    Ok(Json(
        state.escrow.reconcile(&authorized.actor, stryde_id).await?,
    ))
}
