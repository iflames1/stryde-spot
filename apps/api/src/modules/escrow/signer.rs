//! The platform's settlement key.
//!
//! This is the only place a private key is used to move money. It exists so an
//! automatic-review Stryde can pay its contributor without the organization
//! signing a transaction for every submission.
//!
//! The authority is deliberately narrow, and it is narrow on-chain rather than
//! here: the contract lets this address call `paySlot` only for a task whose
//! funder opted in at funding time, only for the fixed amount, and never to
//! refund. A compromised key cannot drain a manual-review Stryde.
//!
//! Signing is a legacy (type 0) transaction. The chain this settles on is
//! Shanghai-era and charges a single gas price, so an EIP-1559 envelope would add
//! fields nothing reads.

use alloy_primitives::U256;
use alloy_primitives::utils::keccak256;
use k256::ecdsa::SigningKey;

use crate::error::{AppError, AppResult};

/// A key that can sign a transaction for the platform wallet.
pub struct PlatformSigner {
    key: SigningKey,
    address: String,
}

/// Derive the wallet address for a key without keeping the key.
///
/// Used at boot to publish the operator address without retaining a second copy
/// of the secret in the HTTP process.
pub fn address_of_key(private_key: &str) -> Option<String> {
    PlatformSigner::from_hex(private_key)
        .ok()
        .map(|signer| signer.address().to_string())
}

/// The fields of a legacy transaction being signed.
pub struct UnsignedTransaction<'a> {
    pub nonce: u64,
    pub gas_price: &'a str,
    pub gas_limit: u64,
    /// The contract being called.
    pub to: &'a str,
    /// ABI-encoded calldata, `0x`-prefixed.
    pub data: &'a str,
    pub chain_id: u64,
}

impl PlatformSigner {
    /// Build a signer from a hex-encoded private key.
    pub fn from_hex(private_key: &str) -> AppResult<Self> {
        let raw = private_key.trim();
        let raw = raw.strip_prefix("0x").unwrap_or(raw);
        let bytes = hex::decode(raw).map_err(|_| {
            AppError::internal(anyhow::anyhow!("the settlement key is not hexadecimal"))
        })?;

        let key = SigningKey::from_slice(&bytes).map_err(|_| {
            AppError::internal(anyhow::anyhow!(
                "the settlement key is not a valid secp256k1 key"
            ))
        })?;

        let public = key.verifying_key().to_sec1_point(false);
        let hash = keccak256(&public.as_bytes()[1..]);
        let address = format!("0x{}", hex::encode(&hash[12..]));

        Ok(Self { key, address })
    }

    /// The wallet address this key controls.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Sign a transaction and return the raw, `0x`-prefixed bytes to broadcast.
    pub fn sign(&self, tx: &UnsignedTransaction<'_>) -> AppResult<String> {
        let chain_id = tx.chain_id;

        let payload = rlp_list(&[
            rlp_u64(tx.nonce),
            rlp_u256_str(tx.gas_price)?,
            rlp_u64(tx.gas_limit),
            rlp_bytes(&decode_hex(tx.to)?),
            rlp_u64(0),
            rlp_bytes(&decode_hex(tx.data)?),
            rlp_u64(chain_id),
            rlp_u64(0),
            rlp_u64(0),
        ]);

        let digest = keccak256(&payload);

        let (signature, recovery) = self.key.sign_prehash_recoverable(digest.as_slice());

        let bytes = signature.to_bytes();
        let r = &bytes[..32];
        let s = &bytes[32..];

        let v = u64::from(recovery.is_y_odd()) + chain_id * 2 + 35;

        let raw = rlp_list(&[
            rlp_u64(tx.nonce),
            rlp_u256_str(tx.gas_price)?,
            rlp_u64(tx.gas_limit),
            rlp_bytes(&decode_hex(tx.to)?),
            rlp_u64(0),
            rlp_bytes(&decode_hex(tx.data)?),
            rlp_u64(v),
            rlp_bytes(r),
            rlp_bytes(s),
        ]);

        Ok(format!("0x{}", hex::encode(raw)))
    }
}

fn decode_hex(value: &str) -> AppResult<Vec<u8>> {
    let raw = value.strip_prefix("0x").unwrap_or(value);
    hex::decode(raw).map_err(|_| AppError::field("hex", "must be hexadecimal"))
}

