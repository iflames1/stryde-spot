//! Stryde persistence.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{
    ApplicationMode, ReviewMode, RewardAsset, StrydeKind, StrydeStatus, VerificationProvider,
    Visibility,
};
use crate::platform::db::Conn;
use crate::platform::pagination::Cursor;

macro_rules! stryde_columns {
    () => {
        "id, path, project_id, created_by, title, summary, description, kind, status, visibility, \
         application_mode, review_mode, capacity, reward_asset, reward_amount::text AS reward_amount, \
         reward_chain_id, reward_token_address, reward_currency, deadline_at, published_at, \
         assigned_at, submitted_at, completed_at, cancelled_at, version, created_at, updated_at"
    };
}

macro_rules! requirement_columns {
    () => {
        "id, stryde_id, provider, method, params, is_required, mode, position, created_at"
    };
}

/// A Stryde.
#[derive(Debug, Clone)]
pub struct Stryde {
    pub id: Uuid,
    /// The short, public address of this Stryde. `/strydes/{path}`.
    pub path: String,
    pub project_id: Uuid,
    pub created_by: Uuid,
    pub title: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub kind: StrydeKind,
    pub status: StrydeStatus,
    pub visibility: Visibility,
    pub application_mode: ApplicationMode,
    /// Whether a submission is decided by a person or by its checks.
    pub review_mode: ReviewMode,
    pub capacity: i32,
    pub reward_asset: RewardAsset,
    /// A decimal string, never a float. A token amount is an integer in the
    /// smallest unit and has to survive JSON intact.
    pub reward_amount: Option<String>,
    pub reward_chain_id: Option<i64>,
    pub reward_token_address: Option<String>,
    pub reward_currency: Option<String>,
    pub deadline_at: Option<DateTime<Utc>>,
    pub published_at: Option<DateTime<Utc>>,
    pub assigned_at: Option<DateTime<Utc>>,
    pub submitted_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    /// Bumped on every change, so a status transition is a compare-and-swap
    /// against the version the caller read.
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Stryde {
    /// Whether a reward is owed on completion.
    pub fn has_reward(&self) -> bool {
        self.reward_asset != RewardAsset::None
    }

    /// Whether a contributor may submit work right now.
    pub fn accepts_submissions(&self) -> bool {
        self.status.accepts_submissions()
    }

    /// Whether a decision is made by a person rather than by the checks.
    pub fn is_manual_review(&self) -> bool {
        self.review_mode == ReviewMode::Manual
    }
}

/// A requirement attached to a Stryde.
#[derive(Debug, Clone)]
pub struct Requirement {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub provider: VerificationProvider,
    pub method: String,
    pub params: serde_json::Value,
    pub is_required: bool,
    pub mode: crate::domain::RequirementMode,
    pub position: i32,
    pub created_at: DateTime<Utc>,
}

/// A Stryde joined with the facts a listing needs about its owner.
#[derive(Debug, Clone)]
pub struct StrydeRow {
    pub stryde: Stryde,
    pub project_slug: String,
    pub project_name: String,
    pub organization_id: Uuid,
    pub organization_slug: String,
    pub organization_name: String,
}

/// Fields a Stryde is created with.
#[derive(Debug, Clone)]
pub struct NewStryde {
    pub project_id: Uuid,
    pub created_by: Uuid,
    pub title: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub kind: StrydeKind,
    pub visibility: Visibility,
    pub application_mode: ApplicationMode,
    pub review_mode: ReviewMode,
    pub capacity: i32,
    pub reward_asset: RewardAsset,
    pub reward_amount: Option<String>,
    pub reward_chain_id: Option<i64>,
    pub reward_token_address: Option<String>,
    pub reward_currency: Option<String>,
    pub deadline_at: Option<DateTime<Utc>>,
}

/// Record how a Stryde's conditions combine.
pub async fn set_requirement_policy(
    conn: &mut Conn,
    stryde_id: Uuid,
    policy: crate::domain::RequirementPolicy,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE strydes SET requirement_policy = $2 WHERE id = $1")
        .bind(stryde_id)
        .bind(policy.as_str())
        .execute(&mut *conn)
        .await?;

    Ok(())
}

/// Fields a draft may have changed. `None` leaves the field alone; the nested
/// `Option` on a nullable field distinguishes "clear it" from "leave it".
#[derive(Debug, Clone, Default)]
pub struct StrydeUpdate {
    pub title: Option<String>,
    pub summary: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub kind: Option<StrydeKind>,
    pub visibility: Option<Visibility>,
    pub application_mode: Option<ApplicationMode>,
    pub review_mode: Option<ReviewMode>,
    pub capacity: Option<i32>,
    pub reward_asset: Option<RewardAsset>,
    pub reward_amount: Option<Option<String>>,
    pub reward_chain_id: Option<Option<i64>>,
    pub reward_token_address: Option<Option<String>>,
    pub reward_currency: Option<Option<String>>,
    pub deadline_at: Option<Option<DateTime<Utc>>>,
    pub clear_deadline: bool,
}

fn closed(value: &str, what: &str) -> sqlx::Error {
    sqlx::Error::Decode(format!("unrecognised {what} `{value}`").into())
}

fn map_stryde(row: &sqlx::postgres::PgRow) -> Result<Stryde, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let status: String = row.try_get("status")?;
    let visibility: String = row.try_get("visibility")?;
    let application_mode: String = row.try_get("application_mode")?;
    let review_mode: String = row.try_get("review_mode")?;
    let reward_asset: String = row.try_get("reward_asset")?;

