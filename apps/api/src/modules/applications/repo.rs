//! Application persistence.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::ApplicationStatus;
use crate::platform::db::Conn;
use crate::platform::pagination::Cursor;

macro_rules! application_columns {
    () => {
        "id, stryde_id, applicant_user_id, message, status, decided_by, decided_at, \
         decision_note, created_at"
    };
}

/// An application: a contributor's expression of interest.
#[derive(Debug, Clone)]
pub struct Application {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub applicant_user_id: Uuid,
    pub message: Option<String>,
    pub status: ApplicationStatus,
    pub decided_by: Option<Uuid>,
    pub decided_at: Option<DateTime<Utc>>,
    pub decision_note: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// An application joined with the applicant, so a review queue can name them
/// without a second query per row.
#[derive(Debug, Clone)]
pub struct ApplicationRow {
    pub application: Application,
    pub applicant_handle: String,
    pub applicant_display_name: String,
    pub applicant_avatar_url: Option<String>,
}

fn map(row: &sqlx::postgres::PgRow) -> Result<Application, sqlx::Error> {
    let status: String = row.try_get("status")?;

    Ok(Application {
        id: row.try_get("id")?,
        stryde_id: row.try_get("stryde_id")?,
        applicant_user_id: row.try_get("applicant_user_id")?,
        message: row.try_get("message")?,
        status: ApplicationStatus::from_str(&status)
            .map_err(|_| sqlx::Error::Decode(format!("unknown status `{status}`").into()))?,
        decided_by: row.try_get("decided_by")?,
        decided_at: row.try_get("decided_at")?,
        decision_note: row.try_get("decision_note")?,
        created_at: row.try_get("created_at")?,
    })
}

fn map_row(row: &sqlx::postgres::PgRow) -> Result<ApplicationRow, sqlx::Error> {
    Ok(ApplicationRow {
        application: map(row)?,
        applicant_handle: row.try_get("applicant_handle")?,
        applicant_display_name: row.try_get("applicant_display_name")?,
        applicant_avatar_url: row.try_get("applicant_avatar_url")?,
    })
}

macro_rules! row_columns {
    () => {
        "a.id, a.stryde_id, a.applicant_user_id, a.message, a.status, a.decided_by, \
         a.decided_at, a.decision_note, a.created_at, u.handle AS applicant_handle, \
         u.display_name AS applicant_display_name, u.avatar_url AS applicant_avatar_url"
    };
}

pub async fn insert(
    conn: &mut Conn,
    id: Uuid,
    stryde_id: Uuid,
    applicant_user_id: Uuid,
    message: Option<&str>,
) -> sqlx::Result<Application> {
    let row = sqlx::query(concat!(
        "INSERT INTO applications (id, stryde_id, applicant_user_id, message)
         VALUES ($1, $2, $3, $4)
         RETURNING ",
        application_columns!()
    ))
    .bind(id)
    .bind(stryde_id)
    .bind(applicant_user_id)
    .bind(message)
    .fetch_one(&mut *conn)
    .await?;

    map(&row)
}

pub async fn find(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<Application>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        application_columns!(),
        " FROM applications WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map).transpose()
}

pub async fn has_live_application(
    conn: &mut Conn,
    stryde_id: Uuid,
    user_id: Uuid,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM applications
         WHERE stryde_id = $1 AND applicant_user_id = $2
           AND status IN ('pending', 'accepted'))",
    )
    .bind(stryde_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
}

pub async fn list_for_stryde(
    conn: &mut Conn,
    stryde_id: Uuid,
    status: Option<ApplicationStatus>,
    limit: i64,
    cursor: Option<Cursor>,
) -> sqlx::Result<Vec<ApplicationRow>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        row_columns!(),
        " FROM applications a JOIN users u ON u.id = a.applicant_user_id
          WHERE a.stryde_id = $1
            AND ($2::text IS NULL OR a.status = $2)
            AND ($3::timestamptz IS NULL OR (a.created_at, a.id) < ($3, $4))
          ORDER BY a.created_at DESC, a.id DESC
          LIMIT $5"
    ))
    .bind(stryde_id)
    .bind(status.map(|status| status.as_str()))
    .bind(cursor.map(|cursor| cursor.0))
    .bind(cursor.map(|cursor| cursor.1))
    .bind(limit + 1)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_row).collect()
}

pub async fn list_for_user(
    conn: &mut Conn,
    user_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<Application>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        application_columns!(),
        " FROM applications WHERE applicant_user_id = $1
         ORDER BY created_at DESC LIMIT $2"
    ))
    .bind(user_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map).collect()
}

/// Decide an application.
///
/// The `status = 'pending'` predicate is the guard: two reviewers acting at once
/// both see `pending`, but only one update matches, so an application cannot be
/// accepted and rejected in the same breath.
pub async fn decide(
    conn: &mut Conn,
    id: Uuid,
    status: ApplicationStatus,
    decided_by: Uuid,
    note: Option<&str>,
) -> sqlx::Result<Option<Application>> {
    let row = sqlx::query(concat!(
        "UPDATE applications
         SET status = $2, decided_by = $3, decided_at = now(), decision_note = $4
         WHERE id = $1 AND status = 'pending'
         RETURNING ",
        application_columns!()
    ))
    .bind(id)
    .bind(status.as_str())
    .bind(decided_by)
    .bind(note)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map).transpose()
}

/// Withdraw an application. Only the applicant's own, and only while pending.
pub async fn withdraw(
    conn: &mut Conn,
    id: Uuid,
    applicant_user_id: Uuid,
) -> sqlx::Result<Option<Application>> {
    let row = sqlx::query(concat!(
        "UPDATE applications SET status = 'withdrawn'
         WHERE id = $1 AND applicant_user_id = $2 AND status = 'pending'
         RETURNING ",
        application_columns!()
    ))
    .bind(id)
    .bind(applicant_user_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map).transpose()
}

pub async fn count_pending(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM applications WHERE stryde_id = $1 AND status = 'pending'",
    )
    .bind(stryde_id)
    .fetch_one(&mut *conn)
    .await
}

/// Reject every other pending application once the work is taken.
///
/// Returns how many were closed, so the caller can record it. Without this a
/// Stryde that was filled would keep showing a queue of applicants waiting on a
/// decision nobody is going to make.
pub async fn close_remaining(
    conn: &mut Conn,
    stryde_id: Uuid,
    decided_by: Uuid,
    note: &str,
) -> sqlx::Result<u64> {
    let result = sqlx::query(
        "UPDATE applications
         SET status = 'rejected', decided_by = $2, decided_at = now(), decision_note = $3
         WHERE stryde_id = $1 AND status = 'pending'",
    )
    .bind(stryde_id)
    .bind(decided_by)
    .bind(note)
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected())
}

use std::str::FromStr;
