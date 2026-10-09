//! The OAuth 2.0 clients for the providers a contributor can connect.
//!
//! One implementation rather than two, because the *protocol* is the same for
//! both: authorization code with PKCE, a token endpoint that takes a form body,
//! and a profile endpoint that returns JSON. What differs is the endpoints, the
//! scopes, the shape of the profile reply, and whether a refresh token is issued
//! at all. Those are data, so they are a struct rather than a branch.
//!
//! This is deliberately not the same code path as `modules/auth/google.rs`. That
//! flow is OpenID Connect: it verifies a signed ID token against a key set, and
//! the security property is a signature. These flows are plain OAuth 2.0: there
//! is no signature to verify, and the security properties are the state
//! parameter, the PKCE verifier, and the fact that the token comes back over
//! TLS from an endpoint we chose. Sharing an abstraction across both would mean
//! a parameter that says "verify a signature or do not", which is the kind of
//! flag that ends up set wrongly.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::time::Duration;

use crate::domain::ConnectionProvider;
use crate::error::{AppError, codes};

/// Where a provider's OAuth endpoints live, and what to ask for.
pub struct ProviderSpec {
    pub provider: ConnectionProvider,
    pub authorization_endpoint: &'static str,
    pub token_endpoint: &'static str,
    pub profile_endpoint: &'static str,
    /// The permissions needed to read activity. Kept as the base set: a
    /// requirement that needs more asks for more explicitly.
    pub default_scopes: &'static [&'static str],
    /// Whether the provider issues a refresh token. GitHub issues one only if the
    /// OAuth app has expiring tokens enabled, so a check that finds no refresh
    /// token there is normal rather than a failure.
    pub issues_refresh_token: bool,
    /// Whether the token endpoint wants client credentials in the body rather
    /// than in a Basic header. X requires Basic; GitHub accepts either and
    /// rejects Basic with some app types.
    pub credentials_in_body: bool,
}

/// GitHub. `read:user` identifies the account; `public_repo` covers the public
/// repository checks. Private repositories need `repo`, which is requested only
/// when a Stryde actually requires one, because it is a much wider grant.
pub const GITHUB: ProviderSpec = ProviderSpec {
    provider: ConnectionProvider::Github,
    authorization_endpoint: "https://github.com/login/oauth/authorize",
    token_endpoint: "https://github.com/login/oauth/access_token",
    profile_endpoint: "https://api.github.com/user",
    default_scopes: &["read:user", "public_repo"],
    issues_refresh_token: false,
    credentials_in_body: true,
};

/// X. `offline.access` is what makes a refresh token possible, and it has to be
/// requested up front: without it the connection dies silently in two hours.
pub const X: ProviderSpec = ProviderSpec {
    provider: ConnectionProvider::X,
    authorization_endpoint: "https://x.com/i/oauth2/authorize",
    token_endpoint: "https://api.x.com/2/oauth2/token",
    profile_endpoint: "https://api.x.com/2/users/me",
    default_scopes: &["tweet.read", "users.read", "like.read", "offline.access"],
    issues_refresh_token: true,
    credentials_in_body: false,
};

pub fn spec_for(provider: ConnectionProvider) -> &'static ProviderSpec {
    match provider {
        ConnectionProvider::Github => &GITHUB,
        ConnectionProvider::X => &X,
    }
}

/// The scopes a check needs that a connection has not been granted.
///
/// Drives the incremental-authorisation prompt: the interface can say exactly
/// what is missing and why, rather than asking the user to reconnect and hoping.
pub fn missing_scopes(
    provider: ConnectionProvider,
    granted: &[String],
    required: &[&str],
) -> Vec<String> {
    let spec = spec_for(provider);

    required
        .iter()
        .filter(|scope| !granted.iter().any(|have| have == *scope))
        .map(|scope| {
            // Say what a permission is for. A user asked to grant `repo` deserves
            // to know it means reading private repositories, not that the word
            // means something.
            describe_scope(spec.provider, scope).to_string()
        })
        .collect()
}

