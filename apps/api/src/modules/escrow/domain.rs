//! The escrow wire format.
//!
//! Everything a Stryde and a contract agree on: the deterministic task id, the
//! evidence commitment, and the small amount of ABI encoding and decoding needed
//! to read the chain without pulling a contract-binding dependency into the API.
//!
//! The functions here are pure, which is what makes the hash a contributor's
//! approval commits to testable without a node.

use alloy_primitives::{U256, utils::keccak256};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{EscrowState, EscrowTransactionKind};
use crate::error::{AppError, AppResult};
use crate::modules::submissions::repo::Evidence;

/// `getTask(bytes32)`.
pub const GET_TASK_SIGNATURE: &str = "getTask(bytes32)";
/// `getSlot(bytes32,uint32)`.
pub const GET_SLOT_SIGNATURE: &str = "getSlot(bytes32,uint32)";
/// `fundTask(bytes32,uint256,uint32,bool)`.
pub const FUND_TASK_SIGNATURE: &str = "fundTask(bytes32,uint256,uint32,bool)";
/// `paySlot(bytes32,uint32,address,bytes32)`.
pub const PAY_SLOT_SIGNATURE: &str = "paySlot(bytes32,uint32,address,bytes32)";
/// `refundTask(bytes32)`.
pub const REFUND_TASK_SIGNATURE: &str = "refundTask(bytes32)";

/// `TaskFunded(bytes32,address,uint256,uint32,bool)`.
pub const TASK_FUNDED_SIGNATURE: &str = "TaskFunded(bytes32,address,uint256,uint32,bool)";
/// `SlotPaid(bytes32,uint32,address,bytes32,uint256)`.
pub const SLOT_PAID_SIGNATURE: &str = "SlotPaid(bytes32,uint32,address,bytes32,uint256)";
/// `TaskRefunded(bytes32,address,uint256)`.
pub const TASK_REFUNDED_SIGNATURE: &str = "TaskRefunded(bytes32,address,uint256)";

/// A task as the contract reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnChainTask {
    pub funder: String,
    pub amount_per_slot: String,
    pub slots: u32,
    pub paid_slots: u32,
    pub operator_may_pay: bool,
    pub state: EscrowState,
    pub funded_at: u64,
}

/// A confirmed log, decoded into the fields the service checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedEscrowEvent {
    pub kind: EscrowTransactionKind,
    pub task_key: String,
    pub tx_hash: String,
    pub block_number: u64,
    pub from_address: Option<String>,
    /// The address the event names as the recipient or payer.
    pub actor_address: Option<String>,
    pub amount: Option<String>,
    /// The place a `SlotPaid` event refers to.
    pub slot_index: Option<u32>,
    /// The evidence a `SlotPaid` event committed to.
    pub evidence_hash: Option<String>,
}

/// Derive the `bytes32` task id from a Stryde id.
///
/// Deterministic on purpose: a retried funding request, a reconciliation read and
/// the browser all compute the same value without a round trip.
pub fn task_key(stryde_id: Uuid) -> String {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(stryde_id.as_bytes());
    format!("0x{}", hex::encode(bytes))
}

pub fn is_bytes32(value: &str) -> bool {
    value.len() == 66
        && value.starts_with("0x")
        && value[2..].chars().all(|c| c.is_ascii_hexdigit())
}

pub fn is_address(value: &str) -> bool {
    value.len() == 42
        && value.starts_with("0x")
        && value[2..].chars().all(|c| c.is_ascii_hexdigit())
}

/// The digest of the evidence attached to a submission.
///
/// Canonical rather than a serialisation of whatever row order the database
/// happened to return: evidence is sorted by id, fields are separated so that
/// `"ab","c"` and `"a","bc"` cannot collide, and the payload is stable JSON.
pub fn evidence_digest(evidence: &[Evidence]) -> [u8; 32] {
    let mut sorted: Vec<&Evidence> = evidence.iter().collect();
    sorted.sort_by_key(|piece| piece.id);

    let mut hasher = Sha256::new();

    for piece in sorted {
        hasher.update(piece.kind.as_str().as_bytes());
        hasher.update([0x1f]);
        hasher.update(piece.uri.as_deref().unwrap_or("").as_bytes());
        hasher.update([0x1f]);
        hasher.update(piece.label.as_deref().unwrap_or("").as_bytes());
        hasher.update([0x1f]);
        hasher.update(
            serde_json::to_vec(&piece.payload)
                .unwrap_or_else(|_| b"null".to_vec())
                .as_slice(),
        );
        hasher.update([0x1e]);
    }

    hasher.finalize().into()
}

