//! Token issuance and verification.
//!
//! Two tokens with different jobs and different lifetimes. The access token is a
//! short-lived JWT so most requests need no database round-trip for identity.
//! The refresh token is opaque, long-lived, stored only as a hash, and rotated on
//! every use so that theft is detectable.

use chrono::{DateTime, Duration, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use uuid::Uuid;

use crate::error::{AppError, AppResult, codes};
use crate::modules::auth::domain::AccessClaims;
use crate::platform::crypto::{Secret, generate_token, sha256_hex};

/// Issues and validates access tokens.
#[derive(Clone)]
pub struct TokenIssuer {
    encoding: EncodingKey,
    decoding: DecodingKey,
    access_ttl: Duration,
}

impl TokenIssuer {
    pub fn new(secret: &Secret<String>, access_ttl: std::time::Duration) -> Self {
        let bytes = secret.expose().as_bytes();

        Self {
            encoding: EncodingKey::from_secret(bytes),
            decoding: DecodingKey::from_secret(bytes),
            access_ttl: Duration::from_std(access_ttl).unwrap_or_else(|_| Duration::minutes(15)),
        }
    }

    /// Mint an access token for a session.
    pub fn issue_access(
        &self,
        user_id: Uuid,
        session_id: Uuid,
        now: DateTime<Utc>,
    ) -> AppResult<(String, DateTime<Utc>)> {
        let expires_at = now + self.access_ttl;

        let claims = AccessClaims {
            sub: user_id,
            sid: session_id,
            iat: now.timestamp(),
            exp: expires_at.timestamp(),
            jti: Uuid::now_v7(),
        };

        let token = jsonwebtoken::encode(&Header::new(Algorithm::HS256), &claims, &self.encoding)
            .map_err(|error| {
            AppError::internal(anyhow::Error::new(error).context("encoding a token"))
        })?;

        Ok((token, expires_at))
    }

    /// Validate an access token and return its claims.
    pub fn verify_access(&self, token: &str) -> AppResult<AccessClaims> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_required_spec_claims(&["exp", "sub"]);

        // A token without an audience is not a token for a different service, so
        // audience checking is off rather than configured to a value nothing sets.
        validation.validate_aud = false;

        let data = jsonwebtoken::decode::<AccessClaims>(token, &self.decoding, &validation)
            .map_err(|error| {
                use jsonwebtoken::errors::ErrorKind;

                let detail = match error.kind() {
                    ErrorKind::ExpiredSignature => "Your session has ended. Sign in again.",
                    _ => "That token is not valid.",
                };

                AppError::unauthenticated(codes::INVALID_TOKEN, detail)
            })?;

        Ok(data.claims)
    }

    pub fn access_ttl(&self) -> Duration {
        self.access_ttl
    }
}

/// Generate an opaque refresh token and the hash to store for it.
///
/// The plaintext is returned to the caller and never persisted. A database leak
/// therefore yields no usable credential.
pub fn issue_refresh() -> AppResult<(String, String)> {
    let token = generate_token()?;
    let hash = hash_refresh(&token);

    Ok((token, hash))
}

pub fn hash_refresh(token: &str) -> String {
    sha256_hex(token)
}

/// Generate a single-use token for an emailed link.
pub fn issue_verification_token() -> AppResult<(String, String)> {
    let token = generate_token()?;
    let hash = sha256_hex(&token);

    Ok((token, hash))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issuer() -> TokenIssuer {
        TokenIssuer::new(
            &Secret::new("a-test-secret-that-is-comfortably-longer-than-thirty-two".into()),
            std::time::Duration::from_secs(900),
        )
    }

    #[test]
    fn an_issued_token_verifies_and_carries_the_expected_identity() {
        let issuer = issuer();
        let user_id = Uuid::now_v7();
        let session_id = Uuid::now_v7();

        let (token, expires_at) = issuer
            .issue_access(user_id, session_id, Utc::now())
            .expect("issued");

        let claims = issuer.verify_access(&token).expect("verifies");

        assert_eq!(claims.sub, user_id);
        assert_eq!(claims.sid, session_id);
        assert!(expires_at > Utc::now());
        assert_eq!(claims.exp, expires_at.timestamp());
    }

    #[test]
    fn a_token_signed_with_another_secret_is_refused() {
        let other = TokenIssuer::new(
            &Secret::new("a-completely-different-secret-of-sufficient-length!!".into()),
            std::time::Duration::from_secs(900),
        );

        let (token, _) = other
            .issue_access(Uuid::now_v7(), Uuid::now_v7(), Utc::now())
            .expect("issued");

        let error = issuer().verify_access(&token).expect_err("must be refused");
        assert_eq!(error.status(), axum::http::StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn an_expired_token_is_refused_with_a_message_that_says_so() {
        let issuer = TokenIssuer::new(
            &Secret::new("a-test-secret-that-is-comfortably-longer-than-thirty-two".into()),
            std::time::Duration::from_secs(1),
        );

        let past = Utc::now() - Duration::hours(1);
        let (token, _) = issuer
            .issue_access(Uuid::now_v7(), Uuid::now_v7(), past)
            .expect("issued");

        let error = issuer.verify_access(&token).expect_err("must be refused");
        assert!(
            error.to_string().contains("session has ended"),
            "the client should be told the session ended, not that the token is malformed: {error}"
        );
    }

    #[test]
    fn garbage_is_refused_rather_than_panicking() {
        let issuer = issuer();

        for bad in ["", "not.a.token", "a.b.c", "eyJhbGciOiJub25lIn0.e30."] {
            let error = issuer.verify_access(bad).expect_err("must be refused");
            assert_eq!(error.status(), axum::http::StatusCode::UNAUTHORIZED);
        }
    }

    #[test]
    fn two_tokens_issued_in_the_same_second_are_distinct() {
        // Without a unique jti they would be byte-identical, and a client that
        // logged one could not tell it from the other.
        let issuer = issuer();
        let now = Utc::now();

        let (first, _) = issuer
            .issue_access(Uuid::now_v7(), Uuid::now_v7(), now)
            .expect("a");
        let (second, _) = issuer
            .issue_access(Uuid::now_v7(), Uuid::now_v7(), now)
            .expect("b");

        assert_ne!(first, second);
    }

    #[test]
    fn refresh_tokens_are_random_and_only_their_hash_is_derivable() {
        let (first, first_hash) = issue_refresh().expect("token");
        let (second, second_hash) = issue_refresh().expect("token");

        assert_ne!(first, second);
        assert_ne!(first_hash, second_hash);
        assert_eq!(hash_refresh(&first), first_hash);
        assert_ne!(first, first_hash, "the stored value must not be the token");
        assert_eq!(first_hash.len(), 64, "sha256 hex");
    }

    #[test]
    fn verification_tokens_are_hashed_the_same_way() {
        let (token, hash) = issue_verification_token().expect("token");

        assert_eq!(sha256_hex(&token), hash);
        assert!(token.len() > 20);
    }
}