    Ok(Stryde {
        id: row.try_get("id")?,
        path: row.try_get("path")?,
        project_id: row.try_get("project_id")?,
        created_by: row.try_get("created_by")?,
        title: row.try_get("title")?,
        summary: row.try_get("summary")?,
        description: row.try_get("description")?,
        kind: StrydeKind::from_str(&kind).map_err(|_| closed(&kind, "stryde kind"))?,
        status: StrydeStatus::from_db(&status).map_err(|_| closed(&status, "stryde status"))?,
        visibility: Visibility::from_str(&visibility)
            .map_err(|_| closed(&visibility, "visibility"))?,
        application_mode: ApplicationMode::from_str(&application_mode)
            .map_err(|_| closed(&application_mode, "application mode"))?,
        review_mode: ReviewMode::from_str(&review_mode)
            .map_err(|_| closed(&review_mode, "review mode"))?,
        capacity: row.try_get("capacity")?,
        reward_asset: RewardAsset::from_str(&reward_asset)
            .map_err(|_| closed(&reward_asset, "reward asset"))?,
        reward_amount: row.try_get("reward_amount")?,
        reward_chain_id: row.try_get("reward_chain_id")?,
        reward_token_address: row.try_get("reward_token_address")?,
        reward_currency: row.try_get("reward_currency")?,
        deadline_at: row.try_get("deadline_at")?,
        published_at: row.try_get("published_at")?,
        assigned_at: row.try_get("assigned_at")?,
        submitted_at: row.try_get("submitted_at")?,
        completed_at: row.try_get("completed_at")?,
        cancelled_at: row.try_get("cancelled_at")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn map_row(row: &sqlx::postgres::PgRow) -> Result<StrydeRow, sqlx::Error> {
    Ok(StrydeRow {
        stryde: map_stryde(row)?,
        project_slug: row.try_get("project_slug")?,
        project_name: row.try_get("project_name")?,
        organization_id: row.try_get("organization_id")?,
        organization_slug: row.try_get("organization_slug")?,
        organization_name: row.try_get("organization_name")?,
    })
}

fn map_requirement(row: &sqlx::postgres::PgRow) -> Result<Requirement, sqlx::Error> {
    let provider: String = row.try_get("provider")?;
    let mode: String = row.try_get("mode")?;

    Ok(Requirement {
        id: row.try_get("id")?,
        stryde_id: row.try_get("stryde_id")?,
        provider: VerificationProvider::from_str(&provider)
            .map_err(|_| closed(&provider, "verification provider"))?,
        method: row.try_get("method")?,
        params: row.try_get("params")?,
        is_required: row.try_get("is_required")?,
        mode: crate::domain::RequirementMode::from_str(&mode)
            .map_err(|_| closed(&mode, "requirement mode"))?,
        position: row.try_get("position")?,
        created_at: row.try_get("created_at")?,
    })
}

macro_rules! owner_columns {
    () => {
        "s.id, s.path, s.project_id, s.created_by, s.title, s.summary, s.description, s.kind, s.status, \
         s.visibility, s.application_mode, s.review_mode, s.capacity, s.reward_asset, \
         s.reward_amount::text AS reward_amount, s.reward_chain_id, s.reward_token_address, \
         s.reward_currency, s.deadline_at, s.published_at, s.assigned_at, s.submitted_at, \
         s.completed_at, s.cancelled_at, s.version, s.created_at, s.updated_at, \
         p.slug AS project_slug, p.name AS project_name, p.organization_id, \
         o.slug AS organization_slug, o.name AS organization_name"
    };
}

macro_rules! from_with_owner {
    () => {
        "FROM strydes s JOIN projects p ON p.id = s.project_id \
         JOIN organizations o ON o.id = p.organization_id"
    };
}

pub async fn insert(conn: &mut Conn, id: Uuid, new: &NewStryde) -> sqlx::Result<Stryde> {
    let row = sqlx::query(concat!(
        "INSERT INTO strydes
             (id, path, project_id, created_by, title, summary, description, kind, visibility,
              application_mode, review_mode, capacity, reward_asset, reward_amount, reward_chain_id,
              reward_token_address, reward_currency, deadline_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14::numeric, $15, $16, $17, $18)
         RETURNING ",
        stryde_columns!()
    ))
    .bind(id)
    .bind(crate::modules::strydes::path::generate())
    .bind(new.project_id)
    .bind(new.created_by)
    .bind(&new.title)
    .bind(new.summary.as_deref())
    .bind(new.description.as_deref())
    .bind(new.kind.as_str())
    .bind(new.visibility.as_str())
    .bind(new.application_mode.as_str())
    .bind(new.review_mode.as_str())
    .bind(new.capacity)
    .bind(new.reward_asset.as_str())
    .bind(new.reward_amount.as_deref())
    .bind(new.reward_chain_id)
    .bind(new.reward_token_address.as_deref())
    .bind(new.reward_currency.as_deref())
    .bind(new.deadline_at)
    .fetch_one(&mut *conn)
    .await?;

    map_stryde(&row)
}

/// Read a Stryde together with its project and organization.
pub async fn find_row(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<StrydeRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        owner_columns!(),
        " ",
        from_with_owner!(),
        " WHERE s.id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_row).transpose()
}

/// A Stryde by its short public path.
///
/// Drafts are included deliberately: the path is reserved from creation, and
/// whether a viewer may see a draft is a separate decision made after the row is
/// loaded. Filtering here would turn "not yours" into "does not exist".
pub async fn find_row_by_path(conn: &mut Conn, path: &str) -> sqlx::Result<Option<StrydeRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        owner_columns!(),
        " ",
        from_with_owner!(),
        " WHERE s.path = $1"
    ))
    .bind(path)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_row).transpose()
}

