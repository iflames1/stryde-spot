//! Domain events: the transactional outbox.
//!
//! An event is written in the same transaction as the state change that caused
//! it. That single decision removes the dual-write problem entirely — an event
//! exists if and only if the change committed — and it is what makes the audit
//! trail trustworthy once autonomous decisions are in the picture.
//!
//! Delivery is at-least-once: rows are marked published only *after* every
//! handler has seen them, so a crash mid-dispatch replays. Handlers are therefore
//! idempotent and keyed on the event id.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::platform::ids;

/// Every event the platform publishes.
///
/// An enum rather than a string at the call site: a typo becomes a compile
/// error, and the full set of things the system can announce is one list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventType {
    UserCreated,
    UserUpdated,
    UserSuspended,
    EmailVerified,
    PasswordChanged,
    SessionCreated,
    SessionRevoked,
    SessionReuseDetected,
    WalletLinked,
    WalletUnlinked,
    IdentityLinked,
    IdentityUnlinked,
    OrganizationCreated,
    OrganizationUpdated,
    OrganizationMemberAdded,
    OrganizationMemberRemoved,
    OrganizationMemberRoleChanged,
    ProjectCreated,
    ProjectUpdated,
    ProjectArchived,
    StrydeCreated,
    StrydePublished,
    StrydeStatusChanged,
    StrydeCancelled,
    StrydeExpired,
    StrydeRequirementAdded,
    StrydeUpdated,
    ApplicationCreated,
    ApplicationAccepted,
    AssignmentStarted,
    SubmissionCreated,
    ReviewCompleted,
    EscrowFunded,
    EscrowAssigned,
    EscrowEvidenceSubmitted,
    EscrowSettled,
    EscrowRefunded,
}

impl EventType {
    /// The wire name. `snake_case`, past tense, `<aggregate>.<fact>`.
    pub fn as_str(self) -> &'static str {
        match self {
            EventType::UserCreated => "user.created",
            EventType::UserUpdated => "user.updated",
            EventType::UserSuspended => "user.suspended",
            EventType::EmailVerified => "email.verified",
            EventType::PasswordChanged => "user.password.changed",
            EventType::SessionCreated => "session.created",
            EventType::SessionRevoked => "session.revoked",
            EventType::SessionReuseDetected => "session.reuse_detected",
            EventType::WalletLinked => "wallet.linked",
            EventType::WalletUnlinked => "wallet.unlinked",
            EventType::IdentityLinked => "identity.linked",
            EventType::IdentityUnlinked => "identity.unlinked",
            EventType::OrganizationCreated => "organization.created",
            EventType::OrganizationUpdated => "organization.updated",
            EventType::OrganizationMemberAdded => "organization.member.added",
            EventType::OrganizationMemberRemoved => "organization.member.removed",
            EventType::OrganizationMemberRoleChanged => "organization.member.role_changed",
            EventType::ProjectCreated => "project.created",
            EventType::ProjectUpdated => "project.updated",
            EventType::ProjectArchived => "project.archived",
            EventType::StrydeCreated => "stryde.created",
            EventType::StrydePublished => "stryde.published",
            EventType::StrydeStatusChanged => "stryde.status.changed",
            EventType::StrydeCancelled => "stryde.cancelled",
            EventType::StrydeExpired => "stryde.expired",
            EventType::StrydeRequirementAdded => "stryde.requirement.added",
            EventType::StrydeUpdated => "stryde.updated",
            EventType::ApplicationCreated => "application.created",
            EventType::ApplicationAccepted => "application.accepted",
            EventType::AssignmentStarted => "assignment.started",
            EventType::SubmissionCreated => "submission.created",
            EventType::ReviewCompleted => "review.completed",
            EventType::EscrowFunded => "escrow.funded",
            EventType::EscrowAssigned => "escrow.assigned",
            EventType::EscrowEvidenceSubmitted => "escrow.evidence.submitted",
            EventType::EscrowSettled => "escrow.settled",
            EventType::EscrowRefunded => "escrow.refunded",
        }
    }
}

impl std::fmt::Display for EventType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What an event is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggregateType {
    User,
    Identity,
    Wallet,
    Session,
    Organization,
    Project,
    Stryde,
    Requirement,
}

