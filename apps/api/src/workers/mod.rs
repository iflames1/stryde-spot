//! Job handlers.
//!
//! `platform::jobs` is the generic queue; this module holds the handlers, because
//! a handler that sends an email or expires a Stryde is application code and the
//! queue must not know that domains exist.
//!
//! Each handler owns the failure classification for its own work, which is what
//! makes `Transient` and `Permanent` mean something specific rather than being a
//! guess at the queue level.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::modules::escrow::service::EscrowService;
use crate::modules::verification::VerificationEngine;
use crate::platform::email::{EmailError, EmailMessage, EmailSender};
use crate::platform::events::HandlerError;
use crate::platform::jobs::{ClaimedJob, JobHandler, JobKind, JobRegistry};

/// The payload of an `email.send` job.
///
/// The rendered message travels in the job rather than a reference to something
/// that would have to be re-read and re-rendered. That keeps delivery a pure
/// function of the job, so a retry cannot send a different message than the
/// first attempt, and a delivery failure is never caused by a later state
/// change.
#[derive(Debug, Serialize, Deserialize)]
pub struct EmailSendPayload {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: Option<String>,
}

/// Build the payload for an `email.send` job.
pub fn email_message(
    to: &str,
    subject: &str,
    text: impl Into<String>,
    html: Option<String>,
) -> EmailSendPayload {
    EmailSendPayload {
        to: to.to_string(),
        subject: subject.to_string(),
        text: text.into(),
        html,
    }
}

/// Enqueue an already-rendered email inside the caller's transaction.
///
/// The message travels in the job rather than a reference to something that
/// would have to be re-read and re-rendered, so a retry cannot send a different
/// message than the first attempt. Enqueueing inside the caller's transaction
/// means the email is only scheduled if the state change it announces commits.
pub async fn enqueue_email(
    conn: &mut crate::platform::db::Conn,
    message: &EmailMessage,
) -> sqlx::Result<()> {
    crate::platform::jobs::enqueue(
        conn,
        crate::platform::jobs::JobDraft::new(
            JobKind::EmailSend,
            email_message(
                &message.to,
                &message.subject,
                &message.text,
                message.html.clone(),
            ),
        ),
    )
    .await
    .map(|_| ())
}

/// Delivers an already-rendered email.
pub struct EmailSendHandler {
    sender: Arc<dyn EmailSender>,
}

impl EmailSendHandler {
    pub fn new(sender: Arc<dyn EmailSender>) -> Self {
        Self { sender }
    }
}

#[async_trait]
impl JobHandler for EmailSendHandler {
    fn kind(&self) -> JobKind {
        JobKind::EmailSend
    }

    async fn run(&self, job: &ClaimedJob) -> Result<(), HandlerError> {
        let payload: EmailSendPayload =
            serde_json::from_value(job.payload.clone()).map_err(|error| {
                // A payload this build cannot read will never become readable, so
                // retrying would only delay the inevitable and burn attempts.
                HandlerError::Permanent(format!("malformed email.send payload: {error}"))
            })?;

        let mut message = EmailMessage::new(&payload.to, &payload.subject, payload.text);
        if let Some(html) = payload.html {
            message = message.with_html(html);
        }

        match self.sender.send(message).await {
            Ok(()) => Ok(()),
            // A provider that refuses a message will refuse it again.
            Err(EmailError::Permanent(reason)) => Err(HandlerError::Permanent(reason)),
            Err(EmailError::Transient(reason)) => Err(HandlerError::Transient(reason)),
            Err(error @ EmailError::Unconfigured(_)) => {
                // Not the message's fault. Retrying is right: the fix is
                // operational, and the queued message should be delivered once
                // the transport is configured.
                tracing::error!(error = %error, "email transport is not configured");
                Err(HandlerError::Transient(error.to_string()))
            }
        }
    }
}

/// The payload of a `verification.run` job.
///
/// Carries the contributor because resolving it needs the submission row, and a
/// job that has to read a row it was told about is a job that can act on a
/// different row if the first one changed. The three identifiers are what the
/// engine needs and nothing else.
#[derive(Debug, Serialize, Deserialize)]
pub struct VerificationRunPayload {
    pub stryde_id: Uuid,
    pub submission_id: Uuid,
    pub contributor_user_id: Uuid,
}

/// Checks a submission's conditions against their providers.
pub struct VerificationRunHandler {
    engine: Arc<VerificationEngine>,
    /// Present only in the worker. A passing automatic Stryde pays instantly;
    /// the API process has no escrow service with a key and no way to settle.
    escrow: Option<Arc<EscrowService>>,
}