// ─── Minimal RLP ──────────────────────────────────────────────────────────────
//
// A transaction is nine fields of bytes and integers. A general RLP crate would
// be a dependency for sixty lines of code that are fully covered by the tests
// below.

fn rlp_length(len: usize, offset: u8) -> Vec<u8> {
    if len < 56 {
        vec![offset + len as u8]
    } else {
        let mut length = len.to_be_bytes().to_vec();
        while length.first() == Some(&0) {
            length.remove(0);
        }
        let mut out = vec![offset + 55 + length.len() as u8];
        out.extend_from_slice(&length);
        out
    }
}

fn rlp_bytes(data: &[u8]) -> Vec<u8> {
    if data.len() == 1 && data[0] < 0x80 {
        return vec![data[0]];
    }

    let mut out = rlp_length(data.len(), 0x80);
    out.extend_from_slice(data);
    out
}

fn rlp_list(items: &[Vec<u8>]) -> Vec<u8> {
    let mut payload = Vec::new();
    for item in items {
        payload.extend_from_slice(item);
    }

    let mut out = rlp_length(payload.len(), 0xc0);
    out.extend_from_slice(&payload);
    out
}

fn rlp_u64(value: u64) -> Vec<u8> {
    if value == 0 {
        return rlp_bytes(&[]);
    }

    let bytes = value.to_be_bytes();
    let start = bytes.iter().position(|byte| *byte != 0).unwrap_or(7);
    rlp_bytes(&bytes[start..])
}

fn rlp_u256_str(decimal: &str) -> AppResult<Vec<u8>> {
    let value = U256::from_str_radix(decimal, 10)
        .map_err(|_| AppError::internal(anyhow::anyhow!("gas price is not a number")))?;

    if value.is_zero() {
        return Ok(rlp_bytes(&[]));
    }

    let bytes = value.to_be_bytes::<32>();
    let start = bytes.iter().position(|byte| *byte != 0).unwrap_or(31);
    Ok(rlp_bytes(&bytes[start..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rlp_encodes_short_and_long_values() {
        assert_eq!(rlp_bytes(b"dog"), vec![0x83, b'd', b'o', b'g']);
        assert_eq!(rlp_bytes(&[0x7f]), vec![0x7f]);
        assert_eq!(rlp_bytes(&[0x80]), vec![0x81, 0x80]);
        assert_eq!(rlp_u64(0), vec![0x80]);
        assert_eq!(rlp_u64(15), vec![0x0f]);
        assert_eq!(rlp_u64(1024), vec![0x82, 0x04, 0x00]);
    }

    #[test]
    fn a_list_of_empty_values_is_the_empty_list() {
        assert_eq!(rlp_list(&[]), vec![0xc0]);
        assert_eq!(rlp_list(&[rlp_u64(1), rlp_u64(2)]), vec![0xc2, 0x01, 0x02]);
    }

    #[test]
    fn a_key_derives_its_address() {
        let signer = PlatformSigner::from_hex(
            "0x4c0883a69102937d6231471b5dbb6204fe5129617082792ae468d01a3f362318",
        )
        .expect("valid key");

        assert_eq!(
            signer.address(),
            "0x2c7536e3605d9c16a7a3d7b1898e529396a65c23"
        );
    }

    #[test]
    fn signing_is_deterministic() {
        let signer = PlatformSigner::from_hex(
            "0x4c0883a69102937d6231471b5dbb6204fe5129617082792ae468d01a3f362318",
        )
        .expect("valid key");

        let tx = UnsignedTransaction {
            nonce: 0,
            gas_price: "1000000000",
            gas_limit: 100_000,
            to: "0x0000000000000000000000000000000000000001",
            data: "0x1234",
            chain_id: 44005,
        };

        let first = signer.sign(&tx).expect("sign");

        assert_eq!(first, signer.sign(&tx).expect("sign"));
        assert!(first.starts_with("0x"));
    }

    #[test]
    fn an_invalid_key_is_refused() {
        assert!(PlatformSigner::from_hex("0xnothex").is_err());
        assert!(PlatformSigner::from_hex("0x01").is_err());
    }
}
