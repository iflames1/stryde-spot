//! Cryptographic primitives: password hashing, token generation and hashing,
//! and wallet signature recovery.
//!
//! This module is the only place in the codebase that touches a credential.
//! Three rules hold here: passwords are hashed with Argon2id and never stored or
//! logged; every bearer token is stored as a SHA-256 hash so a database dump
//! yields no usable credentials; and secrets are wrapped in `Secret`, whose
//! `Debug` output is redacted, so a stray `{:?}` in a log line cannot leak one.

use std::fmt;

use alloy_primitives::{Address, Signature};
use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};

use crate::error::{AppError, AppResult};

/// Number of random bytes in a generated bearer token. 256 bits.
const TOKEN_BYTES: usize = 32;

/// A value that must never appear in a log line, a debug dump or an API
/// response. The wrapper exists so that leaking one requires deliberately
/// calling `expose`.
pub struct Secret<T>(T);

impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Read the inner value. Named to be conspicuous in review.
    pub fn expose(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl<T> Clone for Secret<T>
where
    T: Clone,
{
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> From<T> for Secret<T> {
    fn from(value: T) -> Self {
        Self(value)
    }
}

/// Hash a password with Argon2id.
///
/// `Argon2::default()` is the OWASP baseline — 19 MiB of memory, two passes,
/// one lane — and the salt is generated internally from the operating system
/// CSPRNG. The returned string is a PHC hash: algorithm, parameters, salt and
/// digest in one self-describing value, so parameters can be raised later
/// without invalidating existing hashes.
pub fn hash_password(password: &str) -> AppResult<String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|error| AppError::internal(anyhow::anyhow!(error).context("hashing password")))
}

/// Verify a password against a stored PHC hash.
///
/// Returns `false` rather than an error for a mismatch, so callers cannot
/// accidentally treat "wrong password" as a server fault. A stored hash that
/// cannot be parsed is reported as a failure and logged, because continuing
/// would turn corrupted data into an account that anyone can sign into.
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    match Argon2::default().verify_password(password.as_bytes(), stored_hash) {
        Ok(()) => true,
        Err(argon2::password_hash::Error::PasswordInvalid) => false,
        Err(error) => {
            tracing::warn!(
                error = %error,
                "stored password hash could not be verified; treating as a failed sign-in"
            );
            false
        }
    }
}

/// Spend the same time on a failed lookup as a real one.
///
/// Sign-in for an address that does not exist must take as long as sign-in for
/// one that does, otherwise response latency tells an attacker which addresses
/// are registered. The result is deliberately discarded: this is a timing
/// measure, not an authentication path, and the hash it verifies against is not
/// a usable credential for anything.
pub fn burn_password_verification_time(password: &str) {
    use std::sync::OnceLock;

    static DUMMY: OnceLock<String> = OnceLock::new();
    let dummy = DUMMY.get_or_init(|| {
        hash_password(&generate_token().unwrap_or_else(|_| "unavailable".to_string()))
            .unwrap_or_else(|_| String::from("not-a-hash"))
    });

    let _ = verify_password(password, dummy);
}

/// Generate a new opaque bearer token, URL-safe and unpadded.
pub fn generate_token() -> AppResult<String> {
    use base64::Engine as _;

    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|error| AppError::internal(anyhow::anyhow!(error).context("gathering entropy")))?;

    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// SHA-256, hex encoded.
pub fn sha256_hex(input: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(input.as_ref()))
}

/// Prefix of a token, kept in the clear so a user can identify a credential
/// without the full value being recoverable from storage.
pub fn token_prefix(token: &str) -> String {
    token.chars().take(8).collect()
}

/// Recover the address that produced `signature` over `message`.
///
/// The message is hashed per EIP-191 (`personal_sign`), which is what wallets
/// apply when asked to sign arbitrary text. Only a signature crosses this
/// boundary; a private key is never requested and never handled.
pub fn recover_wallet_address(message: &str, signature: &str) -> AppResult<Address> {
    let signature: Signature = signature.trim().parse().map_err(|_| {
        AppError::unauthenticated(
            crate::error::codes::WALLET_SIGNATURE_INVALID,
            "That signature could not be read. Sign the message again with the same wallet.",
        )
    })?;

    signature
        .recover_address_from_msg(message.as_bytes())
        .map_err(|_| {
            AppError::unauthenticated(
                crate::error::codes::WALLET_SIGNATURE_INVALID,
                "That signature does not match the message, or was produced by a different wallet.",
            )
        })
}

