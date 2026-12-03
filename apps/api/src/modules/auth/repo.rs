//! Authentication persistence.

use std::net::IpAddr;

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{IdentityProvider, RevokeReason, VerificationTokenPurpose};
use crate::platform::db::Conn;

use std::str::FromStr;

macro_rules! session_columns {
    () => {
        "id, user_id, auth_identity_id, family_id, user_agent, expires_at, \
         revoked_at, revoke_reason, last_used_at, created_at"
    };
}

macro_rules! identity_columns {
    () => {
        "id, user_id, provider, provider_subject, password_hash, wallet_id, \
         email, email_verified_at, last_used_at, created_at"
    };
}

/// A session row.
#[derive(Debug, Clone)]
pub struct SessionRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub auth_identity_id: Option<Uuid>,
    pub family_id: Uuid,
    pub user_agent: Option<String>,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoke_reason: Option<RevokeReason>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

fn map_session(row: &sqlx::postgres::PgRow) -> Result<SessionRow, sqlx::Error> {
    let reason: Option<String> = row.try_get("revoke_reason")?;

    Ok(SessionRow {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        auth_identity_id: row.try_get("auth_identity_id")?,
        family_id: row.try_get("family_id")?,
        user_agent: row.try_get("user_agent")?,
        expires_at: row.try_get("expires_at")?,
        revoked_at: row.try_get("revoked_at")?,
        revoke_reason: match reason {
            Some(value) => Some(RevokeReason::from_str(&value).map_err(|_| {
                sqlx::Error::Decode(format!("unknown revoke reason `{value}`").into())
            })?),
            None => None,
        },
        last_used_at: row.try_get("last_used_at")?,
        created_at: row.try_get("created_at")?,
    })
}

/// How a session row is created.
#[derive(Debug, Clone)]
pub struct NewSession {
    pub id: Uuid,
    pub user_id: Uuid,
    pub auth_identity_id: Option<Uuid>,
    pub refresh_token_hash: String,
    pub family_id: Uuid,
    pub rotated_from: Option<Uuid>,
    pub user_agent: Option<String>,
    pub ip: Option<IpAddr>,
    pub expires_at: DateTime<Utc>,
}

pub async fn insert_session(conn: &mut Conn, new: &NewSession) -> sqlx::Result<SessionRow> {
    let row = sqlx::query(concat!(
        "INSERT INTO sessions
             (id, user_id, auth_identity_id, refresh_token_hash, family_id, rotated_from,
              user_agent, ip, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::inet, $9)
         RETURNING ",
        session_columns!()
    ))
    .bind(new.id)
    .bind(new.user_id)
    .bind(new.auth_identity_id)
    .bind(&new.refresh_token_hash)
    .bind(new.family_id)
    .bind(new.rotated_from)
    .bind(new.user_agent.as_deref())
    .bind(new.ip.map(|ip| ip.to_string()))
    .bind(new.expires_at)
    .fetch_one(&mut *conn)
    .await?;

    map_session(&row)
}

pub async fn find_session_by_refresh_hash(
    conn: &mut Conn,
    hash: &str,
) -> sqlx::Result<Option<SessionRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        session_columns!(),
        " FROM sessions WHERE refresh_token_hash = $1"
    ))
    .bind(hash)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_session).transpose()
}

pub async fn find_session(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<SessionRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        session_columns!(),
        " FROM sessions WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_session).transpose()
}

/// The live session in a rotation lineage, if there is one.
pub async fn find_live_session_in_family(
    conn: &mut Conn,
    family_id: Uuid,
) -> sqlx::Result<Option<SessionRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        session_columns!(),
        " FROM sessions
         WHERE family_id = $1 AND revoked_at IS NULL AND expires_at > now()
         ORDER BY created_at DESC
         LIMIT 1"
    ))
    .bind(family_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_session).transpose()
}

pub async fn touch_session(conn: &mut Conn, id: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE sessions SET last_used_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;

    Ok(())
}

pub async fn revoke_session(conn: &mut Conn, id: Uuid, reason: RevokeReason) -> sqlx::Result<bool> {
    let result = sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoke_reason = $2
         WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(reason.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected() == 1)
}

