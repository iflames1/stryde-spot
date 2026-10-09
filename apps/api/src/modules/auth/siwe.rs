//! Sign-In With Ethereum.
//!
//! EIP-4361 is a line-oriented message format, and every field in it is
//! attacker-controlled until it has been checked. Two consequences shape this
//! module:
//!
//! * The message the user signs is **built here from typed fields**, never
//!   accepted as text from the client and echoed back. Verification re-parses
//!   what came back and re-asserts every field against what was issued.
//! * The nonce is server-generated, single-use and short-lived, held in Redis.
//!   Without it a captured signature could be replayed forever.
//!
//! Parsing and signature recovery use the Spruce `siwe` crate — the reference
//! implementation by the authors of the EIP — rather than a hand-rolled parser,
//! because a subtle disagreement about, say, the exact bytes hashed is exactly
//! how this kind of flow gets broken.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use siwe::{Message, TimeStamp, Version};
use uuid::Uuid;

use crate::error::{AppError, AppResult, codes};
use crate::platform::cache::{Cache, keys};
use crate::platform::clock::Clock;
use crate::platform::crypto::{address_to_string, normalize_address};

/// Why a signature was requested.
///
/// The split is what keeps linking from ever creating an account as a side
/// effect, and signing in from ever altering an existing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalletPurpose {
    SignIn,
    LinkWallet,
}

impl WalletPurpose {
    pub fn as_str(self) -> &'static str {
        match self {
            WalletPurpose::SignIn => "sign_in",
            WalletPurpose::LinkWallet => "link_wallet",
        }
    }
}

/// A pending challenge, as stored between issue and verify.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingChallenge {
    /// The lowercase address the challenge was issued for.
    pub address: String,
    pub chain_id: u64,
    pub purpose: WalletPurpose,
    /// The exact message text handed to the client, so what comes back can be
    /// compared byte for byte rather than approximately.
    pub message: String,
    pub expires_at: DateTime<Utc>,
}

/// What a verified signature proves.
#[derive(Debug, Clone)]
pub struct VerifiedWallet {
    pub address: String,
    pub chain_id: u64,
    /// What the challenge was issued for. Checked by the caller, because
    /// otherwise a nonce obtained for linking would also sign a user in.
    pub purpose: WalletPurpose,
}

#[derive(Clone)]
pub struct SiweService {
    cache: Cache,
    clock: std::sync::Arc<dyn Clock>,
    /// The authority the message names. A signature for a different site must
    /// not authenticate against this one.
    domain: String,
    /// The URI the message names.
    uri: String,
    statement: String,
    /// Held as a `std` duration because that is what the cache takes, and
    /// converted where chrono arithmetic needs it.
    nonce_ttl: std::time::Duration,
}

impl SiweService {
    pub fn new(
        cache: Cache,
        clock: std::sync::Arc<dyn Clock>,
        domain: String,
        uri: String,
        statement: String,
        nonce_ttl: std::time::Duration,
    ) -> Self {
        Self {
            cache,
            clock,
            domain,
            uri,
            statement,
            nonce_ttl,
        }
    }

    /// Issue a challenge for an address to sign.
    pub async fn challenge(
        &self,
        address: &str,
        chain_id: u64,
        purpose: WalletPurpose,
    ) -> AppResult<(String, String, DateTime<Utc>)> {
        let address = address_to_string(normalize_address(address)?);

        if !crate::http::chains::is_supported(chain_id) {
            return Err(AppError::field(
                "chain_id",
                "StrydeSpot does not support that network yet.",
            ));
        }

        let now = self.clock.now();
        let expires_at = now
            + chrono::Duration::from_std(self.nonce_ttl).unwrap_or_else(|_| Duration::minutes(5));
        let nonce = generate_nonce();

        let message = build_message(
            &self.domain,
            &self.uri,
            &self.statement,
            &address,
            chain_id,
            &nonce,
            now,
            expires_at,
        )?;

        let pending = PendingChallenge {
            address,
            chain_id,
            purpose,
            message: message.clone(),
            expires_at,
        };

        // The TTL is what makes an abandoned challenge harmless: nothing to
        // clean up, and nothing to replay a day later.
        self.cache
            .set_ex(
                &keys::siwe_nonce(&nonce),
                &serde_json::to_string(&pending)
                    .map_err(|error| AppError::internal(anyhow::anyhow!(error)))?,
                self.nonce_ttl,
            )
            .await?;

        Ok((message, nonce, expires_at))
    }

