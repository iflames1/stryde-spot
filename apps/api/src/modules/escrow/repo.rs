//! Escrow persistence.
//!
//! The task row is a cached observation of the contract, plus the application
//! facts the contract cannot know: which submission the evidence hash commits
//! to, which account owns the contributor address, and which user funded it.
//! The transaction table is append-only.

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{EscrowState, EscrowTransactionKind};
use crate::error::AppResult;
use crate::platform::db::Conn;

macro_rules! escrow_columns {
    () => {
        "id, stryde_id, chain_id, contract_address, token_address, token_decimals, \
         task_key, amount::text AS amount, funder_user_id, funder_address, \
         contributor_user_id, contributor_address, submission_id, evidence_hash, state, \
         funded_at, assigned_at, evidence_at, funded_block, last_synced_block, \
         last_synced_at, created_at, updated_at"
    };
}

#[derive(Debug, Clone)]
pub struct EscrowTask {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub chain_id: i64,
    pub contract_address: String,
    pub token_address: String,
    pub token_decimals: i16,
    pub task_key: String,
    pub amount: String,
    pub funder_user_id: Uuid,
    pub funder_address: String,
    pub contributor_user_id: Option<Uuid>,
    pub contributor_address: Option<String>,
    pub submission_id: Option<Uuid>,
    pub evidence_hash: Option<String>,
    pub state: EscrowState,
    pub funded_at: Option<DateTime<Utc>>,
    pub assigned_at: Option<DateTime<Utc>>,
    pub evidence_at: Option<DateTime<Utc>>,
    pub funded_block: Option<i64>,
    pub last_synced_block: Option<i64>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct EscrowTransaction {
    pub id: Uuid,
    pub escrow_task_id: Uuid,
    pub chain_id: i64,
    pub tx_hash: String,
    pub kind: EscrowTransactionKind,
    pub block_number: i64,
    pub from_address: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// The fields an observation may fill in.
#[derive(Debug, Clone, Default)]
pub struct Observation {
    pub state: Option<EscrowState>,
    pub funder_address: Option<String>,
    pub contributor_user_id: Option<Uuid>,
    pub contributor_address: Option<String>,
    pub submission_id: Option<Uuid>,
    pub evidence_hash: Option<String>,
    pub funded_at: Option<DateTime<Utc>>,
    pub assigned_at: Option<DateTime<Utc>>,
    pub evidence_at: Option<DateTime<Utc>>,
    pub funded_block: Option<i64>,
    pub last_synced_block: Option<i64>,
}

pub struct NewEscrowTask {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub chain_id: i64,
    pub contract_address: String,
    pub token_address: String,
    pub token_decimals: i16,
    pub task_key: String,
    pub amount: String,
    pub funder_user_id: Uuid,
    pub funder_address: String,
}

fn map_task(row: &sqlx::postgres::PgRow) -> AppResult<EscrowTask> {
    let state: String = row.try_get("state")?;

    Ok(EscrowTask {
        id: row.try_get("id")?,
        stryde_id: row.try_get("stryde_id")?,
        chain_id: row.try_get("chain_id")?,
        contract_address: row.try_get("contract_address")?,
        token_address: row.try_get("token_address")?,
        token_decimals: row.try_get("token_decimals")?,
        task_key: row.try_get("task_key")?,
        amount: row.try_get("amount")?,
        funder_user_id: row.try_get("funder_user_id")?,
        funder_address: row.try_get("funder_address")?,
        contributor_user_id: row.try_get("contributor_user_id")?,
        contributor_address: row.try_get("contributor_address")?,
        submission_id: row.try_get("submission_id")?,
        evidence_hash: row.try_get("evidence_hash")?,
        state: state.parse().map_err(|_| {
            crate::error::AppError::internal(anyhow::anyhow!("bad escrow state: {state}"))
        })?,
        funded_at: row.try_get("funded_at")?,
        assigned_at: row.try_get("assigned_at")?,
        evidence_at: row.try_get("evidence_at")?,
        funded_block: row.try_get("funded_block")?,
        last_synced_block: row.try_get("last_synced_block")?,
        last_synced_at: row.try_get("last_synced_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub async fn find_by_stryde(conn: &mut Conn, stryde_id: Uuid) -> AppResult<Option<EscrowTask>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        escrow_columns!(),
        " FROM escrow_tasks WHERE stryde_id = $1"
    ))
    .bind(stryde_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_task).transpose()
}

/// Lock the task row for an update.
///
/// Every write path takes this lock first, so two confirmations racing on the
/// same Stryde serialise and the second sees the first's state.
pub async fn lock_by_stryde(conn: &mut Conn, stryde_id: Uuid) -> AppResult<Option<EscrowTask>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        escrow_columns!(),
        " FROM escrow_tasks WHERE stryde_id = $1 FOR UPDATE"
    ))
    .bind(stryde_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_task).transpose()
}

