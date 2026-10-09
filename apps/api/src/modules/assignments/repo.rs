//! Assignment persistence.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{AssignmentOrigin, AssignmentStatus};
use crate::modules::strydes::repo::Stryde;
use crate::platform::db::Conn;

macro_rules! assignment_columns {
    () => {
        "id, stryde_id, assignee_user_id, assigned_by, origin, application_id, status, \
         started_at, ended_at, created_at"
    };
}

/// An assignment: who is responsible for finishing the work.
#[derive(Debug, Clone)]
pub struct Assignment {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub assignee_user_id: Uuid,
    pub assigned_by: Option<Uuid>,
    pub origin: AssignmentOrigin,
    pub application_id: Option<Uuid>,
    pub status: AssignmentStatus,
    pub started_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

fn map(row: &sqlx::postgres::PgRow) -> Result<Assignment, sqlx::Error> {
    let origin: String = row.try_get("origin")?;
    let status: String = row.try_get("status")?;
    let bad = |value: &str| sqlx::Error::Decode(format!("unknown value `{value}`").into());

    Ok(Assignment {
        id: row.try_get("id")?,
        stryde_id: row.try_get("stryde_id")?,
        assignee_user_id: row.try_get("assignee_user_id")?,
        assigned_by: row.try_get("assigned_by")?,
        origin: AssignmentOrigin::from_str(&origin).map_err(|_| bad(&origin))?,
        application_id: row.try_get("application_id")?,
        status: AssignmentStatus::from_str(&status).map_err(|_| bad(&status))?,
        started_at: row.try_get("started_at")?,
        ended_at: row.try_get("ended_at")?,
        created_at: row.try_get("created_at")?,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn insert(
    conn: &mut Conn,
    id: Uuid,
    stryde_id: Uuid,
    assignee_user_id: Uuid,
    assigned_by: Option<Uuid>,
    origin: AssignmentOrigin,
    application_id: Option<Uuid>,
) -> sqlx::Result<Assignment> {
    let row = sqlx::query(concat!(
        "INSERT INTO assignments
             (id, stryde_id, assignee_user_id, assigned_by, origin, application_id)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING ",
        assignment_columns!()
    ))
    .bind(id)
    .bind(stryde_id)
    .bind(assignee_user_id)
    .bind(assigned_by)
    .bind(origin.as_str())
    .bind(application_id)
    .fetch_one(&mut *conn)
    .await?;

    map(&row)
}

pub async fn active_assignee(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<Option<Uuid>> {
    let row = sqlx::query(
        "SELECT assignee_user_id FROM assignments
         WHERE stryde_id = $1 AND status = 'active'
         ORDER BY created_at LIMIT 1",
    )
    .bind(stryde_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.map(|row| row.try_get("assignee_user_id")).transpose()
}

pub async fn list_active(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<Vec<Assignment>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        assignment_columns!(),
        " FROM assignments WHERE stryde_id = $1 AND status = 'active' ORDER BY created_at"
    ))
    .bind(stryde_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map).collect()
}

pub async fn count_active(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM assignments WHERE stryde_id = $1 AND status = 'active'",
    )
    .bind(stryde_id)
    .fetch_one(&mut *conn)
    .await
}

pub async fn has_active(conn: &mut Conn, stryde_id: Uuid, user_id: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM assignments
         WHERE stryde_id = $1 AND assignee_user_id = $2 AND status = 'active')",
    )
    .bind(stryde_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
}

/// Close one contributor's assignment.
pub async fn close_one(
    conn: &mut Conn,
    stryde_id: Uuid,
    user_id: Uuid,
    status: AssignmentStatus,
) -> sqlx::Result<u64> {
    let result = sqlx::query(
        "UPDATE assignments SET status = $3, ended_at = COALESCE(ended_at, now())
         WHERE stryde_id = $1 AND assignee_user_id = $2 AND status = 'active'",
    )
    .bind(stryde_id)
    .bind(user_id)
    .bind(status.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected())
}

/// Close every active assignment on a Stryde.
pub async fn close_all(
    conn: &mut Conn,
    stryde_id: Uuid,
    status: AssignmentStatus,
) -> sqlx::Result<u64> {
    let result = sqlx::query(
        "UPDATE assignments SET status = $2, ended_at = COALESCE(ended_at, now())
         WHERE stryde_id = $1 AND status = 'active'",
    )
    .bind(stryde_id)
    .bind(status.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected())
}

pub async fn mark_started(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE assignments SET started_at = COALESCE(started_at, now())
         WHERE stryde_id = $1 AND status = 'active'",
    )
    .bind(stryde_id)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// How many slots are left, given the Stryde's capacity.
///
/// The count and the subtraction are one operation so a caller cannot read the
/// capacity and the count at different moments and conclude there is room when
/// there is not. The caller holds the Stryde row lock, which is what makes the
/// number stable for the duration of a claim.
pub async fn remaining_capacity(conn: &mut Conn, stryde: &Stryde) -> sqlx::Result<i32> {
    let taken = count_active(conn, stryde.id).await?;

    Ok((stryde.capacity as i64 - taken).max(0) as i32)
}

pub async fn list_for_user(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<Vec<Assignment>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        assignment_columns!(),
        " FROM assignments WHERE assignee_user_id = $1 ORDER BY created_at DESC"
    ))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map).collect()
}

use std::str::FromStr;