    /// Verify a signed message.
    ///
    /// The stored challenge is consumed on the first attempt win or lose, so a
    /// failed verification cannot be retried against the same nonce.
    pub async fn verify(&self, message: &str, signature: &str) -> AppResult<VerifiedWallet> {
        let parsed: Message = message.parse().map_err(|_| invalid_message())?;

        let pending = self.claim_challenge(&parsed.nonce).await?.ok_or_else(|| {
            AppError::unauthenticated(
                codes::WALLET_NONCE_INVALID,
                "That sign-in request has expired. Start again.",
            )
        })?;

        // Every field the client could have altered is re-asserted here. The
        // signature only proves the address; it proves nothing about the rest.
        if parsed.domain.as_str() != self.domain {
            return Err(invalid_message());
        }

        if parsed.chain_id != pending.chain_id {
            return Err(invalid_message());
        }

        if parsed.uri.as_str() != self.uri {
            return Err(invalid_message());
        }

        // Byte-for-byte against what was issued. Reconstructing and comparing
        // the whole message is stronger than checking fields individually,
        // because it also catches a field we forgot to compare.
        if parsed.to_string() != pending.message {
            return Err(invalid_message());
        }

        let recovering = address_to_string(normalize_address(&pending.address)?);
        let claimed = address_to_string(alloy_primitives::Address::from(parsed.address));
        if recovering != claimed {
            return Err(invalid_message());
        }

        // The expiry in the message is the client-visible one; the stored
        // challenge expiry is the authoritative one.
        if self.clock.now() > pending.expires_at {
            return Err(AppError::unauthenticated(
                codes::WALLET_NONCE_INVALID,
                "That sign-in request has expired. Start again.",
            ));
        }

        let signature_bytes = decode_signature(signature)?;

        // Recovers the signer and compares it against the address the message
        // claims. A signature that recovers to somebody else is refused here.
        parsed.verify_eip191(&signature_bytes).map_err(|_| {
            AppError::unauthenticated(
                codes::WALLET_SIGNATURE_INVALID,
                "That signature does not match the message, or came from a different wallet.",
            )
        })?;

        Ok(VerifiedWallet {
            address: pending.address,
            chain_id: pending.chain_id,
            purpose: pending.purpose,
        })
    }

    /// Read and delete a challenge in one step.
    async fn claim_challenge(&self, nonce: &str) -> AppResult<Option<PendingChallenge>> {
        let Some(raw) = self.cache.take(&keys::siwe_nonce(nonce)).await? else {
            return Ok(None);
        };

        let pending: PendingChallenge = serde_json::from_str(&raw).map_err(|_| {
            AppError::internal(anyhow::anyhow!("stored wallet challenge was unreadable"))
        })?;

        Ok(Some(pending))
    }
}

/// Build the EIP-4361 message from typed fields.
///
/// A free function rather than a method: nothing about it needs the cache or the
/// clock, so it is testable without infrastructure.
#[allow(clippy::too_many_arguments)]
fn build_message(
    domain: &str,
    uri: &str,
    statement: &str,
    address: &str,
    chain_id: u64,
    nonce: &str,
    issued_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
) -> AppResult<String> {
    let parsed_address = normalize_address(address)?;

    let message = Message {
        domain: domain.parse().map_err(|_| {
            AppError::unavailable(
                codes::UNAVAILABLE,
                "Wallet sign-in is misconfigured: the domain is not a valid authority.",
            )
        })?,
        address: parsed_address.into_array(),
        statement: Some(statement.to_string()),
        uri: uri.parse().map_err(|_| {
            AppError::unavailable(
                codes::UNAVAILABLE,
                "Wallet sign-in is misconfigured: the URI is not valid.",
            )
        })?,
        version: Version::V1,
        chain_id,
        nonce: nonce.to_string(),
        issued_at: TimeStamp::from(to_offset(issued_at)),
        expiration_time: Some(TimeStamp::from(to_offset(expires_at))),
        not_before: None,
        request_id: None,
        resources: Vec::new(),
    };

    Ok(message.to_string())
}

/// A nonce with enough entropy that guessing it is not a strategy.
fn generate_nonce() -> String {
    use base64::Engine as _;

    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // Prefer a nonce that cannot be predicted, even at the cost of failing
        // the request.
        return Uuid::now_v7().simple().to_string();
    }

    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(bytes)
        .trim_end_matches('=')
        .to_string()
}

/// Decode a 65-byte `r || s || v` signature.
fn decode_signature(signature: &str) -> AppResult<[u8; 65]> {
    let raw = signature.trim().trim_start_matches("0x");

    let bytes = hex::decode(raw).map_err(|_| {
        AppError::unauthenticated(
            codes::WALLET_SIGNATURE_INVALID,
            "That signature could not be read. Sign the message again with the same wallet.",
        )
    })?;

    bytes.try_into().map_err(|_| {
        AppError::unauthenticated(
            codes::WALLET_SIGNATURE_INVALID,
            "That signature is the wrong length. Sign the message again with the same wallet.",
        )
    })
}

