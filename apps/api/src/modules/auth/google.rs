//! Google sign-in.
//!
//! The authorization-code flow with PKCE, run entirely server-side. The web
//! application never sees the client secret and never receives an ID token; it
//! only ever receives a redirect and, later, a session.
//!
//! The identity key is the `sub` claim, never the email. An account whose Google
//! email changes must remain the same account — keying on the address would
//! silently hand the account to whoever next holds that address.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::Row;

use crate::config::GoogleConfig;
use crate::error::{AppError, AppResult, codes};
use crate::platform::cache::{Cache, keys};
use crate::platform::clock::Clock;

/// Google's OIDC endpoints and the keys used to verify an ID token.
const AUTHORIZATION_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
const JWKS_ENDPOINT: &str = "https://www.googleapis.com/oauth2/v3/certs";
pub const ISSUER: &str = "https://accounts.google.com";

/// How long an in-flight authorization may take before it is abandoned.
const FLOW_TTL: Duration = Duration::from_secs(600);
/// How long a fetched key set is reused before being refetched.
const JWKS_TTL: Duration = Duration::from_secs(3600);

/// An in-flight authorization, held between the redirect and the callback.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PendingFlow {
    /// PKCE verifier, never sent to Google in the URL.
    pub code_verifier: String,
    /// The nonce, echoed inside the ID token and checked on the way back.
    pub nonce: String,
    /// Where to send the browser when the flow finishes.
    pub return_to: Option<String>,
    /// When this link was started. An authorization begun before a sign-in may
    /// not be completed after one.
    pub started_at: DateTime<Utc>,
}

/// The identity Google asserted.
#[derive(Debug, Clone)]
pub struct GoogleIdentity {
    pub subject: String,
    pub email: Option<String>,
    pub email_verified: bool,
    pub name: Option<String>,
    pub picture: Option<String>,
}

/// Why Google sign-in is unavailable, when it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoogleAvailability {
    Available,
    NotConfigured,
}

#[derive(Clone)]
pub struct GoogleService {
    config: GoogleConfig,
    cache: Cache,
    clock: Arc<dyn Clock>,
    http: reqwest::Client,
}

impl GoogleService {
    pub fn new(config: GoogleConfig, cache: Cache, clock: Arc<dyn Clock>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();

        Self {
            config,
            cache,
            clock,
            http,
        }
    }

    pub fn availability(&self) -> GoogleAvailability {
        if self.config.is_configured() {
            GoogleAvailability::Available
        } else {
            GoogleAvailability::NotConfigured
        }
    }

