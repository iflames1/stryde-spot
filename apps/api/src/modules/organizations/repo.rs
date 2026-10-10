//! Organization persistence.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{OrgRole, ProjectStatus};
use crate::platform::db::Conn;

macro_rules! org_columns {
    () => {
        "id, slug, name, description, logo_url, owner_user_id, status, created_at, updated_at"
    };
}

macro_rules! project_columns {
    () => {
        "id, organization_id, slug, name, summary, description, visibility, status, created_by, \
         created_at, updated_at"
    };
}

/// An organization.
#[derive(Debug, Clone)]
pub struct Organization {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub logo_url: Option<String>,
    pub owner_user_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A project. Defined here because a project is meaningless without the
/// organization that owns it, and the two are always read together.
#[derive(Debug, Clone)]
pub struct Project {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub slug: String,
    pub name: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub visibility: crate::domain::Visibility,
    pub status: ProjectStatus,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn map_org(row: &sqlx::postgres::PgRow) -> Result<Organization, sqlx::Error> {
    Ok(Organization {
        id: row.try_get("id")?,
        slug: row.try_get("slug")?,
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        logo_url: row.try_get("logo_url")?,
        owner_user_id: row.try_get("owner_user_id")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn map_project(row: &sqlx::postgres::PgRow) -> Result<Project, sqlx::Error> {
    let visibility: String = row.try_get("visibility")?;
    let status: String = row.try_get("status")?;
    let closed = |value: &str| sqlx::Error::Decode(format!("unknown value `{value}`").into());

    Ok(Project {
        id: row.try_get("id")?,
        organization_id: row.try_get("organization_id")?,
        slug: row.try_get("slug")?,
        name: row.try_get("name")?,
        summary: row.try_get("summary")?,
        description: row.try_get("description")?,
        visibility: crate::domain::Visibility::from_str(&visibility)
            .map_err(|_| closed(&visibility))?,
        status: ProjectStatus::from_str(&status).map_err(|_| closed(&status))?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

// ─── Organizations ────────────────────────────────────────────────────────────

pub async fn insert_organization(
    conn: &mut Conn,
    id: Uuid,
    slug: &str,
    name: &str,
    description: Option<&str>,
    owner_user_id: Uuid,
) -> sqlx::Result<Organization> {
    let row = sqlx::query(concat!(
        "INSERT INTO organizations (id, slug, name, description, owner_user_id)
         VALUES ($1, lower($2), $3, $4, $5)
         RETURNING ",
        org_columns!()
    ))
    .bind(id)
    .bind(slug)
    .bind(name)
    .bind(description)
    .bind(owner_user_id)
    .fetch_one(&mut *conn)
    .await?;

    map_org(&row)
}

pub async fn add_member(
    conn: &mut Conn,
    organization_id: Uuid,
    user_id: Uuid,
    role: OrgRole,
    invited_by: Option<Uuid>,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO organization_members (organization_id, user_id, role, invited_by)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(organization_id)
    .bind(user_id)
    .bind(role.as_str())
    .bind(invited_by)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

pub async fn find_organization(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<Organization>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        org_columns!(),
        " FROM organizations WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_org).transpose()
}

pub async fn find_organization_by_slug(
    conn: &mut Conn,
    slug: &str,
) -> sqlx::Result<Option<Organization>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        org_columns!(),
        " FROM organizations WHERE slug = lower($1)"
    ))
    .bind(slug)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_org).transpose()
}

pub async fn slug_exists(conn: &mut Conn, slug: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM organizations WHERE slug = lower($1))")
        .bind(slug)
        .fetch_one(&mut *conn)
        .await
}

/// Whether a live organization already goes by this name.
///
/// Archived organizations are excluded, matching the partial unique index, so a
/// name freed by archiving can be taken again.
pub async fn name_exists(conn: &mut Conn, name: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM organizations
             WHERE lower(name) = lower($1) AND status <> 'archived'
         )",
    )
    .bind(name)
    .fetch_one(&mut *conn)
    .await
}

/// The same question for an update, which must not collide with itself.
pub async fn name_taken_by_another(conn: &mut Conn, id: Uuid, name: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM organizations
             WHERE lower(name) = lower($1) AND status <> 'archived' AND id <> $2
         )",
    )
    .bind(name)
    .bind(id)
    .fetch_one(&mut *conn)
    .await
}

/// The caller's role in an organization, if they belong to it.
///
/// The single query every authorization decision about an organization begins
/// with, which is why it takes a bare connection: it runs inside the same
/// transaction as the change it guards.
pub async fn role_of(
    conn: &mut Conn,
    organization_id: Uuid,
    user_id: Uuid,
) -> sqlx::Result<Option<OrgRole>> {
    let role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM organization_members WHERE organization_id = $1 AND user_id = $2",
    )
    .bind(organization_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;

    match role {
        Some(role) => Ok(Some(OrgRole::from_str(&role).map_err(|_| {
            sqlx::Error::Decode(format!("unknown organization role `{role}`").into())
        })?)),
        None => Ok(None),
    }
}

