//! Stryde endpoints.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures::stream::Stream;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::{Authorized, MaybeActor};
use crate::modules::escrow::service::EscrowResponse;
use crate::modules::organizations::ProjectRef;
use crate::modules::strydes::service::{
    CancelRequest, CreateStrydeRequest, RequirementView, SearchQuery, StrydePage, StrydeSummary,
    StrydeViewFull, TransitionRequest, UpdateStrydeRequest,
};
use crate::platform::pagination::Page;

#[derive(Debug, Serialize, ToSchema)]
pub struct TimelineResponse {
    pub data: Vec<crate::modules::activity::ActivityEntry>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RequirementResponse {
    pub data: Vec<RequirementView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StrydeListResponse {
    pub data: Vec<StrydeSummary>,
}

/// A created Stryde together with the escrow task that funds it.
///
/// One response, because the creation is not finished until the reward is
/// locked: the client uses `escrow` to sign the funding transaction.
#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedStrydeResponse {
    pub stryde: StrydeViewFull,
    pub escrow: EscrowResponse,
}

/// The answer to a cancellation request.
///
/// `refund_required` tells the client to sign `refundTask` and confirm it through
/// `/escrow/refund`. When it is false the Stryde is already cancelled.
#[derive(Debug, Serialize, ToSchema)]
pub struct CancelResponse {
    pub stryde: StrydeViewFull,
    pub refund_required: bool,
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct TimelineQuery {
    pub limit: Option<i64>,
}

/// Create a draft and prepare its escrow task.
///
/// The funder's wallet must already be linked to the caller. The draft is
/// removed again if the escrow cannot be prepared, so a failed creation leaves
/// nothing behind.
#[utoipa::path(
    post,
    path = "/api/v1/organizations/{organization}/projects/{project}/strydes",
    tag = "strydes",
    params(
        ("organization" = String, Path, description = "The organization's slug"),
        ("project" = String, Path, description = "The project's slug"),
    ),
    request_body = CreateStrydeRequest,
    responses(
        (status = 201, description = "Draft created and escrow prepared", body = CreatedStrydeResponse),
        (status = 403, description = "Not permitted, or no linked wallet", body = crate::error::ProblemDetails),
        (status = 422, description = "Validation failed", body = crate::error::ProblemDetails),
    ),
)]
pub async fn create(
    State(state): State<AppState>,
    authorized: Authorized,
    Path((organization, project)): Path<(String, String)>,
    Json(request): Json<CreateStrydeRequest>,
) -> AppResult<(StatusCode, Json<CreatedStrydeResponse>)> {
    let funder_address = request.funder_address.clone();

    let stryde = state
        .strydes
        .create(
            &authorized.actor,
            &ProjectRef::from_paths(&organization, &project),
            request,
        )
        .await?;

    match state
        .escrow
        .prepare(&authorized.actor, stryde.id, &funder_address)
        .await
    {
        Ok(escrow) => Ok((
            StatusCode::CREATED,
            Json(CreatedStrydeResponse { stryde, escrow }),
        )),
        Err(error) => {
            // No money moved, so the draft is a dead end without its escrow.
            if let Err(cleanup) = state
                .strydes
                .discard_draft(&authorized.actor, stryde.id)
                .await
            {
                tracing::warn!(%error, %cleanup, stryde = %stryde.id, "could not discard an unfunded draft");
            }
            Err(error)
        }
    }
}

/// Discover published work.
#[utoipa::path(
    get,
    path = "/api/v1/strydes",
    tag = "strydes",
    params(SearchQuery),
    responses((status = 200, description = "A page of work", body = StrydePage)),
)]
pub async fn search(
    State(state): State<AppState>,
    MaybeActor(actor): MaybeActor,
    Query(query): Query<SearchQuery>,
) -> AppResult<Json<StrydePage>> {
    Ok(Json(state.strydes.search(&actor, query).await?))
}

/// One Stryde, by its short path.
#[utoipa::path(
    get,
    path = "/api/v1/strydes/{reference}",
    tag = "strydes",
    params(("reference" = String, Path, description = "The Stryde's short path")),
    responses(
        (status = 200, description = "The Stryde", body = StrydeViewFull),
        (status = 404, description = "No such Stryde, or not visible", body = crate::error::ProblemDetails),
    ),
)]
pub async fn get(
    State(state): State<AppState>,
    MaybeActor(actor): MaybeActor,
    Path(reference): Path<String>,
) -> AppResult<Json<StrydeViewFull>> {
    Ok(Json(state.strydes.view_by_path(&actor, &reference).await?))
}

/// Edit a draft.
pub async fn update(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<UpdateStrydeRequest>,
) -> AppResult<Json<StrydeViewFull>> {
    Ok(Json(
        state
            .strydes
            .update(&authorized.actor, stryde_id, request)
            .await?,
    ))
}

/// Pull a lifecycle trigger.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/transitions",
    tag = "strydes",
    request_body = TransitionRequest,
    responses(
        (status = 200, description = "Moved", body = StrydeViewFull),
        (status = 409, description = "The Stryde changed underneath you", body = crate::error::ProblemDetails),
        (status = 422, description = "That transition is not available", body = crate::error::ProblemDetails),
    ),
)]
pub async fn transition(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<TransitionRequest>,
) -> AppResult<Json<StrydeViewFull>> {
    Ok(Json(
        state
            .strydes
            .transition(&authorized.actor, stryde_id, request)
            .await?,
    ))
}

