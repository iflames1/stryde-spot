//! Constructing the service graph.
//!
//! One function, called from the binary and from tests, so a service cannot be
//! wired differently in one place than another — which is how a test comes to
//! exercise a configuration production does not have.

use std::sync::Arc;

use crate::config::Config;
use crate::modules::auth::google::GoogleService;
use crate::modules::auth::siwe::SiweService;
use crate::modules::auth::{AuthService, tokens::TokenIssuer};
use crate::modules::organizations::OrganizationService;
use crate::modules::users::UserService;
use crate::modules::wallets::WalletService;
use crate::platform::cache::Cache;
use crate::platform::clock::Clock;
use crate::platform::crypto::Secret;
use crate::platform::db::Db;
use crate::platform::email::EmailSender;
use crate::platform::events::EventBus;
use crate::platform::jobs::JobRegistry;

use super::state::{AppState, Services};

/// Everything the process needs, opened once.
pub struct Dependencies {
    pub config: Arc<Config>,
    pub db: Db,
    pub cache: Cache,
    pub clock: Arc<dyn Clock>,
    pub email: Arc<dyn EmailSender>,
    pub events: Arc<EventBus>,
    pub jobs: Arc<JobRegistry>,
}

/// Build application state from its dependencies.
pub fn assemble(deps: Dependencies) -> AppState {
    let Dependencies {
        config,
        db,
        cache,
        clock,
        email,
        events,
        jobs,
    } = deps;

    let secret = Secret::new(config.auth.jwt_secret.clone());

    let tokens = Arc::new(TokenIssuer::new(&secret, config.auth.access_ttl));

    let siwe = SiweService::new(
        cache.clone(),
        clock.clone(),
        config.auth.siwe.domain.clone(),
        config.api.public_url.clone(),
        config.auth.siwe.statement.clone(),
        config.auth.siwe.nonce_ttl,
    );

    let google = GoogleService::new(config.auth.google.clone(), cache.clone(), clock.clone());

    let auth = Arc::new(AuthService::new(
        db.clone(),
        clock.clone(),
        &secret,
        config.auth.access_ttl,
        config.auth.refresh_ttl,
        siwe,
        google,
        !matches!(config.email.provider, crate::config::EmailProvider::Log),
        config.api.web_url.clone(),
    ));

    let users = Arc::new(UserService::new(db.clone(), clock.clone()));
    let wallets = Arc::new(WalletService::new(db.clone()));
    let organizations = Arc::new(OrganizationService::new(db.clone(), clock.clone()));
    let strydes = Arc::new(crate::modules::strydes::service::StrydeService::new(
        db.clone(),
        clock.clone(),
    ));
    let applications = Arc::new(crate::modules::applications::ApplicationService::new(
        db.clone(),
        clock.clone(),
    ));
    let assignments = Arc::new(crate::modules::assignments::AssignmentService::new(
        db.clone(),
        clock.clone(),
    ));
    let submissions = Arc::new(
        crate::modules::submissions::service::SubmissionService::new(db.clone(), clock.clone()),
    );

    AppState::new(
        config,
        db,
        cache,
        clock,
        email,
        events,
        jobs,
        Services {
            tokens,
            auth,
            users,
            wallets,
            organizations,
            strydes,
            applications,
            assignments,
            submissions,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::EnvSource;
    use crate::platform::clock::FixedClock;
    use crate::platform::email::LogEmailSender;

    /// State can be assembled from configuration alone, which is what makes the
    /// integration tests able to exercise the real wiring.
    /// A lazy pool still needs a runtime to construct, so this is async — but it
    /// still connects to nothing.
    #[tokio::test]
    async fn state_assembles_without_connecting_to_anything() {
        let config = Config::from_source(EnvSource::from_pairs([
            (
                "DATABASE_URL",
                "postgres://stryde:stryde@localhost:5432/stryde_spot",
            ),
            ("REDIS_URL", "redis://localhost:6379"),
            (
                "JWT_SECRET",
                "a-test-secret-that-is-comfortably-longer-than-thirty-two-bytes",
            ),
        ]))
        .expect("configuration");

        let config = Arc::new(config);

        // A lazy pool and a lazy cache: assembling state must not require a
        // running database, or every unit test would.
        let db = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy(&config.database.url)
            .expect("a valid URL");

        let state = assemble(Dependencies {
            db,
            cache: Cache::connect(&config.redis.url).expect("a valid URL"),
            clock: Arc::new(FixedClock::default()),
            email: Arc::new(LogEmailSender::new("StrydeSpot <no-reply@example.com>")),
            events: Arc::new(EventBus::empty()),
            jobs: Arc::new(crate::workers::build_registry(Arc::new(
                LogEmailSender::new("StrydeSpot <no-reply@example.com>"),
            ))),
            config,
        });

        assert!(state.tokens.verify_access("garbage").is_err());
    }
}