pub async fn update_organization(
    conn: &mut Conn,
    id: Uuid,
    name: Option<&str>,
    description: Option<Option<&str>>,
    logo_url: Option<Option<&str>>,
) -> sqlx::Result<Option<Organization>> {
    let row = sqlx::query(concat!(
        "UPDATE organizations
         SET name = COALESCE($2, name),
             description = CASE WHEN $3 THEN $4 ELSE description END,
             logo_url = CASE WHEN $5 THEN $6 ELSE logo_url END
         WHERE id = $1
         RETURNING ",
        org_columns!()
    ))
    .bind(id)
    .bind(name)
    .bind(description.is_some())
    .bind(description.flatten())
    .bind(logo_url.is_some())
    .bind(logo_url.flatten())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_org).transpose()
}

#[derive(Debug, Clone)]
pub struct MemberRow {
    pub user_id: Uuid,
    pub handle: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub role: OrgRole,
    pub created_at: DateTime<Utc>,
}

pub async fn list_members(conn: &mut Conn, organization_id: Uuid) -> sqlx::Result<Vec<MemberRow>> {
    let rows = sqlx::query(
        "SELECT m.user_id, u.handle, u.display_name, u.avatar_url, m.role, m.created_at
         FROM organization_members m
         JOIN users u ON u.id = m.user_id
         WHERE m.organization_id = $1
         ORDER BY CASE m.role WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 ELSE 2 END, m.created_at",
    )
    .bind(organization_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.into_iter()
        .map(|row| {
            let role: String = row.try_get("role")?;

            Ok(MemberRow {
                user_id: row.try_get("user_id")?,
                handle: row.try_get("handle")?,
                display_name: row.try_get("display_name")?,
                avatar_url: row.try_get("avatar_url")?,
                role: OrgRole::from_str(&role)
                    .map_err(|_| sqlx::Error::Decode(format!("unknown role `{role}`").into()))?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect()
}

pub async fn count_owners(conn: &mut Conn, organization_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM organization_members
         WHERE organization_id = $1 AND role = 'owner'",
    )
    .bind(organization_id)
    .fetch_one(&mut *conn)
    .await
}

pub async fn set_member_role(
    conn: &mut Conn,
    organization_id: Uuid,
    user_id: Uuid,
    role: OrgRole,
) -> sqlx::Result<bool> {
    let result = sqlx::query(
        "UPDATE organization_members SET role = $3 WHERE organization_id = $1 AND user_id = $2",
    )
    .bind(organization_id)
    .bind(user_id)
    .bind(role.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected() == 1)
}

pub async fn remove_member(
    conn: &mut Conn,
    organization_id: Uuid,
    user_id: Uuid,
) -> sqlx::Result<bool> {
    let result =
        sqlx::query("DELETE FROM organization_members WHERE organization_id = $1 AND user_id = $2")
            .bind(organization_id)
            .bind(user_id)
            .execute(&mut *conn)
            .await?;

    Ok(result.rows_affected() == 1)
}

/// Organizations a user belongs to.
pub async fn list_for_user(
    conn: &mut Conn,
    user_id: Uuid,
) -> sqlx::Result<Vec<(Organization, OrgRole)>> {
    let rows = sqlx::query(
        "SELECT o.id, o.slug, o.name, o.description, o.logo_url, o.owner_user_id,
                o.status, o.created_at, o.updated_at, m.role
         FROM organization_members m
         JOIN organizations o ON o.id = m.organization_id
         WHERE m.user_id = $1
         ORDER BY o.created_at",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.into_iter()
        .map(|row| {
            let role: String = row.try_get("role")?;

            Ok((
                map_org(&row)?,
                OrgRole::from_str(&role)
                    .map_err(|_| sqlx::Error::Decode(format!("unknown role `{role}`").into()))?,
            ))
        })
        .collect()
}

// ─── Projects ─────────────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub async fn insert_project(
    conn: &mut Conn,
    id: Uuid,
    organization_id: Uuid,
    slug: &str,
    name: &str,
    summary: Option<&str>,
    description: Option<&str>,
    visibility: crate::domain::Visibility,
    created_by: Uuid,
) -> sqlx::Result<Project> {
    let row = sqlx::query(concat!(
        "INSERT INTO projects
             (id, organization_id, slug, name, summary, description, visibility, created_by)
         VALUES ($1, $2, lower($3), $4, $5, $6, $7, $8)
         RETURNING ",
        project_columns!()
    ))
    .bind(id)
    .bind(organization_id)
    .bind(slug)
    .bind(name)
    .bind(summary)
    .bind(description)
    .bind(visibility.as_str())
    .bind(created_by)
    .fetch_one(&mut *conn)
    .await?;

    map_project(&row)
}

pub async fn find_project(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<Project>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        project_columns!(),
        " FROM projects WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_project).transpose()
}

/// Load a project and the organization that owns it, for callers that need both
/// to make an ownership decision.
pub async fn load_project_with_org(
    conn: &mut Conn,
    reference: &super::ProjectRef,
) -> crate::error::AppResult<(Project, Organization)> {
    let project = find_project_by_ref(conn, reference)
        .await?
        .ok_or_else(|| crate::error::AppError::not_found("No such project."))?;

    let organization = find_organization(conn, project.organization_id)
        .await?
        .ok_or_else(|| crate::error::AppError::not_found("No such project."))?;

    Ok((project, organization))
}

/// A project named by either an id or an organization-scoped slug.
pub async fn find_project_by_ref(
    conn: &mut Conn,
    reference: &super::ProjectRef,
) -> sqlx::Result<Option<Project>> {
    match reference {
        super::ProjectRef::Id(id) => find_project(conn, *id).await,
        super::ProjectRef::Slug {
            organization,
            project,
        } => {
            let Some(organization) = find_organization_by_slug(conn, organization).await? else {
                return Ok(None);
            };

            find_project_by_slug(conn, organization.id, project).await
        }
    }
}

/// A live project by slug, within its organization.
///
/// A slug is unique inside one organization, not across the network: two
/// organizations may both run a project called "Wallet". Which is why the
/// organization is part of the address, and why this takes both.
pub async fn find_project_by_slug(
    conn: &mut Conn,
    organization_id: Uuid,
    slug: &str,
) -> sqlx::Result<Option<Project>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        project_columns!(),
        " FROM projects
          WHERE organization_id = $1 AND slug = lower($2) AND status <> 'archived'"
    ))
    .bind(organization_id)
    .bind(slug)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_project).transpose()
}

