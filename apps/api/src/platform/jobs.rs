//! Background jobs.
//!
//! Events are facts and jobs are intentions, which is why they are separate
//! tables with separate retry semantics. A job is claimed with
//! `FOR UPDATE SKIP LOCKED` and holds a lease, so a killed process cannot strand
//! work: the lease expires and the row becomes visible again.
//!
//! This module is the generic machinery. The handlers themselves live in
//! `crate::workers`, because a handler that transitions a Stryde is domain code
//! and this layer must not know that domains exist.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::platform::events::HandlerError;
use crate::platform::ids;

/// Every kind of background work the platform schedules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobKind {
    /// Deliver an already-rendered email message.
    EmailSend,
    /// Remove sessions that expired or were revoked long ago.
    SessionReap,
    /// Apply the `expired` transition to Strydes past their deadline.
    StrydeExpire,
    /// Check a submission's conditions against their providers.
    VerificationRun,
    /// Retry an automatic payout independently from verification.
    EscrowPayout,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::EmailSend => "email.send",
            JobKind::SessionReap => "session.reap",
            JobKind::StrydeExpire => "stryde.expire",
            JobKind::VerificationRun => "verification.run",
            JobKind::EscrowPayout => "escrow.payout",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "email.send" => Some(JobKind::EmailSend),
            "session.reap" => Some(JobKind::SessionReap),
            "stryde.expire" => Some(JobKind::StrydeExpire),
            "verification.run" => Some(JobKind::VerificationRun),
            "escrow.payout" => Some(JobKind::EscrowPayout),
            _ => None,
        }
    }
}

impl std::fmt::Display for JobKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A job waiting to be scheduled.
#[derive(Debug, Clone)]
pub struct JobDraft {
    pub kind: JobKind,
    pub payload: Value,
    pub run_at: Option<DateTime<Utc>>,
    pub max_attempts: i32,
    /// When set, the database refuses a second job with the same key, which is
    /// what makes a double-enqueue a no-op rather than a duplicate email.
    pub idempotency_key: Option<String>,
}

impl JobDraft {
    pub fn new(kind: JobKind, payload: impl Serialize) -> Self {
        Self {
            kind,
            payload: serde_json::to_value(payload).unwrap_or(Value::Null),
            run_at: None,
            max_attempts: 5,
            idempotency_key: None,
        }
    }

    pub fn idempotent(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }

    pub fn run_at(mut self, at: DateTime<Utc>) -> Self {
        self.run_at = Some(at);
        self
    }
}

/// Schedule a job as part of an existing transaction.
///
/// Returns `None` when the idempotency key already exists, so the caller can
/// tell a fresh enqueue from a suppressed duplicate without treating it as an
/// error.
pub async fn enqueue(conn: &mut PgConnection, draft: JobDraft) -> sqlx::Result<Option<Uuid>> {
    let id = ids::new_id();

    let result = sqlx::query(
        r#"
        INSERT INTO background_jobs (id, kind, payload, run_at, max_attempts, idempotency_key)
        VALUES ($1, $2, $3, COALESCE($4, now()), $5, $6)
        -- The predicate has to be restated, because the unique index is partial
        -- and Postgres cannot infer a partial index from the column alone. A
        -- plain column reference matches no constraint and the insert fails.
        ON CONFLICT (idempotency_key) WHERE idempotency_key IS NOT NULL DO NOTHING
        "#,
    )
    .bind(id)
    .bind(draft.kind.as_str())
    .bind(sqlx::types::Json(draft.payload))
    .bind(draft.run_at)
    .bind(draft.max_attempts)
    .bind(draft.idempotency_key)
    .execute(conn)
    .await?;

    Ok((result.rows_affected() == 1).then_some(id))
}

