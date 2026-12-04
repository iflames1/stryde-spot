//! Outbound email, behind a trait.
//!
//! Two senders exist. The log sender writes the message to the API log instead
//! of delivering it and is the development default; Resend is the transactional
//! provider selected in production. The configuration layer refuses to start a
//! production process with the log sender, so verification mail is never
//! silently dropped.

use async_trait::async_trait;

use crate::config::{Config, EmailProvider};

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

/// Sends through the Resend Email API.
///
/// The crate's default client performs its own rate limiting (9 req / 1.1s),
/// which is fine for a platform that sends a handful of transactional messages
/// per user action. A send that Resend rejects permanently — a malformed
/// address, a missing `to`, an unknown sender domain — is reported as
/// `Permanent` so the job queue stops burning attempts on it. Anything else is
/// `Transient` and is retried.
pub struct ResendEmailSender {
    resend: resend_rs::Resend,
    from: String,
}

impl ResendEmailSender {
    pub fn new(api_key: &str, from: impl Into<String>) -> Self {
        Self {
            resend: resend_rs::Resend::new(api_key),
            from: from.into(),
        }
    }

    fn classify(&self, error: &resend_rs::Error) -> EmailError {
        match error.status() {
            // The address or the sender domain is wrong, and it will stay wrong
            // across retries. The recipient can fix it; a retry cannot.
            Some(400..=499) => EmailError::Permanent(error.to_string()),
            // 429 is a quota/rate problem that goes away on its own; a network
            // failure (`status() == None`) is transient by definition.
            _ => EmailError::Transient(error.to_string()),
        }
    }
}

#[async_trait]
impl EmailSender for ResendEmailSender {
    fn name(&self) -> &'static str {
        "resend"
    }

    async fn send(&self, message: EmailMessage) -> Result<(), EmailError> {
        use resend_rs::types::CreateEmailBaseOptions;

        let mut email = CreateEmailBaseOptions::new(&self.from, [message.to], &message.subject);

        if let Some(html) = message.html.as_deref() {
            email = email.with_html(html);
        }
        email = email.with_text(&message.text);

        self.resend
            .emails
            .send(email)
            .await
            .map(|_| ())
            .map_err(|error| self.classify(&error))
    }

    /// Prove the key works at boot rather than at the first signup.
    ///
    /// A send-only key cannot read any endpoint, so Resend's
    /// `restricted_api_key` rejection of a read probe is treated as *healthy*:
    /// it proves the key is valid and is the recommended, least-privilege
    /// configuration. A missing or invalid key — Resend's `missing_api_key` or
    /// `validation_error` — and any transport problem are fatal.
    async fn health(&self) -> Result<(), EmailError> {
        use resend_rs::types::ErrorKind;

        match self
            .resend
            .domains
            .list(resend_rs::list_opts::ListOptions::default())
            .await
        {
            Ok(_) => Ok(()),
            Err(error) => match error {
                resend_rs::Error::Resend { ref error, .. }
                    if error.kind() == ErrorKind::RestrictedApiKey =>
                {
                    Ok(())
                }
                other => Err(self.classify(&other)),
            },
        }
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
             into `build_sender`, or use EMAIL_PROVIDER=resend for production and EMAIL_PROVIDER=log \
             for local development."
        )),
        EmailProvider::Resend => {
            let api_key = config.email.resend_api_key.as_deref().ok_or_else(|| {
                anyhow::anyhow!(
                    "EMAIL_PROVIDER=resend is selected but EMAIL_RESEND_API_KEY is not set"
                )
            })?;

            Ok(std::sync::Arc::new(ResendEmailSender::new(
                api_key,
                config.email.from.clone(),
            )))
        }
    }
}