/// Normalise an EVM address to the lowercase form used as a storage key.
///
/// Checksummed and lowercased inputs must produce the same row, otherwise the
/// same wallet could be claimed twice under two spellings.
pub fn normalize_address(raw: &str) -> AppResult<Address> {
    raw.trim()
        .parse::<Address>()
        .map_err(|_| AppError::field("address", "must be a 0x-prefixed 20-byte Ethereum address"))
}

/// Constant-time comparison for values an attacker could otherwise discover one
/// byte at a time.
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        difference |= a ^ b;
    }

    difference == 0
}

/// Canonical lowercase rendering of an address, for storage and comparison.
pub fn address_to_string(address: Address) -> String {
    format!("{address:#x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn secret_debug_output_is_redacted() {
        let secret = Secret::new("super-secret-value");
        assert_eq!(format!("{secret:?}"), "Secret([redacted])");
        assert_eq!(format!("{secret}"), "[redacted]");
        assert!(!format!("{secret:?}").contains("super-secret"));
    }

    #[test]
    fn passwords_round_trip() {
        let hash = hash_password("correct horse battery staple").expect("hash");
        assert!(verify_password("correct horse battery staple", &hash));
        assert!(!verify_password("wrong password", &hash));
    }

    #[test]
    fn password_hashes_are_salted_per_call() {
        let first = hash_password("same-password").expect("hash");
        let second = hash_password("same-password").expect("hash");

        assert_ne!(
            first, second,
            "equal passwords must not produce equal hashes"
        );
        assert!(verify_password("same-password", &first));
        assert!(verify_password("same-password", &second));
    }

    #[test]
    fn password_hash_uses_the_documented_argon2id_parameters() {
        let hash = hash_password("x").expect("hash");

        assert!(hash.starts_with("$argon2id$"), "got {hash}");
        assert!(
            hash.contains("m=19456,t=2,p=1"),
            "parameters must match the OWASP baseline, got {hash}"
        );
    }

    #[test]
    fn an_unparseable_stored_hash_fails_closed() {
        assert!(!verify_password("anything", "not-a-phc-hash"));
        assert!(!verify_password("anything", ""));
    }

    #[test]
    fn the_timing_measure_actually_spends_work() {
        // The point of this function is that it costs roughly what a real
        // verification costs. A no-op would defeat it, so assert a floor rather
        // than merely that it returns.
        let start = std::time::Instant::now();
        burn_password_verification_time("any-password-at-all");
        let elapsed = start.elapsed();

        assert!(
            elapsed >= std::time::Duration::from_millis(1),
            "the timing measure returned in {elapsed:?}, which is too fast to be Argon2id"
        );
    }

    #[test]
    fn tokens_are_unique_and_url_safe() {
        let tokens: HashSet<String> = (0..200).map(|_| generate_token().expect("token")).collect();

        assert_eq!(tokens.len(), 200);
        for token in &tokens {
            assert!(
                token
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "token must be URL-safe: {token}"
            );
            // 32 bytes base64 (no padding) is 43 characters.
            assert_eq!(token.len(), 43);
        }
    }

    #[test]
    fn token_prefixes_are_short_and_stable() {
        let token = "abcdefghijklmnop";
        assert_eq!(token_prefix(token), "abcdefgh");
    }

    #[test]
    fn hashing_is_deterministic_and_hex_encoded() {
        let digest = sha256_hex("stryde");
        assert_eq!(digest.len(), 64);
        assert_eq!(digest, sha256_hex("stryde"));
        assert_ne!(digest, sha256_hex("strydes"));
    }

    #[test]
    fn addresses_normalise_to_lowercase_hex() {
        let address =
            normalize_address("0xAbC0000000000000000000000000000000000001").expect("valid address");

        assert_eq!(
            address_to_string(address),
            "0xabc0000000000000000000000000000000000001"
        );
        assert_eq!(
            normalize_address("0xABC0000000000000000000000000000000000001").expect("valid"),
            normalize_address("0xabc0000000000000000000000000000000000001").expect("valid"),
            "the same wallet in different cases must be one identity"
        );
    }

    #[test]
    fn malformed_addresses_are_rejected_as_a_field_error() {
        let error = normalize_address("0xnothex").expect_err("must be rejected");
        assert_eq!(error.code(), crate::error::codes::VALIDATION_FAILED);
    }

    #[test]
    fn constant_time_comparison_matches_equality() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
        assert!(constant_time_eq(b"", b""));
    }

    /// The wallet authentication path is only as trustworthy as this function,
    /// so the test signs a message with a known key and asserts recovery returns
    /// exactly the address that key controls — not merely that it succeeded.
    #[test]
    fn message_recovery_returns_the_signer() {
        use alloy_primitives::{B256, eip191_hash_message, keccak256};
        use k256::ecdsa::SigningKey;

        // A fixed private key. Safe to commit: it exists only in this test.
        let key_bytes =
            hex::decode("4c0883a69102937d6231471b5dbb6204fe5129617082792ae468d01a3f362318")
                .expect("valid hex");
        let signing_key = SigningKey::from_slice(&key_bytes).expect("valid secp256k1 key");
        let verifying_key = signing_key.verifying_key();

        let message = "strydespot.io wants you to sign in with your Ethereum account:\n\
                       0xabc0000000000000000000000000000000000001\n\n\
                       Sign in to StrydeSpot.\n\n\
                       Nonce: 32891756\nChain ID: 968";

        // Wallets sign the EIP-191 framed hash, and `recover_wallet_address`
        // must interpret the signature the same way.
        let prehash = eip191_hash_message(message.as_bytes());
        let (signature, recovery_id) = signing_key.sign_prehash_recoverable(prehash.as_slice());

        let bytes = signature.to_bytes();
        let alloy_signature = alloy_primitives::Signature::from_scalars_and_parity(
            B256::from_slice(&bytes[..32]),
            B256::from_slice(&bytes[32..]),
            recovery_id.is_y_odd(),
        );

        let recovered = recover_wallet_address(message, &alloy_signature.to_string())
            .expect("a genuine signature must recover");

        // Expected address is the last 20 bytes of the hash of the uncompressed
        // public key without its 0x04 prefix.
        let encoded = verifying_key.to_sec1_point(false);
        let expected = Address::from_slice(&keccak256(&encoded.as_bytes()[1..])[12..]);

        assert_eq!(recovered, expected);
        assert_eq!(address_to_string(recovered).len(), 42);
    }

    #[test]
    fn a_signature_over_a_different_message_does_not_recover_to_the_signer() {
        use alloy_primitives::{B256, eip191_hash_message};
        use k256::ecdsa::SigningKey;

        let key_bytes =
            hex::decode("4c0883a69102937d6231471b5dbb6204fe5129617082792ae468d01a3f362318")
                .expect("valid hex");
        let signing_key = SigningKey::from_slice(&key_bytes).expect("valid secp256k1 key");

        let prehash = eip191_hash_message(b"the message that was signed");
        let (signature, recovery_id) = signing_key.sign_prehash_recoverable(prehash.as_slice());
        let bytes = signature.to_bytes();
        let alloy_signature = alloy_primitives::Signature::from_scalars_and_parity(
            B256::from_slice(&bytes[..32]),
            B256::from_slice(&bytes[32..]),
            recovery_id.is_y_odd(),
        );

        // Recovery succeeds cryptographically, but yields an address that is not
        // the signer — which is exactly why the caller must compare the recovered
        // address against the address it asked about, rather than trusting a
        // successful recovery.
        let recovered = recover_wallet_address("a different message", &alloy_signature.to_string())
            .expect("recovery itself succeeds");

        let encoded = signing_key.verifying_key().to_sec1_point(false);
        let signer =
            Address::from_slice(&alloy_primitives::keccak256(&encoded.as_bytes()[1..])[12..]);
        assert_ne!(recovered, signer);
    }

    #[test]
    fn an_unreadable_signature_is_a_typed_authentication_failure() {
        let error = recover_wallet_address("message", "not-a-signature").expect_err("must fail");
        assert_eq!(error.code(), crate::error::codes::WALLET_SIGNATURE_INVALID);
        assert_eq!(error.status(), axum::http::StatusCode::UNAUTHORIZED);
    }
}
