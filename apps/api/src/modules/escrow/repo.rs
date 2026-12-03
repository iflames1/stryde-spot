//! Escrow persistence.
//!
//! The task row is a cached observation of the contract, plus the application
//! facts the contract cannot know: which user funded it and which submission each
//! paid place belongs to. The transaction and slot tables are append-only once a
//! payout is confirmed.

use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::EscrowState;
use crate::error::{AppError, codes};
use crate::platform::db::Conn;

macro_rules! escrow_columns {
    () => {
        "id, stryde_id, chain_id, contract_address, token_address, token_decimals, \
         task_key, amount_per_slot::text AS amount_per_slot, slots, paid_slots, \
         operator_may_pay, funder_user_id, funder_address, state, funded_at, funded_block, \
         last_synced_block, last_synced_at, created_at, updated_at"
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
    pub amount_per_slot: String,
    pub slots: i32,
    pub paid_slots: i32,
    pub operator_may_pay: bool,
    pub funder_user_id: Uuid,
    pub funder_address: String,
    pub state: EscrowState,
    pub funded_at: Option<DateTime<Utc>>,
    pub funded_block: Option<i64>,
    pub last_synced_block: Option<i64>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl EscrowTask {
    /// How many places remain unpaid.
    pub fn slots_remaining(&self) -> i32 {
        (self.slots - self.paid_slots).max(0)
    }
}

#[derive(Debug, Clone)]
pub struct EscrowTransaction {
    pub id: Uuid,
    pub escrow_task_id: Uuid,
    pub chain_id: i64,
    pub tx_hash: String,
    pub kind: crate::domain::EscrowTransactionKind,
    pub block_number: i64,
    pub from_address: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// One paid place.
#[derive(Debug, Clone)]
pub struct EscrowSlot {
    pub id: Uuid,
    pub escrow_task_id: Uuid,
    pub slot_index: i32,
    pub contributor_user_id: Uuid,
    pub contributor_address: String,
    pub submission_id: Uuid,
    pub evidence_hash: String,
    pub state: String,
    pub tx_hash: Option<String>,
    pub signed_transaction: Option<String>,
    pub paid_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct Observation {
    pub state: Option<EscrowState>,
    pub funder_address: Option<String>,
    pub funded_at: Option<DateTime<Utc>>,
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
    pub amount_per_slot: String,
    pub slots: i32,
    pub operator_may_pay: bool,
    pub funder_user_id: Uuid,
    pub funder_address: String,
}

fn decode_state(value: &str) -> Result<EscrowState, sqlx::Error> {
    EscrowState::from_str(value)
        .map_err(|_| sqlx::Error::Decode(format!("unknown escrow state `{value}`").into()))
}

fn map_task(row: &sqlx::postgres::PgRow) -> Result<EscrowTask, sqlx::Error> {
    let state: String = row.try_get("state")?;

    Ok(EscrowTask {
        id: row.try_get("id")?,
        stryde_id: row.try_get("stryde_id")?,
        chain_id: row.try_get("chain_id")?,
        contract_address: row.try_get("contract_address")?,
        token_address: row.try_get("token_address")?,
        token_decimals: row.try_get("token_decimals")?,
        task_key: row.try_get("task_key")?,
        amount_per_slot: row.try_get("amount_per_slot")?,
        slots: row.try_get("slots")?,
        paid_slots: row.try_get("paid_slots")?,
        operator_may_pay: row.try_get("operator_may_pay")?,
        funder_user_id: row.try_get("funder_user_id")?,
        funder_address: row.try_get("funder_address")?,
        state: decode_state(&state)?,
        funded_at: row.try_get("funded_at")?,
        funded_block: row.try_get("funded_block")?,
        last_synced_block: row.try_get("last_synced_block")?,
        last_synced_at: row.try_get("last_synced_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub async fn find_by_stryde(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<Option<EscrowTask>> {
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

pub async fn lock_by_stryde(conn: &mut Conn, stryde_id: Uuid) -> sqlx::Result<Option<EscrowTask>> {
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

pub async fn insert(conn: &mut Conn, new: &NewEscrowTask) -> sqlx::Result<EscrowTask> {
    let row = sqlx::query(concat!(
        "INSERT INTO escrow_tasks
             (id, stryde_id, chain_id, contract_address, token_address, token_decimals,
              task_key, amount_per_slot, slots, operator_may_pay, funder_user_id, funder_address)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::numeric, $9, $10, $11, $12)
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
    .bind(&new.amount_per_slot)
    .bind(new.slots)
    .bind(new.operator_may_pay)
    .bind(new.funder_user_id)
    .bind(&new.funder_address)
    .fetch_one(&mut *conn)
    .await?;

    map_task(&row)
}

/// Re-bind an unfunded preparation to the current contract and amounts.
#[allow(clippy::too_many_arguments)]
pub async fn rebind(
    conn: &mut Conn,
    id: Uuid,
    chain_id: i64,
    contract_address: &str,
    token_address: &str,
    token_decimals: i16,
    amount_per_slot: &str,
    slots: i32,
    operator_may_pay: bool,
    funder_user_id: Uuid,
    funder_address: &str,
) -> sqlx::Result<EscrowTask> {
    let row = sqlx::query(concat!(
        "UPDATE escrow_tasks SET
             chain_id = $2, contract_address = $3, token_address = $4, token_decimals = $5,
             amount_per_slot = $6::numeric, slots = $7, operator_may_pay = $8,
             funder_user_id = $9, funder_address = $10
         WHERE id = $1 AND state = 'awaiting_funding'
         RETURNING ",
        escrow_columns!()
    ))
    .bind(id)
    .bind(chain_id)
    .bind(contract_address)
    .bind(token_address)
    .bind(token_decimals)
    .bind(amount_per_slot)
    .bind(slots)
    .bind(operator_may_pay)
    .bind(funder_user_id)
    .bind(funder_address)
    .fetch_one(&mut *conn)
    .await?;

    map_task(&row)
}

pub async fn observe(
    conn: &mut Conn,
    id: Uuid,
    observation: &Observation,
) -> sqlx::Result<EscrowTask> {
    let row = sqlx::query(concat!(
        "UPDATE escrow_tasks SET
             state = COALESCE($2, state),
             funder_address = COALESCE($3, funder_address),
             funded_at = COALESCE($4, funded_at),
             funded_block = COALESCE($5, funded_block),
             last_synced_block = COALESCE($6, last_synced_block),
             last_synced_at = now()
         WHERE id = $1
         RETURNING ",
        escrow_columns!()
    ))
    .bind(id)
    .bind(observation.state.map(|state| state.as_str()))
    .bind(observation.funder_address.as_deref())
    .bind(observation.funded_at)
    .bind(observation.funded_block)
    .bind(observation.last_synced_block)
    .fetch_one(&mut *conn)
    .await?;

    map_task(&row)
}

/// Persist a signed payout before broadcasting it so a retry can resend the
/// exact same transaction.
pub async fn set_slot_signed_transaction(
    conn: &mut Conn,
    slot_id: Uuid,
    tx_hash: &str,
    signed_transaction: &str,
) -> sqlx::Result<bool> {
    let result = sqlx::query(
        "UPDATE escrow_slots
         SET tx_hash = $2, signed_transaction = $3
         WHERE id = $1 AND state = 'reserved'
           AND (tx_hash IS NULL OR tx_hash = $2)
           AND (signed_transaction IS NULL OR signed_transaction = $3)",
    )
    .bind(slot_id)
    .bind(tx_hash)
    .bind(signed_transaction)
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected() == 1)
}

/// Repair an unbroadcast payout slot when its recipient is the task funder.
pub async fn update_reserved_slot_recipient(
    conn: &mut Conn,
    slot_id: Uuid,
    contributor_address: &str,
) -> sqlx::Result<bool> {
    let result = sqlx::query(
        "UPDATE escrow_slots
         SET contributor_address = lower($2)
         WHERE id = $1 AND state = 'reserved'
           AND tx_hash IS NULL AND signed_transaction IS NULL",
    )
    .bind(slot_id)
    .bind(contributor_address)
    .execute(&mut *conn)
    .await?;

    Ok(result.rows_affected() == 1)
}

/// Serialize nonce allocation for an operator account across worker instances.
pub async fn lock_operator_nonce(
    conn: &mut Conn,
    chain_id: i64,
    operator_address: &str,
) -> sqlx::Result<()> {
    let lock_key = format!("{chain_id}:{operator_address}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(lock_key)
        .fetch_one(&mut *conn)
        .await?;

    Ok(())
}

/// Reserve a nonce above both the chain's pending nonce and previous reservations.
pub async fn reserve_operator_nonce(
    conn: &mut Conn,
    chain_id: i64,
    operator_address: &str,
    chain_pending_nonce: i64,
) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "INSERT INTO escrow_operator_nonces (chain_id, operator_address, next_nonce)
         VALUES ($1, $2, $3 + 1)
         ON CONFLICT (chain_id, operator_address) DO UPDATE
         SET next_nonce = GREATEST(
                 escrow_operator_nonces.next_nonce,
                 EXCLUDED.next_nonce - 1
             ) + 1,
             updated_at = now()
         RETURNING next_nonce - 1",
    )
    .bind(chain_id)
    .bind(operator_address)
    .bind(chain_pending_nonce)
    .fetch_one(&mut *conn)
    .await
}

/// Record one confirmed place.
pub async fn mark_slot_paid(
    conn: &mut Conn,
    task_id: Uuid,
    slot_index: i32,
    tx_hash: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE escrow_slots
         SET state = 'paid', tx_hash = $3, paid_at = now()
         WHERE escrow_task_id = $1 AND slot_index = $2 AND state = 'reserved'",
    )
    .bind(task_id)
    .bind(slot_index)
    .bind(tx_hash)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// Bump the paid counter, and settle the task when it fills.
pub async fn increment_paid_slots(conn: &mut Conn, task_id: Uuid) -> sqlx::Result<EscrowTask> {
    let row = sqlx::query(concat!(
        "UPDATE escrow_tasks SET
             paid_slots = paid_slots + 1,
             state = CASE WHEN paid_slots + 1 >= slots THEN 'settled' ELSE state END
         WHERE id = $1
         RETURNING ",
        escrow_columns!()
    ))
    .bind(task_id)
    .fetch_one(&mut *conn)
    .await?;

    map_task(&row)
}

// ─── Slots ────────────────────────────────────────────────────────────────────

macro_rules! slot_columns {
    () => {
        "id, escrow_task_id, slot_index, contributor_user_id, contributor_address, \
         submission_id, evidence_hash, state, tx_hash, signed_transaction, paid_at, created_at"
    };
}

fn map_slot(row: &sqlx::postgres::PgRow) -> Result<EscrowSlot, sqlx::Error> {
    Ok(EscrowSlot {
        id: row.try_get("id")?,
        escrow_task_id: row.try_get("escrow_task_id")?,
        slot_index: row.try_get("slot_index")?,
        contributor_user_id: row.try_get("contributor_user_id")?,
        contributor_address: row.try_get("contributor_address")?,
        submission_id: row.try_get("submission_id")?,
        evidence_hash: row.try_get("evidence_hash")?,
        state: row.try_get("state")?,
        tx_hash: row.try_get("tx_hash")?,
        signed_transaction: row.try_get("signed_transaction")?,
        paid_at: row.try_get("paid_at")?,
        created_at: row.try_get("created_at")?,
    })
}

/// The lowest place index that is not allocated yet.
pub async fn next_free_slot(conn: &mut Conn, task_id: Uuid) -> sqlx::Result<Option<i32>> {
    let used: Vec<i32> =
        sqlx::query_scalar("SELECT slot_index FROM escrow_slots WHERE escrow_task_id = $1")
            .bind(task_id)
            .fetch_all(&mut *conn)
            .await?;

    Ok((0..32).find(|index| !used.contains(index)))
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_slot(
    conn: &mut Conn,
    id: Uuid,
    task_id: Uuid,
    slot_index: i32,
    contributor_user_id: Uuid,
    contributor_address: &str,
    submission_id: Uuid,
    evidence_hash: &str,
) -> sqlx::Result<EscrowSlot> {
    let row = sqlx::query(concat!(
        "INSERT INTO escrow_slots
             (id, escrow_task_id, slot_index, contributor_user_id, contributor_address,
              submission_id, evidence_hash)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING ",
        slot_columns!()
    ))
    .bind(id)
    .bind(task_id)
    .bind(slot_index)
    .bind(contributor_user_id)
    .bind(contributor_address)
    .bind(submission_id)
    .bind(evidence_hash)
    .fetch_one(&mut *conn)
    .await?;

    map_slot(&row)
}

pub async fn find_slot(
    conn: &mut Conn,
    task_id: Uuid,
    slot_index: i32,
) -> sqlx::Result<Option<EscrowSlot>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        slot_columns!(),
        " FROM escrow_slots WHERE escrow_task_id = $1 AND slot_index = $2"
    ))
    .bind(task_id)
    .bind(slot_index)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_slot).transpose()
}

pub async fn find_slot_for_submission(
    conn: &mut Conn,
    submission_id: Uuid,
) -> sqlx::Result<Option<EscrowSlot>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        slot_columns!(),
        " FROM escrow_slots WHERE submission_id = $1"
    ))
    .bind(submission_id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_slot).transpose()
}

pub async fn list_slots(conn: &mut Conn, task_id: Uuid) -> sqlx::Result<Vec<EscrowSlot>> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        slot_columns!(),
        " FROM escrow_slots WHERE escrow_task_id = $1 ORDER BY slot_index"
    ))
    .bind(task_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_slot).collect()
}