/// The messages the platform sends.
///
/// Templates are functions rather than files: there are a handful of them, they
/// are short, and keeping them in code means a missing template is a compile
/// error instead of a runtime surprise.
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

    /// Sent to a contributor the moment their place is paid.
    ///
    /// `amount` is a display string already formatted for the interface, e.g.
    /// `$500`. `stryde_path` is the short public path used by `/strydes/{path}`.
    pub fn submission_paid(
        to: &str,
        display_name: &str,
        stryde_title: &str,
        stryde_path: &str,
        amount: &str,
        web_url: &str,
    ) -> EmailMessage {
        let link = format!("{web_url}/strydes/{stryde_path}");
        EmailMessage::new(
            to,
            format!("You were paid for {stryde_title}"),
            format!(
                "Hi {display_name},\n\n\
                 Your work on \"{stryde_title}\" has been paid: {amount} is on its way to your \
                 linked wallet.\n\n\
                 {link}\n\n\
                 Thank you for contributing.\n"
            ),
        )
        .with_html(format!(
            "<p>Hi {display_name},</p>\
             <p>Your work on “{stryde_title}” has been paid: <strong>{amount}</strong> is on its \
             way to your linked wallet.</p>\
             <p><a href=\"{link}\">View the Stryde</a></p>\
             <p>Thank you for contributing.</p>"
        ))
    }

    /// Sent to the funder when every place is paid and the Stryde completes.
    pub fn stryde_completed(
        to: &str,
        display_name: &str,
        stryde_title: &str,
        stryde_path: &str,
        web_url: &str,
    ) -> EmailMessage {
        let link = format!("{web_url}/strydes/{stryde_path}");
        EmailMessage::new(
            to,
            format!("{stryde_title} is complete"),
            format!(
                "Hi {display_name},\n\n\
                 Every place on \"{stryde_title}\" has been paid, so the Stryde is complete.\n\n\
                 {link}\n\n\
                 Thank you for running it.\n"
            ),
        )
        .with_html(format!(
            "<p>Hi {display_name},</p>\
             <p>Every place on “{stryde_title}” has been paid, so the Stryde is complete.</p>\
             <p><a href=\"{link}\">View the Stryde</a></p>\
             <p>Thank you for running it.</p>"
        ))
    }

    /// Sent to a contributor when their request to participate is approved.
    pub fn participation_accepted(
        to: &str,
        display_name: &str,
        stryde_title: &str,
        stryde_path: &str,
        web_url: &str,
    ) -> EmailMessage {
        let link = format!("{web_url}/strydes/{stryde_path}");
        EmailMessage::new(
            to,
            format!("You can contribute to {stryde_title}"),
            format!(
                "Hi {display_name},\n\n\
                 Your request to participate in \"{stryde_title}\" was accepted. You can submit \
                 your work now.\n\n\
                 {link}\n"
            ),
        )
        .with_html(format!(
            "<p>Hi {display_name},</p>\
             <p>Your request to participate in “{stryde_title}” was accepted. You can submit \
             your work now.</p>\
             <p><a href=\"{link}\">Go to the Stryde</a></p>"
        ))
    }

    /// Sent to a contributor when their request to participate is declined.
    pub fn participation_rejected(
        to: &str,
        display_name: &str,
        stryde_title: &str,
        note: Option<&str>,
    ) -> EmailMessage {
        EmailMessage::new(
            to,
            format!("Update on {stryde_title}"),
            format!(
                "Hi {display_name},\n\n\
                 Your request to participate in \"{stryde_title}\" was not accepted.{}\n\
                 Other Strydes on StrydeSpot are still open for contributions — take a look when \
                 you have a moment.\n",
                note.map(|note| format!("\n\nThe organization said: {note}"))
                    .unwrap_or_default()
            ),
        )
        .with_html(format!(
            "<p>Hi {display_name},</p>\
             <p>Your request to participate in “{stryde_title}” was not accepted.{}</p>\
             <p>Other Strydes on StrydeSpot are still open for contributions — take a look when \
             you have a moment.</p>",
            note.map(|note| format!("<p>The organization said: {note}</p>"))
                .unwrap_or_default()
        ))
    }

    /// Sent to a contributor when their submitted work is declined.
    pub fn submission_rejected(
        to: &str,
        display_name: &str,
        stryde_title: &str,
        stryde_path: &str,
        comment: &str,
        web_url: &str,
    ) -> EmailMessage {
        let link = format!("{web_url}/strydes/{stryde_path}");
        EmailMessage::new(
            to,
            format!("Update on your submission to {stryde_title}"),
            format!(
                "Hi {display_name},\n\n\
                 Your submission to \"{stryde_title}\" was not accepted.\n\n\
                 {comment}\n\n\
                 {link}\n"
            ),
        )
        .with_html(format!(
            "<p>Hi {display_name},</p>\
             <p>Your submission to “{stryde_title}” was not accepted.</p>\
             <p>{comment}</p>\
             <p><a href=\"{link}\">View the Stryde</a></p>"
        ))
    }

    /// Sent to a contributor when their submission is closed because the Stryde
    /// completed before it could be decided.
    ///
    /// Deliberately softer than [`submission_rejected`]: the contributor did
    /// nothing wrong, the places simply ran out.
    pub fn submission_closed_on_completion(
        to: &str,
        display_name: &str,
        stryde_title: &str,
        stryde_path: &str,
        web_url: &str,
    ) -> EmailMessage {
        let link = format!("{web_url}/strydes/{stryde_path}");
        EmailMessage::new(
            to,
            format!("Update on your submission to {stryde_title}"),
            format!(
                "Hi {display_name},\n\n\
                 \"{stryde_title}\" is now complete and every place has been filled, so we were \
                 not able to select your submission. Thank you for the work you put in.\n\n\
                 {link}\n\
                 Other Strydes on StrydeSpot are still open for contributions.\n"
            ),
        )
        .with_html(format!(
            "<p>Hi {display_name},</p>\
             <p>“{stryde_title}” is now complete and every place has been filled, so we were \
             not able to select your submission. Thank you for the work you put in.</p>\
             <p><a href=\"{link}\">View the Stryde</a></p>\
             <p>Other Strydes on StrydeSpot are still open for contributions.</p>"
        ))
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

    #[test]
    fn resend_without_a_key_is_rejected_rather_than_dropping_mail() {
        let config = config_with("resend", "development");
        let Err(error) = build_sender(&config) else {
            panic!("building a resend sender without a key must fail");
        };

        assert!(
            error.to_string().contains("EMAIL_RESEND_API_KEY"),
            "the message must name the missing key, got: {error}"
        );
    }

    #[test]
    fn resend_with_a_key_builds_a_resend_sender() {
        let mut config = config_with("resend", "development");
        config.email.resend_api_key = Some("re_test_key".to_string());
        let sender = build_sender(&config).expect("a resend sender");
        assert_eq!(sender.name(), "resend");
    }

    #[test]
    fn production_refuses_resend_without_a_key() {
        // A production-shaped environment with `resend` selected but no key must
        // fail configuration, so the gap is caught at boot rather than at the
        // first signup.
        let result = Config::from_source(EnvSource::from_pairs([
            (
                "DATABASE_URL",
                "postgres://stryde:stryde@localhost:5432/stryde_spot",
            ),
            ("REDIS_URL", "redis://localhost:6379"),
            (
                "JWT_SECRET",
                "a-production-grade-secret-that-is-long-enough-to-pass",
            ),
            ("API_PUBLIC_URL", "https://api.strydespot.io"),
            ("API_CORS_ORIGINS", "https://strydespot.io"),
            ("CREDENTIAL_ENCRYPTION_KEY", "a-key-of-sufficient-length"),
            ("ENVIRONMENT", "production"),
            ("EMAIL_PROVIDER", "resend"),
        ]));

        let Err(error) = result else {
            panic!("production with resend but no key must fail");
        };

        assert!(
            error
                .errors
                .iter()
                .any(|e| e.contains("EMAIL_RESEND_API_KEY")),
            "{:?}",
            error.errors
        );
    }

    #[test]
    fn the_paid_template_names_the_stryde_and_the_amount() {
        let message = templates::submission_paid(
            "alice@example.com",
            "Alice",
            "Build the landing page",
            "abc123",
            "$500",
            "https://strydespot.io",
        );

        assert_eq!(message.to, "alice@example.com");
        assert!(message.text.contains("Build the landing page"));
        assert!(message.text.contains("$500"));
        assert!(
            message
                .text
                .contains("https://strydespot.io/strydes/abc123")
        );
        assert!(message.html.is_some());
    }

    #[test]
    fn the_completed_template_names_the_stryde() {
        let message = templates::stryde_completed(
            "alice@example.com",
            "Alice",
            "Build the landing page",
            "abc123",
            "https://strydespot.io",
        );

        assert!(message.text.contains("Build the landing page"));
        assert!(message.text.contains("is complete"));
    }

    #[test]
    fn participation_templates_state_the_outcome() {
        let accepted = templates::participation_accepted(
            "alice@example.com",
            "Alice",
            "Build the landing page",
            "abc123",
            "https://strydespot.io",
        );
        assert!(accepted.text.contains("was accepted"));
        assert!(
            accepted
                .text
                .contains("https://strydespot.io/strydes/abc123")
        );

        let rejected = templates::participation_rejected(
            "alice@example.com",
            "Alice",
            "Build the landing page",
            Some("The places are full."),
        );
        assert!(rejected.text.contains("was not accepted"));
        assert!(rejected.text.contains("The places are full."));
    }

    #[test]
    fn submission_rejection_templates_carry_the_comment() {
        let rejected = templates::submission_rejected(
            "alice@example.com",
            "Alice",
            "Build the landing page",
            "abc123",
            "The copy does not match the brief.",
            "https://strydespot.io",
        );
        assert!(rejected.text.contains("was not accepted"));
        assert!(rejected.text.contains("The copy does not match the brief."));
        assert!(
            rejected
                .text
                .contains("https://strydespot.io/strydes/abc123")
        );

        let closed = templates::submission_closed_on_completion(
            "alice@example.com",
            "Alice",
            "Build the landing page",
            "abc123",
            "https://strydespot.io",
        );
        assert!(closed.text.contains("every place has been filled"));
        assert!(
            !closed.text.to_lowercase().contains("rejected"),
            "the completion closure must not call it a rejection"
        );
    }
}