pub async fn insert(conn: &mut Conn, new: &NewEscrowTask) -> AppResult<EscrowTask> {
    let row = sqlx::query(concat!(
        "INSERT INTO escrow_tasks
             (id, stryde_id, chain_id, contract_address, token_address, token_decimals,
              task_key, amount, funder_user_id, funder_address)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::numeric, $9, $10)
         RETURNING ",
        escrow_columns!()
    ))
    .bind(new.id)
    .bind(new.stryde_id)
    .bind(new.chain_id)
    .bind(&new.contract_address)
    .bind(&new.token_address)
    .bind(new.token_decimals)
    .bind(&new.task_key)
    .bind(&new.amount)
    .bind(new.funder_user_id)
    .bind(&new.funder_address)
    .fetch_one(&mut *conn)
    .await?;

    map_task(&row)
}

/// Point an unfunded preparation at the currently configured contract.
///
/// Only `awaiting_funding` rows may be rebound, and the caller checks that before
/// calling: a funded row's contract is the one holding its money.
#[allow(clippy::too_many_arguments)]
pub async fn rebind(
    conn: &mut Conn,
    id: Uuid,
    chain_id: i64,
    contract_address: &str,
    token_address: &str,
    token_decimals: i16,
    amount: &str,
    funder_user_id: Uuid,
    funder_address: &str,
) -> AppResult<EscrowTask> {
    let row = sqlx::query(concat!(
        "UPDATE escrow_tasks SET
             chain_id = $2,
             contract_address = $3,
             token_address = $4,
             token_decimals = $5,
             amount = $6::numeric,
             funder_user_id = $7,
             funder_address = $8
         WHERE id = $1 AND state = 'awaiting_funding'
         RETURNING ",
        escrow_columns!()
    ))
    .bind(id)
    .bind(chain_id)
    .bind(contract_address)
    .bind(token_address)
    .bind(token_decimals)
    .bind(amount)
    .bind(funder_user_id)
    .bind(funder_address)
    .fetch_one(&mut *conn)
    .await?;

    map_task(&row)
}

/// Save a verified observation.
///
/// `COALESCE` is deliberate: a reconciliation that only learned the state must
/// not erase the submission the evidence hash was tied to.
pub async fn observe(
    conn: &mut Conn,
    id: Uuid,
    observation: &Observation,
) -> AppResult<EscrowTask> {
    let row = sqlx::query(concat!(
        "UPDATE escrow_tasks SET
             state = COALESCE($2, state),
             funder_address = COALESCE($3, funder_address),
             contributor_user_id = COALESCE($4, contributor_user_id),
             contributor_address = COALESCE($5, contributor_address),
             submission_id = COALESCE($6, submission_id),
             evidence_hash = COALESCE($7, evidence_hash),
             funded_at = COALESCE($8, funded_at),
             assigned_at = COALESCE($9, assigned_at),
             evidence_at = COALESCE($10, evidence_at),
             funded_block = COALESCE($11, funded_block),
             last_synced_block = COALESCE($12, last_synced_block),
             last_synced_at = now()
         WHERE id = $1
         RETURNING ",
        escrow_columns!()
    ))
    .bind(id)
    .bind(observation.state.map(|state| state.as_str()))
    .bind(observation.funder_address.clone())
    .bind(observation.contributor_user_id)
    .bind(observation.contributor_address.clone())
    .bind(observation.submission_id)
    .bind(observation.evidence_hash.clone())
    .bind(observation.funded_at)
    .bind(observation.assigned_at)
    .bind(observation.evidence_at)
    .bind(observation.funded_block)
    .bind(observation.last_synced_block)
    .fetch_one(&mut *conn)
    .await?;

    map_task(&row)
}