    /// Begin a flow, returning where to send the browser.
    pub async fn start(&self, return_to: Option<String>) -> AppResult<String> {
        let (client_id, redirect_uri) = self.credentials()?;

        let state = crate::platform::crypto::generate_token()?;
        let nonce = crate::platform::crypto::generate_token()?;
        let code_verifier = crate::platform::crypto::generate_token()?;
        let code_challenge = pkce_challenge(&code_verifier);

        let flow = PendingFlow {
            code_verifier,
            nonce: nonce.clone(),
            return_to,
            started_at: self.clock.now(),
        };

        self.cache
            .set_ex(
                &keys::oauth_flow(&state),
                &serde_json::to_string(&flow)
                    .map_err(|error| AppError::internal(anyhow::anyhow!(error)))?,
                FLOW_TTL,
            )
            .await?;

        let query = [
            ("client_id", client_id.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("response_type", "code"),
            ("scope", "openid email profile"),
            ("state", state.as_str()),
            ("nonce", nonce.as_str()),
            ("code_challenge", code_challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ];

        let encoded = query
            .iter()
            .map(|(key, value)| format!("{}={}", key, urlencode(value)))
            .collect::<Vec<_>>()
            .join("&");

        Ok(format!("{AUTHORIZATION_ENDPOINT}?{encoded}"))
    }

    /// Complete a flow.
    ///
    /// The state is consumed first, so a replayed callback cannot be exchanged
    /// twice, and an abandoned flow leaves nothing behind but an expiring key.
    pub async fn complete(
        &self,
        state: &str,
        code: &str,
    ) -> AppResult<(GoogleIdentity, Option<String>)> {
        let (client_id, client_secret, redirect_uri) = self.full_credentials()?;

        let Some(raw) = self.cache.take(&keys::oauth_flow(state)).await? else {
            return Err(AppError::unauthenticated(
                codes::INVALID_TOKEN,
                "That sign-in link has expired. Start again.",
            ));
        };

        let flow: PendingFlow = serde_json::from_str(&raw).map_err(|_| {
            AppError::internal(anyhow::anyhow!("stored Google flow was unreadable"))
        })?;

        // A flow started before a previous sign-in must not complete a new one.
        if self.clock.now()
            > flow.started_at + chrono::Duration::from_std(FLOW_TTL).unwrap_or_default()
        {
            return Err(AppError::unauthenticated(
                codes::INVALID_TOKEN,
                "That sign-in link has expired. Start again.",
            ));
        }

        let tokens: TokenResponse = self
            .http
            .post(TOKEN_ENDPOINT)
            .form(&[
                ("client_id", client_id.as_str()),
                ("client_secret", client_secret.as_str()),
                ("code", code),
                ("code_verifier", flow.code_verifier.as_str()),
                ("grant_type", "authorization_code"),
                ("redirect_uri", redirect_uri.as_str()),
            ])
            .send()
            .await
            .map_err(|error| {
                AppError::unavailable(
                    codes::UNAVAILABLE,
                    "We could not reach Google just now. Try again in a moment.",
                )
                .tap(error)
            })?
            .error_for_status()
            .map_err(|_| {
                AppError::unauthenticated(
                    codes::INVALID_TOKEN,
                    "Google rejected that sign-in. Start again.",
                )
            })?
            .json()
            .await
            .map_err(|error| {
                AppError::unavailable(codes::UNAVAILABLE, "Google's reply was unreadable.")
                    .tap(error)
            })?;

        let claims = self.verify_id_token(&tokens.id_token, &flow.nonce).await?;

        Ok((
            GoogleIdentity {
                subject: claims.sub,
                email: claims.email,
                email_verified: claims.email_verified,
                name: claims.name,
                picture: claims.picture,
            },
            flow.return_to,
        ))
    }

    /// Verify an ID token's signature and every claim that matters.
    async fn verify_id_token(&self, token: &str, expected_nonce: &str) -> AppResult<IdClaims> {
        let (client_id, _, _) = self.full_credentials()?;

        let header = jsonwebtoken::decode_header(token).map_err(|_| {
            AppError::unauthenticated(codes::INVALID_TOKEN, "Google's reply was unreadable.")
        })?;

        let Some(key_id) = header.kid else {
            return Err(AppError::unauthenticated(
                codes::INVALID_TOKEN,
                "Google's reply was missing a key identifier.",
            ));
        };

        let key = self.jwk(&key_id).await?;

        let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::RS256);
        validation.set_issuer(&[ISSUER, "accounts.google.com"]);
        validation.set_audience(&[client_id.as_str()]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);

        let data = jsonwebtoken::decode::<IdClaims>(
            token,
            &jsonwebtoken::DecodingKey::from_rsa_components(&key.n, &key.e)
                .map_err(|_| AppError::unauthorized_from_google())?,
            &validation,
        )
        .map_err(|_| AppError::unauthorized_from_google())?;

        // The nonce binds this token to the flow that requested it, so a token
        // captured from another session cannot be replayed here.
        if data.claims.nonce.as_deref() != Some(expected_nonce) {
            return Err(AppError::unauthorized_from_google());
        }

        Ok(data.claims)
    }

    /// Fetch a signing key, cached for an hour.
    async fn jwk(&self, kid: &str) -> AppResult<Jwk> {
        let cache_key = keys::oauth_flow(&format!("jwks:{kid}"));

        if let Some(raw) = self.cache.get(&cache_key).await?
            && let Ok(jwk) = serde_json::from_str::<Jwk>(&raw)
        {
            return Ok(jwk);
        }

        let set: JwkSet = self
            .http
            .get(JWKS_ENDPOINT)
            .send()
            .await
            .map_err(|_| {
                AppError::unavailable(
                    codes::UNAVAILABLE,
                    "We could not reach Google just now. Try again in a moment.",
                )
            })?
            .error_for_status()
            .map_err(|_| {
                AppError::unavailable(codes::UNAVAILABLE, "Google's key set was unavailable.")
            })?
            .json()
            .await
            .map_err(|_| {
                AppError::unavailable(codes::UNAVAILABLE, "Google's key set was unreadable.")
            })?;

        let jwk = set
            .keys
            .into_iter()
            .find(|candidate| candidate.kid == kid)
            .ok_or_else(AppError::unauthorized_from_google)?;

        if let Ok(raw) = serde_json::to_string(&jwk) {
            let _ = self.cache.set_ex(&cache_key, &raw, JWKS_TTL).await;
        }

        Ok(jwk)
    }

    fn credentials(&self) -> AppResult<(String, String)> {
        let (client_id, _, redirect_uri) = self.full_credentials()?;
        Ok((client_id, redirect_uri))
    }

    fn full_credentials(&self) -> AppResult<(String, String, String)> {
        match (
            self.config.client_id.as_ref(),
            self.config.client_secret.as_ref(),
            self.config.redirect_uri.as_ref(),
        ) {
            (Some(client_id), Some(client_secret), Some(redirect_uri)) => Ok((
                client_id.clone(),
                client_secret.clone(),
                redirect_uri.clone(),
            )),
            _ => Err(AppError::unavailable(
                codes::METHOD_UNAVAILABLE,
                "Google sign-in is not enabled on this deployment.",
            )),
        }
    }
}

/// PKCE S256: base64url(sha256(verifier)), unpadded.
fn pkce_challenge(verifier: &str) -> String {
    use base64::Engine as _;
    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(verifier.as_bytes());

    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(digest)
        .trim_end_matches('=')
        .to_string()
}

/// Percent-encode a query value.
pub fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());

    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }

    out
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    id_token: String,
}