/// What a scope permits, in plain language.
pub fn describe_scope(provider: ConnectionProvider, scope: &str) -> &'static str {
    match (provider, scope) {
        (ConnectionProvider::Github, "read:user") => "your GitHub profile",
        (ConnectionProvider::Github, "public_repo") => "your public repositories",
        (ConnectionProvider::Github, "repo") => "your private repositories",
        (ConnectionProvider::X, "tweet.read") => "posts on your timeline",
        (ConnectionProvider::X, "users.read") => "your X profile",
        (ConnectionProvider::X, "like.read") => "the posts you have liked",
        (ConnectionProvider::X, "offline.access") => {
            "keeping this connection alive without signing in again"
        }
        _ => "an additional permission",
    }
}

/// An in-flight authorisation, held between the redirect and the callback.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PendingFlow {
    pub provider: ConnectionProvider,
    pub code_verifier: String,
    /// Extra scopes this authorisation is asking for, on top of the defaults.
    /// Carried through so the callback records what was actually requested.
    pub extra_scopes: Vec<String>,
    pub started_at: DateTime<Utc>,
    /// Which account began the flow. A flow started by one account must not be
    /// completed by another, even holding the state value.
    pub user_id: uuid::Uuid,
}

/// The account a provider told us this token belongs to.
#[derive(Debug, Clone)]
pub struct ProviderIdentity {
    pub subject: String,
    pub handle: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

/// Tokens a provider returned.
#[derive(Debug, Clone)]
pub struct ProviderTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub scopes: Vec<String>,
    pub expires_at: Option<DateTime<Utc>>,
}

/// How long an in-flight authorisation may take before it is abandoned.
pub const FLOW_TTL: Duration = Duration::from_secs(600);

/// Build the URL to send the browser to.
///
/// `force_consent` is the difference between signing in again and granting an
/// *additional* permission, which is why the caller has to choose it rather than
/// this defaulting to either.
pub fn authorize_url(
    spec: &ProviderSpec,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    scopes: &[String],
    code_challenge: &str,
    force_consent: bool,
) -> String {
    let mut query = vec![
        ("client_id", client_id.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("response_type", "code".to_string()),
        ("scope", scopes.join(" ")),
        ("state", state.to_string()),
        ("code_challenge", code_challenge.to_string()),
        ("code_challenge_method", "S256".to_string()),
    ];

    // Asking again is what grants an *additional* permission. Without this,
    // GitHub re-uses the previous grant and silently returns a token without the
    // new scope, which is the failure mode that looks like our bug.
    if force_consent {
        query.push(("prompt", "consent".to_string()));
    }

    build_url(spec.authorization_endpoint, &query)
}

fn build_url(base: &str, query: &[(&str, String)]) -> String {
    let encoded = query
        .iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(key, value)| format!("{}={}", key, urlencode(value)))
        .collect::<Vec<_>>()
        .join("&");

    format!("{base}?{encoded}")
}

/// PKCE S256: base64url(sha256(verifier)), unpadded.
pub fn pkce_challenge(verifier: &str) -> String {
    use base64::Engine as _;
    use sha2::{Digest, Sha256};

    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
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

/// The token endpoint's reply.
#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<i64>,
    /// Space-separated, when the provider reports it at all. GitHub returns the
    /// granted scopes in the response; X does not, so the requested set is
    /// recorded instead.
    pub scope: Option<String>,
}

impl TokenResponse {
    /// The granted scopes, falling back to what was asked for.
    ///
    /// The fallback is honest but imperfect, and it is why X's granted scopes are
    /// simply the requested ones: X omits the field, and a connection that says
    /// "granted" about something it cannot check would produce a confusing
    /// failure later instead of a clear prompt now.
    pub fn granted_scopes(&self, requested: &[String]) -> Vec<String> {
        match &self.scope {
            Some(raw) if !raw.trim().is_empty() => raw
                .split([' ', ',', '+'])
                .filter(|part| !part.is_empty())
                .map(|part| part.to_string())
                .collect(),
            _ => requested.to_vec(),
        }
    }

    pub fn expires_at(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.expires_in
            .map(|seconds| now + chrono::Duration::seconds(seconds))
    }
}

