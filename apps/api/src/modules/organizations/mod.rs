//! Organizations and their projects.
//!
//! An organization is what makes "Project Owner" a role rather than a parallel
//! concept: a solo creator gets a one-member organization, so every project has
//! exactly one accountable owner and there is one ownership model in the code
//! rather than two.

pub mod http;
pub mod repo;

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::authz::{Action, Actor, Resource};
use crate::domain::{OrgRole, ProjectStatus, Visibility};
use crate::error::{AppError, AppResult, codes};
use crate::modules::users::domain::handle_from_seed as slug_from_seed;
use crate::platform::clock::Clock;
use crate::platform::db::Db;
use crate::platform::events::{ActorRef, AggregateType, DomainEventDraft, EventType};
use crate::platform::ids;

/// A resource that can be reached by either its id or its slug.
#[derive(Debug, Clone)]
pub enum ByRef {
    Id(Uuid),
    Slug(String),
}

impl ByRef {
    /// Parse a path segment.
    ///
    /// A UUID in a path is an id; anything else is a slug. Written once so every
    /// endpoint accepts both without each one deciding for itself.
    pub fn parse(value: &str) -> Self {
        match Uuid::parse_str(value) {
            Ok(id) => ByRef::Id(id),
            Err(_) => ByRef::Slug(value.to_lowercase()),
        }
    }
}

/// A project, addressed the way a URL addresses it.
///
/// A project's slug is unique inside its organization, so a slug alone does not
/// identify one: two organizations may both run a project called "Wallet". The
/// organization is therefore part of the address, which is what `/o/{org}/{project}`
/// spells out. An id still resolves on its own, because ids are unique everywhere
/// and stored references to one should keep working.
#[derive(Debug, Clone)]
pub enum ProjectRef {
    Id(Uuid),
    Slug { organization: String, project: String },
}

