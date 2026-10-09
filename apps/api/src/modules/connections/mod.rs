//! Connected accounts: a contributor's authorisation for StrydeSpot to read
//! their activity on an external service.
//!
//! Deliberately **not** authentication. `auth_identities` records how somebody
//! signs in; this records what they have allowed us to look at. The two are
//! separate tables with separate lifetimes because they answer separate
//! questions: revoking a GitHub read must not remove a way of signing in, and
//! signing in with Google must not silently grant access to a repository.
//!
//! What this module owns:
//!
//! - The OAuth dance for each provider, run entirely server-side. The browser
//!   receives a redirect and then a redirect back; it never sees a client secret
//!   and never receives a provider token.
//! - Credentials at rest, encrypted under a key held in configuration. Nothing in
//!   a database dump is usable, and no API response contains a token.
//! - Token lifetime: refreshing before use where the provider issues refresh
//!   tokens, and marking a connection `expired` where it does not.
//! - The reuse guarantee: one connection per provider per account, shared across
//!   every Stryde that needs it.
//!
//! What it does not own: whether a connection *satisfies* a requirement. That is
//! the verification engine's question, and it reads the credential through
//! [`service::ConnectionService::access_token`] rather than reaching into the
//! table.

pub mod http;
pub mod oauth;
pub mod repo;
pub mod service;

pub use service::{ConnectOutcome, ConnectionService, ConnectionSummary};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::{ConnectionProvider, ConnectionStatus};

/// A connection as returned to a client.
///
/// Shaped so that leaking a token is impossible rather than merely unlikely:
/// there is no field for one, and [`ConnectionSummary::view`] is the only
/// conversion from the stored row. Scopes are included because the interface must
/// be able to say what was granted, and a scope name is not a secret.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ConnectionView {
    pub id: Uuid,
    pub provider: ConnectionProvider,
    /// The provider's name for it, for a human: `octocat`, `jack`.
    pub handle: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub scopes: Vec<String>,
    pub status: ConnectionStatus,
    /// Whether the stored token has to be refreshed before its next use.
    pub refreshable: bool,
    pub token_expires_at: Option<DateTime<Utc>>,
    /// When the provider last accepted this credential, which is the useful
    /// signal for whether it still works.
    pub last_verified_at: Option<DateTime<Utc>>,
    pub connected_at: DateTime<Utc>,
    /// What a check using this connection will be able to do, in plain language.
    pub access_summary: String,
}

/// A provider the deployment can connect.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct AvailableProvider {
    pub provider: ConnectionProvider,
    pub display_name: String,
    pub access_summary: String,
}

/// Everything a client needs to render the connected-accounts section.
///
/// Returned in one response so the interface never has to guess whether a missing
/// GitHub button means "not connected" or "not available on this deployment".
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ConnectionsResponse {
    pub data: Vec<ConnectionView>,
    pub available: Vec<AvailableProvider>,
}