/// Enqueue a job, or make its existing idempotent job runnable again.
///
/// Queued and running work is left alone. Completed or exhausted work can be
/// retried, which is needed for an explicit user-requested recovery action.
pub async fn enqueue_or_requeue(conn: &mut PgConnection, draft: JobDraft) -> sqlx::Result<Uuid> {
    let id = ids::new_id();
    let idempotency_key = draft.idempotency_key.clone();

    let updated = sqlx::query(
        r#"
        INSERT INTO background_jobs (id, kind, payload, run_at, max_attempts, idempotency_key)
        VALUES ($1, $2, $3, COALESCE($4, now()), $5, $6)
        ON CONFLICT (idempotency_key) WHERE idempotency_key IS NOT NULL
        DO UPDATE SET
            status = 'queued',
            run_at = COALESCE(EXCLUDED.run_at, now()),
            attempts = 0,
            max_attempts = EXCLUDED.max_attempts,
            locked_by = NULL,
            locked_at = NULL,
            last_error = NULL
        WHERE background_jobs.status IN ('succeeded', 'failed', 'dead')
        RETURNING id
        "#,
    )
    .bind(id)
    .bind(draft.kind.as_str())
    .bind(sqlx::types::Json(draft.payload))
    .bind(draft.run_at)
    .bind(draft.max_attempts)
    .bind(draft.idempotency_key)
    .fetch_optional(&mut *conn)
    .await?;

    if let Some(row) = updated {
        return Ok(row.get("id"));
    }

    let Some(idempotency_key) = idempotency_key else {
        return Err(sqlx::Error::RowNotFound);
    };

    sqlx::query_scalar("SELECT id FROM background_jobs WHERE idempotency_key = $1")
        .bind(idempotency_key)
        .fetch_one(&mut *conn)
        .await
}

/// A claimed job, handed to a handler.
#[derive(Debug, Clone)]
pub struct ClaimedJob {
    pub id: Uuid,
    pub kind: JobKind,
    pub payload: Value,
    pub attempts: i32,
    pub max_attempts: i32,
}

/// Runs one kind of job.
#[async_trait]
pub trait JobHandler: Send + Sync {
    fn kind(&self) -> JobKind;

    async fn run(&self, job: &ClaimedJob) -> Result<(), HandlerError>;
}

/// Maps job kinds to their handlers.
#[derive(Default)]
pub struct JobRegistry {
    handlers: HashMap<JobKind, Arc<dyn JobHandler>>,
}

impl JobRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, handler: Arc<dyn JobHandler>) {
        self.handlers.insert(handler.kind(), handler);
    }

    pub fn get(&self, kind: JobKind) -> Option<&Arc<dyn JobHandler>> {
        self.handlers.get(&kind)
    }

    pub fn kinds(&self) -> Vec<JobKind> {
        let mut kinds: Vec<_> = self.handlers.keys().copied().collect();
        kinds.sort_by_key(|kind| kind.as_str());
        kinds
    }
}

/// Claim the next runnable job.
///
/// One statement, so two workers cannot claim the same row. The subquery holds
/// the row lock and `SKIP LOCKED` lets a worker step over rows another worker is
/// already holding rather than waiting on them.
pub async fn claim_next(pool: &PgPool, instance_id: &str) -> sqlx::Result<Option<ClaimedJob>> {
    let row = sqlx::query(
        r#"
        UPDATE background_jobs
        SET status = 'running',
            locked_by = $1,
            locked_at = now(),
            attempts = attempts + 1
        WHERE id = (
            SELECT id FROM background_jobs
            WHERE status = 'queued' AND run_at <= now()
            ORDER BY run_at, id
            FOR UPDATE SKIP LOCKED
            LIMIT 1
        )
        RETURNING id, kind, payload, attempts, max_attempts
        "#,
    )
    .bind(instance_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let kind_name: String = row.get("kind");
    let Some(kind) = JobKind::parse(&kind_name) else {
        // A job kind this build does not know about. That happens during a
        // rolling deploy if a new kind is enqueued before every instance is
        // upgraded. Failing it is wrong; leaving it queued forever is also
        // wrong, so it is retired with the reason recorded.
        sqlx::query("UPDATE background_jobs SET status = 'dead', last_error = $2 WHERE id = $1")
            .bind(row.get::<Uuid, _>("id"))
            .bind(format!("unknown job kind `{kind_name}`"))
            .execute(pool)
            .await?;

        tracing::warn!(kind = %kind_name, "retired a job of an unknown kind");
        return Ok(None);
    };

    Ok(Some(ClaimedJob {
        id: row.get("id"),
        kind,
        payload: row.get("payload"),
        attempts: row.get("attempts"),
        max_attempts: row.get("max_attempts"),
    }))
}

/// Mark a job finished.
pub async fn complete(pool: &PgPool, job_id: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE background_jobs SET status = 'succeeded', locked_by = NULL, locked_at = NULL WHERE id = $1",
    )
    .bind(job_id)
    .execute(pool)
    .await?;

    Ok(())
}

