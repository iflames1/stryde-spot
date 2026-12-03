//! Verification run persistence.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{
    RequirementMode, SubmissionVerification, VerificationFailure, VerificationProvider,
    VerificationStatus,
};
use crate::platform::db::Conn;

macro_rules! columns {
    () => {
        "id, stryde_id, submission_id, requirement_id, evidence_id, connection_id, provider, \
         method, attempt, status, detail, reason, failure_kind, evidence_hash, duration_ms, \
         observed_at, created_at"
    };
}

/// One attempt to verify one requirement against one submission.
#[derive(Debug, Clone)]
pub struct Run {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub submission_id: Uuid,
    pub requirement_id: Uuid,
    pub evidence_id: Option<Uuid>,
    pub connection_id: Option<Uuid>,
    pub provider: VerificationProvider,
    pub method: String,
    pub attempt: i32,
    pub status: VerificationStatus,
    pub detail: serde_json::Value,
    pub reason: Option<String>,
    pub failure_kind: Option<VerificationFailure>,
    pub observed_at: DateTime<Utc>,
}

fn map(row: &sqlx::postgres::PgRow) -> Result<Run, sqlx::Error> {
    let provider: String = row.try_get("provider")?;
    let status: String = row.try_get("status")?;
    let failure: Option<String> = row.try_get("failure_kind")?;

    let bad = |value: &str| sqlx::Error::Decode(format!("unknown value `{value}`").into());

    Ok(Run {
        id: row.try_get("id")?,
        stryde_id: row.try_get("stryde_id")?,
        submission_id: row.try_get("submission_id")?,
        requirement_id: row.try_get("requirement_id")?,
        evidence_id: row.try_get("evidence_id")?,
        connection_id: row.try_get("connection_id")?,
        provider: VerificationProvider::from_str(&provider).map_err(|_| bad(&provider))?,
        method: row.try_get("method")?,
        attempt: row.try_get("attempt")?,
        status: VerificationStatus::from_str(&status).map_err(|_| bad(&status))?,
        detail: row.try_get("detail")?,
        reason: row.try_get("reason")?,
        failure_kind: failure
            .map(|value| VerificationFailure::from_str(&value).map_err(|_| bad(&value)))
            .transpose()?,
        observed_at: row.try_get("observed_at")?,
    })
}

/// What the engine learned about a requirement, ready to persist.
pub struct NewRun<'a> {
    pub stryde_id: Uuid,
    pub submission_id: Uuid,
    pub requirement_id: Uuid,
    pub evidence_id: Option<Uuid>,
    pub connection_id: Option<Uuid>,
    pub provider: VerificationProvider,
    pub method: &'a str,
    pub attempt: i32,
    pub status: VerificationStatus,
    pub detail: &'a serde_json::Value,
    pub reason: Option<&'a str>,
    pub failure_kind: Option<VerificationFailure>,
    pub duration_ms: i32,
}

/// Record an attempt.
///
/// Append-only in practice: a retry writes a new row rather than overwriting the
/// previous outcome, so the history of a flaky provider stays visible instead of
/// being flattened into its last answer. The unique index on
/// `(requirement_id, submission_id, attempt)` is what stops a queue redelivery
/// producing two rows for one call.
pub async fn insert(conn: &mut Conn, id: Uuid, run: &NewRun<'_>) -> sqlx::Result<Run> {
    let row = sqlx::query(concat!(
        "INSERT INTO verification_runs
             (id, stryde_id, submission_id, requirement_id, evidence_id, connection_id, provider,
              method, attempt, status, detail, reason, failure_kind, duration_ms)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
         ON CONFLICT (requirement_id, submission_id, attempt) DO UPDATE SET
             status       = EXCLUDED.status,
             detail       = EXCLUDED.detail,
             reason       = EXCLUDED.reason,
             failure_kind = EXCLUDED.failure_kind,
             duration_ms  = EXCLUDED.duration_ms,
             observed_at  = now()
         RETURNING ",
        columns!()
    ))
    .bind(id)
    .bind(run.stryde_id)
    .bind(run.submission_id)
    .bind(run.requirement_id)
    .bind(run.evidence_id)
    .bind(run.connection_id)
    .bind(run.provider.as_str())
    .bind(run.method)
    .bind(run.attempt)
    .bind(run.status.as_str())
    .bind(sqlx::types::Json(run.detail))
    .bind(run.reason)
    .bind(run.failure_kind.map(|kind| kind.as_str()))
    .bind(run.duration_ms)
    .fetch_one(&mut *conn)
    .await?;

    map(&row)
}

/// The latest attempt for each requirement of a submission.
///
/// The distinct-on keeps this to one row per condition, which is what a reviewer
/// reads. The full history stays in the table for the audit.
pub async fn latest_for_submission(conn: &mut Conn, submission_id: Uuid) -> sqlx::Result<Vec<Run>> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (requirement_id)
             id, stryde_id, submission_id, requirement_id, evidence_id, connection_id, provider,
             method, attempt, status, detail, reason, failure_kind, evidence_hash, duration_ms,
             observed_at, created_at
         FROM verification_runs
         WHERE submission_id = $1
         ORDER BY requirement_id, attempt DESC",
    )
    .bind(submission_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map).collect()
}

