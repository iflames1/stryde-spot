//! Submission, evidence and review persistence.

use std::collections::HashMap;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{EvidenceKind, ReviewDecision, SubmissionStatus};
use crate::platform::db::Conn;
use crate::platform::pagination::Cursor;

macro_rules! submission_columns {
    () => {
        "id, stryde_id, submitted_by, contributor_user_id, revision, summary, content, status, \
         slot_index, verification_status, created_at"
    };
}

/// One submission, from one contributor.
#[derive(Debug, Clone)]
pub struct Submission {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub contributor_user_id: Uuid,
    pub revision: i32,
    pub summary: String,
    pub content: Option<String>,
    pub status: SubmissionStatus,
    /// The place this submission was paid from, once approved.
    pub slot_index: Option<i32>,
    /// The engine's verdict, read from the column rather than recomputed.
    pub verification_status: crate::domain::SubmissionVerification,
    pub created_at: DateTime<Utc>,
}

macro_rules! evidence_columns {
    () => {
        "id, submission_id, requirement_id, kind, label, uri, payload, content_hash, created_at"
    };
}

/// One piece of supporting material.
#[derive(Debug, Clone)]
pub struct Evidence {
    pub id: Uuid,
    pub submission_id: Uuid,
    pub requirement_id: Option<Uuid>,
    pub kind: EvidenceKind,
    pub label: Option<String>,
    pub uri: Option<String>,
    pub payload: serde_json::Value,
    pub content_hash: Option<String>,
    pub created_at: DateTime<Utc>,
}

macro_rules! review_columns {
    () => {
        "id, submission_id, stryde_id, reviewer_user_id, decision, comment, created_at"
    };
}

/// A decision on one submission.
#[derive(Debug, Clone)]
pub struct Review {
    pub id: Uuid,
    pub submission_id: Uuid,
    pub stryde_id: Uuid,
    pub reviewer_user_id: Option<Uuid>,
    pub decision: ReviewDecision,
    pub comment: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// A review joined with its reviewer.
#[derive(Debug, Clone)]
pub struct ReviewRow {
    pub review: Review,
    pub reviewer_handle: Option<String>,
    pub reviewer_display_name: Option<String>,
}

fn decode_status(value: &str) -> Result<SubmissionStatus, sqlx::Error> {
    SubmissionStatus::from_str(value)
        .map_err(|_| sqlx::Error::Decode(format!("unknown submission status `{value}`").into()))
}

fn map_submission(row: &sqlx::postgres::PgRow) -> Result<Submission, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let verification: String = row.try_get("verification_status")?;

    Ok(Submission {
        id: row.try_get("id")?,
        stryde_id: row.try_get("stryde_id")?,
        contributor_user_id: row.try_get("contributor_user_id")?,
        revision: row.try_get("revision")?,
        summary: row.try_get("summary")?,
        content: row.try_get("content")?,
        status: decode_status(&status)?,
        slot_index: row.try_get("slot_index")?,
        verification_status: crate::domain::SubmissionVerification::from_str(&verification)
            .map_err(|_| {
                sqlx::Error::Decode(format!("unknown verification status `{verification}`").into())
            })?,
        created_at: row.try_get("created_at")?,
    })
}

fn map_evidence(row: &sqlx::postgres::PgRow) -> Result<Evidence, sqlx::Error> {
    let kind: String = row.try_get("kind")?;

    Ok(Evidence {
        id: row.try_get("id")?,
        submission_id: row.try_get("submission_id")?,
        requirement_id: row.try_get("requirement_id")?,
        kind: EvidenceKind::from_str(&kind)
            .map_err(|_| sqlx::Error::Decode(format!("unknown evidence kind `{kind}`").into()))?,
        label: row.try_get("label")?,
        uri: row.try_get("uri")?,
        payload: row.try_get("payload")?,
        content_hash: row.try_get("content_hash")?,
        created_at: row.try_get("created_at")?,
    })
}

fn map_review(row: &sqlx::postgres::PgRow) -> Result<Review, sqlx::Error> {
    let decision: String = row.try_get("decision")?;

    Ok(Review {
        id: row.try_get("id")?,
        submission_id: row.try_get("submission_id")?,
        stryde_id: row.try_get("stryde_id")?,
        reviewer_user_id: row.try_get("reviewer_user_id")?,
        decision: ReviewDecision::from_str(&decision).map_err(|_| {
            sqlx::Error::Decode(format!("unknown review decision `{decision}`").into())
        })?,
        comment: row.try_get("comment")?,
        created_at: row.try_get("created_at")?,
    })
}

// ─── Submissions ──────────────────────────────────────────────────────────────