/// Read a Stryde for update, taking a row lock.
///
/// The lock is what makes a transition and a capacity check safe against a
/// concurrent one: two callers cannot both read the same version and both
/// proceed. `SELECT ... FOR UPDATE` on the row, inside the caller's transaction.
pub async fn lock_for_update(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<StrydeRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        owner_columns!(),
        " ",
        from_with_owner!(),
        " WHERE s.id = $1 FOR UPDATE OF s"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_row).transpose()
}

pub async fn apply_update(
    conn: &mut Conn,
    id: Uuid,
    expected_version: i32,
    update: &StrydeUpdate,
) -> sqlx::Result<Option<Stryde>> {
    let row = sqlx::query(concat!(
        "UPDATE strydes SET
             title = COALESCE($3, title),
             summary = CASE WHEN $4 THEN $5 ELSE summary END,
             description = CASE WHEN $6 THEN $7 ELSE description END,
             kind = COALESCE($8, kind),
             visibility = COALESCE($9, visibility),
             application_mode = COALESCE($10, application_mode),
             review_mode = COALESCE($11, review_mode),
             capacity = COALESCE($12, capacity),
             reward_asset = COALESCE($13, reward_asset),
             reward_amount = CASE WHEN $14 THEN $15::numeric ELSE reward_amount END,
             reward_chain_id = CASE WHEN $16 THEN $17 ELSE reward_chain_id END,
             reward_token_address = CASE WHEN $18 THEN lower($19) ELSE reward_token_address END,
             reward_currency = CASE WHEN $20 THEN $21 ELSE reward_currency END,
             deadline_at = CASE WHEN $22 THEN $23 ELSE deadline_at END,
             version = version + 1
         WHERE id = $1 AND version = $2 AND status = 'draft'
         RETURNING ",
        stryde_columns!()
    ))
    .bind(id)
    .bind(expected_version)
    .bind(update.title.as_deref())
    .bind(update.summary.is_some())
    .bind(update.summary.clone().flatten())
    .bind(update.description.is_some())
    .bind(update.description.clone().flatten())
    .bind(update.kind.map(|value| value.as_str()))
    .bind(update.visibility.map(|value| value.as_str()))
    .bind(update.application_mode.map(|value| value.as_str()))
    .bind(update.review_mode.map(|value| value.as_str()))
    .bind(update.capacity)
    .bind(update.reward_asset.map(|value| value.as_str()))
    .bind(update.reward_amount.is_some())
    .bind(update.reward_amount.clone().flatten())
    .bind(update.reward_chain_id.is_some())
    .bind(update.reward_chain_id.flatten())
    .bind(update.reward_token_address.is_some())
    .bind(update.reward_token_address.clone().flatten())
    .bind(update.reward_currency.is_some())
    .bind(update.reward_currency.clone().flatten())
    .bind(update.deadline_at.is_some() || update.clear_deadline)
    .bind(update.deadline_at.flatten())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_stryde).transpose()
}

