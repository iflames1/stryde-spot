//! Redis-backed ephemeral state.
//!
//! Nothing here is authoritative. Redis holds SIWE nonces, OAuth flow state, and
//! rate-limit counters — all of which are either regenerable or expire on their
//! own. Losing Redis degrades the platform; it does not corrupt it. That
//! property is why these three things are here and not in Postgres.

use std::sync::Arc;
use std::time::Duration;

use redis::AsyncCommands;
use redis::aio::ConnectionManager;

use crate::error::{AppError, AppResult};

/// A clustered-safe handle: `ConnectionManager` reconnects on its own, so a
/// Redis restart does not require an API restart.
///
/// The connection is established on first use rather than at construction. A
/// malformed URL still fails immediately, and callers that must prove the cache
/// is reachable call [`Cache::health`] — which the deploy does at boot. What this
/// buys is that a code path which never touches ephemeral state cannot be broken
/// by Redis being absent, and a unit test does not need a running server to
/// construct a service.
#[derive(Clone)]
pub struct Cache {
    client: redis::Client,
    manager: Arc<tokio::sync::OnceCell<ConnectionManager>>,
}

impl Cache {
    /// Parse the connection URL. Does not connect.
    pub fn connect(url: &str) -> anyhow::Result<Self> {
        let client = redis::Client::open(url)?;

        Ok(Self {
            client,
            manager: Arc::new(tokio::sync::OnceCell::new()),
        })
    }

    async fn manager(&self) -> AppResult<ConnectionManager> {
        let manager = self
            .manager
            .get_or_try_init(|| async { self.client.get_connection_manager().await })
            .await?;

        Ok(manager.clone())
    }

    /// Store a value with a time to live.
    pub async fn set_ex(&self, key: &str, value: &str, ttl: Duration) -> AppResult<()> {
        let mut conn = self.manager().await?;
        conn.set_ex::<_, _, ()>(key, value, ttl.as_secs().max(1))
            .await?;
        Ok(())
    }

    pub async fn get(&self, key: &str) -> AppResult<Option<String>> {
        let mut conn = self.manager().await?;
        let value: Option<String> = conn.get(key).await?;
        Ok(value)
    }

    /// Read and delete in one atomic step.
    ///
    /// Single-use values — a SIWE nonce, an OAuth state — must be consumed
    /// exactly once even if two requests race, so this is one command rather
    /// than a `GET` followed by a `DEL`.
    pub async fn take(&self, key: &str) -> AppResult<Option<String>> {
        let mut conn = self.manager().await?;
        let value: Option<String> = redis::cmd("GETDEL").arg(key).query_async(&mut conn).await?;
        Ok(value)
    }

    pub async fn delete(&self, key: &str) -> AppResult<()> {
        let mut conn = self.manager().await?;
        conn.del::<_, ()>(key).await?;
        Ok(())
    }

    /// Increment a counter, setting its expiry on first use.
    ///
    /// Returns the new count. Used for rate limits and sign-in failure counts,
    /// both of which are counters over a window rather than values.
    pub async fn increment(&self, key: &str, ttl: Duration) -> AppResult<i64> {
        let mut conn = self.manager().await?;

        let count: i64 = conn.incr(key, 1).await?;
        if count == 1 {
            // Only the first increment sets the window, so the window is fixed
            // from the first event rather than sliding on every request.
            conn.expire::<_, ()>(key, ttl.as_secs().max(1) as i64)
                .await?;
        }

        Ok(count)
    }

    /// Delete every key matching a prefix. Used to revoke all of a user's
    /// outstanding ephemeral state at once.
    pub async fn delete_prefix(&self, prefix: &str) -> AppResult<()> {
        let mut conn = self.manager().await?;
        // A deployed Redis should never hold enough keys to make this dangerous,
        // and ephemeral keys are few by construction. If that stops being true,
        // this becomes a `SCAN` loop with a cursor.
        let keys: Vec<String> = conn.keys(format!("{prefix}*")).await?;
        if !keys.is_empty() {
            conn.del::<_, ()>(keys).await?;
        }
        Ok(())
    }

    pub async fn health(&self) -> AppResult<()> {
        let mut conn = self.manager().await?;
        let pong: String = redis::cmd("PING").query_async(&mut conn).await?;
        if pong == "PONG" {
            Ok(())
        } else {
            Err(AppError::unavailable(
                crate::error::codes::UNAVAILABLE,
                "cache did not answer a health check",
            ))
        }
    }
}

/// Key naming. Centralised so two features cannot collide, and so an operator
/// can reason about what a key is from its name alone.
pub mod keys {
    /// A single-use SIWE nonce, bound to an address and a purpose.
    pub fn siwe_nonce(nonce: &str) -> String {
        format!("siwe:nonce:{nonce}")
    }

    /// An in-flight OAuth flow, bound to the browser that started it.
    pub fn oauth_flow(state: &str) -> String {
        format!("oauth:flow:{state}")
    }

    /// Rate-limit counter for a route class and an identity.
    pub fn rate_limit(class: &str, subject: &str) -> String {
        format!("ratelimit:{class}:{subject}")
    }

    /// Consecutive failed sign-in attempts for an account.
    pub fn login_failures(user_id: &str) -> String {
        format!("auth:failures:{user_id}")
    }

    /// Platform-wide counters for operational visibility.
    pub fn metric(name: &str) -> String {
        format!("metric:{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_are_namespaced_by_feature() {
        assert_eq!(keys::siwe_nonce("abc"), "siwe:nonce:abc");
        assert_eq!(keys::oauth_flow("xyz"), "oauth:flow:xyz");
        assert_eq!(
            keys::rate_limit("login", "1.2.3.4"),
            "ratelimit:login:1.2.3.4"
        );
        assert!(keys::login_failures("u1").starts_with("auth:failures:"));
    }
}