/// Cancel a Stryde.
///
/// A funded Stryde answers `refund_required: true`; the client then signs
/// `refundTask` and confirms it through `/escrow/refund`.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/cancel",
    tag = "strydes",
    request_body = CancelRequest,
    responses(
        (status = 200, description = "Cancelled, or ready to refund", body = CancelResponse),
        (status = 422, description = "A submission is waiting, or nothing can be refunded", body = crate::error::ProblemDetails),
    ),
)]
pub async fn cancel(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<CancelRequest>,
) -> AppResult<Json<CancelResponse>> {
    let (stryde, refund_required) = state
        .strydes
        .begin_cancel(&authorized.actor, stryde_id, request.version)
        .await?;

    Ok(Json(CancelResponse {
        stryde,
        refund_required,
    }))
}

/// Discard an unfunded draft.
pub async fn discard(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    state
        .strydes
        .discard_draft(&authorized.actor, stryde_id)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// A Stryde's requirements.
pub async fn requirements(
    State(state): State<AppState>,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<RequirementResponse>> {
    Ok(Json(RequirementResponse {
        data: state.strydes.requirements(stryde_id).await?,
    }))
}

/// What has happened so far.
pub async fn timeline(
    State(state): State<AppState>,
    MaybeActor(actor): MaybeActor,
    Path(stryde_id): Path<Uuid>,
    Query(query): Query<TimelineQuery>,
) -> AppResult<Json<TimelineResponse>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);

    Ok(Json(TimelineResponse {
        data: state.strydes.timeline(&actor, stryde_id, limit).await?,
    }))
}

/// A project's work.
pub async fn for_project(
    State(state): State<AppState>,
    Path((organization, project)): Path<(String, String)>,
    MaybeActor(actor): MaybeActor,
) -> AppResult<Json<StrydeListResponse>> {
    let data = state
        .strydes
        .for_project(&actor, &ProjectRef::from_paths(&organization, &project), 50)
        .await?;

    Ok(Json(StrydeListResponse { data }))
}

/// A live view of one Stryde.
///
/// Server-sent events rather than a socket: the stream is one-way, it reconnects
/// on its own, and it needs no new protocol on either side. The event carries a
/// cheap fingerprint of the facts a page renders; the client refetches when it
/// changes, so the payload stays small and the query stays the source of truth.
#[utoipa::path(
    get,
    path = "/api/v1/strydes/{stryde_id}/events",
    tag = "strydes",
    params(("stryde_id" = Uuid, Path, description = "The Stryde's id")),
    responses((status = 200, description = "A stream of change events")),
)]
pub async fn events(
    State(state): State<AppState>,
    MaybeActor(actor): MaybeActor,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>> {
    // One authorisation check for the connection. A stream that re-checked on
    // every tick would hold a request open against the database forever.
    state.strydes.view_by_id(&actor, stryde_id).await?;

    let db = state.db.clone();

    let stream = futures::stream::unfold(
        (db, stryde_id, String::new(), state.shutdown.clone()),
        |(db, stryde_id, last, mut shutdown)| async move {
            if let Some(receiver) = shutdown.as_mut() {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    result = receiver.changed() => {
                        if result.is_err() || *receiver.borrow() {
                            return None;
                        }
                    }
                }
            } else {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }

            let current = fingerprint(&db, stryde_id).await.unwrap_or_default();

            let event = if current != last {
                Event::default().event("stryde").data(current.clone())
            } else {
                // A comment keeps the connection alive through a proxy that
                // would otherwise close an idle stream.
                Event::default().comment("keep-alive")
            };

            Some((Ok(event), (db, stryde_id, current, shutdown)))
        },
    );

    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

/// The facts a page would re-render for, in one query.
async fn fingerprint(db: &crate::platform::db::Db, stryde_id: Uuid) -> sqlx::Result<String> {
    sqlx::query_scalar(
        "SELECT concat_ws('|',
             s.version,
             s.status,
             (SELECT count(*) FROM submissions b WHERE b.stryde_id = s.id),
             (SELECT COALESCE(max(b.updated_at), 'epoch')::text
                FROM submissions b WHERE b.stryde_id = s.id),
             (SELECT COALESCE(max(b.verified_at), 'epoch')::text
                FROM submissions b WHERE b.stryde_id = s.id),
             (SELECT COALESCE(max(j.updated_at), 'epoch')::text
                FROM background_jobs j
                JOIN submissions b ON j.payload ->> 'submission_id' = b.id::text
               WHERE j.kind = 'escrow.payout' AND b.stryde_id = s.id),
             (SELECT md5(concat_ws('|',
                 count(*),
                 count(*) FILTER (WHERE p.status = 'pending'),
                 count(*) FILTER (WHERE p.status = 'approved'),
                 count(*) FILTER (WHERE p.status = 'rejected'),
                 COALESCE(max(p.created_at), 'epoch')::text,
                 COALESCE(max(p.decided_at), 'epoch')::text
             ))
                FROM participation_requests p WHERE p.stryde_id = s.id),
             (SELECT COALESCE(sum(t.paid_slots), 0) FROM escrow_tasks t WHERE t.stryde_id = s.id)
         )
         FROM strydes s WHERE s.id = $1",
    )
    .bind(stryde_id)
    .fetch_one(db)
    .await
}

/// Keeps `Page` in scope for the OpenAPI schema of paginated responses.
#[allow(dead_code)]
fn _page(_: Page) {}