pub async fn project_slug_exists(
    conn: &mut Conn,
    organization_id: Uuid,
    slug: &str,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM projects WHERE organization_id = $1 AND slug = lower($2))",
    )
    .bind(organization_id)
    .bind(slug)
    .fetch_one(&mut *conn)
    .await
}

/// Whether this organization already runs a live project by this name.
pub async fn project_name_exists(
    conn: &mut Conn,
    organization_id: Uuid,
    name: &str,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM projects
             WHERE organization_id = $1 AND lower(name) = lower($2) AND status <> 'archived'
         )",
    )
    .bind(organization_id)
    .bind(name)
    .fetch_one(&mut *conn)
    .await
}

/// The same question for an update, which must not collide with itself.
pub async fn project_name_taken_by_another(
    conn: &mut Conn,
    project_id: Uuid,
    name: &str,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM projects
             WHERE organization_id = (SELECT organization_id FROM projects WHERE id = $1)
               AND lower(name) = lower($2)
               AND status <> 'archived'
               AND id <> $1
         )",
    )
    .bind(project_id)
    .bind(name)
    .fetch_one(&mut *conn)
    .await
}

pub async fn update_project(
    conn: &mut Conn,
    id: Uuid,
    name: Option<&str>,
    summary: Option<Option<&str>>,
    description: Option<Option<&str>>,
    visibility: Option<crate::domain::Visibility>,
) -> sqlx::Result<Option<Project>> {
    let row = sqlx::query(concat!(
        "UPDATE projects
         SET name = COALESCE($2, name),
             summary = CASE WHEN $3 THEN $4 ELSE summary END,
             description = CASE WHEN $5 THEN $6 ELSE description END,
             visibility = COALESCE($7, visibility)
         WHERE id = $1
         RETURNING ",
        project_columns!()
    ))
    .bind(id)
    .bind(name)
    .bind(summary.is_some())
    .bind(summary.flatten())
    .bind(description.is_some())
    .bind(description.flatten())
    .bind(visibility.map(|value| value.as_str()))
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_project).transpose()
}

pub async fn set_project_status(
    conn: &mut Conn,
    id: Uuid,
    status: ProjectStatus,
) -> sqlx::Result<Option<Project>> {
    let row = sqlx::query(concat!(
        "UPDATE projects SET status = $2 WHERE id = $1 RETURNING ",
        project_columns!()
    ))
    .bind(id)
    .bind(status.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_project).transpose()
}

/// Public projects, newest first, with cursor pagination.
pub async fn list_public_projects(
    conn: &mut Conn,
    limit: i64,
    cursor: Option<(DateTime<Utc>, Uuid)>,
    organization_id: Option<Uuid>,
) -> sqlx::Result<Vec<Project>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        project_columns!(),
        " FROM projects
         WHERE visibility = 'public' AND status <> 'archived'
           AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3))
           AND ($4::uuid IS NULL OR organization_id = $4)
         ORDER BY created_at DESC, id DESC
         LIMIT $1"
    ))
    .bind(limit)
    .bind(cursor.map(|c| c.0))
    .bind(cursor.map(|c| c.1))
    .bind(organization_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_project).collect()
}

use std::str::FromStr;