/// The latest attempt for each condition of several submissions.
///
/// One query for a page rather than one per submission.
/// exactly where a per-row query becomes an N+1.
pub async fn latest_for(
    conn: &mut Conn,
    submission_ids: &[Uuid],
) -> sqlx::Result<std::collections::HashMap<Uuid, Vec<Run>>> {
    if submission_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }

    let rows = sqlx::query(
        "SELECT DISTINCT ON (submission_id, requirement_id)
             id, stryde_id, submission_id, requirement_id, evidence_id, connection_id, provider,
             method, attempt, status, detail, reason, failure_kind, evidence_hash, duration_ms,
             observed_at, created_at
         FROM verification_runs
         WHERE submission_id = ANY($1)
         ORDER BY submission_id, requirement_id, attempt DESC",
    )
    .bind(submission_ids)
    .fetch_all(&mut *conn)
    .await?;

    let mut grouped: std::collections::HashMap<Uuid, Vec<Run>> = std::collections::HashMap::new();

    for row in rows.iter() {
        let run = map(row)?;
        grouped.entry(run.submission_id).or_default().push(run);
    }

    Ok(grouped)
}

/// Every attempt for a submission, newest first. The audit view.
pub async fn all_for_submission(conn: &mut Conn, submission_id: Uuid) -> sqlx::Result<Vec<Run>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM verification_runs WHERE submission_id = $1
         ORDER BY requirement_id, attempt DESC"
    ))
    .bind(submission_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map).collect()
}

/// The next attempt number for a requirement on a submission.
pub async fn next_attempt(
    conn: &mut Conn,
    requirement_id: Uuid,
    submission_id: Uuid,
) -> sqlx::Result<i32> {
    let highest: Option<i32> = sqlx::query_scalar(
        "SELECT MAX(attempt) FROM verification_runs
         WHERE requirement_id = $1 AND submission_id = $2",
    )
    .bind(requirement_id)
    .bind(submission_id)
    .fetch_one(&mut *conn)
    .await?;

    Ok(highest.unwrap_or(0) + 1)
}

/// Whether a submission's conditions have all reached a settled state.
pub async fn outstanding(conn: &mut Conn, submission_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM (
             SELECT DISTINCT ON (requirement_id) status
             FROM verification_runs
             WHERE submission_id = $1
             ORDER BY requirement_id, attempt DESC
         ) AS latest
         WHERE latest.status = 'pending'",
    )
    .bind(submission_id)
    .fetch_one(&mut *conn)
    .await
}

/// Record the combined result on the submission.
///
/// Denormalised deliberately: the reviewer's queue and the contributor's own view
/// both need "is this ready to look at" without aggregating the runs table on
/// every read. Written only by the engine, in the same transaction as the runs it
/// summarises.
pub async fn set_submission_state(
    conn: &mut Conn,
    submission_id: Uuid,
    status: SubmissionVerification,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE submissions
         SET verification_status = $2,
             verified_at = CASE WHEN $2 = 'not_run' THEN NULL ELSE now() END
         WHERE id = $1
           AND status IN ('submitted', 'verified')",
    )
    .bind(submission_id)
    .bind(status.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// The requirements of a Stryde, as the engine needs them.
pub async fn requirements_for(
    conn: &mut Conn,
    stryde_id: Uuid,
) -> sqlx::Result<Vec<crate::modules::verification::Requirement>> {
    let rows = sqlx::query(
        "SELECT id, provider, method, params, is_required, mode
         FROM stryde_requirements WHERE stryde_id = $1 ORDER BY position, id",
    )
    .bind(stryde_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter()
        .map(|row| {
            let provider: String = row.try_get("provider")?;
            let mode: String = row.try_get("mode")?;

            let bad = |value: &str| sqlx::Error::Decode(format!("unknown value `{value}`").into());

            Ok(crate::modules::verification::Requirement {
                id: row.try_get("id")?,
                provider: VerificationProvider::from_str(&provider).map_err(|_| bad(&provider))?,
                method: row.try_get("method")?,
                params: row.try_get("params")?,
                is_required: row.try_get("is_required")?,
                mode: RequirementMode::from_str(&mode).map_err(|_| bad(&mode))?,
            })
        })
        .collect()
}

/// The evidence submitted for a submission, as the engine needs it.
pub async fn evidence_for(
    conn: &mut Conn,
    submission_id: Uuid,
) -> sqlx::Result<Vec<crate::modules::verification::Evidence>> {
    let rows = sqlx::query(
        "SELECT id, requirement_id, kind, uri, payload
         FROM submission_evidence WHERE submission_id = $1 ORDER BY created_at, id",
    )
    .bind(submission_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;

            Ok(crate::modules::verification::Evidence {
                id: row.try_get("id")?,
                requirement_id: row.try_get("requirement_id")?,
                kind: crate::domain::EvidenceKind::from_str(&kind)
                    .map_err(|_| sqlx::Error::Decode(format!("unknown kind `{kind}`").into()))?,
                uri: row.try_get("uri")?,
                payload: row.try_get("payload")?,
            })
        })
        .collect()
}

/// The policy and summary of a Stryde, which live on the Stryde row.
pub async fn stryde_policy(
    conn: &mut Conn,
    stryde_id: Uuid,
) -> sqlx::Result<crate::domain::RequirementPolicy> {
    let raw: String = sqlx::query_scalar("SELECT requirement_policy FROM strydes WHERE id = $1")
        .bind(stryde_id)
        .fetch_one(&mut *conn)
        .await?;

    crate::domain::RequirementPolicy::from_str(&raw)
        .map_err(|_| sqlx::Error::Decode(format!("unknown requirement policy `{raw}`").into()))
}

/// When the Stryde was published, so work done before it existed does not count.
pub async fn published_at(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<Option<DateTime<Utc>>> {
    sqlx::query_scalar("SELECT published_at FROM strydes WHERE id = $1")
        .bind(stryde_id)
        .fetch_one(&mut *conn)
        .await
}

use std::str::FromStr;