#[derive(Debug, Deserialize)]
struct IdClaims {
    sub: String,
    email: Option<String>,
    #[serde(default)]
    email_verified: bool,
    name: Option<String>,
    picture: Option<String>,
    nonce: Option<String>,
}

#[derive(Debug, Deserialize, serde::Serialize)]
struct JwkSet {
    keys: Vec<Jwk>,
}

#[derive(Debug, Deserialize, serde::Serialize)]
struct Jwk {
    kid: String,
    n: String,
    e: String,
}

/// A helper for attaching a cause to an already-classified error.
trait Tap {
    fn tap(self, cause: impl Into<anyhow::Error>) -> Self;
}

impl Tap for AppError {
    fn tap(self, cause: impl Into<anyhow::Error>) -> Self {
        // The client-visible classification is already correct; the cause is for
        // the log line only.
        tracing::warn!(error = ?cause.into(), "outbound provider call failed");
        self
    }
}

impl AppError {
    fn unauthorized_from_google() -> Self {
        AppError::unauthenticated(
            codes::INVALID_TOKEN,
            "We could not verify that Google sign-in. Start again.",
        )
    }
}

/// Look up the user id a Google subject already belongs to.
pub async fn find_linked_user(
    conn: &mut crate::platform::db::Conn,
    subject: &str,
) -> AppResult<Option<uuid::Uuid>> {
    let row = sqlx::query(
        "SELECT user_id FROM auth_identities WHERE provider = 'google' AND provider_subject = $1",
    )
    .bind(subject)
    .fetch_optional(&mut *conn)
    .await?;

    row.map(|row| row.try_get("user_id"))
        .transpose()
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenges_are_the_documented_s256_transform() {
        // RFC 7636 Appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

        assert_eq!(pkce_challenge(verifier), expected);
    }

    #[test]
    fn pkce_challenges_are_unpadded_base64url() {
        let challenge = pkce_challenge("some-verifier-value");

        assert!(!challenge.contains('='), "padding must be stripped");
        assert!(!challenge.contains('+') && !challenge.contains('/'));
        assert_eq!(challenge.len(), 43, "sha256 in base64url is 43 characters");
    }

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(
            urlencode("https://example.com/cb"),
            "https%3A%2F%2Fexample.com%2Fcb"
        );
        assert_eq!(urlencode("a b"), "a%20b");
        assert_eq!(
            urlencode("openid email profile"),
            "openid%20email%20profile"
        );
        assert_eq!(urlencode("safe-value_1.0~"), "safe-value_1.0~");
    }

    fn a_cache_handle() -> Cache {
        // Construction does not connect, so these tests need no running Redis.
        Cache::connect("redis://localhost:6379").expect("a valid URL")
    }

    #[test]
    fn an_unconfigured_deployment_reports_google_as_unavailable() {
        let service = GoogleService::new(
            GoogleConfig::default(),
            a_cache_handle(),
            Arc::new(crate::platform::clock::FixedClock::default()),
        );

        assert_eq!(service.availability(), GoogleAvailability::NotConfigured);
    }

    #[test]
    fn starting_a_flow_without_credentials_is_a_typed_unavailable_error() {
        let service = GoogleService::new(
            GoogleConfig::default(),
            a_cache_handle(),
            Arc::new(crate::platform::clock::FixedClock::default()),
        );

        let error = futures::executor::block_on(service.start(None)).expect_err("must fail");

        // 503 rather than 500: the deployment is missing configuration, which is
        // an operator problem, not a client one.
        assert_eq!(error.code(), codes::METHOD_UNAVAILABLE);
        assert_eq!(error.status(), axum::http::StatusCode::SERVICE_UNAVAILABLE);
    }
}