impl AggregateType {
    pub fn as_str(self) -> &'static str {
        match self {
            AggregateType::User => "user",
            AggregateType::Identity => "identity",
            AggregateType::Wallet => "wallet",
            AggregateType::Session => "session",
            AggregateType::Organization => "organization",
            AggregateType::Project => "project",
            AggregateType::Stryde => "stryde",
            AggregateType::Requirement => "requirement",
        }
    }
}

/// Who caused the event.
///
/// `System` exists so scheduled transitions are attributable rather than
/// anonymous — "the deadline passed" must not look like nobody did anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActorType {
    User,
    Agent,
    System,
}

impl ActorType {
    pub fn as_str(self) -> &'static str {
        match self {
            ActorType::User => "user",
            ActorType::Agent => "agent",
            ActorType::System => "system",
        }
    }
}

/// An actor reference, as stored on an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActorRef {
    pub actor_type: ActorType,
    pub actor_id: Option<Uuid>,
}

impl ActorRef {
    pub fn user(id: Uuid) -> Self {
        Self {
            actor_type: ActorType::User,
            actor_id: Some(id),
        }
    }

    pub fn agent(id: Uuid) -> Self {
        Self {
            actor_type: ActorType::Agent,
            actor_id: Some(id),
        }
    }

    pub fn system() -> Self {
        Self {
            actor_type: ActorType::System,
            actor_id: None,
        }
    }
}

/// An event that has not been written yet.
#[derive(Debug, Clone)]
pub struct DomainEventDraft {
    pub event_type: EventType,
    pub aggregate_type: AggregateType,
    pub aggregate_id: Uuid,
    pub actor: ActorRef,
    /// Typed at the construction site via `new`, stored as JSON.
    pub payload: Value,
}

impl DomainEventDraft {
    pub fn new(
        event_type: EventType,
        aggregate_type: AggregateType,
        aggregate_id: Uuid,
        actor: ActorRef,
        payload: impl Serialize,
    ) -> Self {
        Self {
            event_type,
            aggregate_type,
            aggregate_id,
            actor,
            payload: serde_json::to_value(payload).unwrap_or(Value::Null),
        }
    }

    pub fn with_no_payload(
        event_type: EventType,
        aggregate_type: AggregateType,
        aggregate_id: Uuid,
        actor: ActorRef,
    ) -> Self {
        Self::new(
            event_type,
            aggregate_type,
            aggregate_id,
            actor,
            serde_json::json!({}),
        )
    }
}

/// A persisted event, as handed to a handler.
#[derive(Debug, Clone)]
pub struct DomainEvent {
    pub id: Uuid,
    pub event_type: String,
    pub aggregate_type: String,
    pub aggregate_id: Uuid,
    pub actor_type: ActorType,
    pub actor_id: Option<Uuid>,
    pub payload: Value,
    pub version: i16,
    pub occurred_at: DateTime<Utc>,
    pub attempts: i32,
}

/// Write an event as part of an existing transaction.
///
/// Taking a connection rather than a pool is the whole point: the caller must
/// already be in the transaction that performs the state change.
pub async fn append(conn: &mut PgConnection, draft: DomainEventDraft) -> AppResult<Uuid> {
    let id = ids::new_id();

    sqlx::query(
        r#"
        INSERT INTO domain_events
            (id, event_type, aggregate_type, aggregate_id, actor_type, actor_id, payload)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#,
    )
    .bind(id)
    .bind(draft.event_type.as_str())
    .bind(draft.aggregate_type.as_str())
    .bind(draft.aggregate_id)
    .bind(draft.actor.actor_type.as_str())
    .bind(draft.actor.actor_id)
    .bind(sqlx::types::Json(draft.payload))
    .execute(conn)
    .await?;

    Ok(id)
}

/// What a handler can tell the dispatcher.
#[derive(Debug, thiserror::Error)]
pub enum HandlerError {
    /// The work can succeed later. Requeued with backoff.
    #[error("transient: {0}")]
    Transient(String),
    /// The work will never succeed for this event. Recorded and skipped, so one
    /// broken consumer cannot block an aggregate forever.
    #[error("permanent: {0}")]
    Permanent(String),
}

