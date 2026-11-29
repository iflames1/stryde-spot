//! The dashboard read model.
//!
//! One screen answers five questions that live in five modules. Rather than
//! making the browser stitch them together — five requests, five loading states,
//! five chances to disagree — this module reads the tables it needs in one
//! consistent pass.
//!
//! It is deliberately read-only and owns no tables. Every write stays in the
//! module that owns the rule; this is a projection, and it is allowed to know
//! how the facts are stored so that the interface does not have to.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::platform::db::Conn;

/// One application and the work it refers to.
pub struct ApplicationRow {
    pub id: Uuid,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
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

/// A settlement fact about the caller's work.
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

pub async fn application_counts(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<(i64, i64)> {
    let row = sqlx::query(
        "SELECT count(*) AS total,
                count(*) FILTER (WHERE status = 'pending') AS awaiting_decision
         FROM applications
         WHERE applicant_user_id = $1",
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?;

    Ok((row.try_get("total")?, row.try_get("awaiting_decision")?))
}

pub async fn recent_applications(
    conn: &mut Conn,
    user_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<ApplicationRow>> {
    let rows = sqlx::query(
        "SELECT a.id, a.status, a.created_at, s.path AS stryde_path, s.title,
                o.name AS organization_name
         FROM applications a
         JOIN strydes s ON s.id = a.stryde_id
         JOIN projects p ON p.id = s.project_id
         JOIN organizations o ON o.id = p.organization_id
         WHERE a.applicant_user_id = $1
         ORDER BY a.created_at DESC, a.id DESC
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.into_iter()
        .map(|row| {
            Ok(ApplicationRow {
                id: row.try_get("id")?,
                status: row.try_get("status")?,
                created_at: row.try_get("created_at")?,
                stryde_path: row.try_get("stryde_path")?,
                title: row.try_get("title")?,
                organization_name: row.try_get("organization_name")?,
            })
        })
        .collect()
}

/// Submissions on work the caller administers that are still awaiting a
/// decision.
///
/// Counting the rows is what makes "3 need your review" honest: the badge is
/// the number of decisions outstanding, not the number of things on screen.
pub async fn review_count(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*)
         FROM submissions s
         JOIN strydes st ON st.id = s.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organization_members m
              ON m.organization_id = p.organization_id AND m.user_id = $1
         WHERE s.status = 'submitted'
           AND m.role IN ('owner', 'admin')",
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
                o.name AS organization_name, u.display_name AS contributor_name
         FROM submissions s
         JOIN strydes st ON st.id = s.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organizations o ON o.id = p.organization_id
         JOIN organization_members m
              ON m.organization_id = o.id AND m.user_id = $1
         JOIN users u ON u.id = s.submitted_by
         WHERE s.status = 'submitted'
           AND m.role IN ('owner', 'admin')
         ORDER BY s.created_at DESC, s.id DESC
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.into_iter()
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

/// The caller's escrow settlements, restricted to one settlement asset.
///
/// Earnings are what the escrow module recorded, not what a card claims. A
/// deployment without a configured rail reports no earnings; the caller passes
/// that in rather than this query inventing a currency.
pub async fn earnings(
    conn: &mut Conn,
    user_id: Uuid,
    chain_id: i64,
    token_address: &str,
    limit: i64,
) -> sqlx::Result<Vec<EarningRow>> {
    let rows = sqlx::query(
        "SELECT t.state, t.amount::text AS amount, t.token_decimals, t.updated_at,
                st.id AS stryde_id, st.path AS stryde_path, st.title,
                o.name AS organization_name
         FROM escrow_tasks t
         JOIN strydes st ON st.id = t.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organizations o ON o.id = p.organization_id
         WHERE t.contributor_user_id = $1
           AND t.chain_id = $2
           AND lower(t.token_address) = lower($3)
         ORDER BY t.updated_at DESC, t.id DESC
         LIMIT $4",
    )
    .bind(user_id)
    .bind(chain_id)
    .bind(token_address)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.into_iter()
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

/// The most recent activity across every organization the caller belongs to.
pub async fn recent_activity(
    conn: &mut Conn,
    user_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<ActivityRow>> {
    let rows = sqlx::query(
        "SELECT a.kind, a.summary, a.created_at,
                u.handle AS actor_handle,
                st.id AS stryde_id, st.path AS stryde_path, st.title,
                o.slug AS organization_slug, o.name AS organization_name
         FROM stryde_activities a
         JOIN strydes st ON st.id = a.stryde_id
         JOIN projects p ON p.id = st.project_id
         JOIN organizations o ON o.id = p.organization_id
         JOIN organization_members m
              ON m.organization_id = o.id AND m.user_id = $1
         LEFT JOIN users u ON u.id = a.actor_id AND a.actor_type = 'user'
         ORDER BY a.created_at DESC, a.id DESC
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.into_iter()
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

/// What the caller has been paid, and what is still in flight.
///
/// Summed in SQL over every row rather than over the page of recent ones: a
/// total that silently excluded older settlements would be worse than no total.
pub async fn earning_totals(
    conn: &mut Conn,
    user_id: Uuid,
    chain_id: i64,
    token_address: &str,
) -> sqlx::Result<(String, String)> {
    let row = sqlx::query(
        "SELECT COALESCE(sum(amount) FILTER (WHERE state = 'settled'), 0)::text AS paid,
                COALESCE(sum(amount) FILTER (
                    WHERE state IN ('funded', 'assigned', 'evidence_submitted')
                ), 0)::text AS pending
         FROM escrow_tasks
         WHERE contributor_user_id = $1
           AND chain_id = $2
           AND lower(token_address) = lower($3)",
    )
    .bind(user_id)
    .bind(chain_id)
    .bind(token_address)
    .fetch_one(&mut *conn)
    .await?;

    Ok((row.try_get("paid")?, row.try_get("pending")?))
}
