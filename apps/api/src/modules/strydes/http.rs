//! Stryde endpoints.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use uuid::Uuid;

use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::{Authorized, MaybeActor};
use crate::modules::applications::{AppliedWith, service::ApplicationService};
use crate::modules::assignments::service::HeldWork;
use crate::modules::organizations::ProjectRef;
use crate::modules::strydes::service::{
    CreateStrydeRequest, RequirementView, SearchQuery, StrydePage, StrydeViewFull,
    TransitionRequest, UpdateStrydeRequest,
};
use crate::platform::pagination::Page;

use std::str::FromStr;

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct TimelineResponse {
    pub data: Vec<crate::modules::activity::ActivityEntry>,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct RequirementResponse {
    pub data: Vec<RequirementView>,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct ApplicationListResponse {
    pub data: Vec<AppliedWith>,
    pub page: Page,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct HeldWorkResponse {
    pub data: Vec<HeldWork>,
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct TimelineQuery {
    pub limit: Option<i64>,
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct ApplicationQuery {
    /// Filter to one status.
    pub status: Option<String>,
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct ApplyRequest {
    pub message: Option<String>,
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct ClaimRequest {
    /// The version the client last saw.
    pub version: i32,
    pub message: Option<String>,
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct DecisionRequest {
    pub note: Option<String>,
}

/// Create a draft Stryde in a project.
#[utoipa::path(
    post,
    path = "/api/v1/organizations/{organization}/projects/{project}/strydes",
    tag = "strydes",
    params(
        ("organization" = String, Path, description = "The organization's slug"),
        ("project" = String, Path, description = "The project's slug, unique inside the organization"),
    ),
    request_body = CreateStrydeRequest,
    responses(
        (status = 201, description = "Draft created", body = StrydeViewFull),
        (status = 403, description = "Not permitted in this organization", body = crate::error::ProblemDetails),
        (status = 422, description = "Validation failed", body = crate::error::ProblemDetails),
    ),
)]
pub async fn create(
    State(state): State<AppState>,
    authorized: Authorized,
    Path((organization, project)): Path<(String, String)>,
    Json(request): Json<CreateStrydeRequest>,
) -> AppResult<(StatusCode, Json<StrydeViewFull>)> {
    let view = state
        .strydes
        .create(
            &authorized.actor,
            &ProjectRef::from_paths(&organization, &project),
            request,
        )
        .await?;

    Ok((StatusCode::CREATED, Json(view)))
}

/// Discover published work.
///
/// Unauthenticated on purpose: finding work must not require an account. What a
/// draft or an unlisted Stryde holds back is handled by the filters, not by
/// requiring a token.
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
///
/// Public, like discovery: reading a published Stryde should not need an account.
/// What a draft or an unlisted Stryde holds back is decided after the row is
/// loaded, not by whether a token was sent.
#[utoipa::path(
    get,
    path = "/api/v1/strydes/{reference}",
    tag = "strydes",
    params(("reference" = String, Path, description = "The Stryde's short path")),
    responses(
        (status = 200, description = "The Stryde", body = StrydeViewFull),
        (status = 404, description = "No such Stryde, or not visible to the caller", body = crate::error::ProblemDetails),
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

/// Move a Stryde through a lifecycle trigger.
///
/// One endpoint for every transition, rather than a verb per action. The state
/// machine has one door, so a transition the table does not permit cannot be
/// reached by inventing a route.
#[utoipa::path(
    post,
    path = "/api/v1/strydes/{stryde_id}/transitions",
    tag = "strydes",
    request_body = TransitionRequest,
    responses(
        (status = 200, description = "Moved", body = StrydeViewFull),
        (status = 409, description = "The Stryde changed underneath you", body = crate::error::ProblemDetails),
        (status = 422, description = "That transition is not available from this state", body = crate::error::ProblemDetails),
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

/// A Stryde's requirements, as data rather than prose.
pub async fn requirements(
    State(state): State<AppState>,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<RequirementResponse>> {
    Ok(Json(RequirementResponse {
        data: state.strydes.requirements(stryde_id).await?,
    }))
}

/// What has happened so far.
///
/// Filtered to what the viewer may see: the shape of the work is public, but who
/// applied and who was chosen is between the owner and the contributor.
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

/// Apply for work.
pub async fn apply(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<ApplyRequest>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    let application = state
        .applications
        .apply(&authorized.actor, stryde_id, request.message)
        .await?;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": application.id,
            "status": application.status,
            "created_at": application.created_at,
        })),
    ))
}

/// Claim work directly.
pub async fn claim(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Json(request): Json<ClaimRequest>,
) -> AppResult<Json<StrydeViewFull>> {
    state
        .applications
        .claim(
            &authorized.actor,
            stryde_id,
            request.version,
            request.message,
        )
        .await?;

    Ok(Json(
        state
            .strydes
            .view_by_id(&authorized.actor, stryde_id)
            .await?,
    ))
}

/// Applications on a Stryde, for its owners.
pub async fn list_applications(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
    Query(query): Query<ApplicationQuery>,
) -> AppResult<Json<ApplicationListResponse>> {
    let (limit, cursor) =
        crate::platform::pagination::resolve(query.limit, query.cursor.as_deref())?;

    let status = match query.status.as_deref() {
        Some(raw) => Some(
            <crate::domain::ApplicationStatus as FromStr>::from_str(raw).map_err(|_| {
                crate::error::AppError::field("status", "That is not an application status.")
            })?,
        ),
        None => None,
    };

    let data = state
        .applications
        .list(&authorized.actor, stryde_id, status, limit, cursor)
        .await?;

    Ok(Json(ApplicationListResponse {
        page: Page::from_items(&data, limit, |applied| (applied.created_at, applied.id)),
        data,
    }))
}

/// Accept an application.
pub async fn accept_application(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(application_id): Path<Uuid>,
    Json(request): Json<DecisionRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let application = state
        .applications
        .accept(&authorized.actor, application_id, request.note)
        .await?;

    Ok(Json(serde_json::json!({
        "id": application.id,
        "status": application.status,
        "decided_at": application.decided_at,
    })))
}

/// Reject an application.
pub async fn reject_application(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(application_id): Path<Uuid>,
    Json(request): Json<DecisionRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let application = state
        .applications
        .reject(&authorized.actor, application_id, request.note)
        .await?;

    Ok(Json(serde_json::json!({
        "id": application.id,
        "status": application.status,
        "decided_at": application.decided_at,
    })))
}

/// Withdraw the caller's own application.
pub async fn withdraw_application(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(application_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    state
        .applications
        .withdraw(&authorized.actor, application_id)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Applications the caller has made.
pub async fn my_applications(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<Json<serde_json::Value>> {
    let applications = state.applications.mine(&authorized.actor, 100).await?;
    let mut conn = state.db.acquire().await?;

    let mut data = Vec::with_capacity(applications.len());

    for application in &applications {
        // The directory of applications carries the work it refers to: a
        // dashboard that lists an application without the title, the
        // organization or a link to the Stryde is a list of ids.
        let row = crate::modules::strydes::repo::find_row(&mut conn, application.stryde_id).await?;

        data.push(serde_json::json!({
            "id": application.id,
            "stryde_id": application.stryde_id,
            "stryde_path": row.as_ref().map(|row| row.stryde.path.clone()),
            "title": row.as_ref().map(|row| row.stryde.title.clone()),
            "organization_name": row.as_ref().map(|row| row.organization_name.clone()),
            "reward_display": row
                .as_ref()
                .and_then(|row| crate::modules::strydes::service::display_reward(&row.stryde)),
            "status": application.status,
            "message": application.message,
            "created_at": application.created_at,
        }));
    }

    Ok(Json(serde_json::json!({ "data": data })))
}

/// Work the caller holds.
pub async fn my_work(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<Json<HeldWorkResponse>> {
    Ok(Json(HeldWorkResponse {
        data: state.assignments.for_user(&authorized.actor, 100).await?,
    }))
}

/// Begin work on an assignment the caller holds.
pub async fn start_work(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<StrydeViewFull>> {
    state
        .assignments
        .start(&authorized.actor, stryde_id)
        .await?;

    Ok(Json(
        state
            .strydes
            .view_by_id(&authorized.actor, stryde_id)
            .await?,
    ))
}

/// Give work back.
pub async fn abandon_work(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(stryde_id): Path<Uuid>,
) -> AppResult<Json<StrydeViewFull>> {
    state
        .assignments
        .abandon(&authorized.actor, stryde_id)
        .await?;

    Ok(Json(
        state
            .strydes
            .view_by_id(&authorized.actor, stryde_id)
            .await?,
    ))
}

/// A project's work.
///
/// Anyone sees what is open. A member of the organization also sees its drafts
/// and the Strydes waiting for their reward to be funded.
pub async fn for_project(
    State(state): State<AppState>,
    Path((organization, project)): Path<(String, String)>,
    MaybeActor(actor): MaybeActor,
) -> AppResult<Json<serde_json::Value>> {
    let data = state
        .strydes
        .for_project(&actor, &ProjectRef::from_paths(&organization, &project), 50)
        .await?;

    Ok(Json(serde_json::json!({ "data": data })))
}

/// Keeps the service type in scope for the handlers above.
#[allow(dead_code)]
fn _services_in_scope(_: ApplicationService) {}