pub async fn find_transaction(
    conn: &mut Conn,
    escrow_task_id: Uuid,
    kind: EscrowTransactionKind,
) -> AppResult<Option<EscrowTransaction>> {
    let row = sqlx::query(
        "SELECT id, escrow_task_id, chain_id, tx_hash, kind, block_number, from_address, created_at
         FROM escrow_transactions
         WHERE escrow_task_id = $1 AND kind = $2",
    )
    .bind(escrow_task_id)
    .bind(kind.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    Ok(row.as_ref().map(map_transaction).transpose()?)
}

/// Whether this transaction hash has already been recorded anywhere.
pub async fn find_transaction_by_hash(
    conn: &mut Conn,
    chain_id: i64,
    tx_hash: &str,
) -> AppResult<Option<EscrowTransaction>> {
    let row = sqlx::query(
        "SELECT id, escrow_task_id, chain_id, tx_hash, kind, block_number, from_address, created_at
         FROM escrow_transactions
         WHERE chain_id = $1 AND tx_hash = $2",
    )
    .bind(chain_id)
    .bind(tx_hash)
    .fetch_optional(&mut *conn)
    .await?;

    Ok(row.as_ref().map(map_transaction).transpose()?)
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_transaction(
    conn: &mut Conn,
    id: Uuid,
    escrow_task_id: Uuid,
    chain_id: i64,
    tx_hash: &str,
    kind: EscrowTransactionKind,
    block_number: i64,
    from_address: Option<&str>,
) -> sqlx::Result<EscrowTransaction> {
    let row = sqlx::query(
        "INSERT INTO escrow_transactions
             (id, escrow_task_id, chain_id, tx_hash, kind, block_number, from_address)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, escrow_task_id, chain_id, tx_hash, kind, block_number, from_address, created_at",
    )
    .bind(id)
    .bind(escrow_task_id)
    .bind(chain_id)
    .bind(tx_hash)
    .bind(kind.as_str())
    .bind(block_number)
    .bind(from_address)
    .fetch_one(&mut *conn)
    .await?;

    map_transaction(&row)
}

pub async fn list_transactions(
    conn: &mut Conn,
    escrow_task_id: Uuid,
) -> AppResult<Vec<EscrowTransaction>> {
    let rows = sqlx::query(
        "SELECT id, escrow_task_id, chain_id, tx_hash, kind, block_number, from_address, created_at
         FROM escrow_transactions
         WHERE escrow_task_id = $1
         ORDER BY block_number, created_at",
    )
    .bind(escrow_task_id)
    .fetch_all(&mut *conn)
    .await?;

    Ok(rows
        .iter()
        .map(map_transaction)
        .collect::<sqlx::Result<Vec<_>>>()?)
}

fn map_transaction(row: &sqlx::postgres::PgRow) -> sqlx::Result<EscrowTransaction> {
    let kind: String = row.try_get("kind")?;

    let kind = kind.parse().map_err(|_| {
        sqlx::Error::Decode(Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("bad escrow transaction kind: {kind}"),
        )))
    })?;

    Ok(EscrowTransaction {
        id: row.try_get("id")?,
        escrow_task_id: row.try_get("escrow_task_id")?,
        chain_id: row.try_get("chain_id")?,
        tx_hash: row.try_get("tx_hash")?,
        kind,
        block_number: row.try_get("block_number")?,
        from_address: row.try_get("from_address")?,
        created_at: row.try_get("created_at")?,
    })
}