pub async fn count_slots(conn: &mut Conn, task_id: Uuid) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM escrow_slots WHERE escrow_task_id = $1")
        .bind(task_id)
        .fetch_one(&mut *conn)
        .await
}

// ─── Transactions ─────────────────────────────────────────────────────────────

fn map_transaction(row: &sqlx::postgres::PgRow) -> Result<EscrowTransaction, sqlx::Error> {
    let kind: String = row.try_get("kind")?;

    Ok(EscrowTransaction {
        id: row.try_get("id")?,
        escrow_task_id: row.try_get("escrow_task_id")?,
        chain_id: row.try_get("chain_id")?,
        tx_hash: row.try_get("tx_hash")?,
        kind: crate::domain::EscrowTransactionKind::from_str(&kind)
            .map_err(|_| sqlx::Error::Decode(format!("unknown escrow kind `{kind}`").into()))?,
        block_number: row.try_get("block_number")?,
        from_address: row.try_get("from_address")?,
        created_at: row.try_get("created_at")?,
    })
}

pub async fn find_transaction(
    conn: &mut Conn,
    task_id: Uuid,
    kind: crate::domain::EscrowTransactionKind,
) -> sqlx::Result<Option<EscrowTransaction>> {
    let row = sqlx::query(
        "SELECT id, escrow_task_id, chain_id, tx_hash, kind, block_number, from_address, created_at
         FROM escrow_transactions WHERE escrow_task_id = $1 AND kind = $2
         ORDER BY created_at LIMIT 1",
    )
    .bind(task_id)
    .bind(kind.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_transaction).transpose()
}