/// Move a Stryde to a new status, guarding against a concurrent change.
///
/// The `version` in the predicate is the whole mechanism: a caller that read
/// version 3 and finds the row at version 4 updates nothing and is told the
/// Stryde changed underneath them, rather than silently overwriting a decision
/// somebody else made.
///
/// `timestamp_column` names the column to stamp, and comes from the trigger that
/// was applied rather than from the caller, so the schema and the lifecycle
/// cannot disagree about which column records which transition.
pub async fn apply_transition(
    conn: &mut Conn,
    id: Uuid,
    expected_version: i32,
    next_status: StrydeStatus,
    timestamp_column: Option<&'static str>,
) -> sqlx::Result<Option<Stryde>> {
    // The column name is checked against a fixed list before it reaches the SQL,
    // so it can never be a caller-supplied string.
    const ALLOWED: &[&str] = &[
        "published_at",
        "assigned_at",
        "submitted_at",
        "completed_at",
        "cancelled_at",
    ];

    let stamp = match timestamp_column {
        Some(column) if ALLOWED.contains(&column) => Some(column),
        Some(_) => {
            return Err(sqlx::Error::Decode(
                "refusing to write to an unrecognised timestamp column".into(),
            ));
        }
        None => None,
    };

    let row = match stamp {
        Some(column) => {
            // Written as four arms rather than by interpolating the name, because
            // the statement has to stay static. The list above is what keeps this
            // match exhaustive with the lifecycle's own table.
            let sql = match column {
                "published_at" => sql_publish(),
                "assigned_at" => sql_assign(),
                "submitted_at" => sql_submit(),
                "completed_at" => sql_complete(),
                _ => sql_cancel(),
            };

            sqlx::query(sql)
                .bind(id)
                .bind(expected_version)
                .bind(next_status.as_str())
                .fetch_optional(&mut *conn)
                .await?
        }
        None => {
            sqlx::query(concat!(
                "UPDATE strydes SET status = $3, version = version + 1
                 WHERE id = $1 AND version = $2
                 RETURNING ",
                stryde_columns!()
            ))
            .bind(id)
            .bind(expected_version)
            .bind(next_status.as_str())
            .fetch_optional(&mut *conn)
            .await?
        }
    };

    row.as_ref().map(map_stryde).transpose()
}

// One statement per timestamp column. Written out rather than built, because
// `sqlx` requires a static string and a static string cannot name a column.
fn sql_publish() -> &'static str {
    concat!(
        "UPDATE strydes SET status = $3, version = version + 1,
             published_at = COALESCE(published_at, now())
         WHERE id = $1 AND version = $2 RETURNING ",
        stryde_columns!()
    )
}

