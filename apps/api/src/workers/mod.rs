//! Job handlers.
//!
//! `platform::jobs` is the generic queue; this module holds the handlers, because
//! a handler that sends an email or expires a Stryde is application code and the
//! queue must not know that domains exist.
//!
//! Phase 1 registers the one handler whose dependencies exist: email delivery.
//! The session reaper and the deadline sweeper arrive with the modules that own
//! those tables, and nothing enqueues them before then — which matters, because
//! a queued job of an unregistered kind would be retired rather than run.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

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

/// Assemble the registry.
pub fn build_registry(email: Arc<dyn EmailSender>) -> JobRegistry {
    let mut registry = JobRegistry::new();
    registry.register(Arc::new(EmailSendHandler::new(email)));
    registry
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn the_registry_registers_exactly_the_handlers_that_exist() {
        let registry = build_registry(Arc::new(SpySender::new(Behaviour::Succeed)));

        assert_eq!(registry.kinds(), vec![JobKind::EmailSend]);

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
