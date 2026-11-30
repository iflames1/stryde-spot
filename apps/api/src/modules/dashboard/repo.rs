//! The dashboard read model.
//!
//! One screen answers four questions that live in four modules. This module
//! reads the tables it needs in one consistent pass and owns no tables of its
//! own.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::platform::db::Conn;

/// A submission the caller has made.
pub struct SubmissionRow {
    pub submission_id: Uuid,
    pub revision: i32,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub stryde_id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
    pub reward_display: Option<String>,
    pub slots_filled: i32,
    pub capacity: i32,
}

/// A submission waiting on the caller's decision.
pub struct ReviewRow {
    pub submission_id: Uuid,
    pub revision: i32,
    pub submitted_at: DateTime<Utc>,
    pub stryde_id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
    pub contributor_name: String,
}

/// A payout fact about the caller's work.
pub struct EarningRow {
    pub state: String,
    pub amount: String,
    pub token_decimals: i16,
    pub updated_at: DateTime<Utc>,
    pub stryde_id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
}

/// A recent change in an organization the caller belongs to.
pub struct ActivityRow {
    pub kind: String,
    pub summary: String,
    pub created_at: DateTime<Utc>,
    pub actor_handle: Option<String>,
    pub stryde_id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_slug: String,
    pub organization_name: String,
}