/// Revoke every session in a rotation lineage.
///
/// This is the response to a replayed refresh token: if one copy of the chain is
/// in the wrong hands, every session descended from it is suspect.
pub async fn revoke_session_family(
    conn: &mut Conn,
    family_id: Uuid,
    reason: RevokeReason,
) -> sqlx::Result<u64> {
    let result = sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoke_reason = $2
         WHERE family_id = $1 AND revoked_at IS NULL",
    )
    .bind(family_id)
    .bind(reason.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected())
}

pub async fn revoke_all_sessions(
    conn: &mut Conn,
    user_id: Uuid,
    reason: RevokeReason,
) -> sqlx::Result<u64> {
    let result = sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoke_reason = $2
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .bind(reason.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected())
}

pub async fn revoke_other_sessions(
    conn: &mut Conn,
    user_id: Uuid,
    current_session_id: Uuid,
    reason: RevokeReason,
) -> sqlx::Result<u64> {
    let result = sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoke_reason = $3
         WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .bind(current_session_id)
    .bind(reason.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected())
}

pub async fn list_sessions(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<Vec<SessionRow>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        session_columns!(),
        " FROM sessions
         WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now()
         ORDER BY created_at DESC"
    ))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_session).collect()
}

/// Delete sessions that ended long enough ago that nobody will ask about them.
pub async fn delete_stale_sessions(conn: &mut Conn, older_than_days: i32) -> sqlx::Result<u64> {
    let result = sqlx::query(
        "DELETE FROM sessions
         WHERE (revoked_at IS NOT NULL AND revoked_at < now() - make_interval(days => $1))
            OR (expires_at < now() - make_interval(days => $1))",
    )
    .bind(older_than_days)
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected())
}

// ─── Auth identities ──────────────────────────────────────────────────────────

/// An authentication method row.
#[derive(Debug, Clone)]
pub struct IdentityRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub provider: IdentityProvider,
    pub provider_subject: Option<String>,
    pub password_hash: Option<String>,
    pub wallet_id: Option<Uuid>,
    pub email: Option<String>,
    pub email_verified_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

fn map_identity(row: &sqlx::postgres::PgRow) -> Result<IdentityRow, sqlx::Error> {
    let provider: String = row.try_get("provider")?;

    Ok(IdentityRow {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        provider: IdentityProvider::from_str(&provider)
            .map_err(|_| sqlx::Error::Decode(format!("unknown provider `{provider}`").into()))?,
        provider_subject: row.try_get("provider_subject")?,
        password_hash: row.try_get("password_hash")?,
        wallet_id: row.try_get("wallet_id")?,
        email: row.try_get("email")?,
        email_verified_at: row.try_get("email_verified_at")?,
        last_used_at: row.try_get("last_used_at")?,
        created_at: row.try_get("created_at")?,
    })
}

pub async fn insert_password_identity(
    conn: &mut Conn,
    id: Uuid,
    user_id: Uuid,
    email: &str,
    password_hash: &str,
    email_verified_at: Option<DateTime<Utc>>,
) -> sqlx::Result<IdentityRow> {
    let row = sqlx::query(concat!(
        "INSERT INTO auth_identities
             (id, user_id, provider, email, email_verified_at, password_hash)
         VALUES ($1, $2, 'password', lower($3), $4, $5)
         RETURNING ",
        identity_columns!()
    ))
    .bind(id)
    .bind(user_id)
    .bind(email)
    .bind(email_verified_at)
    .bind(password_hash)
    .fetch_one(&mut *conn)
    .await?;

    map_identity(&row)
}

pub async fn insert_google_identity(
    conn: &mut Conn,
    id: Uuid,
    user_id: Uuid,
    subject: &str,
    email: Option<&str>,
    email_verified_at: Option<DateTime<Utc>>,
    metadata: serde_json::Value,
) -> sqlx::Result<IdentityRow> {
    let row = sqlx::query(concat!(
        "INSERT INTO auth_identities
             (id, user_id, provider, provider_subject, email, email_verified_at, metadata)
         VALUES ($1, $2, 'google', $3, lower($4), $5, $6)
         RETURNING ",
        identity_columns!()
    ))
    .bind(id)
    .bind(user_id)
    .bind(subject)
    .bind(email)
    .bind(email_verified_at)
    .bind(sqlx::types::Json(metadata))
    .fetch_one(&mut *conn)
    .await?;

    map_identity(&row)
}

