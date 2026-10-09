//! Rate limiting.
//!
//! A fixed window per (class, subject) in Redis. Classes exist because the
//! limits that matter are wildly different: a sign-in attempt and a Stryde list
//! are not the same kind of request, and a single global limit would either be
//! useless against credential stuffing or hostile to ordinary browsing.
//!
//! Fail-open by design. Redis is explicitly not authoritative — see
//! `platform::cache` — so an outage here degrades protection rather than taking
//! the API down. The error is logged, because a limiter that is silently off is
//! worse than one that is loudly off.

use std::net::IpAddr;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::http::state::AppState;
use crate::platform::cache::keys;

/// The kinds of request that get their own budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Credential submission and other high-value guessing targets.
    Auth,
    /// Issuing a challenge. Cheap to serve, but abused to exhaust nonces.
    Challenge,
    /// Maintaining a session by exchanging a refresh token.
    ///
    /// Its own class because it is not credential submission: the token is
    /// already held, and a client refreshes on every page load. Sharing the auth
    /// budget would sign a person out for using the product.
    Session,
    Read,
    Write,
}

impl Class {
    /// How many requests are allowed in the window.
    ///
    /// Kept in code rather than configuration: these are product decisions, and
    /// a deployment knob that nobody sets is a knob that is wrong by accident.
    pub const fn limit(self) -> u64 {
        match self {
            Class::Auth => 10,
            Class::Challenge => 30,
            Class::Session => 120,
            Class::Read => 300,
            Class::Write => 60,
        }
    }

    pub const fn window(self) -> Duration {
        match self {
            Class::Auth | Class::Challenge | Class::Session => Duration::from_secs(900),
            Class::Read | Class::Write => Duration::from_secs(60),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Class::Auth => "auth",
            Class::Challenge => "challenge",
            Class::Session => "session",
            Class::Read => "read",
            Class::Write => "write",
        }
    }

    /// Classify a request by method and path.
    ///
    /// Auth-sensitive paths are matched by suffix on the *unversioned* tail, so
    /// adding a version prefix cannot accidentally move them into a looser
    /// class.
    pub fn of(method: &axum::http::Method, path: &str) -> Self {
        let tail = path.rsplit('/').next().unwrap_or("");

        match tail {
            // Refreshing is session maintenance, not credential guessing.
            "refresh" => Class::Session,
            "login" | "register" | "password" | "reset" => Class::Auth,
            "challenge" | "verify" => Class::Challenge,
            _ if method == axum::http::Method::GET || method == axum::http::Method::HEAD => {
                Class::Read
            }
            _ => Class::Write,
        }
    }
}

/// The subject a budget is counted against.
///
/// The peer address, not a client-supplied header: `X-Forwarded-For` is
/// attacker-controlled unless a trusted proxy rewrites it, and trusting it here
/// would let a caller mint a fresh budget per request.
fn subject(request: &Request) -> String {
    request
        .extensions()
        .get::<ConnectInfo<std::net::SocketAddr>>()
        .map(|ConnectInfo(addr)| match addr.ip() {
            IpAddr::V4(ip) => ip.to_string(),
            IpAddr::V6(ip) => ip.to_string(),
        })
        .unwrap_or_else(|| "unknown".to_string())
}

/// Apply the limit for this request's class.
pub async fn middleware(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if !state.config.rate_limit.enabled {
        return next.run(request).await;
    }

    let class = Class::of(request.method(), request.uri().path());
    let key = keys::rate_limit(class.as_str(), &subject(&request));

    match state.cache.increment(&key, class.window()).await {
        Ok(count) if count > class.limit() as i64 => {
            tracing::warn!(
                class = class.as_str(),
                count,
                limit = class.limit(),
                path = %request.uri().path(),
                "rate limit exceeded"
            );

            crate::error::AppError::rate_limited(
                class.window(),
                "Too many requests. Try again shortly.",
            )
            .into_response()
        }
        Ok(_) => next.run(request).await,
        Err(error) => {
            tracing::error!(
                error = ?error,
                class = class.as_str(),
                "rate limiting is unavailable; allowing the request"
            );
            next.run(request).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Method;

    #[test]
    fn credential_endpoints_get_the_tightest_budget() {
        for path in [
            "/api/v1/auth/login",
            "/api/v1/auth/register",
            "/api/v1/auth/password/reset",
        ] {
            assert_eq!(
                Class::of(&Method::POST, path),
                Class::Auth,
                "{path} must be treated as credential submission"
            );
        }
    }

    /// Refreshing happens on every page load. Sharing the credential budget would
    /// sign a signed-in person out for using the product.
    #[test]
    fn refreshing_a_session_has_its_own_budget() {
        assert_eq!(
            Class::of(&Method::POST, "/api/v1/auth/refresh"),
            Class::Session
        );
        assert!(
            Class::Session.limit() > Class::Auth.limit(),
            "session maintenance must not be rationed like guessing a password"
        );
    }

    #[test]
    fn challenge_issuance_has_its_own_class() {
        assert_eq!(
            Class::of(&Method::POST, "/api/v1/auth/wallet/challenge"),
            Class::Challenge
        );
        assert_eq!(
            Class::of(&Method::POST, "/api/v1/auth/wallet/verify"),
            Class::Challenge
        );
    }

    #[test]
    fn reads_and_writes_are_separated_by_method() {
        assert_eq!(Class::of(&Method::GET, "/api/v1/strydes"), Class::Read);
        assert_eq!(Class::of(&Method::HEAD, "/api/v1/strydes"), Class::Read);
        assert_eq!(Class::of(&Method::POST, "/api/v1/strydes"), Class::Write);
        assert_eq!(Class::of(&Method::PATCH, "/api/v1/strydes/1"), Class::Write);
        assert_eq!(
            Class::of(&Method::DELETE, "/api/v1/strydes/1"),
            Class::Write
        );
    }

    #[test]
    fn a_version_prefix_does_not_move_a_path_out_of_its_class() {
        // The suffix is what is matched, so `/api/v2/auth/login` is still a
        // credential endpoint.
        assert_eq!(Class::of(&Method::POST, "/api/v2/auth/login"), Class::Auth);
        assert_eq!(
            Class::of(&Method::POST, "/api/v9/auth/wallet/verify"),
            Class::Challenge
        );
    }

    #[test]
    fn reads_are_generous_and_credentials_are_not() {
        assert!(Class::Read.limit() > Class::Write.limit());
        assert!(Class::Write.limit() > Class::Auth.limit());
        assert!(Class::Auth.window() > Class::Read.window());
        assert_eq!(Class::Auth.limit(), 10);
        assert_eq!(Class::Auth.window(), Duration::from_secs(900));
    }

    #[test]
    fn class_names_are_stable_keys() {
        assert_eq!(Class::Auth.as_str(), "auth");
        assert_eq!(Class::Challenge.as_str(), "challenge");
        assert_eq!(Class::Session.as_str(), "session");
        assert_eq!(Class::Read.as_str(), "read");
        assert_eq!(Class::Write.as_str(), "write");
    }
}