fn sql_assign() -> &'static str {
    concat!(
        "UPDATE strydes SET status = $3, version = version + 1,
             assigned_at = COALESCE(assigned_at, now())
         WHERE id = $1 AND version = $2 RETURNING ",
        stryde_columns!()
    )
}

fn sql_submit() -> &'static str {
    concat!(
        "UPDATE strydes SET status = $3, version = version + 1,
             submitted_at = COALESCE(submitted_at, now())
         WHERE id = $1 AND version = $2 RETURNING ",
        stryde_columns!()
    )
}

fn sql_complete() -> &'static str {
    concat!(
        "UPDATE strydes SET status = $3, version = version + 1,
             completed_at = COALESCE(completed_at, now())
         WHERE id = $1 AND version = $2 RETURNING ",
        stryde_columns!()
    )
}

fn sql_cancel() -> &'static str {
    concat!(
        "UPDATE strydes SET status = $3, version = version + 1,
             cancelled_at = COALESCE(cancelled_at, now())
         WHERE id = $1 AND version = $2 RETURNING ",
        stryde_columns!()
    )
}

pub async fn delete_draft(conn: &mut Conn, id: Uuid) -> sqlx::Result<bool> {
    let result = sqlx::query("DELETE FROM strydes WHERE id = $1 AND status = 'draft'")
        .bind(id)
        .execute(&mut *conn)
        .await?;

    Ok(result.rows_affected() == 1)
}

// ─── Requirements ─────────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub async fn insert_requirement(
    conn: &mut Conn,
    id: Uuid,
    stryde_id: Uuid,
    provider: VerificationProvider,
    method: &str,
    params: &serde_json::Value,
    is_required: bool,
    mode: crate::domain::RequirementMode,
    position: i32,
) -> sqlx::Result<Requirement> {
    let row = sqlx::query(concat!(
        "INSERT INTO stryde_requirements
             (id, stryde_id, provider, method, params, is_required, mode, position)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING ",
        requirement_columns!()
    ))
    .bind(id)
    .bind(stryde_id)
    .bind(provider.as_str())
    .bind(method)
    .bind(sqlx::types::Json(params))
    .bind(is_required)
    .bind(mode.as_str())
    .bind(position)
    .fetch_one(&mut *conn)
    .await?;

    map_requirement(&row)
}

pub async fn list_requirements(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<Vec<Requirement>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        requirement_columns!(),
        " FROM stryde_requirements WHERE stryde_id = $1 ORDER BY position, created_at"
    ))
    .bind(stryde_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_requirement).collect()
}

/// Replace a draft's requirements wholesale.
///
/// Requirements are set together rather than edited one at a time, because they
/// are only meaningful as a set and only while the Stryde is a draft. The delete
/// and the inserts share the caller's transaction, so a failure leaves the
/// previous set intact rather than a half-updated one.
pub async fn clear_requirements(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<u64> {
    let result = sqlx::query("DELETE FROM stryde_requirements WHERE stryde_id = $1")
        .bind(stryde_id)
        .execute(&mut *conn)
        .await?;

    Ok(result.rows_affected())
}

// ─── Discovery ────────────────────────────────────────────────────────────────

/// How a list is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// Most recently published first.
    Newest,
    /// Soonest deadline first, with anything undated last.
    Deadline,
}

impl Sort {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw {
            Some("deadline") => Sort::Deadline,
            _ => Sort::Newest,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Sort::Newest => "newest",
            Sort::Deadline => "deadline",
        }
    }
}

/// Everything a discovery query can filter on.
#[derive(Debug, Clone)]
pub struct Filter {
    pub project_id: Option<Uuid>,
    pub organization_id: Option<Uuid>,
    pub kind: Option<StrydeKind>,
    /// Empty means "any published state". Never empty from the API, which
    /// resolves an omitted status to the published states.
    pub statuses: Vec<StrydeStatus>,
    /// Restrict to work with a reward, or to work without one.
    pub has_reward: Option<bool>,
    pub reward_asset: Option<RewardAsset>,
    /// Only work whose deadline is at or after this instant.
    pub deadline_after: Option<DateTime<Utc>>,
    /// Substring match over title, summary and description.
    pub search: Option<String>,
    /// Whether unlisted Strydes are included. True only for an owner looking at
    /// their own organization's work.
    pub include_unlisted: bool,
    pub sort: Sort,
    pub cursor: Option<Cursor>,
    pub limit: i64,
}

