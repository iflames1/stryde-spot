//! Outbound email, behind a trait.
//!
//! Phase 1 ships exactly one working sender: the log sender, which writes the
//! message instead of delivering it. That is deliberate — no transactional email
//! provider has been selected yet, and silently dropping verification mail in
//! production would be worse than refusing to start. Selecting a provider is a
//! pre-deploy task recorded in `docs/README.md`; implementing `EmailSender` for
//! it is the whole of that task.

use std::fmt;

use async_trait::async_trait;

use crate::config::{Config, EmailConfig, EmailProvider};

/// A message to deliver.
#[derive(Debug, Clone)]
pub struct EmailMessage {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: Option<String>,
}

impl EmailMessage {
    pub fn new(to: impl Into<String>, subject: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            to: to.into(),
            subject: subject.into(),
            text: text.into(),
            html: None,
        }
    }

    pub fn with_html(mut self, html: impl Into<String>) -> Self {
        self.html = Some(html.into());
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EmailError {
    /// The provider refused or was unreachable. Worth retrying.
    #[error("email transport failed: {0}")]
    Transient(String),
    /// The message will never be deliverable — a malformed address, a rejected
    /// template. Retrying wastes the queue's time.
    #[error("email was rejected: {0}")]
    Permanent(String),
    /// No transport is configured. An operator problem, not a message problem.
    #[error("no email transport is configured: {0}")]
    Unconfigured(String),
}

#[async_trait]
pub trait EmailSender: Send + Sync + 'static {
    /// A name for logs and for the startup banner.
    fn name(&self) -> &'static str;

    async fn send(&self, message: EmailMessage) -> Result<(), EmailError>;

    /// Prove the transport is usable, at boot rather than at the first signup.
    async fn health(&self) -> Result<(), EmailError> {
        Ok(())
    }
}

/// Writes messages to the log. Local development only — the configuration layer
/// refuses to start with this sender in production.
pub struct LogEmailSender {
    from: String,
}

impl LogEmailSender {
    pub fn new(from: impl Into<String>) -> Self {
        Self { from: from.into() }
    }
}

#[async_trait]
impl EmailSender for LogEmailSender {
    fn name(&self) -> &'static str {
        "log"
    }

    async fn send(&self, message: EmailMessage) -> Result<(), EmailError> {
        tracing::info!(
            from = %self.from,
            to = %message.to,
            subject = %message.subject,
            body = %message.text,
            "email not sent: the log sender is active"
        );
        Ok(())
    }
}

/// Build the sender the deployment asked for.
///
/// Fails at boot for a provider that has no implementation, so a misconfigured
/// deployment stops immediately instead of discovering the problem when the
/// first user tries to verify an address.
pub fn build_sender(config: &Config) -> anyhow::Result<std::sync::Arc<dyn EmailSender>> {
    match config.email.provider {
        EmailProvider::Log => Ok(std::sync::Arc::new(LogEmailSender::new(
            config.email.from.clone(),
        ))),
        EmailProvider::Smtp => Err(anyhow::anyhow!(
            "EMAIL_PROVIDER=smtp is selected but no SMTP transport is implemented. \
             Add an `EmailSender` implementation in apps/api/src/platform/email.rs and wire it \
             into `build_sender`, or use EMAIL_PROVIDER=log for local development."
        )),
    }
}

/// Kept for callers that only need the configured sender's name.
impl fmt::Display for EmailConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} from {}", self.provider, self.from)
    }
}

/// The messages Phase 1 sends.
///
/// Templates are functions rather than files: there are three of them, they are
/// short, and keeping them in code means a missing template is a compile error
/// instead of a runtime surprise.
pub mod templates {
    use super::EmailMessage;

    pub fn email_verification(to: &str, display_name: &str, link: &str) -> EmailMessage {
        EmailMessage::new(
            to,
            "Confirm your StrydeSpot email",
            format!(
                "Hi {display_name},\n\n\
                 Confirm this address to finish setting up your StrydeSpot account:\n\n\
                 {link}\n\n\
                 The link expires in 24 hours and can only be used once.\n\n\
                 If you did not create a StrydeSpot account, you can ignore this email.\n"
            ),
        )
        .with_html(format!(
            "<p>Hi {display_name},</p>\
             <p>Confirm this address to finish setting up your StrydeSpot account:</p>\
             <p><a href=\"{link}\">Confirm my email</a></p>\
             <p>The link expires in 24 hours and can only be used once.</p>\
             <p>If you did not create a StrydeSpot account, you can ignore this email.</p>"
        ))
    }