/// Record a wallet as a way in.
///
/// `provider_subject` is left null. The address lives on the wallet row and
/// `wallet_id` is the link, so storing it here too would be a second copy of one
/// fact — and the shape constraint refuses it outright, because a wallet identity
/// is defined by the wallet it points at and not by a subject of its own.
pub async fn insert_wallet_identity(
    conn: &mut Conn,
    id: Uuid,
    user_id: Uuid,
    wallet_id: Uuid,
) -> sqlx::Result<IdentityRow> {
    let row = sqlx::query(concat!(
        "INSERT INTO auth_identities (id, user_id, provider, wallet_id)
         VALUES ($1, $2, 'wallet', $3)
         RETURNING ",
        identity_columns!()
    ))
    .bind(id)
    .bind(user_id)
    .bind(wallet_id)
    .fetch_one(&mut *conn)
    .await?;

    map_identity(&row)
}

pub async fn find_identity_by_email(
    conn: &mut Conn,
    email: &str,
) -> sqlx::Result<Option<IdentityRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        identity_columns!(),
        " FROM auth_identities
         WHERE provider IN ('password', 'google') AND email = lower($1)
         LIMIT 1"
    ))
    .bind(email)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_identity).transpose()
}

pub async fn find_identity_by_email_and_provider(
    conn: &mut Conn,
    email: &str,
    provider: IdentityProvider,
) -> sqlx::Result<Option<IdentityRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        identity_columns!(),
        " FROM auth_identities
         WHERE provider = $1 AND email = lower($2)"
    ))
    .bind(provider.as_str())
    .bind(email)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_identity).transpose()
}

pub async fn find_identity_by_user_and_provider(
    conn: &mut Conn,
    user_id: Uuid,
    provider: IdentityProvider,
) -> sqlx::Result<Option<IdentityRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        identity_columns!(),
        " FROM auth_identities
         WHERE user_id = $1 AND provider = $2"
    ))
    .bind(user_id)
    .bind(provider.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_identity).transpose()
}

pub async fn lock_user(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<bool> {
    Ok(sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?
        .is_some())
}

pub async fn update_password_hash(
    conn: &mut Conn,
    user_id: Uuid,
    identity_id: Uuid,
    password_hash: &str,
) -> sqlx::Result<bool> {
    let result = sqlx::query(
        "UPDATE auth_identities SET password_hash = $3
         WHERE id = $1 AND user_id = $2 AND provider = 'password'",
    )
    .bind(identity_id)
    .bind(user_id)
    .bind(password_hash)
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected() == 1)
}

pub async fn find_identity_by_subject(
    conn: &mut Conn,
    provider: IdentityProvider,
    subject: &str,
) -> sqlx::Result<Option<IdentityRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        identity_columns!(),
        " FROM auth_identities
         WHERE provider = $1 AND provider_subject = $2"
    ))
    .bind(provider.as_str())
    .bind(subject)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_identity).transpose()
}

pub async fn find_identity_by_wallet(
    conn: &mut Conn,
    wallet_id: Uuid,
) -> sqlx::Result<Option<IdentityRow>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        identity_columns!(),
        " FROM auth_identities WHERE wallet_id = $1"
    ))
    .bind(wallet_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_identity).transpose()
}

pub async fn list_identities(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<Vec<IdentityRow>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        identity_columns!(),
        " FROM auth_identities
         WHERE user_id = $1 ORDER BY created_at"
    ))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_identity).collect()
}

pub async fn count_identities(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM auth_identities WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await
}