/// The published states a public listing shows.
///
/// A draft is excluded because it is not finished, and cancelled work because it
/// is not work to be discovered. Everything about an individual contributor's
/// progress lives on their submission, so there is no state to hide for it.
pub const BROWSABLE: &[StrydeStatus] = &[
    StrydeStatus::Open,
    StrydeStatus::Paused,
    StrydeStatus::Completed,
];

/// Search the published work.
///
/// Every filter is expressed as a null-or-value predicate rather than assembled
/// into a dynamic `WHERE`, so the statement stays static — which `sqlx` enforces
/// — and there is no string-building path that could be reached with user input.
pub async fn search(conn: &mut Conn, filter: &Filter) -> sqlx::Result<Vec<StrydeRow>> {
    let statuses: Vec<String> = filter
        .statuses
        .iter()
        .map(|status| status.as_str().to_string())
        .collect();

    let by_deadline = filter.sort == Sort::Deadline;

    // Two statements, one per sort. The cursor comparison differs because a
    // deadline can be null, so undated work is ordered last with a sentinel
    // rather than being dropped by a null comparison.
    let sql = if by_deadline {
        concat!(
            "SELECT ",
            owner_columns!(),
            " ",
            from_with_owner!(),
            " WHERE s.status = ANY($1)
               AND ($2::uuid IS NULL OR s.project_id = $2)
               AND ($3::uuid IS NULL OR p.organization_id = $3)
               AND ($4::text IS NULL OR s.kind = $4)
               AND ($5::bool IS NULL OR $5)
               AND ($6::text IS NULL OR s.reward_asset = $6)
               AND ($7::timestamptz IS NULL OR COALESCE(s.deadline_at, 'infinity'::timestamptz) >= $7)
               AND ($8::text IS NULL OR s.title ILIKE '%' || $8 || '%'
                    OR s.summary ILIKE '%' || $8 || '%'
                    OR s.description ILIKE '%' || $8 || '%')
               AND ($9 OR s.visibility = 'public')
               AND ($10::timestamptz IS NULL
                    OR COALESCE(s.deadline_at, 'infinity'::timestamptz) > $10
                    OR (COALESCE(s.deadline_at, 'infinity'::timestamptz) = $10 AND s.id > $11))
             ORDER BY COALESCE(s.deadline_at, 'infinity'::timestamptz) ASC, s.id ASC
             LIMIT $12"
        )
    } else {
        concat!(
            "SELECT ",
            owner_columns!(),
            " ",
            from_with_owner!(),
            " WHERE s.status = ANY($1)
               AND ($2::uuid IS NULL OR s.project_id = $2)
               AND ($3::uuid IS NULL OR p.organization_id = $3)
               AND ($4::text IS NULL OR s.kind = $4)
               AND ($5::bool IS NULL OR $5)
               AND ($6::text IS NULL OR s.reward_asset = $6)
               AND ($7::timestamptz IS NULL OR COALESCE(s.deadline_at, 'infinity'::timestamptz) >= $7)
               AND ($8::text IS NULL OR s.title ILIKE '%' || $8 || '%'
                    OR s.summary ILIKE '%' || $8 || '%'
                    OR s.description ILIKE '%' || $8 || '%')
               AND ($9 OR s.visibility = 'public')
               AND ($10::timestamptz IS NULL
                    OR COALESCE(s.published_at, s.created_at) < $10
                    OR (COALESCE(s.published_at, s.created_at) = $10 AND s.id < $11))
             ORDER BY COALESCE(s.published_at, s.created_at) DESC, s.id DESC
             LIMIT $12"
        )
    };

    let rows = sqlx::query(sql)
        .bind(&statuses)
        .bind(filter.project_id)
        .bind(filter.organization_id)
        .bind(filter.kind.map(|value| value.as_str()))
        .bind(filter.has_reward)
        .bind(filter.reward_asset.map(|value| value.as_str()))
        .bind(filter.deadline_after)
        .bind(filter.search.as_deref())
        .bind(filter.include_unlisted)
        .bind(filter.cursor.map(|cursor| cursor.0))
        .bind(filter.cursor.map(|cursor| cursor.1))
        // One extra row, so the caller can tell whether another page exists
        // without a second counting query.
        .bind(filter.limit + 1)
        .fetch_all(&mut *conn)
        .await?;

    rows.iter().map(map_row).collect()
}

