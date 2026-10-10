//! Organization and project endpoints.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::authz::Actor;
use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::{Authorized, MaybeActor};
use crate::modules::organizations::{
    AddMemberRequest, ByRef, ChangeRoleRequest, CreateOrganizationRequest, CreateProjectRequest,
    MemberView, OrganizationView, ProjectRef, ProjectView, UpdateOrganizationRequest,
    UpdateProjectRequest,
};
use crate::platform::pagination::Page;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct ListQuery {
    pub limit: Option<i64>,
    pub cursor: Option<String>,
    /// Restrict to one organization.
    pub organization: Option<Uuid>,
}

#[derive(Debug, serde::Serialize, ToSchema)]
pub struct OrganizationList {
    pub data: Vec<OrganizationView>,
    pub page: Page,
}

#[derive(Debug, serde::Serialize, ToSchema)]
pub struct ProjectList {
    pub data: Vec<ProjectView>,
    pub page: Page,
}

/// Create an organization. The creator becomes its owner.
#[utoipa::path(
    post,
    path = "/api/v1/organizations",
    tag = "organizations",
    request_body = CreateOrganizationRequest,
    responses(
        (status = 201, description = "Created", body = OrganizationView),
        (status = 409, description = "Address already taken", body = crate::error::ProblemDetails),
    ),
)]
pub async fn create_organization(
    State(state): State<AppState>,
    authorized: Authorized,
    Json(request): Json<CreateOrganizationRequest>,
) -> AppResult<(StatusCode, Json<OrganizationView>)> {
    let view = state
        .organizations
        .create(&authorized.actor, request, &authorized.user)
        .await?;

    Ok((StatusCode::CREATED, Json(view)))
}

/// Organizations the caller belongs to.
pub async fn my_organizations(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<Json<OrganizationList>> {
    let data = state.organizations.list_for_user(&authorized.actor).await?;

    Ok(Json(OrganizationList {
        page: Page::complete(data.len()),
        data,
    }))
}

/// One organization, by id or address.
pub async fn get_organization(
    State(state): State<AppState>,
    MaybeActor(actor): MaybeActor,
    Path(reference): Path<String>,
) -> AppResult<Json<OrganizationView>> {
    let view = state
        .organizations
        .view(&ByRef::parse(&reference), &actor)
        .await?;

    Ok(Json(view))
}

/// Update an organization.
pub async fn update_organization(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(reference): Path<String>,
    Json(request): Json<UpdateOrganizationRequest>,
) -> AppResult<Json<OrganizationView>> {
    let view = state
        .organizations
        .update(&authorized.actor, &ByRef::parse(&reference), request)
        .await?;

    Ok(Json(view))
}

/// Archive an organization.
pub async fn archive_organization(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(reference): Path<String>,
) -> AppResult<StatusCode> {
    state
        .organizations
        .archive(&authorized.actor, &ByRef::parse(&reference))
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Members of an organization. Members only.
pub async fn list_members(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(reference): Path<String>,
) -> AppResult<Json<Vec<MemberView>>> {
    Ok(Json(
        state
            .organizations
            .members(&authorized.actor, &ByRef::parse(&reference))
            .await?,
    ))
}

/// Add a member by handle.
pub async fn add_member(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(reference): Path<String>,
    Json(request): Json<AddMemberRequest>,
) -> AppResult<(StatusCode, Json<MemberView>)> {
    let member = state
        .organizations
        .add_member(&authorized.actor, &ByRef::parse(&reference), request)
        .await?;

    Ok((StatusCode::CREATED, Json(member)))
}

/// Change a member's role. Owners only.
pub async fn change_member_role(
    State(state): State<AppState>,
    authorized: Authorized,
    Path((reference, user_id)): Path<(String, Uuid)>,
    Json(request): Json<ChangeRoleRequest>,
) -> AppResult<StatusCode> {
    state
        .organizations
        .change_role(
            &authorized.actor,
            &ByRef::parse(&reference),
            user_id,
            request.role,
        )
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Remove a member.
pub async fn remove_member(
    State(state): State<AppState>,
    authorized: Authorized,
    Path((reference, user_id)): Path<(String, Uuid)>,
) -> AppResult<StatusCode> {
    state
        .organizations
        .remove_member(&authorized.actor, &ByRef::parse(&reference), user_id)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Create a project in an organization.
pub async fn create_project(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(reference): Path<String>,
    Json(request): Json<CreateProjectRequest>,
) -> AppResult<(StatusCode, Json<ProjectView>)> {
    let view = state
        .organizations
        .create_project(&authorized.actor, &ByRef::parse(&reference), request)
        .await?;

    Ok((StatusCode::CREATED, Json(view)))
}

/// Public projects.
pub async fn list_projects(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> AppResult<Json<ProjectList>> {
    let (limit, cursor) =
        crate::platform::pagination::resolve(query.limit, query.cursor.as_deref())?;

    let data = state
        .organizations
        .list_public_projects(limit, cursor, query.organization)
        .await?;

    Ok(Json(ProjectList {
        page: Page::from_items(&data, limit, |project| (project.created_at, project.id)),
        data,
    }))
}

/// One project, addressed as `/o/{organization}/{project}`.
///
/// The organization is in the path because a project's slug is unique inside its
/// organization and nowhere else. An id in the project position still resolves,
/// so a stored reference keeps working.
pub async fn get_project(
    State(state): State<AppState>,
    Path((organization, project)): Path<(String, String)>,
) -> AppResult<Json<ProjectView>> {
    let (project, organization) = state
        .organizations
        .resolve_project(&ProjectRef::from_paths(&organization, &project))
        .await?;

    Ok(Json(crate::modules::organizations::project_view_for(
        &project,
        &organization,
    )))
}

/// Update a project.
pub async fn update_project(
    State(state): State<AppState>,
    authorized: Authorized,
    Path((organization, project)): Path<(String, String)>,
    Json(request): Json<UpdateProjectRequest>,
) -> AppResult<Json<ProjectView>> {
    Ok(Json(
        state
            .organizations
            .update_project(
                &authorized.actor,
                &ProjectRef::from_paths(&organization, &project),
                request,
            )
            .await?,
    ))
}

/// Archive a project.
pub async fn archive_project(
    State(state): State<AppState>,
    authorized: Authorized,
    Path((organization, project)): Path<(String, String)>,
) -> AppResult<StatusCode> {
    state
        .organizations
        .archive_project(
            &authorized.actor,
            &ProjectRef::from_paths(&organization, &project),
        )
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Keeps the unused-import warning honest: `Actor` is part of the signatures
/// above via `Authorized`.
#[allow(dead_code)]
fn _actor_is_used(actor: Actor) -> Actor {
    actor
}

// ─── The id form of the same endpoints ────────────────────────────────────────
//
// Every response carries an id, so a client that already holds one can still act
// on a project without knowing its organization. These exist for that, and they
// are deliberately thin: the address a person reads is the nested one, and having
// two full implementations would be two things to keep in step.

/// One project, by id.
pub async fn get_project_by_id(
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> AppResult<Json<ProjectView>> {
    let (project, organization) = state
        .organizations
        .resolve_project(&ProjectRef::Id(project_id))
        .await?;

    Ok(Json(crate::modules::organizations::project_view_for(
        &project,
        &organization,
    )))
}

/// Update a project, by id.
pub async fn update_project_by_id(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(project_id): Path<Uuid>,
    Json(request): Json<UpdateProjectRequest>,
) -> AppResult<Json<ProjectView>> {
    Ok(Json(
        state
            .organizations
            .update_project(&authorized.actor, &ProjectRef::Id(project_id), request)
            .await?,
    ))
}