    pub fn password_reset(to: &str, display_name: &str, link: &str) -> EmailMessage {
        EmailMessage::new(
            to,
            "Reset your StrydeSpot password",
            format!(
                "Hi {display_name},\n\n\
                 Someone asked to reset the password for this StrydeSpot account.\n\n\
                 {link}\n\n\
                 The link expires in 1 hour and can only be used once. Resetting your password \
                 signs you out of every device.\n\n\
                 If this was not you, no action is needed and your password is unchanged.\n"
            ),
        )
        .with_html(format!(
            "<p>Hi {display_name},</p>\
             <p>Someone asked to reset the password for this StrydeSpot account.</p>\
             <p><a href=\"{link}\">Choose a new password</a></p>\
             <p>The link expires in 1 hour and can only be used once. Resetting your password \
             signs you out of every device.</p>\
             <p>If this was not you, no action is needed and your password is unchanged.</p>"
        ))
    }

    pub fn email_changed(to: &str, display_name: &str, link: &str) -> EmailMessage {
        EmailMessage::new(
            to,
            "Confirm your new StrydeSpot email",
            format!(
                "Hi {display_name},\n\n\
                 Confirm this address to make it the email on your StrydeSpot account:\n\n\
                 {link}\n\n\
                 Until you confirm it, your current email stays in place.\n"
            ),
        )
    }

    /// Sent when a rotated refresh token is replayed, which means the token was
    /// copied. The recipient needs to know, because the response was to sign
    /// every device out.
    pub fn session_reuse_detected(to: &str, display_name: &str) -> EmailMessage {
        EmailMessage::new(
            to,
            "StrydeSpot security alert: you were signed out",
            format!(
                "Hi {display_name},\n\n\
                 We detected a StrydeSpot sign-in token being reused, which usually means it was \
                 copied. As a precaution we signed your account out of every device.\n\n\
                 Sign in again with your usual method. If you have not used this account recently, \
                 change your password and review your linked wallets and sign-ins.\n"
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::EnvSource;
    use crate::config::{Config, Environment};

    fn config_with(provider: &str, environment: &str) -> Config {
        Config::from_source(EnvSource::from_pairs([
            (
                "DATABASE_URL",
                "postgres://stryde:stryde@localhost:5432/stryde_spot",
            ),
            ("REDIS_URL", "redis://localhost:6379"),
            (
                "JWT_SECRET",
                "a-test-secret-that-is-comfortably-longer-than-thirty-two-bytes",
            ),
            ("EMAIL_PROVIDER", provider),
            ("ENVIRONMENT", environment),
        ]))
        .expect("configuration should load")
    }

    #[test]
    fn log_sender_is_selected_by_default() {
        let sender = build_sender(&config_with("log", "development")).expect("sender");
        assert_eq!(sender.name(), "log");
    }

    #[test]
    fn environment_defaults_to_development_here() {
        let config = config_with("log", "development");
        assert_eq!(config.environment, Environment::Development);
    }

    #[tokio::test]
    async fn the_log_sender_succeeds_without_sending() {
        let sender = LogEmailSender::new("StrydeSpot <no-reply@strydespot.local>");
        let result = sender
            .send(templates::email_verification(
                "alice@example.com",
                "Alice",
                "https://strydespot.io/verify?token=abc",
            ))
            .await;

        assert!(result.is_ok());
    }

    #[test]
    fn verification_template_names_the_recipient_and_the_link() {
        let message = templates::email_verification(
            "alice@example.com",
            "Alice",
            "https://strydespot.io/verify?token=abc",
        );

        assert_eq!(message.to, "alice@example.com");
        assert!(message.text.contains("Alice"));
        assert!(
            message
                .text
                .contains("https://strydespot.io/verify?token=abc")
        );
        assert!(message.text.contains("24 hours"));
        assert!(message.html.is_some());
    }

    #[test]
    fn password_reset_template_states_the_expiry_and_the_side_effect() {
        let message =
            templates::password_reset("alice@example.com", "Alice", "https://strydespot.io/reset");

        assert!(message.text.contains("1 hour"));
        assert!(
            message.text.to_lowercase().contains("every device"),
            "the user must know that other sessions end"
        );
    }

    #[test]
    fn an_unimplemented_provider_is_rejected_rather_than_dropping_mail() {
        // The guard has to live here rather than in `send`, because a sender that
        // starts successfully and then fails at send time would drop every
        // verification email before anyone noticed.
        let config = config_with("smtp", "development");
        let Err(error) = build_sender(&config) else {
            panic!("building a sender for an unimplemented provider must fail");
        };

        assert!(
            error.to_string().contains("no SMTP transport"),
            "the message must name the missing transport, got: {error}"
        );
    }
}