/// The sort key of a row, matching the ordering the query used.
pub fn sort_key(row: &StrydeRow, sort: Sort) -> Cursor {
    match sort {
        Sort::Newest => (
            row.stryde.published_at.unwrap_or(row.stryde.created_at),
            row.stryde.id,
        ),
        Sort::Deadline => (
            row.stryde.deadline_at.unwrap_or(DateTime::<Utc>::MAX_UTC),
            row.stryde.id,
        ),
    }
}

/// Strydes belonging to one project, for a project page.
pub async fn list_for_project(
    conn: &mut Conn,
    project_id: Uuid,
    statuses: &[StrydeStatus],
    limit: i64,
) -> sqlx::Result<Vec<StrydeRow>> {
    let statuses: Vec<String> = statuses
        .iter()
        .map(|status| status.as_str().to_string())
        .collect();

    let rows = sqlx::query(concat!(
        "SELECT ",
        owner_columns!(),
        " ",
        from_with_owner!(),
        " WHERE s.project_id = $1 AND s.status = ANY($2)
         ORDER BY COALESCE(s.published_at, s.created_at) DESC
         LIMIT $3"
    ))
    .bind(project_id)
    .bind(&statuses)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_row).collect()
}

/// How many Strydes in a project are in each browsable state.
///
/// One query rather than one per state, because a project page shows them
/// together.
pub async fn project_status_counts(
    conn: &mut Conn,
    project_id: Uuid,
) -> sqlx::Result<Vec<(StrydeStatus, i64)>> {
    let rows = sqlx::query(
        "SELECT status, count(*) AS total FROM strydes
         WHERE project_id = $1 AND status = ANY($2)
         GROUP BY status",
    )
    .bind(project_id)
    .bind(
        BROWSABLE
            .iter()
            .map(|status| status.as_str().to_string())
            .collect::<Vec<_>>(),
    )
    .fetch_all(&mut *conn)
    .await?;

    rows.into_iter()
        .map(|row| {
            let status: String = row.try_get("status")?;
            let total: i64 = row.try_get("total")?;

            StrydeStatus::from_db(&status)
                .map(|status| (status, total))
                .map_err(|_| closed(&status, "stryde status"))
        })
        .collect()
}

use std::str::FromStr;

// ─── Cross-cutting counts ─────────────────────────────────────────────────────
//
// These are read by the Stryde view and by the publish guard. They live here so
// the Stryde service does not grow hand-written SQL, and they return counts
// rather than rows because nothing else about the row is needed.

/// How many places on this Stryde have been allocated or paid.
pub async fn count_filled_slots(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*)
         FROM escrow_slots s
         JOIN escrow_tasks t ON t.id = s.escrow_task_id
         WHERE t.stryde_id = $1",
    )
    .bind(stryde_id)
    .fetch_one(&mut *conn)
    .await
}

/// Whether this contributor has a submission awaiting a decision.
pub async fn has_live_submission(
    conn: &mut Conn,
    stryde_id: Uuid,
    user_id: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM submissions
             WHERE stryde_id = $1 AND contributor_user_id = $2
               AND status IN ('submitted', 'verified')
         )",
    )
    .bind(stryde_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
}

/// Whether this contributor has ever delivered work here.
pub async fn has_any_submission(
    conn: &mut Conn,
    stryde_id: Uuid,
    user_id: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM submissions
             WHERE stryde_id = $1 AND contributor_user_id = $2
         )",
    )
    .bind(stryde_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
}

/// Whether any submission is currently waiting for an approval or a rejection.
///
/// A Stryde with one of these cannot be cancelled or refunded: the money is
/// spoken for by work somebody has already delivered.
pub async fn has_pending_submission(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM submissions
             WHERE stryde_id = $1 AND status IN ('submitted', 'verified')
         )",
    )
    .bind(stryde_id)
    .fetch_one(&mut *conn)
    .await
}

/// The stored escrow state for a Stryde, when it has a task.
pub async fn escrow_state(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT state FROM escrow_tasks WHERE stryde_id = $1")
        .bind(stryde_id)
        .fetch_optional(&mut *conn)
        .await
}