/// The commitment a payout anchors on-chain.
///
/// It covers the Stryde, the exact submission and its revision, and the evidence
/// digest, so an approval cannot be moved to a different revision after the fact.
pub fn evidence_hash(
    stryde_id: Uuid,
    submission_id: Uuid,
    revision: i32,
    digest: &[u8; 32],
) -> String {
    let message = format!(
        "stryde-escrow-evidence:v2|{stryde_id}|{submission_id}|{revision}|0x{}",
        hex::encode(digest)
    );

    format!("0x{}", hex::encode(keccak256(message.as_bytes())))
}

/// The four-byte selector for a function signature.
pub fn selector(signature: &str) -> [u8; 4] {
    let digest = keccak256(signature.as_bytes());
    [digest[0], digest[1], digest[2], digest[3]]
}

/// The 32-byte topic for an event signature.
pub fn event_topic(signature: &str) -> String {
    format!("0x{}", hex::encode(keccak256(signature.as_bytes())))
}

/// Encode an address as an ABI word.
pub fn word_address(address: &str) -> AppResult<[u8; 32]> {
    let raw = address
        .strip_prefix("0x")
        .ok_or_else(|| AppError::field("address", "must be 0x-prefixed"))?;

    if raw.len() != 40 {
        return Err(AppError::field("address", "must be 20 bytes"));
    }

    let mut word = [0u8; 32];
    hex::decode_to_slice(raw, &mut word[12..])
        .map_err(|_| AppError::field("address", "must be hexadecimal"))?;

    Ok(word)
}

/// Encode a 32-byte value as an ABI word.
pub fn word_bytes32(value: &str) -> AppResult<[u8; 32]> {
    if !is_bytes32(value) {
        return Err(AppError::field("value", "must be a 32-byte hex string"));
    }

    let mut word = [0u8; 32];
    hex::decode_to_slice(&value[2..], &mut word)
        .map_err(|_| AppError::field("value", "must be hexadecimal"))?;

    Ok(word)
}

/// Encode a decimal integer as an ABI word.
pub fn word_u256(decimal: &str) -> AppResult<[u8; 32]> {
    let value = U256::from_str_radix(decimal, 10)
        .map_err(|_| AppError::field("amount", "must be a decimal integer"))?;

    Ok(value.to_be_bytes::<32>())
}

/// Encode a `uint32` as an ABI word.
pub fn word_u32(value: u32) -> [u8; 32] {
    let mut word = [0u8; 32];
    word[28..].copy_from_slice(&value.to_be_bytes());
    word
}

/// Encode a `bool` as an ABI word.
pub fn word_bool(value: bool) -> [u8; 32] {
    let mut word = [0u8; 32];
    word[31] = u8::from(value);
    word
}

fn word(hex_data: &str, index: usize) -> AppResult<&str> {
    let start = 2 + index * 64;
    let end = start + 64;

    if hex_data.len() < end {
        return Err(AppError::unavailable(
            crate::error::codes::ESCROW_UNAVAILABLE,
            "The contract returned a short task record.",
        ));
    }

    Ok(&hex_data[start..end])
}

pub fn word_to_decimal(word: &str) -> AppResult<String> {
    let word = word.strip_prefix("0x").unwrap_or(word);
    let value = U256::from_str_radix(word, 16)
        .map_err(|_| AppError::field("word", "must be hexadecimal"))?;

    Ok(value.to_string())
}

pub fn word_to_address(word: &str) -> AppResult<String> {
    let word = word.strip_prefix("0x").unwrap_or(word);
    if word.len() < 64 {
        return Err(AppError::field("word", "must be a 32-byte word"));
    }

    Ok(format!("0x{}", word[24..64].to_ascii_lowercase()))
}

pub fn word_to_bytes32(word: &str) -> AppResult<Option<String>> {
    let word = word.strip_prefix("0x").unwrap_or(word);
    if word.len() < 64 {
        return Err(AppError::field("word", "must be a 32-byte word"));
    }

    let value = word[..64].to_ascii_lowercase();

    if value.chars().all(|c| c == '0') {
        return Ok(None);
    }

    Ok(Some(format!("0x{value}")))
}

/// Decode an indexed `uint32` topic.
pub fn topic_to_u32(word: &str) -> AppResult<u32> {
    word_to_u32(word)
}

fn word_to_u32(word: &str) -> AppResult<u32> {
    let word = word.strip_prefix("0x").unwrap_or(word);
    let value = U256::from_str_radix(word, 16)
        .map_err(|_| AppError::field("word", "must be hexadecimal"))?;

    u32::try_from(value).map_err(|_| AppError::field("word", "does not fit a 32-bit integer"))
}

fn word_to_u64(word: &str) -> AppResult<u64> {
    let word = word.strip_prefix("0x").unwrap_or(word);
    let value = U256::from_str_radix(word, 16)
        .map_err(|_| AppError::field("word", "must be hexadecimal"))?;

    u64::try_from(value).map_err(|_| AppError::field("word", "does not fit a 64-bit integer"))
}