/// Record a failure and decide whether to try again.
///
/// Backoff is exponential from the job's own attempt count, capped so a
/// long-lived retry does not end up scheduled days away.
pub async fn fail(
    pool: &PgPool,
    job: &ClaimedJob,
    reason: &str,
    retry_base: Duration,
) -> sqlx::Result<bool> {
    let exhausted = job.attempts >= job.max_attempts;

    if exhausted {
        sqlx::query(
            "UPDATE background_jobs SET status = 'dead', last_error = $2, locked_by = NULL, locked_at = NULL WHERE id = $1",
        )
        .bind(job.id)
        .bind(reason)
        .execute(pool)
        .await?;

        return Ok(false);
    }

    let exponent = (job.attempts.max(1) - 1).min(6) as u32;
    let delay = retry_base.saturating_mul(2u32.saturating_pow(exponent));
    let run_at = Utc::now() + chrono::Duration::from_std(delay).unwrap_or_default();

    sqlx::query(
        r#"
        UPDATE background_jobs
        SET status = 'queued', run_at = $2, last_error = $3, locked_by = NULL, locked_at = NULL
        WHERE id = $1
        "#,
    )
    .bind(job.id)
    .bind(run_at)
    .bind(reason)
    .execute(pool)
    .await?;

    Ok(true)
}

/// Return leases that outlived their worker to the queue.
///
/// Without this a `SIGKILL` mid-job would leave the row `running` forever.
pub async fn reclaim_stale(pool: &PgPool, lease: Duration) -> sqlx::Result<u64> {
    let seconds = lease.as_secs().max(1) as f64;

    let result = sqlx::query(
        r#"
        UPDATE background_jobs
        SET status = 'queued', locked_by = NULL, locked_at = NULL,
            last_error = COALESCE(last_error, 'worker lease expired')
        WHERE status = 'running'
          AND locked_at IS NOT NULL
          AND locked_at < now() - ($1::double precision * interval '1 second')
        "#,
    )
    .bind(seconds)
    .execute(pool)
    .await?;

    if result.rows_affected() > 0 {
        tracing::warn!(
            count = result.rows_affected(),
            "reclaimed jobs whose worker lease expired"
        );
    }

    Ok(result.rows_affected())
}