/// GitHub's profile reply.
#[derive(Debug, Deserialize)]
pub struct GithubProfile {
    pub id: i64,
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
}

impl From<GithubProfile> for ProviderIdentity {
    fn from(profile: GithubProfile) -> Self {
        Self {
            // The numeric id, not the login: a handle can be changed and the
            // renamed account must stay the same account.
            subject: profile.id.to_string(),
            handle: Some(profile.login),
            display_name: profile.name,
            avatar_url: profile.avatar_url,
        }
    }
}

/// X's profile reply. Wrapped, because the API returns `{"data": {...}}`.
#[derive(Debug, Deserialize)]
pub struct XProfileEnvelope {
    pub data: XProfile,
}

#[derive(Debug, Deserialize)]
pub struct XProfile {
    pub id: String,
    pub username: String,
    pub name: Option<String>,
}

impl From<XProfile> for ProviderIdentity {
    fn from(profile: XProfile) -> Self {
        Self {
            subject: profile.id,
            handle: Some(profile.username),
            display_name: profile.name,
            // The X API's v2 user object does not include an avatar without an
            // extra field expansion, and a broken avatar is worse than none.
            avatar_url: None,
        }
    }
}

/// Interpret a provider's error body into something a person can act on.
///
/// The important classification is `misconfigured` against `transient`: a client
/// id that no longer exists is our problem to fix, and reporting it as a
/// contributor failure would send them looking for a mistake they did not make.
pub fn classify_token_error(status: u16, body: &str) -> AppError {
    match status {
        // A rejected client, a bad redirect URI, or a grant the app is not
        // allowed. All of these need an operator.
        400 | 401 if body.contains("invalid_client") || body.contains("unauthorized_client") => {
            AppError::unavailable(
                codes::UNAVAILABLE,
                "Connecting an account is not working on this deployment right now.",
            )
        }
        // The code was already used, or it belonged to a different flow.
        400 | 401 | 403 => AppError::unprocessable(
            codes::INVALID_TOKEN,
            "That authorisation has expired. Start the connection again.",
        ),
        429 => AppError::unavailable(
            codes::RATE_LIMITED,
            "The provider is rate limiting us. Try again in a few minutes.",
        ),
        _ => AppError::unavailable(
            codes::UNAVAILABLE,
            "We could not reach the provider just now. Try again in a moment.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_authorize_url_carries_pkce_and_state() {
        let url = authorize_url(
            &GITHUB,
            "client-123",
            "https://api.example.com/callback",
            "state-abc",
            &["read:user".to_string(), "public_repo".to_string()],
            "challenge-xyz",
            false,
        );

        assert!(url.starts_with("https://github.com/login/oauth/authorize?"));
        assert!(url.contains("client_id=client-123"));
        assert!(url.contains("state=state-abc"));
        assert!(url.contains("code_challenge=challenge-xyz"));
        assert!(url.contains("code_challenge_method=S256"));
        // The redirect URI has to be percent-encoded or GitHub reads the path as
        // part of the query.
        assert!(url.contains("redirect_uri=https%3A%2F%2Fapi.example.com%2Fcallback"));
        // Two scopes become one space-separated value, encoded.
        assert!(url.contains("scope=read%3Auser%20public_repo"));
    }

    #[test]
    fn asking_again_asks_for_consent() {
        let without = authorize_url(
            &GITHUB,
            "id",
            "https://example.com/cb",
            "s",
            &[],
            "c",
            false,
        );
        let with = authorize_url(&GITHUB, "id", "https://example.com/cb", "s", &[], "c", true);

        // Without consent, GitHub reuses the previous grant and returns a token
        // that is still missing the permission we just asked for.
        assert!(!without.contains("prompt=consent"));
        assert!(with.contains("prompt=consent"));
    }

    #[test]
    fn pkce_challenges_are_pinned_to_their_verifier() {
        let challenge = pkce_challenge("a-verifier-value");
        assert_eq!(challenge, pkce_challenge("a-verifier-value"));
        assert_ne!(challenge, pkce_challenge("a-different-verifier"));
        // base64url, unpadded, and 32 bytes of digest.
        assert!(!challenge.contains('='));
        assert!(!challenge.contains('+'));
        assert!(!challenge.contains('/'));
        assert_eq!(challenge.len(), 43);
    }

    #[test]
    fn granted_scopes_come_from_the_provider_when_it_says() {
        let response = TokenResponse {
            access_token: "t".into(),
            refresh_token: None,
            expires_in: None,
            scope: Some("read:user public_repo".into()),
        };

        assert_eq!(
            response.granted_scopes(&["read:user".to_string()]),
            vec!["read:user", "public_repo"]
        );
    }

    #[test]
    fn a_provider_that_omits_scopes_falls_back_to_what_was_asked_for() {
        let response = TokenResponse {
            access_token: "t".into(),
            refresh_token: None,
            expires_in: None,
            scope: None,
        };

        let requested = vec!["tweet.read".to_string(), "offline.access".to_string()];
        assert_eq!(response.granted_scopes(&requested), requested);
    }

    #[test]
    fn expiry_is_derived_from_the_lifetime() {
        let now = Utc::now();

        let with_lifetime = TokenResponse {
            access_token: "t".into(),
            refresh_token: None,
            expires_in: Some(7200),
            scope: None,
        };
        assert_eq!(
            with_lifetime.expires_at(now),
            Some(now + chrono::Duration::seconds(7200))
        );

        // GitHub's default: no expiry, so the token is usable until refused.
        let without = TokenResponse {
            access_token: "t".into(),
            refresh_token: None,
            expires_in: None,
            scope: None,
        };
        assert_eq!(without.expires_at(now), None);
    }

    #[test]
    fn missing_scopes_are_named_in_plain_language() {
        let missing = missing_scopes(
            ConnectionProvider::Github,
            &["read:user".to_string()],
            &["read:user", "repo"],
        );

        assert_eq!(missing, vec!["your private repositories"]);
    }

    #[test]
    fn a_scope_already_granted_is_not_asked_for_again() {
        let missing = missing_scopes(
            ConnectionProvider::X,
            &["tweet.read".to_string(), "users.read".to_string()],
            &["tweet.read", "users.read"],
        );

        assert!(missing.is_empty());
    }

    #[test]
    fn a_rejected_client_is_our_problem_not_the_contributors() {
        let error = classify_token_error(401, r#"{"error":"invalid_client"}"#);

        assert_eq!(error.status(), axum::http::StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            !error.to_string().contains("invalid_client"),
            "the provider's wording must not reach the user"
        );
    }

    #[test]
    fn a_spent_code_asks_the_user_to_start_again() {
        let error = classify_token_error(400, r#"{"error":"invalid_grant"}"#);

        assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn a_provider_rate_limit_is_reported_as_one() {
        let error = classify_token_error(429, "");
        assert_eq!(error.code(), codes::RATE_LIMITED);
    }

    #[test]
    fn github_identifies_an_account_by_id_not_by_handle() {
        // A renamed account must remain the same account.
        let identity = ProviderIdentity::from(GithubProfile {
            id: 583231,
            login: "octocat".into(),
            name: Some("The Octocat".into()),
            avatar_url: None,
        });

        assert_eq!(identity.subject, "583231");
        assert_eq!(identity.handle.as_deref(), Some("octocat"));

        let renamed = ProviderIdentity::from(GithubProfile {
            id: 583231,
            login: "octocat-renamed".into(),
            name: None,
            avatar_url: None,
        });

        assert_eq!(
            renamed.subject, identity.subject,
            "a rename must not create a second connection"
        );
    }

    #[test]
    fn x_profiles_are_read_out_of_their_envelope() {
        let envelope: XProfileEnvelope = serde_json::from_str(
            r#"{"data":{"id":"2244994945","username":"XDevelopers","name":"X"}}"#,
        )
        .expect("parsed");

        let identity = ProviderIdentity::from(envelope.data);
        assert_eq!(identity.subject, "2244994945");
        assert_eq!(identity.handle.as_deref(), Some("XDevelopers"));
    }
}
