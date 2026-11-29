//! Shared application state.
//!
//! Assembled once at boot and cloned into every handler. It holds only
//! long-lived handles: nothing request-scoped, and nothing mutable, so a request
//! cannot observe a half-initialised dependency.

use std::sync::Arc;

use crate::config::Config;
use crate::modules::auth::AuthService;
use crate::modules::auth::tokens::TokenIssuer;
use crate::modules::organizations::OrganizationService;
use crate::modules::users::UserService;
use crate::modules::wallets::WalletService;
use crate::platform::cache::Cache;
use crate::platform::clock::Clock;
use crate::platform::db::Db;
use crate::platform::email::EmailSender;
use crate::platform::events::EventBus;
use crate::platform::jobs::JobRegistry;

/// The service graph, kept separate from [`AppState`] so construction happens in
/// one place rather than being repeated by every entry point.
pub struct Services {
    /// Held separately from the auth service because the request extractor
    /// verifies tokens before any service is involved.
    pub tokens: Arc<TokenIssuer>,
    pub auth: Arc<AuthService>,
    pub users: Arc<UserService>,
    pub wallets: Arc<WalletService>,
    pub organizations: Arc<OrganizationService>,
    pub strydes: Arc<crate::modules::strydes::service::StrydeService>,
    pub applications: Arc<crate::modules::applications::ApplicationService>,
    pub assignments: Arc<crate::modules::assignments::AssignmentService>,
    pub submissions: Arc<crate::modules::submissions::service::SubmissionService>,
    pub connections: Arc<crate::modules::connections::ConnectionService>,
    pub verification: Arc<crate::modules::verification::VerificationEngine>,
    pub escrow: Arc<crate::modules::escrow::EscrowService>,
    pub dashboard: Arc<crate::modules::dashboard::DashboardService>,
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: Db,
    pub cache: Cache,
    /// Injected so deadline and expiry rules are testable without sleeping.
    pub clock: Arc<dyn Clock>,
    pub email: Arc<dyn EmailSender>,
    pub events: Arc<EventBus>,
    pub jobs: Arc<JobRegistry>,

    pub tokens: Arc<TokenIssuer>,
    pub auth: Arc<AuthService>,
    pub users: Arc<UserService>,
    pub wallets: Arc<WalletService>,
    pub organizations: Arc<OrganizationService>,
    pub strydes: Arc<crate::modules::strydes::service::StrydeService>,
    pub applications: Arc<crate::modules::applications::ApplicationService>,
    pub assignments: Arc<crate::modules::assignments::AssignmentService>,
    pub submissions: Arc<crate::modules::submissions::service::SubmissionService>,
    pub connections: Arc<crate::modules::connections::ConnectionService>,
    pub verification: Arc<crate::modules::verification::VerificationEngine>,
    pub escrow: Arc<crate::modules::escrow::EscrowService>,
    pub dashboard: Arc<crate::modules::dashboard::DashboardService>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: Arc<Config>,
        db: Db,
        cache: Cache,
        clock: Arc<dyn Clock>,
        email: Arc<dyn EmailSender>,
        events: Arc<EventBus>,
        jobs: Arc<JobRegistry>,
        services: Services,
    ) -> Self {
        Self {
            config,
            db,
            cache,
            clock,
            email,
            events,
            jobs,
            tokens: services.tokens,
            auth: services.auth,
            users: services.users,
            wallets: services.wallets,
            organizations: services.organizations,
            strydes: services.strydes,
            applications: services.applications,
            assignments: services.assignments,
            submissions: services.submissions,
            connections: services.connections,
            verification: services.verification,
            escrow: services.escrow,
            dashboard: services.dashboard,
        }
    }

    pub fn environment(&self) -> crate::config::Environment {
        self.config.environment
    }
}

impl std::fmt::Debug for AppState {
    /// Deliberately opaque: the configuration behind this state includes secrets
    /// and the database handle includes credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("environment", &self.config.environment)
            .field("email", &self.email.name())
            .finish_non_exhaustive()
    }
}