impl VerificationRunHandler {
    pub fn new(engine: Arc<VerificationEngine>, escrow: Option<Arc<EscrowService>>) -> Self {
        Self { engine, escrow }
    }
}

#[async_trait]
impl JobHandler for VerificationRunHandler {
    fn kind(&self) -> JobKind {
        JobKind::VerificationRun
    }

    async fn run(&self, job: &ClaimedJob) -> Result<(), HandlerError> {
        let payload: VerificationRunPayload =
            serde_json::from_value(job.payload.clone()).map_err(|error| {
                HandlerError::Permanent(format!("malformed verification.run payload: {error}"))
            })?;

        let mut tx = self
            .engine
            .begin()
            .await
            .map_err(|error| HandlerError::Transient(error.to_string()))?;

        match self
            .engine
            .evaluate(
                &mut tx,
                payload.stryde_id,
                payload.submission_id,
                payload.contributor_user_id,
            )
            .await
        {
            Ok(evaluation) => {
                if evaluation.status == crate::domain::SubmissionVerification::RequirementsMet
                    && self.escrow.is_some()
                {
                    let automatic: bool = sqlx::query_scalar(
                        "SELECT review_mode = 'automatic' FROM strydes WHERE id = $1",
                    )
                    .bind(payload.stryde_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|error| HandlerError::Transient(error.to_string()))?;

                    if automatic {
                        crate::platform::jobs::enqueue_or_requeue(
                            &mut tx,
                            crate::platform::jobs::JobDraft::new(
                                JobKind::EscrowPayout,
                                EscrowPayoutPayload {
                                    submission_id: payload.submission_id,
                                },
                            )
                            .idempotent(format!("escrow-payout:{}", payload.submission_id)),
                        )
                        .await
                        .map_err(|error| HandlerError::Transient(error.to_string()))?;
                    }
                }

                tx.commit()
                    .await
                    .map_err(|error| HandlerError::Transient(error.to_string()))?;

                tracing::info!(
                    %payload.submission_id,
                    status = %evaluation.status,
                    conditions = evaluation.runs.len(),
                    "verified a submission"
                );

                // A condition still waiting on a provider is not a failure of the
                // job: the queue would burn its attempts retrying, and the retry
                // sweep owns that cadence instead.
                Ok(())
            }
            Err(error) => {
                let _ = tx.rollback().await;

                if error.code() == crate::error::codes::SUBMISSION_CLOSED {
                    tracing::debug!(
                        %payload.submission_id,
                        "skipped verification for a submission that is no longer open"
                    );
                    return Ok(());
                }

                // Verification is a sequence of outbound calls, so the failure is
                // usually a provider that is briefly unavailable. A retry is right,
                // and the submission stays `pending` until it succeeds or the
                // sweep gives up and routes it to a person.
                Err(HandlerError::Transient(error.to_string()))
            }
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EscrowPayoutPayload {
    pub submission_id: Uuid,
}

/// Performs an automatic payout independently from verification, so a payout
/// failure can be retried without re-running checks on a decided submission.
pub struct EscrowPayoutHandler {
    escrow: Arc<EscrowService>,
}

impl EscrowPayoutHandler {
    pub fn new(escrow: Arc<EscrowService>) -> Self {
        Self { escrow }
    }
}

#[async_trait]
impl JobHandler for EscrowPayoutHandler {
    fn kind(&self) -> JobKind {
        JobKind::EscrowPayout
    }

    async fn run(&self, job: &ClaimedJob) -> Result<(), HandlerError> {
        let payload: EscrowPayoutPayload =
            serde_json::from_value(job.payload.clone()).map_err(|error| {
                HandlerError::Permanent(format!("malformed escrow.payout payload: {error}"))
            })?;

        match self.escrow.autopay(payload.submission_id).await {
            Ok(_) => Ok(()),
            Err(error) if error.status().is_client_error() => {
                tracing::warn!(
                    submission_id = %payload.submission_id,
                    %error,
                    "automatic payout was refused"
                );
                Err(HandlerError::Permanent(error.to_string()))
            }
            Err(error) => Err(HandlerError::Transient(error.to_string())),
        }
    }
}

/// Assemble the registry.
pub fn build_registry(
    email: Arc<dyn EmailSender>,
    engine: Arc<VerificationEngine>,
    escrow: Option<Arc<EscrowService>>,
) -> JobRegistry {
    let mut registry = JobRegistry::new();
    registry.register(Arc::new(EmailSendHandler::new(email)));
    registry.register(Arc::new(VerificationRunHandler::new(
        engine,
        escrow.clone(),
    )));
    if let Some(escrow) = escrow {
        registry.register(Arc::new(EscrowPayoutHandler::new(escrow)));
    }
    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An engine with no live database or cache behind it.
    ///
    /// Both handles connect lazily, so this constructs without either. The tests
    /// that use it are about registration and payload handling, not about reaching
    /// a provider.
    fn inert_engine() -> Arc<VerificationEngine> {
        let db = sqlx::PgPool::connect_lazy("postgres://unused").expect("a lazy pool");
        let cache = crate::platform::cache::Cache::connect("redis://unused").expect("a lazy cache");

        crate::http::bootstrap::verification_engine(
            &crate::config::Config::for_tests(),
            db,
            cache,
            Arc::new(crate::platform::clock::SystemClock),
        )
    }
    use parking_lot::Mutex;
    use uuid::Uuid;

    /// Records what it was asked to send, and can be told how to behave.
    struct SpySender {
        sent: Mutex<Vec<EmailMessage>>,
        behaviour: Behaviour,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Behaviour {
        Succeed,
        Transient,
        Permanent,
    }

    impl SpySender {
        fn new(behaviour: Behaviour) -> Self {
            Self {
                sent: Mutex::new(Vec::new()),
                behaviour,
            }
        }
    }

    #[async_trait]
    impl EmailSender for SpySender {
        fn name(&self) -> &'static str {
            "spy"
        }

        async fn send(&self, message: EmailMessage) -> Result<(), EmailError> {
            self.sent.lock().push(message);
            match self.behaviour {
                Behaviour::Succeed => Ok(()),
                Behaviour::Transient => Err(EmailError::Transient("later".into())),
                Behaviour::Permanent => Err(EmailError::Permanent("refused".into())),
            }
        }
    }

    fn a_job(payload: serde_json::Value) -> ClaimedJob {
        ClaimedJob {
            id: Uuid::now_v7(),
            kind: JobKind::EmailSend,
            payload,
            attempts: 1,
            max_attempts: 5,
        }
    }

    fn payload() -> serde_json::Value {
        serde_json::to_value(email_message(
            "alice@example.com",
            "Confirm your email",
            "Click the link.",
            Some("<p>Click the link.</p>".to_string()),
        ))
        .expect("serialisable")
    }

    #[tokio::test]
    async fn the_handler_delivers_the_message_the_job_carries() {
        let sender = Arc::new(SpySender::new(Behaviour::Succeed));
        let handler = EmailSendHandler::new(sender.clone());

        handler
            .run(&a_job(payload()))
            .await
            .expect("should succeed");

        let sent = sender.sent.lock();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, "alice@example.com");
        assert_eq!(sent[0].subject, "Confirm your email");
        assert_eq!(sent[0].html.as_deref(), Some("<p>Click the link.</p>"));
    }

    #[tokio::test]
    async fn a_malformed_payload_fails_permanently_rather_than_retrying() {
        let handler = EmailSendHandler::new(Arc::new(SpySender::new(Behaviour::Succeed)));

        let outcome = handler
            .run(&a_job(serde_json::json!({ "nonsense": true })))
            .await;

        assert!(matches!(outcome, Err(HandlerError::Permanent(_))));
    }

    #[tokio::test]
    async fn a_transport_failure_is_retried() {
        let handler = EmailSendHandler::new(Arc::new(SpySender::new(Behaviour::Transient)));

        let outcome = handler.run(&a_job(payload())).await;

        assert!(matches!(outcome, Err(HandlerError::Transient(_))));
    }

    #[tokio::test]
    async fn a_rejected_message_is_not_retried() {
        let handler = EmailSendHandler::new(Arc::new(SpySender::new(Behaviour::Permanent)));

        let outcome = handler.run(&a_job(payload())).await;

        assert!(matches!(outcome, Err(HandlerError::Permanent(_))));
    }

    /// Async because building the pool needs a Tokio context, even lazily.
    #[tokio::test]
    async fn the_registry_registers_exactly_the_handlers_that_exist() {
        let registry = build_registry(
            Arc::new(SpySender::new(Behaviour::Succeed)),
            inert_engine(),
            None,
        );

        // Sorted, so this asserts the set rather than the registration order.
        let mut kinds = registry.kinds();
        kinds.sort_by_key(|kind| kind.as_str());

        assert_eq!(kinds, vec![JobKind::EmailSend, JobKind::VerificationRun]);

        // The remaining kinds are declared but not yet handled. Asserted rather
        // than ignored, so adding a handler is a deliberate change and nothing
        // enqueues a kind that would be retired on arrival.
        let unregistered: Vec<&str> = [JobKind::SessionReap, JobKind::StrydeExpire]
            .iter()
            .filter(|kind| registry.get(**kind).is_none())
            .map(|kind| kind.as_str())
            .collect();

        assert_eq!(unregistered, vec!["session.reap", "stryde.expire"]);
    }
}