/// A consumer of domain events.
#[async_trait]
pub trait EventHandler: Send + Sync {
    fn name(&self) -> &'static str;

    fn handles(&self, event_type: &str) -> bool;

    async fn handle(&self, event: &DomainEvent) -> Result<(), HandlerError>;
}

/// Fans an event out to the handlers that want it.
pub struct EventBus {
    handlers: Vec<Arc<dyn EventHandler>>,
}

impl EventBus {
    pub fn new(handlers: Vec<Arc<dyn EventHandler>>) -> Self {
        Self { handlers }
    }

    pub fn empty() -> Self {
        Self {
            handlers: Vec::new(),
        }
    }

    pub fn handler_names(&self) -> Vec<&'static str> {
        self.handlers.iter().map(|h| h.name()).collect()
    }

    /// Deliver to every interested handler.
    ///
    /// A transient failure from any handler makes the whole event retryable, so
    /// a later handler is not skipped on the attempt where an earlier one
    /// recovers. Permanent failures are logged and do not hold the event back.
    pub async fn dispatch(&self, event: &DomainEvent) -> Result<(), HandlerError> {
        let mut transient: Option<HandlerError> = None;

        for handler in self
            .handlers
            .iter()
            .filter(|h| h.handles(&event.event_type))
        {
            match handler.handle(event).await {
                Ok(()) => {}
                Err(HandlerError::Permanent(reason)) => {
                    tracing::error!(
                        handler = handler.name(),
                        event_type = %event.event_type,
                        event_id = %event.id,
                        reason = %reason,
                        "event handler failed permanently"
                    );
                }
                Err(error @ HandlerError::Transient(_)) => {
                    tracing::warn!(
                        handler = handler.name(),
                        event_type = %event.event_type,
                        event_id = %event.id,
                        error = %error,
                        "event handler failed; the event will be retried"
                    );
                    transient = transient.or(Some(error));
                }
            }
        }

        match transient {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

/// How many times an event is retried before it is set aside.
const MAX_ATTEMPTS: i32 = 5;
/// Backoff step between attempts.
const RETRY_BACKOFF: Duration = Duration::from_secs(10);
/// Rows fetched per poll.
const BATCH_SIZE: i64 = 50;

/// Drain the outbox until the shutdown signal fires.
///
/// Selection uses `FOR UPDATE SKIP LOCKED`, so several workers can run without
/// coordinating and without one worker's slow handler blocking another's.
pub async fn run_worker(
    pool: PgPool,
    bus: Arc<EventBus>,
    poll_interval: Duration,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> anyhow::Result<()> {
    tracing::info!(
        handlers = ?bus.handler_names(),
        "outbox worker started"
    );

    loop {
        if *shutdown.borrow() {
            tracing::info!("outbox worker stopping");
            return Ok(());
        }

        match drain_once(&pool, &bus).await {
            Ok(0) => {}
            Ok(count) => {
                tracing::debug!(count, "dispatched domain events");
            }
            Err(error) => {
                tracing::error!(error = ?error, "outbox poll failed");
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(poll_interval) => {}
            _ = shutdown.changed() => {}
        }
    }
}

/// One poll. Returns how many events were handled.
pub async fn drain_once(pool: &PgPool, bus: &EventBus) -> AppResult<usize> {
    let mut tx = pool.begin().await?;

    // Backoff is computed from the columns that already exist rather than from a
    // dedicated `next_attempt_at`: an event with `n` failed attempts becomes
    // eligible again `n * RETRY_BACKOFF` after it occurred.
    let rows = sqlx::query(
        r#"
        SELECT id, event_type, aggregate_type, aggregate_id, actor_type, actor_id,
               payload, version, occurred_at, attempts
        FROM domain_events
        WHERE published_at IS NULL
          AND occurred_at + (attempts * $1::double precision * interval '1 second') <= now()
        ORDER BY occurred_at
        LIMIT $2
        FOR UPDATE SKIP LOCKED
        "#,
    )
    .bind(RETRY_BACKOFF.as_secs_f64())
    .bind(BATCH_SIZE)
    .fetch_all(&mut *tx)
    .await?;

    if rows.is_empty() {
        return Ok(0);
    }

    let mut handled = 0usize;

    for row in rows {
        let event = DomainEvent {
            id: row.get("id"),
            event_type: row.get("event_type"),
            aggregate_type: row.get("aggregate_type"),
            aggregate_id: row.get("aggregate_id"),
            actor_type: match row.get::<String, _>("actor_type").as_str() {
                "user" => ActorType::User,
                "agent" => ActorType::Agent,
                _ => ActorType::System,
            },
            actor_id: row.get("actor_id"),
            payload: row.get("payload"),
            version: row.get("version"),
            occurred_at: row.get("occurred_at"),
            attempts: row.get("attempts"),
        };

        match bus.dispatch(&event).await {
            Ok(()) => {
                sqlx::query("UPDATE domain_events SET published_at = now() WHERE id = $1")
                    .bind(event.id)
                    .execute(&mut *tx)
                    .await?;
                handled += 1;
            }
            Err(error) => {
                let attempts = event.attempts + 1;
                let final_attempt = attempts >= MAX_ATTEMPTS;

                if final_attempt {
                    // Set aside rather than retried forever. `last_error` keeps
                    // the reason, and the row stays visible to operators.
                    sqlx::query(
                        "UPDATE domain_events SET published_at = now(), attempts = $2, last_error = $3 WHERE id = $1",
                    )
                    .bind(event.id)
                    .bind(attempts)
                    .bind(format!("abandoned after {attempts} attempts: {error}"))
                    .execute(&mut *tx)
                    .await?;

                    tracing::error!(
                        event_id = %event.id,
                        event_type = %event.event_type,
                        attempts,
                        "event abandoned after repeated handler failures"
                    );
                } else {
                    sqlx::query(
                        "UPDATE domain_events SET attempts = $2, last_error = $3 WHERE id = $1",
                    )
                    .bind(event.id)
                    .bind(attempts)
                    .bind(error.to_string())
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
    }

    tx.commit().await?;
    Ok(handled)
}

/// Count events that have never been dispatched. Exposed for the readiness and
/// operations surface: a number that only grows is the signal that a consumer is
/// stuck.
pub async fn unpublished_count(pool: &PgPool) -> AppResult<i64> {
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM domain_events WHERE published_at IS NULL",
    )
    .fetch_one(pool)
    .await
    .map_err(AppError::from)?;

    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_names_follow_the_aggregate_dot_fact_convention() {
        for event_type in [
            EventType::UserCreated,
            EventType::WalletLinked,
            EventType::OrganizationMemberRoleChanged,
            EventType::StrydeStatusChanged,
        ] {
            let name = event_type.as_str();
            assert!(name.contains('.'), "{name} must be aggregate.fact");
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c == '.' || c == '_'),
                "{name} must be snake_case"
            );
        }

        assert_eq!(EventType::WalletLinked.as_str(), "wallet.linked");
        assert_eq!(
            EventType::SessionReuseDetected.as_str(),
            "session.reuse_detected"
        );
    }

    /// The names must satisfy the database's own CHECK constraint, so a new
    /// event type cannot be added without a name the schema accepts.
    #[test]
    fn event_names_satisfy_the_schema_format() {
        let pattern = |value: &str| {
            // ^[a-z][a-z0-9_]*\.[a-z][a-z0-9_.]*$
            let Some((head, tail)) = value.split_once('.') else {
                return false;
            };
            let head_ok = head.starts_with(|c: char| c.is_ascii_lowercase())
                && head
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            let tail_ok = tail.starts_with(|c: char| c.is_ascii_lowercase())
                && tail
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
            head_ok && tail_ok
        };

        for event_type in [
            EventType::UserCreated,
            EventType::PasswordChanged,
            EventType::IdentityUnlinked,
            EventType::StrydeRequirementAdded,
        ] {
            assert!(
                pattern(event_type.as_str()),
                "{} is rejected by the domain_events CHECK constraint",
                event_type.as_str()
            );
        }
    }

    #[test]
    fn actor_references_carry_their_kind() {
        let id = ids::new_id();
        assert_eq!(ActorRef::user(id).actor_type, ActorType::User);
        assert_eq!(ActorRef::agent(id).actor_type, ActorType::Agent);
        assert_eq!(ActorRef::system().actor_type, ActorType::System);
        assert_eq!(ActorRef::system().actor_id, None, "system is unattributed");
    }

    #[test]
    fn a_payload_is_serialised_at_construction() {
        let draft = DomainEventDraft::new(
            EventType::WalletLinked,
            AggregateType::Wallet,
            ids::new_id(),
            ActorRef::system(),
            serde_json::json!({ "chain_id": 968 }),
        );

        assert_eq!(draft.payload["chain_id"], 968);
    }

    struct Recorder {
        seen: parking_lot::Mutex<Vec<String>>,
        behaviour: HandlerBehaviour,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum HandlerBehaviour {
        Succeed,
        Transient,
        Permanent,
        Ignore,
    }

    #[async_trait]
    impl EventHandler for Recorder {
        fn name(&self) -> &'static str {
            "recorder"
        }

        fn handles(&self, event_type: &str) -> bool {
            self.behaviour != HandlerBehaviour::Ignore && event_type == "user.created"
        }

        async fn handle(&self, event: &DomainEvent) -> Result<(), HandlerError> {
            self.seen.lock().push(event.id.to_string());
            match self.behaviour {
                HandlerBehaviour::Succeed | HandlerBehaviour::Ignore => Ok(()),
                HandlerBehaviour::Transient => Err(HandlerError::Transient("later".into())),
                HandlerBehaviour::Permanent => Err(HandlerError::Permanent("never".into())),
            }
        }
    }

    fn an_event() -> DomainEvent {
        DomainEvent {
            id: ids::new_id(),
            event_type: "user.created".to_string(),
            aggregate_type: "user".to_string(),
            aggregate_id: ids::new_id(),
            actor_type: ActorType::System,
            actor_id: None,
            payload: serde_json::json!({}),
            version: 1,
            occurred_at: Utc::now(),
            attempts: 0,
        }
    }

    #[tokio::test]
    async fn a_bus_with_no_handlers_is_harmless() {
        let bus = EventBus::empty();
        assert!(bus.dispatch(&an_event()).await.is_ok());
    }

    #[tokio::test]
    async fn only_interested_handlers_are_called() {
        let recorder = Arc::new(Recorder {
            seen: parking_lot::Mutex::new(Vec::new()),
            behaviour: HandlerBehaviour::Ignore,
        });
        let bus = EventBus::new(vec![recorder.clone()]);

        bus.dispatch(&an_event()).await.expect("dispatch");
        assert!(recorder.seen.lock().is_empty());
    }

    #[tokio::test]
    async fn an_interested_handler_receives_the_event() {
        let recorder = Arc::new(Recorder {
            seen: parking_lot::Mutex::new(Vec::new()),
            behaviour: HandlerBehaviour::Succeed,
        });
        let bus = EventBus::new(vec![recorder.clone()]);
        let event = an_event();

        bus.dispatch(&event).await.expect("dispatch");
        assert_eq!(recorder.seen.lock().as_slice(), [event.id.to_string()]);
    }

    #[tokio::test]
    async fn a_transient_failure_makes_the_event_retryable() {
        let recorder = Arc::new(Recorder {
            seen: parking_lot::Mutex::new(Vec::new()),
            behaviour: HandlerBehaviour::Transient,
        });
        let bus = EventBus::new(vec![recorder.clone()]);

        let result = bus.dispatch(&an_event()).await;
        assert!(matches!(result, Err(HandlerError::Transient(_))));
    }

    #[tokio::test]
    async fn a_permanent_failure_does_not_hold_back_the_event() {
        let recorder = Arc::new(Recorder {
            seen: parking_lot::Mutex::new(Vec::new()),
            behaviour: HandlerBehaviour::Permanent,
        });
        let bus = EventBus::new(vec![recorder.clone()]);

        assert!(
            bus.dispatch(&an_event()).await.is_ok(),
            "one permanently broken consumer must not block the queue"
        );
        assert_eq!(recorder.seen.lock().len(), 1);
    }
}
