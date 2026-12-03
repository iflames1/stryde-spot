//! Wallet persistence.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::Row;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::platform::db::Conn;

macro_rules! wallet_columns {
    () => {
        "id, user_id, chain_family, chain_id, address, label, is_primary, \
         verified_at, verification_method, last_seen_at, created_at"
    };
}

/// A wallet owned by an account.
///
/// Chain-aware, and never a private key. Uniqueness is per chain *family*, not
/// per chain id, because an EVM address is derived from the same key on every EVM
/// chain — see `docs/decisions.md`.
#[derive(Debug, Clone)]
pub struct Wallet {
    pub id: Uuid,
    pub user_id: Uuid,
    pub chain_family: String,
    pub chain_id: i64,
    pub address: String,
    pub label: Option<String>,
    pub is_primary: bool,
    pub verified_at: DateTime<Utc>,
    pub verification_method: String,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl Wallet {
    pub fn short_address(&self) -> String {
        crate::modules::auth::service::short_address(&self.address)
    }
}

/// The public shape of a wallet.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WalletView {
    pub id: Uuid,
    pub chain_id: i64,
    pub address: String,
    /// Abbreviated for display. The full address is in `address`.
    pub short_address: String,
    pub label: Option<String>,
    pub is_primary: bool,
    pub verified: bool,
    pub created_at: DateTime<Utc>,
}

impl From<&Wallet> for WalletView {
    fn from(wallet: &Wallet) -> Self {
        Self {
            id: wallet.id,
            chain_id: wallet.chain_id,
            address: wallet.address.clone(),
            short_address: wallet.short_address(),
            label: wallet.label.clone(),
            is_primary: wallet.is_primary,
            verified: true,
            created_at: wallet.created_at,
        }
    }
}

fn map_wallet(row: &sqlx::postgres::PgRow) -> Result<Wallet, sqlx::Error> {
    Ok(Wallet {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        chain_family: row.try_get("chain_family")?,
        chain_id: row.try_get("chain_id")?,
        address: row.try_get("address")?,
        label: row.try_get("label")?,
        is_primary: row.try_get("is_primary")?,
        verified_at: row.try_get("verified_at")?,
        verification_method: row.try_get("verification_method")?,
        last_seen_at: row.try_get("last_seen_at")?,
        created_at: row.try_get("created_at")?,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn insert(
    conn: &mut Conn,
    id: Uuid,
    user_id: Uuid,
    chain_id: u64,
    address: &str,
    label: Option<&str>,
    is_primary: bool,
) -> sqlx::Result<Wallet> {
    let row = sqlx::query(concat!(
        "INSERT INTO wallets
             (id, user_id, chain_family, chain_id, address, label, is_primary,
              verified_at, verification_method)
         VALUES ($1, $2, 'evm', $3, lower($4), $5, $6, now(), 'siwe_signature')
         RETURNING ",
        wallet_columns!()
    ))
    .bind(id)
    .bind(user_id)
    .bind(chain_id as i64)
    .bind(address)
    .bind(label)
    .bind(is_primary)
    .fetch_one(&mut *conn)
    .await?;

    map_wallet(&row)
}

pub async fn find_by_id(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<Wallet>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        wallet_columns!(),
        " FROM wallets WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_wallet).transpose()
}

/// Find a wallet by address.
///
/// Matches on the chain family, ignoring the chain id the caller passed, because
/// the same address on another EVM chain is the same owner. Accepting the chain
/// id here would let one wallet be claimed twice.
pub async fn find_by_address(
    conn: &mut Conn,
    _chain_id: u64,
    address: &str,
) -> sqlx::Result<Option<Wallet>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        wallet_columns!(),
        " FROM wallets
         WHERE chain_family = 'evm' AND address = lower($1)
         LIMIT 1"
    ))
    .bind(address)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_wallet).transpose()
}

pub async fn list_for_user(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<Vec<Wallet>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        wallet_columns!(),
        " FROM wallets
         WHERE user_id = $1
         ORDER BY is_primary DESC, created_at"
    ))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_wallet).collect()
}

pub async fn count_for_user(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM wallets WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await
}

pub async fn mark_seen(conn: &mut Conn, id: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE wallets SET last_seen_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;

    Ok(())
}

/// Make one wallet the user's primary.
///
/// Clears the flag on the others first, because `wallets_one_primary_per_user` is
/// a partial unique index and setting a second primary would violate it.
pub async fn set_primary(conn: &mut Conn, user_id: Uuid, wallet_id: Uuid) -> sqlx::Result<bool> {
    sqlx::query("UPDATE wallets SET is_primary = false WHERE user_id = $1 AND is_primary")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;

    let result = sqlx::query("UPDATE wallets SET is_primary = true WHERE id = $1 AND user_id = $2")
        .bind(wallet_id)
        .bind(user_id)
        .execute(&mut *conn)
        .await?;

    Ok(result.rows_affected() == 1)
}

pub async fn update_label(
    conn: &mut Conn,
    user_id: Uuid,
    wallet_id: Uuid,
    label: Option<&str>,
) -> sqlx::Result<Option<Wallet>> {
    let row = sqlx::query(concat!(
        "UPDATE wallets SET label = $3 WHERE id = $1 AND user_id = $2 RETURNING ",
        wallet_columns!()
    ))
    .bind(wallet_id)
    .bind(user_id)
    .bind(label)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_wallet).transpose()
}

pub async fn delete(conn: &mut Conn, user_id: Uuid, wallet_id: Uuid) -> sqlx::Result<bool> {
    let result = sqlx::query("DELETE FROM wallets WHERE id = $1 AND user_id = $2")
        .bind(wallet_id)
        .bind(user_id)
        .execute(&mut *conn)
        .await?;

    Ok(result.rows_affected() == 1)
}

/// The address a reward should be sent to: the primary wallet, else the newest.
pub async fn payout_wallet(conn: &mut Conn, user_id: Uuid) -> sqlx::Result<Option<Wallet>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        wallet_columns!(),
        " FROM wallets
         WHERE user_id = $1
         ORDER BY is_primary DESC, created_at DESC
         LIMIT 1"
    ))
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_wallet).transpose()
}

/// Select the contributor's preferred payout wallet unless it funded this task.
pub async fn payout_wallet_avoiding(
    conn: &mut Conn,
    user_id: Uuid,
    excluded_address: &str,
) -> sqlx::Result<Option<Wallet>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        wallet_columns!(),
        " FROM wallets
         WHERE user_id = $1 AND lower(address) <> lower($2)
         ORDER BY is_primary DESC, created_at DESC
         LIMIT 1"
    ))
    .bind(user_id)
    .bind(excluded_address)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_wallet).transpose()
}