/// Run jobs until the shutdown signal fires.
pub async fn run_worker(
    pool: PgPool,
    registry: Arc<JobRegistry>,
    instance_id: String,
    poll_interval: Duration,
    lease: Duration,
    retry_base: Duration,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> anyhow::Result<()> {
    tracing::info!(
        instance_id = %instance_id,
        kinds = ?registry.kinds().iter().map(|k| k.as_str()).collect::<Vec<_>>(),
        "job worker started"
    );

    let mut last_reclaim = std::time::Instant::now();

    loop {
        if *shutdown.borrow() {
            tracing::info!("job worker stopping");
            return Ok(());
        }

        // Reclaim periodically rather than every poll: it is a table-wide scan
        // over running rows and there is no benefit to running it hot.
        if last_reclaim.elapsed() > Duration::from_secs(60) {
            if let Err(error) = reclaim_stale(&pool, lease).await {
                tracing::error!(error = ?error, "reclaiming stale jobs failed");
            }
            last_reclaim = std::time::Instant::now();
        }

        let mut worked = false;

        // Drain the ready set before sleeping, so a burst is not rate-limited by
        // the poll interval.
        loop {
            match claim_next(&pool, &instance_id).await {
                Ok(Some(job)) => {
                    worked = true;
                    execute(&pool, &registry, &job, retry_base).await;
                }
                Ok(None) => break,
                Err(error) => {
                    tracing::error!(error = ?error, "claiming a job failed");
                    break;
                }
            }
        }

        if !worked {
            tokio::select! {
                _ = tokio::time::sleep(poll_interval) => {}
                _ = shutdown.changed() => {}
            }
        }
    }
}

/// Run one claimed job and record its outcome.
pub async fn execute(
    pool: &PgPool,
    registry: &JobRegistry,
    job: &ClaimedJob,
    retry_base: Duration,
) {
    let started = std::time::Instant::now();

    let outcome = match registry.get(job.kind) {
        Some(handler) => handler.run(job).await,
        None => Err(HandlerError::Permanent(format!(
            "no handler is registered for `{}`",
            job.kind
        ))),
    };

    match outcome {
        Ok(()) => {
            if let Err(error) = complete(pool, job.id).await {
                tracing::error!(error = ?error, job_id = %job.id, "marking a job complete failed");
            }
            tracing::debug!(
                job_id = %job.id,
                kind = %job.kind,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "job succeeded"
            );
        }
        Err(HandlerError::Permanent(reason)) => {
            let job = ClaimedJob {
                max_attempts: job.attempts,
                ..job.clone()
            };
            if let Err(error) = fail(pool, &job, &format!("permanent: {reason}"), retry_base).await
            {
                tracing::error!(error = ?error, job_id = %job.id, "recording a permanent job failure failed");
            }
            tracing::error!(job_id = %job.id, kind = %job.kind, reason = %reason, "job failed permanently");
        }
        Err(HandlerError::Transient(reason)) => match fail(pool, job, &reason, retry_base).await {
            Ok(true) => tracing::warn!(
                job_id = %job.id,
                kind = %job.kind,
                attempt = job.attempts,
                reason = %reason,
                "job failed; retry scheduled"
            ),
            Ok(false) => tracing::error!(
                job_id = %job.id,
                kind = %job.kind,
                attempts = job.attempts,
                reason = %reason,
                "job exhausted its attempts"
            ),
            Err(error) => {
                tracing::error!(error = ?error, job_id = %job.id, "recording a job failure failed")
            }
        },
    }
}

/// Count work still waiting. Exposed for operations, where a growing number is
/// the signal that a handler is failing faster than it recovers.
pub async fn queued_count(pool: &PgPool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM background_jobs WHERE status = 'queued'")
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_names_round_trip() {
        for kind in [
            JobKind::EmailSend,
            JobKind::SessionReap,
            JobKind::StrydeExpire,
            JobKind::VerificationRun,
        ] {
            assert_eq!(JobKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(JobKind::parse("nonsense"), None);
        assert_eq!(JobKind::EmailSend.as_str(), "email.send");
    }

    #[test]
    fn job_names_satisfy_the_schema_format() {
        // ^[a-z][a-z0-9_.]{2,49}$
        for kind in [
            JobKind::EmailSend,
            JobKind::SessionReap,
            JobKind::StrydeExpire,
            JobKind::VerificationRun,
        ] {
            let name = kind.as_str();
            assert!(name.starts_with(|c: char| c.is_ascii_lowercase()), "{name}");
            assert!(name.len() <= 50, "{name}");
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_'),
                "{name}"
            );
        }
    }

    #[test]
    fn a_draft_carries_serialised_payload_and_defaults() {
        let draft = JobDraft::new(JobKind::EmailSend, serde_json::json!({ "to": "a@b.com" }));

        assert_eq!(draft.kind, JobKind::EmailSend);
        assert_eq!(draft.max_attempts, 5);
        assert_eq!(draft.run_at, None);
        assert_eq!(draft.idempotency_key, None);
        assert_eq!(draft.payload["to"], "a@b.com");
    }

    #[test]
    fn an_idempotency_key_can_be_attached() {
        let draft =
            JobDraft::new(JobKind::EmailSend, serde_json::json!({})).idempotent("verify:user-1");

        assert_eq!(draft.idempotency_key.as_deref(), Some("verify:user-1"));
    }

    struct NoopHandler(JobKind);

    #[async_trait]
    impl JobHandler for NoopHandler {
        fn kind(&self) -> JobKind {
            self.0
        }

        async fn run(&self, _job: &ClaimedJob) -> Result<(), HandlerError> {
            Ok(())
        }
    }

    #[test]
    fn the_registry_resolves_by_kind() {
        let mut registry = JobRegistry::new();
        registry.register(Arc::new(NoopHandler(JobKind::SessionReap)));

        assert!(registry.get(JobKind::SessionReap).is_some());
        assert!(registry.get(JobKind::EmailSend).is_none());
        assert_eq!(registry.kinds(), vec![JobKind::SessionReap]);
    }

    #[test]
    fn registering_the_same_kind_twice_replaces_the_handler() {
        let mut registry = JobRegistry::new();
        registry.register(Arc::new(NoopHandler(JobKind::EmailSend)));
        registry.register(Arc::new(NoopHandler(JobKind::EmailSend)));

        assert_eq!(registry.kinds().len(), 1);
    }
}