impl ProjectRef {
    /// Read a project address out of two path segments.
    pub fn from_paths(organization: &str, project: &str) -> Self {
        // A uuid in the project position is an id, matching how every other
        // reference in the API is read.
        match Uuid::parse_str(project) {
            Ok(id) => ProjectRef::Id(id),
            Err(_) => ProjectRef::Slug {
                organization: organization.to_lowercase(),
                project: project.to_lowercase(),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrganizationView {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub logo_url: Option<String>,
    /// Whether the requesting user belongs to it. Absent for anonymous callers.
    pub viewer_role: Option<OrgRole>,
    pub created_at: DateTime<Utc>,
}

impl OrganizationView {
    pub fn of(organization: &repo::Organization, viewer_role: Option<OrgRole>) -> Self {
        Self {
            id: organization.id,
            slug: organization.slug.clone(),
            name: organization.name.clone(),
            description: organization.description.clone(),
            logo_url: organization.logo_url.clone(),
            viewer_role,
            created_at: organization.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MemberView {
    pub user_id: Uuid,
    pub handle: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub role: OrgRole,
    pub joined_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProjectView {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub organization_slug: String,
    pub organization_name: String,
    pub slug: String,
    pub name: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub visibility: Visibility,
    pub status: ProjectStatus,
    pub created_at: DateTime<Utc>,
}

// ─── Request bodies ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateOrganizationRequest {
    /// Also the address. `/o/{slug}` where the slug is this name, slugified.
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateOrganizationRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub logo_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AddMemberRequest {
    /// The handle of the person to add.
    pub handle: String,
    #[serde(default = "default_member_role")]
    pub role: OrgRole,
}

fn default_member_role() -> OrgRole {
    OrgRole::Member
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ChangeRoleRequest {
    pub role: OrgRole,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateProjectRequest {
    /// Also the address, within its organization.
    pub name: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    #[serde(default = "default_visibility")]
    pub visibility: Visibility,
}

fn default_visibility() -> Visibility {
    Visibility::Public
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateProjectRequest {
    pub name: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub visibility: Option<Visibility>,
}

#[derive(Clone)]
pub struct OrganizationService {
    db: Db,
    clock: Arc<dyn Clock>,
}

impl OrganizationService {
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Create an organization, with the creator as its owner.
    pub async fn create(
        &self,
        actor: &Actor,
        request: CreateOrganizationRequest,
        user: &crate::modules::users::domain::User,
    ) -> AppResult<OrganizationView> {
        let user_id = require_user(actor)?;
        require_verified_email(user)?;
        let name = validate_org_name(&request.name)?;
        let description = validate_optional(&request.description, 1000, "description")?;

        let slug = derive_slug(&name)?;

        let mut tx = self.db.begin().await?;

        // Checked on the address rather than the name, because the address is
        // what has to be unique and the two are the same thing. Reported against
        // `name` because that is the field the person filled in. Two names that
        // slugify identically are the same address, so the second is refused
        // rather than silently given a different one.
        if repo::slug_exists(&mut tx, &slug).await? {
            tx.rollback().await?;
            return Err(AppError::field(
                "name",
                "An organization already uses that name.",
            ));
        }

        let organization = repo::insert_organization(
            &mut tx,
            ids::new_id(),
            &slug,
            &name,
            description.as_deref(),
            user_id,
        )
        .await
        .map_err(|error| {
            crate::error::map_unique_violation(
                error,
                &[(
                    "organizations_name_key",
                    "name",
                    "An organization already goes by that name.",
                )],
            )
        })?;

        // The creator is an owner by membership as well as by column, so
        // authorization has one source of truth rather than two.
        repo::add_member(
            &mut tx,
            organization.id,
            user_id,
            OrgRole::Owner,
            Some(user_id),
        )
        .await?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::OrganizationCreated,
                AggregateType::Organization,
                organization.id,
                ActorRef::user(user_id),
                serde_json::json!({ "slug": organization.slug, "name": organization.name }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(OrganizationView::of(&organization, Some(OrgRole::Owner)))
    }

    pub async fn resolve(&self, reference: &ByRef) -> AppResult<repo::Organization> {
        let mut conn = self.db.acquire().await?;

        let found = match reference {
            ByRef::Id(id) => repo::find_organization(&mut conn, *id).await?,
            ByRef::Slug(slug) => repo::find_organization_by_slug(&mut conn, slug).await?,
        };

        found.ok_or_else(|| AppError::not_found("No such organization."))
    }

    pub async fn view(&self, reference: &ByRef, viewer: &Actor) -> AppResult<OrganizationView> {
        let organization = self.resolve(reference).await?;

        let role = match viewer.acting_user() {
            Some(user_id) => {
                let mut conn = self.db.acquire().await?;
                repo::role_of(&mut conn, organization.id, user_id).await?
            }
            None => None,
        };

        Ok(OrganizationView::of(&organization, role))
    }

    pub async fn update(
        &self,
        actor: &Actor,
        reference: &ByRef,
        request: UpdateOrganizationRequest,
    ) -> AppResult<OrganizationView> {
        let organization = self.resolve(reference).await?;

        let mut tx = self.db.begin().await?;

        let context = authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::OrganizationUpdate,
            &Resource::organization(organization.id),
            &context,
        )?;

        let name = match &request.name {
            Some(name) => Some(validate_org_name(name)?),
            None => None,
        };

        if name.is_some() {
            tx.rollback().await?;
            return Err(rename_not_supported("organization"));
        }

        // `Some(None)` clears the field, `None` leaves it alone.
        let description: Option<Option<String>> = match &request.description {
            Some(value) => Some(validate_optional(
                &Some(value.clone()),
                1000,
                "description",
            )?),
            None => None,
        };

        let updated = repo::update_organization(
            &mut tx,
            organization.id,
            name.as_deref(),
            description.as_ref().map(|value| value.as_deref()),
            request.logo_url.as_deref().map(Some),
        )
        .await
        .map_err(|error| {
            crate::error::map_unique_violation(
                error,
                &[(
                    "organizations_name_key",
                    "name",
                    "An organization already goes by that name.",
                )],
            )
        })?
        .ok_or_else(|| AppError::not_found("No such organization."))?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::OrganizationUpdated,
                AggregateType::Organization,
                organization.id,
                activity_actor(actor),
                serde_json::json!({ "slug": updated.slug }),
            ),
        )
        .await?;

        tx.commit().await?;

        let role = self.role_for(actor, organization.id).await?;

        Ok(OrganizationView::of(&updated, role))
    }

    pub async fn archive(&self, actor: &Actor, reference: &ByRef) -> AppResult<()> {
        let organization = self.resolve(reference).await?;

        let mut tx = self.db.begin().await?;

        let context = authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::OrganizationArchive,
            &Resource::organization(organization.id),
            &context,
        )?;

        sqlx::query("UPDATE organizations SET status = 'archived' WHERE id = $1")
            .bind(organization.id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    pub async fn members(&self, actor: &Actor, reference: &ByRef) -> AppResult<Vec<MemberView>> {
        let organization = self.resolve(reference).await?;

        // Membership is not public: who is on a team is the team's business.
        self.require_membership(actor, organization.id).await?;

        let mut conn = self.db.acquire().await?;

        Ok(repo::list_members(&mut conn, organization.id)
            .await?
            .into_iter()
            .map(|member| MemberView {
                user_id: member.user_id,
                handle: member.handle,
                display_name: member.display_name,
                avatar_url: member.avatar_url,
                role: member.role,
                joined_at: member.created_at,
            })
            .collect())
    }

    pub async fn add_member(
        &self,
        actor: &Actor,
        reference: &ByRef,
        request: AddMemberRequest,
    ) -> AppResult<MemberView> {
        let organization = self.resolve(reference).await?;
        let actor_id = require_user(actor)?;

        let mut tx = self.db.begin().await?;

        let context = authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::OrganizationMemberAdd,
            &Resource::organization(organization.id),
            &context,
        )?;

        // Adding somebody as an owner is a role change, which only an owner may
        // perform. Letting an admin add an owner would be an escalation.
        if request.role.is_owner() {
            crate::authz::policy::authorize(
                actor,
                Action::OrganizationMemberRoleChange,
                &Resource::organization(organization.id),
                &context,
            )?;
        }

        let target = crate::modules::users::repo::find_by_handle(
            &mut tx,
            &crate::modules::users::domain::validate_handle(&request.handle)?,
        )
        .await?
        .ok_or_else(|| AppError::not_found("No account with that handle."))?;

        if repo::role_of(&mut tx, organization.id, target.id)
            .await?
            .is_some()
        {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::CONFLICT,
                "They are already a member.",
            ));
        }

        repo::add_member(
            &mut tx,
            organization.id,
            target.id,
            request.role,
            Some(actor_id),
        )
        .await?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::OrganizationMemberAdded,
                AggregateType::Organization,
                organization.id,
                activity_actor(actor),
                serde_json::json!({ "user_id": target.id, "role": request.role.as_str() }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(MemberView {
            user_id: target.id,
            handle: target.handle,
            display_name: target.display_name,
            avatar_url: target.avatar_url,
            role: request.role,
            joined_at: self.clock.now(),
        })
    }

    pub async fn change_role(
        &self,
        actor: &Actor,
        reference: &ByRef,
        user_id: Uuid,
        role: OrgRole,
    ) -> AppResult<()> {
        let organization = self.resolve(reference).await?;

        let mut tx = self.db.begin().await?;

        let context = authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::OrganizationMemberRoleChange,
            &Resource::organization(organization.id),
            &context,
        )?;

        self.assert_owner_survives(&mut tx, organization.id, Some(user_id), role)
            .await?;

        if !repo::set_member_role(&mut tx, organization.id, user_id, role).await? {
            tx.rollback().await?;
            return Err(AppError::not_found("They are not a member."));
        }

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::OrganizationMemberRoleChanged,
                AggregateType::Organization,
                organization.id,
                activity_actor(actor),
                serde_json::json!({ "user_id": user_id, "role": role.as_str() }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(())
    }

    pub async fn remove_member(
        &self,
        actor: &Actor,
        reference: &ByRef,
        user_id: Uuid,
    ) -> AppResult<()> {
        let organization = self.resolve(reference).await?;

        let mut tx = self.db.begin().await?;

        let context = authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::OrganizationMemberRemove,
            &Resource::organization(organization.id),
            &context,
        )?;

        self.assert_owner_survives(&mut tx, organization.id, Some(user_id), OrgRole::Member)
            .await?;

        if !repo::remove_member(&mut tx, organization.id, user_id).await? {
            tx.rollback().await?;
            return Err(AppError::not_found("They are not a member."));
        }

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::OrganizationMemberRemoved,
                AggregateType::Organization,
                organization.id,
                activity_actor(actor),
                serde_json::json!({ "user_id": user_id }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Refuse a change that would leave an organization with no owner.
    ///
    /// A database constraint cannot express this without a trigger, and a
    /// trigger would be harder to audit than the check itself. The check runs
    /// inside the same transaction as the change, so two concurrent demotions
    /// cannot each see an owner and both proceed.
    async fn assert_owner_survives(
        &self,
        conn: &mut crate::platform::db::Conn,
        organization_id: Uuid,
        leaving: Option<Uuid>,
        _new_role: OrgRole,
    ) -> AppResult<()> {
        let owners_before = repo::count_owners(conn, organization_id).await?;
        let members = repo::list_members(conn, organization_id).await?;

        let owners_remaining_after = members
            .iter()
            .filter(|member| member.role.is_owner())
            .filter(|member| Some(member.user_id) != leaving)
            .count();

        if would_orphan_organization(owners_before, owners_remaining_after) {
            return Err(AppError::conflict(
                codes::LAST_OWNER,
                "An organization must keep at least one owner. Make somebody else an owner first.",
            ));
        }

        Ok(())
    }

    pub async fn list_for_user(&self, actor: &Actor) -> AppResult<Vec<OrganizationView>> {
        let user_id = require_user(actor)?;
        let mut conn = self.db.acquire().await?;

        Ok(repo::list_for_user(&mut conn, user_id)
            .await?
            .into_iter()
            .map(|(organization, role)| OrganizationView::of(&organization, Some(role)))
            .collect())
    }

    // ─── Projects ─────────────────────────────────────────────────────────────

    pub async fn create_project(
        &self,
        actor: &Actor,
        reference: &ByRef,
        request: CreateProjectRequest,
    ) -> AppResult<ProjectView> {
        let organization = self.resolve(reference).await?;
        let user_id = require_user(actor)?;

        let name = validate_project_name(&request.name)?;
        let summary = validate_optional(&request.summary, 280, "summary")?;
        let description = validate_optional(&request.description, 20000, "description")?;

        let mut tx = self.db.begin().await?;

        let context = authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::ProjectCreate,
            &Resource::organization(organization.id),
            &context,
        )?;

        let slug = derive_slug(&name)?;

        // Unique within the organization, not the network: two organizations may
        // both run a project called "Wallet", which is why a project is addressed
        // as /o/{organization}/{project} rather than by a name of its own.
        if repo::project_slug_exists(&mut tx, organization.id, &slug).await? {
            tx.rollback().await?;
            return Err(AppError::field(
                "name",
                "This organization already has a project with that name.",
            ));
        }

        let project = repo::insert_project(
            &mut tx,
            ids::new_id(),
            organization.id,
            &slug,
            &name,
            summary.as_deref(),
            description.as_deref(),
            request.visibility,
            user_id,
        )
        .await
        .map_err(|error| {
            crate::error::map_unique_violation(
                error,
                &[
                    (
                        "projects_org_name_key",
                        "name",
                        "This organization already runs a project by that name.",
                    ),
                    (
                        "projects_slug_key",
                        "slug",
                        "Another project already answers to that address.",
                    ),
                ],
            )
        })?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::ProjectCreated,
                AggregateType::Project,
                project.id,
                ActorRef::user(user_id),
                serde_json::json!({ "slug": project.slug, "organization_id": organization.id }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(project_view(&project, &organization))
    }

    /// Load a project and the organization that owns it.
    ///
    /// The reference may be an id or a slug, so a caller holding either works:
    /// stored ids keep resolving, and every link the product produces carries
    /// the slug rather than a UUID.
    pub async fn resolve_project(
        &self,
        reference: &ProjectRef,
    ) -> AppResult<(repo::Project, repo::Organization)> {
        let mut conn = self.db.acquire().await?;

        let project = repo::find_project_by_ref(&mut conn, reference)
            .await?
            .ok_or_else(|| AppError::not_found("No such project."))?;

        let organization = repo::find_organization(&mut conn, project.organization_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such project."))?;

        Ok((project, organization))
    }

    pub async fn update_project(
        &self,
        actor: &Actor,
        reference: &ProjectRef,
        request: UpdateProjectRequest,
    ) -> AppResult<ProjectView> {
        let (project, organization) = self.resolve_project(reference).await?;

        let mut tx = self.db.begin().await?;

        let context = authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::ProjectUpdate,
            &Resource::project(project.id, organization.id),
            &context,
        )?;

        let name = match &request.name {
            Some(name) => Some(validate_project_name(name)?),
            None => None,
        };

        if name.is_some() {
            tx.rollback().await?;
            return Err(rename_not_supported("project"));
        }

        let summary = match &request.summary {
            Some(value) => Some(validate_optional(&Some(value.clone()), 280, "summary")?),
            None => None,
        };

        let description = match &request.description {
            Some(value) => Some(validate_optional(
                &Some(value.clone()),
                20000,
                "description",
            )?),
            None => None,
        };

        let updated = repo::update_project(
            &mut tx,
            project.id,
            name.as_deref(),
            summary.as_ref().map(|value| value.as_deref()),
            description.as_ref().map(|value| value.as_deref()),
            request.visibility,
        )
        .await
        .map_err(|error| {
            crate::error::map_unique_violation(
                error,
                &[
                    (
                        "projects_org_name_key",
                        "name",
                        "This organization already runs a project by that name.",
                    ),
                    (
                        "projects_slug_key",
                        "slug",
                        "Another project already answers to that address.",
                    ),
                ],
            )
        })?
        .ok_or_else(|| AppError::not_found("No such project."))?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::ProjectUpdated,
                AggregateType::Project,
                project.id,
                activity_actor(actor),
                serde_json::json!({ "slug": updated.slug }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(project_view(&updated, &organization))
    }

    pub async fn archive_project(&self, actor: &Actor, reference: &ProjectRef) -> AppResult<()> {
        let (project, organization) = self.resolve_project(reference).await?;

        let mut tx = self.db.begin().await?;

        let context = authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::ProjectArchive,
            &Resource::project(project.id, organization.id),
            &context,
        )?;

        repo::set_project_status(&mut tx, project.id, ProjectStatus::Archived).await?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::ProjectArchived,
                AggregateType::Project,
                project.id,
                activity_actor(actor),
                serde_json::json!({}),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(())
    }

    pub async fn list_public_projects(
        &self,
        limit: i64,
        cursor: Option<(DateTime<Utc>, Uuid)>,
        organization_id: Option<Uuid>,
    ) -> AppResult<Vec<ProjectView>> {
        let mut conn = self.db.acquire().await?;

        let projects =
            repo::list_public_projects(&mut conn, limit, cursor, organization_id).await?;

        let mut views = Vec::with_capacity(projects.len());

        for project in projects {
            // One lookup per project, because the list is small and a join would
            // duplicate the organization for every row.
            let organization = repo::find_organization(&mut conn, project.organization_id)
                .await?
                .ok_or_else(|| AppError::not_found("No such project."))?;

            views.push(project_view(&project, &organization));
        }

        Ok(views)
    }

    async fn role_for(&self, actor: &Actor, organization_id: Uuid) -> AppResult<Option<OrgRole>> {
        let Some(user_id) = actor.acting_user() else {
            return Ok(None);
        };

        let mut conn = self.db.acquire().await?;
        Ok(repo::role_of(&mut conn, organization_id, user_id).await?)
    }

    /// Refuse anything that needs membership, for callers that want a plain
    /// answer rather than a policy decision.
    pub async fn require_membership(
        &self,
        actor: &Actor,
        organization_id: Uuid,
    ) -> AppResult<OrgRole> {
        let role = self.role_for(actor, organization_id).await?;

        role.ok_or_else(|| {
            AppError::forbidden(
                codes::NOT_ORGANIZATION_MEMBER,
                "You are not a member of this organization.",
            )
        })
    }
}

/// Build an authorization context for an organization.
///
/// Kept here rather than on the service trait because it needs a connection: the
/// role has to be read inside the same transaction as the change it authorizes,
/// or a concurrent role change could be raced past the check.
pub async fn authz_context(
    conn: &mut crate::platform::db::Conn,
    actor: &Actor,
    organization_id: Uuid,
) -> AppResult<crate::authz::AuthzContext> {
    let Some(user_id) = actor.acting_user() else {
        return Ok(crate::authz::AuthzContext::anonymous());
    };

    let mut context = crate::authz::AuthzContext::for_user(user_id);

    if let Some(role) = repo::role_of(conn, organization_id, user_id).await? {
        context = context.with_membership(organization_id, role);
    }

    Ok(context)
}

/// The public view of a project, for callers outside this module.
pub fn project_view_for(project: &repo::Project, organization: &repo::Organization) -> ProjectView {
    project_view(project, organization)
}

fn project_view(project: &repo::Project, organization: &repo::Organization) -> ProjectView {
    ProjectView {
        id: project.id,
        organization_id: organization.id,
        organization_slug: organization.slug.clone(),
        organization_name: organization.name.clone(),
        slug: project.slug.clone(),
        name: project.name.clone(),
        summary: project.summary.clone(),
        description: project.description.clone(),
        visibility: project.visibility,
        status: project.status,
        created_at: project.created_at,
    }
}

fn require_user(actor: &Actor) -> AppResult<Uuid> {
    actor
        .acting_user()
        .ok_or_else(|| AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to do that."))
}

/// Refuse to let an account that has not confirmed its address create work.
///
/// Gated here rather than at sign-in: a person should be able to sign in and look
/// around straight away, but an organization that will owe money to contributors
/// needs a reachable address behind it.
fn require_verified_email(user: &crate::modules::users::domain::User) -> AppResult<()> {
    if user.email_verified_at.is_some() {
        return Ok(());
    }

    Err(AppError::forbidden(
        codes::EMAIL_NOT_VERIFIED,
        "Confirm your email address before creating work. Check your inbox for the link.",
    ))
}

/// The event attribution for an action taken by a user or an agent.
fn activity_actor(actor: &Actor) -> ActorRef {
    crate::modules::activity::actor_ref(actor)
}

/// Validate an organization name.
/// A name, which is also the URL.
///
/// The cap is 40 rather than 80 because the slug is derived from the name and a
/// slug is 40 at most: a name longer than that could not become an address, and
/// the two being the same thing is the point.
pub fn validate_org_name(name: &str) -> AppResult<String> {
    let name = name.trim().to_string();

    if name.chars().count() < 2 {
        return Err(AppError::field("name", "A name is required."));
    }

    if name.chars().count() > 40 {
        return Err(AppError::field(
            "name",
            "A name may be at most 40 characters, because it is also the address.",
        ));
    }

    Ok(name)
}

pub fn validate_project_name(name: &str) -> AppResult<String> {
    let name = name.trim().to_string();

    if name.chars().count() < 2 {
        return Err(AppError::field("name", "A name is required."));
    }

    if name.chars().count() > 40 {
        return Err(AppError::field(
            "name",
            "A name may be at most 40 characters, because it is also the address.",
        ));
    }

    Ok(name)
}

/// Refuse a rename, explicitly.
///
/// The address of a resource is its name, so renaming one would break every link
/// to it, and the old address would stop working by design. Rather than accept a
/// change that quietly invalidates URLs, this says so. The field stays on the
/// request so the refusal is a clear answer rather than a value that is ignored.
fn rename_not_supported(what: &str) -> AppError {
    AppError::field(
        "name",
        format!(
            "A {what} cannot be renamed yet. Its name is its address, so renaming it would break every link to it."
        ),
    )
}

/// The address a name becomes.
///
/// Derived, never chosen. The URL for a resource is its name, so there is one
/// thing for a person to remember and one thing for the product to keep in step.
/// A name that cannot become a valid address is refused rather than silently
/// mangled into one, because a URL that does not match the name it came from is
/// worse than being told to adjust the name.
pub fn derive_slug(name: &str) -> AppResult<String> {
    let derived = slug_from_seed(name);

    validate_slug(&derived).map_err(|_| {
        AppError::field(
            "name",
            "That name cannot be used as an address. Include at least one letter or number.",
        )
    })
}

/// Validate a slug, reusing the handle rules.
pub fn validate_slug(raw: &str) -> AppResult<String> {
    let slug = raw.trim().to_lowercase();

    let valid = (1..=40).contains(&slug.len())
        && slug.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');

    if !valid {
        return Err(AppError::field(
            "slug",
            "An address may contain only lowercase letters, numbers and hyphens, and must start with a letter or a number.",
        ));
    }

    Ok(slug)
}

fn validate_optional(value: &Option<String>, max: usize, field: &str) -> AppResult<Option<String>> {
    match value {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();

            if trimmed.is_empty() {
                return Ok(None);
            }

            if trimmed.chars().count() > max {
                return Err(AppError::field(
                    field,
                    format!("A {field} may be at most {max} characters."),
                ));
            }

            Ok(Some(trimmed.to_string()))
        }
    }
}

/// Candidate slugs derived from a name, best first.
///
/// Pure, so the shaping is testable without a database. The first candidate is
/// the name itself; the rest carry a short random suffix.
/// Whether a proposed change would leave an organization without an owner.
///
/// Pure, because the rule is the thing worth testing: an organization with no
/// owner can never be administered again.
fn would_orphan_organization(owners_before: i64, owners_remaining_after: usize) -> bool {
    owners_before > 0 && owners_remaining_after == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ulid_shaped_segment_is_treated_as_an_id() {
        let id = Uuid::now_v7();

        match ByRef::parse(&id.to_string()) {
            ByRef::Id(parsed) => assert_eq!(parsed, id),
            ByRef::Slug(_) => panic!("a UUID should parse as an id"),
        }
    }

    #[test]
    fn anything_else_is_a_slug_and_is_lowercased() {
        match ByRef::parse("Acme-Labs") {
            ByRef::Slug(slug) => assert_eq!(slug, "acme-labs"),
            ByRef::Id(_) => panic!("a name should parse as a slug"),
        }
    }

    #[test]
    fn slugs_are_validated() {
        assert_eq!(validate_slug("acme").expect("valid"), "acme");
        assert_eq!(validate_slug("  ACME-labs  ").expect("valid"), "acme-labs");

        // A single character is allowed: a slug is derived from a name, and "X"
        // is a reasonable name. The old floor of three was arbitrary.
        assert_eq!(validate_slug("x").expect("valid"), "x");

        for bad in [
            "-leading",
            "has space",
            "has_underscore",
            &"a".repeat(41),
        ] {
            assert!(validate_slug(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn names_are_length_checked() {
        assert!(validate_org_name("A").is_err());
        assert!(validate_org_name(&"a".repeat(81)).is_err());
        assert!(validate_org_name("Acme").is_ok());
        assert_eq!(validate_org_name("  Acme  ").expect("valid"), "Acme");
    }

    #[test]
    fn an_optional_field_is_trimmed_and_emptied_to_none() {
        assert_eq!(validate_optional(&None, 10, "x").expect("ok"), None);
        assert_eq!(
            validate_optional(&Some("   ".into()), 10, "x").expect("ok"),
            None,
            "whitespace is not content"
        );
        assert_eq!(
            validate_optional(&Some(" hi ".into()), 10, "x").expect("ok"),
            Some("hi".into())
        );
        assert!(validate_optional(&Some("a".repeat(11)), 10, "x").is_err());
    }

    /// An organization with no owner could never be administered again.
    #[test]
    fn a_change_that_would_leave_no_owner_is_refused() {
        assert!(would_orphan_organization(1, 0), "last owner leaving");
        assert!(!would_orphan_organization(1, 1), "another owner remains");
        assert!(!would_orphan_organization(2, 1), "two owners, one leaving");
        assert!(
            !would_orphan_organization(0, 0),
            "an organization that already has no owner is a pre-existing state, not a change"
        );
    }

}
