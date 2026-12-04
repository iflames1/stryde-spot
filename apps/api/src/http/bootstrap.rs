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

/// The escrow service the worker uses: the same service, with the platform key.
///
/// Only the worker calls this. The HTTP process never holds a key, which is what
/// makes a request handler unable to move money even if it were compromised.
pub fn worker_escrow(
    config: &Config,
    db: Db,
    clock: Arc<dyn Clock>,
) -> Arc<crate::modules::escrow::EscrowService> {
    let gateway = crate::modules::escrow::gateway::build(&config.escrow);

    let signer = match &config.escrow.operator_private_key {
        Some(key) if config.escrow.autopay_enabled => {
            match crate::modules::escrow::signer::PlatformSigner::from_hex(key) {
                Ok(signer) => Some(Arc::new(signer)),
                Err(error) => {
                    tracing::error!(%error, "the settlement key is invalid; automatic payouts are disabled");
                    None
                }
            }
        }
        _ => None,
    };

    let service = crate::modules::escrow::EscrowService::new(
        db,
        clock,
        config.escrow.clone(),
        gateway,
        config.api.web_url.clone(),
    );

    match signer {
        Some(signer) => Arc::new(service.with_signer(signer)),
        None => Arc::new(service),
    }
}

/// Build application state from its dependencies.
/// The verification engine, built from configuration.
///
/// Exposed rather than assembled inside [`assemble`] because the worker needs it
/// too: verification runs on the queue, so the process that drains the queue has
/// to be able to construct the same engine the API does.
pub fn verification_engine(
    config: &Config,
    db: Db,
    cache: Cache,
    clock: Arc<dyn Clock>,
) -> Arc<crate::modules::verification::VerificationEngine> {
    let connections = Arc::new(crate::modules::connections::ConnectionService::new(
        db.clone(),
        cache,
        clock.clone(),
        config.connections.clone(),
        config.auth.credential_key.clone(),
    ));

    Arc::new(crate::modules::verification::VerificationEngine::new(
        db,
        crate::modules::verification::registry::default_registry(),
        connections,
        clock,
    ))
}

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
    let strydes = Arc::new(
        crate::modules::strydes::service::StrydeService::new(db.clone(), clock.clone())
            .with_escrow(config.escrow.enabled())
            .with_web_url(config.api.web_url.clone()),
    );
    let submissions = Arc::new(
        crate::modules::submissions::service::SubmissionService::new(
            db.clone(),
            clock.clone(),
            config.connections.clone(),
            config.api.web_url.clone(),
        ),
    );

    // The credential key is passed by value rather than read from config inside
    // the service, so the service cannot be constructed without one.
    let connections = Arc::new(crate::modules::connections::ConnectionService::new(
        db.clone(),
        cache.clone(),
        clock.clone(),
        config.connections.clone(),
        config.auth.credential_key.clone(),
    ));

    // One engine, shared with the job registry the caller builds. Two would be
    // two registries and two connection services doing the same work.
    let verification = verification_engine(&config, db.clone(), cache.clone(), clock.clone());

    // The escrow gateway reads the chain; it never signs for it. A deployment
    // without a contract address still assembles, with the rail reported as
    // unavailable.
    let escrow_gateway = crate::modules::escrow::gateway::build(&config.escrow);

    let escrow = Arc::new(crate::modules::escrow::EscrowService::new(
        db.clone(),
        clock.clone(),
        config.escrow.clone(),
        escrow_gateway,
        config.api.web_url.clone(),
    ));

    // The dashboard is a read model over the services above; it is built after
    // them so it can reuse their rules instead of repeating them.
    let dashboard = Arc::new(crate::modules::dashboard::DashboardService::new(
        db.clone(),
        config.escrow.clone(),
    ));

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
            submissions,
            connections,
            verification,
            escrow,
            dashboard,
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

        let clock: Arc<dyn Clock> = Arc::new(FixedClock::default());
        let cache = Cache::connect(&config.redis.url).expect("a valid URL");
        let email: Arc<dyn crate::platform::email::EmailSender> =
            Arc::new(LogEmailSender::new("StrydeSpot <no-reply@example.com>"));

        let engine = verification_engine(&config, db.clone(), cache.clone(), clock.clone());

        let state = assemble(Dependencies {
            db,
            cache,
            clock,
            email: email.clone(),
            events: Arc::new(EventBus::empty()),
            jobs: Arc::new(crate::workers::build_registry(email, engine, None)),
            config,
        });

        assert!(state.tokens.verify_access("garbage").is_err());
    }
}