pub async fn delete_identity(conn: &mut Conn, id: Uuid, user_id: Uuid) -> sqlx::Result<bool> {
    let result = sqlx::query("DELETE FROM auth_identities WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(&mut *conn)
        .await?;

    Ok(result.rows_affected() == 1)
}

pub async fn touch_identity(conn: &mut Conn, id: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE auth_identities SET last_used_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;

    Ok(())
}

pub async fn mark_user_identities_email_verified(
    conn: &mut Conn,
    user_id: Uuid,
    email: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE auth_identities SET email_verified_at = COALESCE(email_verified_at, now())
         WHERE user_id = $1 AND email = lower($2)",
    )
    .bind(user_id)
    .bind(email)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

// ─── Single-use tokens ────────────────────────────────────────────────────────

/// Store a hashed single-use token.
///
/// Any outstanding token of the same purpose is consumed first, so that a second
/// "forgot password" click invalidates the first link rather than leaving two
/// live tokens.
pub async fn insert_verification_token(
    conn: &mut Conn,
    id: Uuid,
    user_id: Uuid,
    purpose: VerificationTokenPurpose,
    token_hash: &str,
    target_email: Option<&str>,
    expires_at: DateTime<Utc>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE verification_tokens SET consumed_at = now()
         WHERE user_id = $1 AND purpose = $2 AND consumed_at IS NULL",
    )
    .bind(user_id)
    .bind(purpose.as_str())
    .execute(&mut *conn)
    .await?;

    sqlx::query(
        "INSERT INTO verification_tokens (id, user_id, purpose, token_hash, target_email, expires_at)
         VALUES ($1, $2, $3, $4, lower($5), $6)",
    )
    .bind(id)
    .bind(user_id)
    .bind(purpose.as_str())
    .bind(token_hash)
    .bind(target_email)
    .bind(expires_at)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// A token row, read back.
#[derive(Debug, Clone)]
pub struct VerificationTokenRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub purpose: VerificationTokenPurpose,
    pub target_email: Option<String>,
    pub expires_at: DateTime<Utc>,
}

/// A token by its hash, whatever its state.
///
/// Used to tell "this link was already used" apart from "this link is not ours".
/// The first is somebody opening their own confirmation link twice, which is not
/// a failure and should not be treated as one. The second is a bad link.
pub async fn find_verification_token(
    conn: &mut Conn,
    token_hash: &str,
    purpose: VerificationTokenPurpose,
) -> sqlx::Result<Option<VerificationTokenRow>> {
    let row = sqlx::query(
        "SELECT id, user_id, purpose, target_email, expires_at
         FROM verification_tokens WHERE token_hash = $1 AND purpose = $2",
    )
    .bind(token_hash)
    .bind(purpose.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.map(|row| {
        let purpose: String = row.try_get("purpose")?;

        Ok(VerificationTokenRow {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            purpose: VerificationTokenPurpose::from_str(&purpose)
                .map_err(|_| sqlx::Error::Decode(format!("unknown purpose `{purpose}`").into()))?,
            target_email: row.try_get("target_email")?,
            expires_at: row.try_get("expires_at")?,
        })
    })
    .transpose()
}

/// Consume a token, returning it only if it was valid and unused.
///
/// The update and the check are one statement, so two concurrent requests cannot
/// both consume the same token — one of them updates zero rows.
pub async fn consume_verification_token(
    conn: &mut Conn,
    token_hash: &str,
    purpose: VerificationTokenPurpose,
) -> sqlx::Result<Option<VerificationTokenRow>> {
    let row = sqlx::query(
        "UPDATE verification_tokens SET consumed_at = now()
         WHERE token_hash = $1 AND purpose = $2 AND consumed_at IS NULL AND expires_at > now()
         RETURNING id, user_id, purpose, target_email, expires_at",
    )
    .bind(token_hash)
    .bind(purpose.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.map(|row| {
        let purpose: String = row.try_get("purpose")?;

        Ok(VerificationTokenRow {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            purpose: VerificationTokenPurpose::from_str(&purpose)
                .map_err(|_| sqlx::Error::Decode(format!("unknown purpose `{purpose}`").into()))?,
            target_email: row.try_get("target_email")?,
            expires_at: row.try_get("expires_at")?,
        })
    })
    .transpose()
}