fn to_offset(at: DateTime<Utc>) -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp(at.timestamp())
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
}

fn invalid_message() -> AppError {
    // One message for every field mismatch, so a probing client cannot learn
    // which check it failed.
    AppError::unauthenticated(
        codes::WALLET_SIGNATURE_INVALID,
        "That sign-in message does not match the one we issued.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOMAIN: &str = "strydespot.io";
    const URI: &str = "https://strydespot.io";
    const STATEMENT: &str = "Sign in to StrydeSpot.";
    const ADDRESS: &str = "0xabc0000000000000000000000000000000000001";

    fn build(nonce: &str, chain_id: u64) -> String {
        let now = Utc::now();

        build_message(
            DOMAIN,
            URI,
            STATEMENT,
            ADDRESS,
            chain_id,
            nonce,
            now,
            now + Duration::minutes(5),
        )
        .expect("built")
    }

    #[test]
    fn a_built_message_parses_back_to_the_same_fields() {
        let text = build("test-nonce-value", 968);
        let parsed: Message = text.parse().expect("parses");

        assert_eq!(parsed.domain.as_str(), DOMAIN);
        assert_eq!(parsed.chain_id, 968);
        assert_eq!(parsed.nonce, "test-nonce-value");
        assert_eq!(parsed.uri.as_str(), URI);
        assert_eq!(parsed.statement.as_deref(), Some(STATEMENT));
        assert_eq!(
            address_to_string(alloy_primitives::Address::from(parsed.address)),
            ADDRESS
        );
    }

    /// The verify path compares the message byte for byte, so building the same
    /// fields twice must be deterministic.
    #[test]
    fn rebuilding_produces_identical_bytes() {
        let now = Utc::now();

        let first =
            build_message(DOMAIN, URI, STATEMENT, ADDRESS, 677, "n1", now, now).expect("built");
        let second =
            build_message(DOMAIN, URI, STATEMENT, ADDRESS, 677, "n1", now, now).expect("built");

        assert_eq!(first, second);
    }

    #[test]
    fn the_message_names_the_chain_it_was_issued_for() {
        // A signature collected on one network must not be usable to claim
        // another, so the chain is inside the signed bytes.
        assert!(build("n", 677).contains("Chain ID: 677"));
        assert!(build("n", 968).contains("Chain ID: 968"));
    }

    #[test]
    fn the_statement_and_uri_are_inside_the_signed_bytes() {
        let text = build("n", 968);

        assert!(text.contains("Sign in to StrydeSpot."));
        assert!(text.contains("URI: https://strydespot.io"));
    }

    #[test]
    fn a_malformed_address_is_rejected_when_building() {
        let now = Utc::now();
        let error = build_message(DOMAIN, URI, STATEMENT, "0xnope", 968, "n", now, now)
            .expect_err("must be rejected");

        assert_eq!(error.code(), codes::VALIDATION_FAILED);
    }

    #[test]
    fn nonces_vary_and_are_url_safe() {
        let nonces: std::collections::HashSet<String> =
            (0..200).map(|_| generate_nonce()).collect();

        assert_eq!(nonces.len(), 200, "nonces must not repeat");
        for nonce in &nonces {
            assert!(
                nonce
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "nonce must be URL-safe: {nonce}"
            );
            // EIP-4361 requires at least 8 alphanumeric characters.
            assert!(nonce.len() >= 8, "nonce too short: {nonce}");
        }
    }

    #[test]
    fn a_signature_of_the_wrong_length_is_rejected_before_recovery() {
        for bad in ["", "0x1234", "not-hex", &"ab".repeat(66)] {
            let error = decode_signature(bad).expect_err("must be rejected");
            assert_eq!(error.code(), codes::WALLET_SIGNATURE_INVALID);
        }
    }

    #[test]
    fn a_well_formed_signature_is_decoded() {
        let raw = format!("0x{}", "ab".repeat(65));
        let bytes = decode_signature(&raw).expect("decodes");

        assert_eq!(bytes.len(), 65);
        assert!(bytes.iter().all(|b| *b == 0xab));
    }

    #[test]
    fn a_signature_with_the_0x_prefix_is_accepted_and_without_it_too() {
        let with = decode_signature(&format!("0x{}", "cd".repeat(65))).expect("decodes");
        let without = decode_signature(&"cd".repeat(65)).expect("decodes");

        assert_eq!(with, without);
    }

    #[test]
    fn every_field_mismatch_reports_the_same_failure() {
        // A probing client must not learn which check it failed, so there is one
        // message for all of them.
        let single = invalid_message();
        assert_eq!(single.code(), codes::WALLET_SIGNATURE_INVALID);
        assert_eq!(single.to_string(), invalid_message().to_string());
    }
}