pub async fn submission_counts(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<(i64, i64, i64)> {
    let row = sqlx::query(
        "SELECT count(*) AS total,
                count(*) FILTER (WHERE status IN ('submitted', 'verified')) AS open,
                count(*) FILTER (WHERE status = 'approved') AS approved
         FROM submissions
         WHERE contributor_user_id = $1",
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?;

    Ok((
        row.try_get("total")?,
        row.try_get("open")?,
        row.try_get("approved")?,
    ))
}

pub async fn recent_submissions(
    conn: &mut Conn,
    user_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<SubmissionRow>> {
    let rows = sqlx::query(
        "SELECT s.id AS submission_id, s.revision, s.status, s.created_at,
                st.id AS stryde_id, st.path AS stryde_path, st.title,
                st.capacity,
                o.name AS organization_name,
                COALESCE((
                    SELECT count(*) FROM escrow_slots es
                    JOIN escrow_tasks et ON et.id = es.escrow_task_id
                    WHERE et.stryde_id = st.id
                ), 0)::int AS slots_filled
         FROM submissions s
         JOIN strydes st ON st.id = s.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organizations o ON o.id = p.organization_id
         WHERE s.contributor_user_id = $1
         ORDER BY s.created_at DESC
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter()
        .map(|row| {
            Ok(SubmissionRow {
                submission_id: row.try_get("submission_id")?,
                revision: row.try_get("revision")?,
                status: row.try_get("status")?,
                created_at: row.try_get("created_at")?,
                stryde_id: row.try_get("stryde_id")?,
                stryde_path: row.try_get("stryde_path")?,
                title: row.try_get("title")?,
                organization_name: row.try_get("organization_name")?,
                reward_display: None,
                slots_filled: row.try_get("slots_filled")?,
                capacity: row.try_get("capacity")?,
            })
        })
        .collect()
}

pub async fn review_count(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*)
         FROM submissions s
         JOIN strydes st ON st.id = s.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organization_members m ON m.organization_id = p.organization_id
         WHERE m.user_id = $1 AND m.role IN ('owner', 'admin')
           AND s.status IN ('submitted', 'verified')",
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
}

pub async fn recent_reviews(
    conn: &mut Conn,
    user_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<ReviewRow>> {
    let rows = sqlx::query(
        "SELECT s.id AS submission_id, s.revision, s.created_at AS submitted_at,
                st.id AS stryde_id, st.path AS stryde_path, st.title,
                o.name AS organization_name,
                u.display_name AS contributor_name
         FROM submissions s
         JOIN strydes st ON st.id = s.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organizations o ON o.id = p.organization_id
         JOIN organization_members m ON m.organization_id = p.organization_id
         JOIN users u ON u.id = s.contributor_user_id
         WHERE m.user_id = $1 AND m.role IN ('owner', 'admin')
           AND s.status IN ('submitted', 'verified')
         ORDER BY s.created_at
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter()
        .map(|row| {
            Ok(ReviewRow {
                submission_id: row.try_get("submission_id")?,
                revision: row.try_get("revision")?,
                submitted_at: row.try_get("submitted_at")?,
                stryde_id: row.try_get("stryde_id")?,
                stryde_path: row.try_get("stryde_path")?,
                title: row.try_get("title")?,
                organization_name: row.try_get("organization_name")?,
                contributor_name: row.try_get("contributor_name")?,
            })
        })
        .collect()
}

/// What escrow has paid, and what is allocated but not yet confirmed.
pub async fn earnings(
    conn: &mut Conn,
    user_id: Uuid,
    chain_id: i64,
    token_address: &str,
    limit: i64,
) -> sqlx::Result<Vec<EarningRow>> {
    let rows = sqlx::query(
        "SELECT es.state, et.amount_per_slot::text AS amount, et.token_decimals,
                es.updated_at, st.id AS stryde_id, st.path AS stryde_path, st.title,
                o.name AS organization_name
         FROM escrow_slots es
         JOIN escrow_tasks et ON et.id = es.escrow_task_id
         JOIN strydes st ON st.id = et.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organizations o ON o.id = p.organization_id
         WHERE es.contributor_user_id = $1
           AND et.chain_id = $2 AND lower(et.token_address) = lower($3)
         ORDER BY es.updated_at DESC
         LIMIT $4",
    )
    .bind(user_id)
    .bind(chain_id)
    .bind(token_address)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter()
        .map(|row| {
            Ok(EarningRow {
                state: row.try_get("state")?,
                amount: row.try_get("amount")?,
                token_decimals: row.try_get("token_decimals")?,
                updated_at: row.try_get("updated_at")?,
                stryde_id: row.try_get("stryde_id")?,
                stryde_path: row.try_get("stryde_path")?,
                title: row.try_get("title")?,
                organization_name: row.try_get("organization_name")?,
            })
        })
        .collect()
}

pub async fn earning_totals(
    conn: &mut Conn,
    user_id: Uuid,
    chain_id: i64,
    token_address: &str,
) -> sqlx::Result<(String, String)> {
    let row = sqlx::query(
        "SELECT COALESCE(sum(et.amount_per_slot) FILTER (WHERE es.state = 'paid'), 0)::text AS paid,
                COALESCE(sum(et.amount_per_slot) FILTER (WHERE es.state = 'reserved'), 0)::text AS pending
         FROM escrow_slots es
         JOIN escrow_tasks et ON et.id = es.escrow_task_id
         WHERE es.contributor_user_id = $1
           AND et.chain_id = $2 AND lower(et.token_address) = lower($3)",
    )
    .bind(user_id)
    .bind(chain_id)
    .bind(token_address)
    .fetch_one(&mut *conn)
    .await?;

    Ok((row.try_get("paid")?, row.try_get("pending")?))
}

pub async fn recent_activity(
    conn: &mut Conn,
    user_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<ActivityRow>> {
    let rows = sqlx::query(
        "SELECT a.kind, a.summary, a.created_at, u.handle AS actor_handle,
                st.id AS stryde_id, st.path AS stryde_path, st.title,
                o.slug AS organization_slug, o.name AS organization_name
         FROM stryde_activities a
         JOIN strydes st ON st.id = a.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organizations o ON o.id = p.organization_id
         JOIN organization_members m ON m.organization_id = o.id
         LEFT JOIN users u ON u.id = a.actor_id AND a.actor_type = 'user'
         WHERE m.user_id = $1
         ORDER BY a.created_at DESC
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter()
        .map(|row| {
            Ok(ActivityRow {
                kind: row.try_get("kind")?,
                summary: row.try_get("summary")?,
                created_at: row.try_get("created_at")?,
                actor_handle: row.try_get("actor_handle")?,
                stryde_id: row.try_get("stryde_id")?,
                stryde_path: row.try_get("stryde_path")?,
                title: row.try_get("title")?,
                organization_slug: row.try_get("organization_slug")?,
                organization_name: row.try_get("organization_name")?,
            })
        })
        .collect()
}

/// The reward display for a Stryde, when the settlement asset is the platform's.
pub fn reward_display(amount: &str, decimals: i16) -> String {
    format!(
        "${}",
        crate::modules::escrow::service::format_money(amount, decimals)
    )
}