pub async fn find_transaction_by_hash(
    conn: &mut Conn,
    chain_id: i64,
    tx_hash: &str,
) -> sqlx::Result<Option<EscrowTransaction>> {
    let row = sqlx::query(
        "SELECT id, escrow_task_id, chain_id, tx_hash, kind, block_number, from_address, created_at
         FROM escrow_transactions WHERE chain_id = $1 AND tx_hash = $2",
    )
    .bind(chain_id)
    .bind(tx_hash.to_ascii_lowercase())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_transaction).transpose()
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_transaction(
    conn: &mut Conn,
    id: Uuid,
    task_id: Uuid,
    chain_id: i64,
    tx_hash: &str,
    kind: crate::domain::EscrowTransactionKind,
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
    .bind(task_id)
    .bind(chain_id)
    .bind(tx_hash.to_ascii_lowercase())
    .bind(kind.as_str())
    .bind(block_number)
    .bind(from_address.map(str::to_ascii_lowercase))
    .fetch_one(&mut *conn)
    .await?;

    map_transaction(&row)
}

pub async fn list_transactions(
    conn: &mut Conn,
    task_id: Uuid,
) -> sqlx::Result<Vec<EscrowTransaction>> {
    let rows = sqlx::query(
        "SELECT id, escrow_task_id, chain_id, tx_hash, kind, block_number, from_address, created_at
         FROM escrow_transactions WHERE escrow_task_id = $1 ORDER BY created_at, id",
    )
    .bind(task_id)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_transaction).collect()
}

/// Translate a uniqueness violation from a slot insert into a readable refusal.
///
/// The service checks for a free place first; this exists for the race that
/// check cannot cover, where two approvals allocate the same index.
pub fn slot_conflict(error: &sqlx::Error) -> AppError {
    match error
        .as_database_error()
        .and_then(|database| database.constraint())
    {
        Some("escrow_slots_task_slot_key") => AppError::conflict(
            codes::ESCROW_STATE_CONFLICT,
            "That place has just been taken by another submission.",
        ),
        Some("escrow_slots_task_contributor_key") => AppError::conflict(
            codes::ESCROW_STATE_CONFLICT,
            "This contributor already holds a place on this Stryde.",
        ),
        _ => AppError::from(sqlx::Error::Protocol(error.to_string())),
    }
}