/// The revision number the next submission from this contributor takes.
pub async fn next_revision(
    conn: &mut Conn,
    stryde_id: Uuid,
    contributor_user_id: Uuid,
) -> sqlx::Result<i32> {
    sqlx::query_scalar(
        "SELECT COALESCE(MAX(revision), 0) + 1 FROM submissions
         WHERE stryde_id = $1 AND contributor_user_id = $2",
    )
    .bind(stryde_id)
    .bind(contributor_user_id)
    .fetch_one(&mut *conn)
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn insert(
    conn: &mut Conn,
    id: Uuid,
    stryde_id: Uuid,
    contributor_user_id: Uuid,
    revision: i32,
    summary: &str,
    content: Option<&str>,
) -> sqlx::Result<Submission> {
    let row = sqlx::query(concat!(
        "INSERT INTO submissions
             (id, stryde_id, submitted_by, contributor_user_id, revision, summary, content)
         VALUES ($1, $2, $3, $3, $4, $5, $6)
         RETURNING ",
        submission_columns!()
    ))
    .bind(id)
    .bind(stryde_id)
    .bind(contributor_user_id)
    .bind(revision)
    .bind(summary)
    .bind(content)
    .fetch_one(&mut *conn)
    .await?;

    map_submission(&row)
}

pub async fn find(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<Submission>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        submission_columns!(),
        " FROM submissions WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_submission).transpose()
}

/// This contributor's open attempt on this Stryde, if any.
pub async fn find_live(
    conn: &mut Conn,
    stryde_id: Uuid,
    contributor_user_id: Uuid,
) -> sqlx::Result<Option<Submission>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        submission_columns!(),
        " FROM submissions
          WHERE stryde_id = $1 AND contributor_user_id = $2
            AND status IN ('submitted', 'verified')"
    ))
    .bind(stryde_id)
    .bind(contributor_user_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_submission).transpose()
}

/// Every submission on a Stryde, newest first.
pub async fn list_for_stryde(
    conn: &mut Conn,
    stryde_id: Uuid,
    limit: i64,
    cursor: Option<Cursor>,
) -> sqlx::Result<Vec<Submission>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        submission_columns!(),
        " FROM submissions
          WHERE stryde_id = $1
            AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3))
          ORDER BY created_at DESC, id DESC
          LIMIT $4"
    ))
    .bind(stryde_id)
    .bind(cursor.map(|cursor| cursor.0))
    .bind(cursor.map(|cursor| cursor.1))
    .bind(limit + 1)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_submission).collect()
}

/// Every submission from one contributor on one Stryde, newest first.
pub async fn list_for_contributor(
    conn: &mut Conn,
    stryde_id: Uuid,
    contributor_user_id: Uuid,
) -> sqlx::Result<Vec<Submission>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        submission_columns!(),
        " FROM submissions
          WHERE stryde_id = $1 AND contributor_user_id = $2
          ORDER BY revision DESC"
    ))
    .bind(stryde_id)
    .bind(contributor_user_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_submission).collect()
}

/// The pending submissions for a Stryde, oldest first: the review queue.
pub async fn list_pending(
    conn: &mut Conn,
    stryde_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<Submission>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        submission_columns!(),
        " FROM submissions
          WHERE stryde_id = $1 AND status IN ('submitted', 'verified')
          ORDER BY created_at, id
          LIMIT $2"
    ))
    .bind(stryde_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_submission).collect()
}

/// Move a revision out of its open state.
///
/// The predicate is the guard: two reviewers deciding at once both see a pending
/// revision, but only one update matches.
pub async fn decide_status(
    conn: &mut Conn,
    id: Uuid,
    to: SubmissionStatus,
) -> sqlx::Result<Option<Submission>> {
    let row = sqlx::query(concat!(
        "UPDATE submissions SET status = $2
         WHERE id = $1 AND status IN ('submitted', 'verified')
         RETURNING ",
        submission_columns!()
    ))
    .bind(id)
    .bind(to.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_submission).transpose()
}

/// Accept a submission, recording the place it was paid from.
pub async fn approve_with_slot(
    conn: &mut Conn,
    id: Uuid,
    slot_index: i32,
) -> sqlx::Result<Option<Submission>> {
    let row = sqlx::query(concat!(
        "UPDATE submissions SET status = 'approved', slot_index = $2
         WHERE id = $1 AND status IN ('submitted', 'verified')
         RETURNING ",
        submission_columns!()
    ))
    .bind(id)
    .bind(slot_index)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_submission).transpose()
}

