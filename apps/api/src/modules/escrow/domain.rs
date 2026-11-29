//! The escrow wire format.
//!
//! Everything a Stryde and a contract have to agree on: the deterministic task
//! id, the evidence commitment, and the small amount of ABI encoding and decoding
//! needed to read the chain without pulling a contract-binding dependency into
//! the API.
//!
//! The functions here are pure, which is what makes the hash that a contributor
//! signs on-chain testable without a node.

use alloy_primitives::{U256, utils::keccak256};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::domain::{EscrowState, EscrowTransactionKind};
use crate::error::{AppError, AppResult};
use crate::modules::submissions::repo::Evidence;

/// `getTask(bytes32)`.
pub const GET_TASK_SIGNATURE: &str = "getTask(bytes32)";
/// `TaskFunded(bytes32,address,uint256)`.
pub const TASK_FUNDED_SIGNATURE: &str = "TaskFunded(bytes32,address,uint256)";
/// `ContributorAssigned(bytes32,address)`.
pub const CONTRIBUTOR_ASSIGNED_SIGNATURE: &str = "ContributorAssigned(bytes32,address)";
/// `EvidenceSubmitted(bytes32,address,bytes32)`.
pub const EVIDENCE_SUBMITTED_SIGNATURE: &str = "EvidenceSubmitted(bytes32,address,bytes32)";
/// `TaskSettled(bytes32,address,uint256)`.
pub const TASK_SETTLED_SIGNATURE: &str = "TaskSettled(bytes32,address,uint256)";
/// `TaskRefunded(bytes32,address,uint256)`.
pub const TASK_REFUNDED_SIGNATURE: &str = "TaskRefunded(bytes32,address,uint256)";

/// A task as the contract reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnChainTask {
    pub funder: String,
    pub contributor: Option<String>,
    pub amount: String,
    pub evidence_hash: Option<String>,
    pub state: EscrowState,
    pub funded_at: u64,
    pub assigned_at: u64,
    pub evidence_at: u64,
}

/// A confirmed log, decoded into the fields the service checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedEscrowEvent {
    pub kind: EscrowTransactionKind,
    pub task_key: String,
    pub tx_hash: String,
    pub block_number: u64,
    pub from_address: Option<String>,
    /// The funder or contributor named by the event.
    pub actor_address: Option<String>,
    pub amount: Option<String>,
    pub evidence_hash: Option<String>,
}

/// Derive the `bytes32` task id from a Stryde id.
///
/// Deterministic on purpose. A retried funding request, a reconciliation read
/// and the browser all compute the same value without a round trip, and a
/// second task cannot be created for the same Stryde by accident.
pub fn task_key(stryde_id: Uuid) -> String {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(stryde_id.as_bytes());
    format!("0x{}", hex::encode(bytes))
}

