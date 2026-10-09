//! Connection persistence.
//!
//! Credentials are bound as ciphertext. Nothing in this file decrypts anything,
//! and nothing in it can: the key lives in configuration and is used by the
//! service, so a bug in a query cannot expose a token.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{ConnectionProvider, ConnectionStatus};
use crate::platform::db::Conn;

macro_rules! columns {
    () => {
        "id, user_id, provider, provider_subject, handle, display_name, avatar_url, scopes, \
         access_token_ct, refresh_token_ct, token_expires_at, status, last_error, \
         last_verified_at, connected_at, revoked_at, created_at"
    };
}

/// A stored authorisation.
#[derive(Debug, Clone)]
pub struct Connection {
    pub id: Uuid,
    pub user_id: Uuid,
    pub provider: ConnectionProvider,
    pub provider_subject: String,
    pub handle: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub scopes: Vec<String>,
    pub access_token_ct: Option<String>,
    pub refresh_token_ct: Option<String>,
    pub token_expires_at: Option<DateTime<Utc>>,
    pub status: ConnectionStatus,
    pub last_error: Option<String>,
    pub last_verified_at: Option<DateTime<Utc>>,
    pub connected_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

impl Connection {
    /// Whether the access token needs refreshing before it is used.
    ///
    /// A minute of margin, because a token that expires during an outbound call
    /// fails the call it was fetched for.
    pub fn needs_refresh(&self, now: DateTime<Utc>) -> bool {
        match self.token_expires_at {
            Some(expires_at) => expires_at <= now + chrono::Duration::seconds(60),
            // No expiry recorded. Providers that do not issue expiring tokens
            // (GitHub OAuth apps by default) leave this null, and the token stays
            // usable until the provider refuses it.
            None => false,
        }
    }
}

fn map(row: &sqlx::postgres::PgRow) -> Result<Connection, sqlx::Error> {
    let provider: String = row.try_get("provider")?;
    let status: String = row.try_get("status")?;

    let bad = |value: &str| sqlx::Error::Decode(format!("unknown value `{value}`").into());

    Ok(Connection {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        provider: ConnectionProvider::from_str(&provider).map_err(|_| bad(&provider))?,
        provider_subject: row.try_get("provider_subject")?,
        handle: row.try_get("handle")?,
        display_name: row.try_get("display_name")?,
        avatar_url: row.try_get("avatar_url")?,
        scopes: row.try_get("scopes")?,
        access_token_ct: row.try_get("access_token_ct")?,
        refresh_token_ct: row.try_get("refresh_token_ct")?,
        token_expires_at: row.try_get("token_expires_at")?,
        status: ConnectionStatus::from_str(&status).map_err(|_| bad(&status))?,
        last_error: row.try_get("last_error")?,
        last_verified_at: row.try_get("last_verified_at")?,
        connected_at: row.try_get("connected_at")?,
        revoked_at: row.try_get("revoked_at")?,
    })
}

/// What a completed authorisation gives us.
pub struct NewConnection<'a> {
    pub user_id: Uuid,
    pub provider: ConnectionProvider,
    pub provider_subject: &'a str,
    pub handle: Option<&'a str>,
    pub display_name: Option<&'a str>,
    pub avatar_url: Option<&'a str>,
    pub scopes: &'a [String],
    pub access_token_ct: &'a str,
    pub refresh_token_ct: Option<&'a str>,
    pub token_expires_at: Option<DateTime<Utc>>,
}

/// Record or refresh an authorisation.
///
/// An upsert keyed on `(user_id, provider)`, because connecting again is how a
/// user grants an additional permission or repairs a revoked token. Writing a
/// second row would give one account two GitHub credentials with different
/// scopes, and nothing to say which a check should use.
///
/// Reconnecting clears `revoked_at` and the last error: a user who has just
/// authorised successfully should not be shown the reason it failed before.
pub async fn upsert(
    conn: &mut Conn,
    id: Uuid,
    new: &NewConnection<'_>,
) -> sqlx::Result<Connection> {
    let row = sqlx::query(concat!(
        "INSERT INTO provider_connections
             (id, user_id, provider, provider_subject, handle, display_name, avatar_url, scopes,
              access_token_ct, refresh_token_ct, token_expires_at, status)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'active')
         ON CONFLICT (user_id, provider) DO UPDATE SET
             provider_subject = EXCLUDED.provider_subject,
             handle           = EXCLUDED.handle,
             display_name     = EXCLUDED.display_name,
             avatar_url       = EXCLUDED.avatar_url,
             scopes           = EXCLUDED.scopes,
             access_token_ct  = EXCLUDED.access_token_ct,
             refresh_token_ct = COALESCE(EXCLUDED.refresh_token_ct, provider_connections.refresh_token_ct),
             token_expires_at = EXCLUDED.token_expires_at,
             status           = 'active',
             last_error       = NULL,
             revoked_at       = NULL
         RETURNING ",
        columns!()
    ))
    .bind(id)
    .bind(new.user_id)
    .bind(new.provider.as_str())
    .bind(new.provider_subject)
    .bind(new.handle)
    .bind(new.display_name)
    .bind(new.avatar_url)
    .bind(new.scopes.to_vec())
    .bind(new.access_token_ct)
    .bind(new.refresh_token_ct)
    .bind(new.token_expires_at)
    .fetch_one(&mut *conn)
    .await?;

    map(&row)
}