pub async fn verification_status(
    conn: &mut Conn,
    submission_id: Uuid,
) -> sqlx::Result<crate::domain::SubmissionVerification> {
    let raw: String =
        sqlx::query_scalar("SELECT verification_status FROM submissions WHERE id = $1")
            .bind(submission_id)
            .fetch_one(&mut *conn)
            .await?;

    crate::domain::SubmissionVerification::from_str(&raw)
        .map_err(|_| sqlx::Error::Decode(format!("unknown verification status `{raw}`").into()))
}

/// The handles of the contributors who delivered a set of submissions.
pub async fn contributor_handles(
    conn: &mut Conn,
    submission_ids: &[Uuid],
) -> sqlx::Result<HashMap<Uuid, String>> {
    if submission_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let rows = sqlx::query(
        "SELECT DISTINCT s.contributor_user_id, u.handle
         FROM submissions s JOIN users u ON u.id = s.contributor_user_id
         WHERE s.id = ANY($1)",
    )
    .bind(submission_ids)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter()
        .map(|row| Ok((row.try_get("contributor_user_id")?, row.try_get("handle")?)))
        .collect()
}

// ─── Evidence ─────────────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub async fn insert_evidence(
    conn: &mut Conn,
    id: Uuid,
    submission_id: Uuid,
    requirement_id: Option<Uuid>,
    kind: EvidenceKind,
    label: Option<&str>,
    uri: Option<&str>,
    payload: &serde_json::Value,
) -> sqlx::Result<Evidence> {
    let row = sqlx::query(concat!(
        "INSERT INTO submission_evidence
             (id, submission_id, requirement_id, kind, label, uri, payload)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING ",
        evidence_columns!()
    ))
    .bind(id)
    .bind(submission_id)
    .bind(requirement_id)
    .bind(kind.as_str())
    .bind(label)
    .bind(uri)
    .bind(sqlx::types::Json(payload))
    .fetch_one(&mut *conn)
    .await?;

    map_evidence(&row)
}

pub async fn evidence_for(conn: &mut Conn, submission_ids: &[Uuid]) -> sqlx::Result<Vec<Evidence>> {
    if submission_ids.is_empty() {
        return Ok(Vec::new());
    }

    let rows = sqlx::query(concat!(
        "SELECT ",
        evidence_columns!(),
        " FROM submission_evidence
          WHERE submission_id = ANY($1)
          ORDER BY created_at, id"
    ))
    .bind(submission_ids)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_evidence).collect()
}

/// Which requirements a set of submissions has evidence against.
pub async fn covered_requirements(
    conn: &mut Conn,
    submission_ids: &[Uuid],
) -> sqlx::Result<Vec<Uuid>> {
    if submission_ids.is_empty() {
        return Ok(Vec::new());
    }

    sqlx::query_scalar(
        "SELECT DISTINCT requirement_id FROM submission_evidence
         WHERE submission_id = ANY($1) AND requirement_id IS NOT NULL",
    )
    .bind(submission_ids)
    .fetch_all(&mut *conn)
    .await
}

// ─── Reviews ──────────────────────────────────────────────────────────────────

pub async fn insert_review(
    conn: &mut Conn,
    id: Uuid,
    submission_id: Uuid,
    stryde_id: Uuid,
    reviewer_user_id: Uuid,
    decision: ReviewDecision,
    comment: Option<&str>,
) -> sqlx::Result<Review> {
    let row = sqlx::query(concat!(
        "INSERT INTO reviews
             (id, submission_id, stryde_id, reviewer_user_id, decision, comment)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING ",
        review_columns!()
    ))
    .bind(id)
    .bind(submission_id)
    .bind(stryde_id)
    .bind(reviewer_user_id)
    .bind(decision.as_str())
    .bind(comment)
    .fetch_one(&mut *conn)
    .await?;

    map_review(&row)
}

pub async fn reviews_for(conn: &mut Conn, submission_ids: &[Uuid]) -> sqlx::Result<Vec<ReviewRow>> {
    if submission_ids.is_empty() {
        return Ok(Vec::new());
    }

    let rows = sqlx::query(
        "SELECT r.id, r.submission_id, r.stryde_id, r.reviewer_user_id, r.decision,
                r.comment, r.created_at,
                u.handle AS reviewer_handle, u.display_name AS reviewer_display_name
         FROM reviews r
         LEFT JOIN users u ON u.id = r.reviewer_user_id
         WHERE r.submission_id = ANY($1)
         ORDER BY r.created_at, r.id",
    )
    .bind(submission_ids)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter()
        .map(|row| {
            Ok(ReviewRow {
                review: map_review(row)?,
                reviewer_handle: row.try_get("reviewer_handle")?,
                reviewer_display_name: row.try_get("reviewer_display_name")?,
            })
        })
        .collect()
}