fn word_to_bool(word: &str) -> AppResult<bool> {
    let word = word.strip_prefix("0x").unwrap_or(word);
    let value = U256::from_str_radix(word, 16)
        .map_err(|_| AppError::field("word", "must be hexadecimal"))?;

    Ok(!value.is_zero())
}

/// Decode `getTask(bytes32)`.
///
/// Seven static words: funder, amountPerSlot, slots, paidSlots, operatorMayPay,
/// status, fundedAt.
pub fn decode_task(data: &str) -> AppResult<OnChainTask> {
    let status = word_to_u32(word(data, 5)?)?;

    Ok(OnChainTask {
        funder: word_to_address(word(data, 0)?)?,
        amount_per_slot: word_to_decimal(word(data, 1)?)?,
        slots: word_to_u32(word(data, 2)?)?,
        paid_slots: word_to_u32(word(data, 3)?)?,
        operator_may_pay: word_to_bool(word(data, 4)?)?,
        state: EscrowState::from_chain_status(status as u8).ok_or_else(|| {
            AppError::unavailable(
                crate::error::codes::ESCROW_UNAVAILABLE,
                "The contract reported an unknown task state.",
            )
        })?,
        funded_at: word_to_u64(word(data, 6)?)?,
    })
}

/// Decode `getSlot(bytes32,uint32)` into `(contributor, evidenceHash, paidAt)`.
pub fn decode_slot(data: &str) -> AppResult<(Option<String>, Option<String>, u64)> {
    let contributor = word_to_address(word(data, 0)?)?;
    let contributor = if contributor == "0x0000000000000000000000000000000000000000" {
        None
    } else {
        Some(contributor)
    };

    Ok((
        contributor,
        word_to_bytes32(word(data, 1)?)?,
        word_to_u64(word(data, 2)?)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::EvidenceKind;

    fn evidence(id: u128, uri: &str) -> Evidence {
        Evidence {
            id: Uuid::from_u128(id),
            submission_id: Uuid::from_u128(99),
            requirement_id: None,
            kind: EvidenceKind::Url,
            label: None,
            uri: Some(uri.to_string()),
            payload: serde_json::json!({}),
            content_hash: None,
            created_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn the_evidence_hash_covers_the_revision_and_the_digest() {
        let stryde = Uuid::from_u128(1);
        let submission = Uuid::from_u128(2);
        let digest = evidence_digest(&[evidence(10, "https://example.com/a")]);

        let first = evidence_hash(stryde, submission, 1, &digest);

        assert_eq!(first, evidence_hash(stryde, submission, 1, &digest));
        assert_ne!(first, evidence_hash(stryde, submission, 2, &digest));
        assert_ne!(
            first,
            evidence_hash(Uuid::from_u128(3), submission, 1, &digest)
        );
    }

    #[test]
    fn the_evidence_digest_is_order_independent() {
        let a = evidence(10, "https://example.com/a");
        let b = evidence(11, "https://example.com/b");

        assert_eq!(
            evidence_digest(&[a.clone(), b.clone()]),
            evidence_digest(&[b, a])
        );
    }

    #[test]
    fn changing_one_evidence_field_changes_the_digest() {
        let original = evidence_digest(&[evidence(10, "https://example.com/a")]);
        let changed = evidence_digest(&[evidence(10, "https://example.com/b")]);

        assert_ne!(original, changed);
    }

    #[test]
    fn a_task_record_decodes_its_seven_words() {
        // funder, per-slot, slots, paid, operatorMayPay, status(1 = funded), fundedAt
        let data = format!(
            "0x{:0>64}{:064x}{:064x}{:064x}{:064x}{:064x}{:064x}",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            500_000_000u64,
            3u64,
            1u64,
            1u64,
            1u64,
            1_700_000_000u64,
        );

        let task = decode_task(&data).expect("decode");

        assert_eq!(task.funder, "0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(task.amount_per_slot, "500000000");
        assert_eq!(task.slots, 3);
        assert_eq!(task.paid_slots, 1);
        assert!(task.operator_may_pay);
        assert_eq!(task.state, EscrowState::Funded);
        assert_eq!(task.funded_at, 1_700_000_000);
    }

    #[test]
    fn a_settled_task_decodes_its_status() {
        let data = format!(
            "0x{:0>64}{:064x}{:064x}{:064x}{:064x}{:064x}{:064x}",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 1u64, 1u64, 1u64, 0u64, 2u64, 1u64,
        );

        assert_eq!(decode_task(&data).unwrap().state, EscrowState::Settled);
    }

    #[test]
    fn the_task_key_is_the_stryde_uuid_in_the_first_sixteen_bytes() {
        let id = Uuid::from_u128(42);
        let key = task_key(id);

        assert_eq!(key.len(), 66);
        assert!(key.starts_with("0x"));
        assert_eq!(
            key,
            format!("0x{}{}", hex::encode(id.as_bytes()), "00".repeat(16))
        );
    }
}