/// Whether a value is a 32-byte hex string.
pub fn is_bytes32(value: &str) -> bool {
    value.len() == 66
        && value.starts_with("0x")
        && value[2..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Whether a value is a 20-byte hex address.
pub fn is_address(value: &str) -> bool {
    value.len() == 42
        && value.starts_with("0x")
        && value[2..].chars().all(|c| c.is_ascii_hexdigit())
}

/// The digest of the evidence attached to a submission.
///
/// Canonical rather than a serialisation of whatever row order the database
/// happened to return: evidence is sorted by id, fields are separated so that
/// `"ab","c"` and `"a","bc"` cannot collide, and the JSON payload is rendered by
/// a stable serialiser.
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

/// The commitment a contributor anchors on-chain.
///
/// It covers the Stryde, the exact revision and the evidence digest, so an
/// approval cannot be moved to a different revision after the fact. The backend
/// computes it and the contributor signs it; the contract only stores it.
pub fn evidence_hash(
    stryde_id: Uuid,
    submission_id: Uuid,
    revision: i32,
    digest: &[u8; 32],
) -> String {
    let message = format!(
        "stryde-escrow-evidence:v1|{stryde_id}|{submission_id}|{revision}|0x{}",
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

/// Encode a `bytes32` as an ABI word.
pub fn word_bytes32(value: &str) -> AppResult<[u8; 32]> {
    let raw = value
        .strip_prefix("0x")
        .ok_or_else(|| AppError::field("bytes32", "must be 0x-prefixed"))?;

    let mut word = [0u8; 32];
    hex::decode_to_slice(raw, &mut word)
        .map_err(|_| AppError::field("bytes32", "must be 32 bytes of hexadecimal"))?;

    Ok(word)
}

/// Encode a decimal integer string as an ABI word.
pub fn word_u256(decimal: &str) -> AppResult<[u8; 32]> {
    let value: U256 = decimal
        .parse()
        .map_err(|_| AppError::field("amount", "must be a whole number"))?;

    Ok(value.to_be_bytes())
}

/// Decode an ABI word into a decimal string.
pub fn word_to_decimal(word: &str) -> AppResult<String> {
    let raw = word.strip_prefix("0x").unwrap_or(word);

    if raw.len() != 64 {
        return Err(AppError::internal(anyhow::anyhow!(
            "expected a 32-byte word, got {} characters",
            raw.len()
        )));
    }

    let value = U256::from_str_radix(raw, 16)
        .map_err(|_| AppError::internal(anyhow::anyhow!("a word was not hexadecimal")))?;

    Ok(value.to_string())
}

/// Decode an ABI address word into a lowercase `0x` address.
pub fn word_to_address(word: &str) -> AppResult<String> {
    let raw = word.strip_prefix("0x").unwrap_or(word);

    if raw.len() != 64 {
        return Err(AppError::internal(anyhow::anyhow!(
            "expected an address word, got {} characters",
            raw.len()
        )));
    }

    Ok(format!("0x{}", raw[24..].to_ascii_lowercase()))
}

/// Decode a `bytes32` word, or report that it is zero.
pub fn word_to_bytes32(word: &str) -> AppResult<Option<String>> {
    let raw = word.strip_prefix("0x").unwrap_or(word);

    if raw.len() != 64 {
        return Err(AppError::internal(anyhow::anyhow!(
            "expected a bytes32 word, got {} characters",
            raw.len()
        )));
    }

    if raw.chars().all(|c| c == '0') {
        return Ok(None);
    }

    Ok(Some(format!("0x{}", raw.to_ascii_lowercase())))
}

/// Decode the reply of `getTask(bytes32)`.
pub fn decode_task(data: &str) -> AppResult<OnChainTask> {
    let raw = data.strip_prefix("0x").unwrap_or(data);

    if raw.len() < 64 * 8 {
        return Err(AppError::internal(anyhow::anyhow!(
            "getTask returned {} bytes; expected at least 256",
            raw.len() / 2
        )));
    }

    let word = |index: usize| &raw[index * 64..(index + 1) * 64];

    let state_code = U256::from_str_radix(word(4), 16)
        .map_err(|_| AppError::internal(anyhow::anyhow!("escrow status was not an integer")))?;
    let status: u8 = state_code
        .try_into()
        .map_err(|_| AppError::internal(anyhow::anyhow!("escrow status did not fit in a byte")))?;

    let state = EscrowState::from_chain_status(status)
        .ok_or_else(|| AppError::not_found("No such escrow task on-chain."))?;

    let contributor = if word(1).chars().all(|c| c == '0') {
        None
    } else {
        Some(word_to_address(word(1))?)
    };

    Ok(OnChainTask {
        funder: word_to_address(word(0))?,
        contributor,
        amount: word_to_decimal(word(2))?,
        evidence_hash: word_to_bytes32(word(3))?,
        state,
        funded_at: parse_u64_word(word(5))?,
        assigned_at: parse_u64_word(word(6))?,
        evidence_at: parse_u64_word(word(7))?,
    })
}

fn parse_u64_word(word: &str) -> AppResult<u64> {
    let value = U256::from_str_radix(word, 16)
        .map_err(|_| AppError::internal(anyhow::anyhow!("a timestamp was not an integer")))?;

    value
        .try_into()
        .map_err(|_| AppError::internal(anyhow::anyhow!("timestamp did not fit in u64")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::EvidenceKind;
    use chrono::Utc;

    fn evidence(id: u128, uri: &str) -> Evidence {
        Evidence {
            id: Uuid::from_u128(id),
            submission_id: Uuid::from_u128(99),
            requirement_id: None,
            kind: EvidenceKind::Url,
            label: Some("Proof".to_string()),
            uri: Some(uri.to_string()),
            payload: serde_json::json!({ "note": "done" }),
            content_hash: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn the_task_key_is_a_bytes32_derived_from_the_stryde() {
        let id = Uuid::parse_str("018f2a3b-4c5d-7e8f-9012-3456789abcde").unwrap();
        let key = task_key(id);

        assert_eq!(key.len(), 66);
        assert!(key.starts_with("0x018f2a3b4c5d7e8f90123456789abcde"));
        assert!(key.ends_with(&"0".repeat(32)));
        assert!(is_bytes32(&key));
        assert_eq!(key, task_key(id));
        assert_ne!(key, task_key(Uuid::from_u128(1)));
    }

    #[test]
    fn a_zero_uuid_is_not_a_valid_task_and_is_refused_by_the_contract() {
        // Not refused here — the contract owns that rule — but documented by a
        // test so the derivation cannot quietly produce something else.
        assert_eq!(task_key(Uuid::nil()), format!("0x{}", "0".repeat(64)));
    }

    #[test]
    fn the_selector_matches_the_published_abi() {
        // cast sig "getTask(bytes32)"
        assert_eq!(hex::encode(selector(GET_TASK_SIGNATURE)), "15a29035");
    }

    #[test]
    fn event_topics_are_stable() {
        // cast keccak "TaskFunded(bytes32,address,uint256)"
        assert_eq!(
            event_topic(TASK_FUNDED_SIGNATURE),
            "0x445261f2d48e762c283603166fc492190fa0fe097281e8169f243b94077aafcf"
        );
    }

    #[test]
    fn addresses_and_words_round_trip() {
        let address = "0x456569838f1d43009a91eba4263147afd7233483";
        let word = word_address(address).unwrap();

        assert_eq!(
            word_to_address(&format!("0x{}", hex::encode(word))).unwrap(),
            address
        );
        assert_eq!(
            word_to_decimal(&format!(
                "0x{}",
                hex::encode(word_u256("500000000").unwrap())
            ))
            .unwrap(),
            "500000000"
        );
        assert!(
            word_to_bytes32(&format!("0x{}", "0".repeat(64)))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn the_evidence_hash_covers_the_revision_and_the_digest() {
        let stryde = Uuid::from_u128(1);
        let submission = Uuid::from_u128(2);
        let digest = evidence_digest(&[evidence(10, "https://example.com/a")]);

        let first = evidence_hash(stryde, submission, 1, &digest);

        assert!(is_bytes32(&first));
        assert_eq!(
            first,
            evidence_hash(stryde, submission, 1, &digest),
            "the same facts must produce the same commitment"
        );
        assert_ne!(
            first,
            evidence_hash(stryde, submission, 2, &digest),
            "a different revision is a different commitment"
        );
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
    fn a_task_reply_is_decoded() {
        // funder = 0x1111..., contributor = 0x2222..., amount = 500000000,
        // status = 3 (EvidenceSubmitted).
        let address = |byte: &str| format!("{}{}", "0".repeat(24), byte.repeat(20));
        let word = |hex: String| format!("{hex:0>64}");
        let decimal = |value: u64| word(format!("{value:x}"));

        let data = format!(
            "0x{}{}{}{}{}{}{}{}",
            address("11"),
            address("22"),
            decimal(500_000_000),
            "aa".repeat(32),
            decimal(3),
            decimal(1_700_000_000),
            decimal(1_700_000_100),
            decimal(1_700_000_200),
        );

        let task = decode_task(&data).unwrap();

        assert_eq!(task.funder, format!("0x{}", "11".repeat(20)));
        assert_eq!(task.contributor, Some(format!("0x{}", "22".repeat(20))));
        assert_eq!(task.amount, "500000000");
        assert_eq!(task.evidence_hash, Some(format!("0x{}", "aa".repeat(32))));
        assert_eq!(task.state, EscrowState::EvidenceSubmitted);
        assert_eq!(task.funded_at, 1_700_000_000);
        assert_eq!(task.assigned_at, 1_700_000_100);
        assert_eq!(task.evidence_at, 1_700_000_200);
    }

    #[test]
    fn a_real_anvil_reply_is_decoded() {
        // Captured from `cast call <StrydeEscrow> "getTask(bytes32)" <task>`
        // against the local deployment, after fund, assign and submitEvidence.
        // This is the layout check that a synthetic fixture cannot give: it is
        // the exact bytes the contract returned.
        let data = "0x000000000000000000000000f39fd6e51aad88f6f4ce6ab8827279cfffb9226600000000000000000000000070997970c51812dc3a010c7d01b50e0d17dc79c8000000000000000000000000000000000000000000000000000000001dcd650011111111111111111111111111111111111111111111111111111111111111110000000000000000000000000000000000000000000000000000000000000003000000000000000000000000000000000000000000000000000000006b0ad8be000000000000000000000000000000000000000000000000000000006b0ad8bf000000000000000000000000000000000000000000000000000000006b0ad8c0";

        let task = decode_task(data).expect("a real reply");

        assert_eq!(task.funder, "0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266");
        assert_eq!(
            task.contributor.as_deref(),
            Some("0x70997970c51812dc3a010c7d01b50e0d17dc79c8")
        );
        assert_eq!(task.amount, "500000000");
        assert_eq!(
            task.evidence_hash.as_deref(),
            Some("0x1111111111111111111111111111111111111111111111111111111111111111")
        );
        assert_eq!(task.state, EscrowState::EvidenceSubmitted);
        assert_eq!(task.funded_at, 1_795_872_958);
        assert_eq!(task.assigned_at, 1_795_872_959);
        assert_eq!(task.evidence_at, 1_795_872_960);
    }

    #[test]
    fn an_unfunded_task_is_reported_as_missing() {
        let zero = |value: u64| format!("{value:0>64}");
        let data = format!(
            "0x{}{}{}{}{}{}{}{}",
            zero(0),
            zero(0),
            zero(0),
            word_bytes32("0x0000000000000000000000000000000000000000000000000000000000000000")
                .map(hex::encode)
                .unwrap(),
            zero(0),
            zero(0),
            zero(0),
            zero(0)
        );

        assert!(decode_task(&data).is_err());
    }
}