pub async fn find(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<Connection>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM provider_connections WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map).transpose()
}

/// The account's connection to one provider.
pub async fn find_for_user(
    conn: &mut Conn,
    user_id: Uuid,
    provider: ConnectionProvider,
) -> sqlx::Result<Option<Connection>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM provider_connections WHERE user_id = $1 AND provider = $2"
    ))
    .bind(user_id)
    .bind(provider.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map).transpose()
}

/// Whose connection holds this provider account.
///
/// Used to refuse a second StrydeSpot account claiming the same GitHub. The
/// alternative is two accounts offering the same evidence trail, which makes the
/// verification result ambiguous about which person did the work.
pub async fn find_by_subject(
    conn: &mut Conn,
    provider: ConnectionProvider,
    provider_subject: &str,
) -> sqlx::Result<Option<Connection>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM provider_connections WHERE provider = $1 AND provider_subject = $2"
    ))
    .bind(provider.as_str())
    .bind(provider_subject)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map).transpose()
}

pub async fn list_for_user(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<Vec<Connection>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM provider_connections WHERE user_id = $1 ORDER BY provider"
    ))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map).collect()
}

/// Replace a connection's tokens after a refresh.
pub async fn store_refreshed(
    conn: &mut Conn,
    id: Uuid,
    access_token_ct: &str,
    refresh_token_ct: Option<&str>,
    expires_at: Option<DateTime<Utc>>,
) -> sqlx::Result<Option<Connection>> {
    let row = sqlx::query(concat!(
        "UPDATE provider_connections
         SET access_token_ct  = $2,
             -- A provider may or may not return a new refresh token. Keeping the
             -- old one when it does not is what stops a refresh from locking the
             -- user out.
             refresh_token_ct = COALESCE($3, refresh_token_ct),
             token_expires_at = $4,
             status           = 'active',
             last_error       = NULL
         WHERE id = $1
         RETURNING ",
        columns!()
    ))
    .bind(id)
    .bind(access_token_ct)
    .bind(refresh_token_ct)
    .bind(expires_at)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map).transpose()
}

/// Note that the provider accepted the credential, which is the signal the
/// interface uses to say a connection is working.
pub async fn mark_verified(conn: &mut Conn, id: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE provider_connections SET last_verified_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;

    Ok(())
}

/// Note that the credential no longer works.
///
/// `expired` is for a refresh token that is gone or refused; the user has to
/// reconnect. `revoked` is for one the provider rejected outright, or that the
/// user withdrew. The distinction changes what the interface asks for: reconnect
/// versus reconnect-and-check.
pub async fn mark_broken(
    conn: &mut Conn,
    id: Uuid,
    status: ConnectionStatus,
    error: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE provider_connections
         SET status = $2,
             last_error = $3,
             revoked_at = CASE WHEN $2 = 'revoked' THEN now() ELSE revoked_at END
         WHERE id = $1",
    )
    .bind(id)
    .bind(status.as_str())
    .bind(error)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// Remove an authorisation.
///
/// A delete rather than a tombstone: the user asked for it to be gone, and the
/// verification history that referenced it keeps the results it produced, which
/// is what the audit needs. `connection_id` on a run is `ON DELETE SET NULL` for
/// exactly this reason.
pub async fn delete(conn: &mut Conn, id: Uuid) -> sqlx::Result<bool> {
    let result = sqlx::query("DELETE FROM provider_connections WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;

    Ok(result.rows_affected() == 1)
}

use std::str::FromStr;
