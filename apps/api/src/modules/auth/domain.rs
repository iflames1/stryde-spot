//! Authentication types and request shapes.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::{IdentityProvider, RevokeReason};

/// The claims carried by an access token.
///
/// Deliberately minimal: identity, the session it belongs to, and expiry. **No
/// roles.** Authorization reads membership from the database on every decision,
/// so a token minted before a role changed cannot grant the old role.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessClaims {
    /// The user this token authenticates.
    pub sub: Uuid,
    /// The session row. Checked on every request, so revoking a session
    /// invalidates tokens that have not yet expired.
    pub sid: Uuid,
    /// Issued at, unix seconds.
    pub iat: i64,
    /// Expiry, unix seconds.
    pub exp: i64,
    /// Unique token id, so two tokens issued in the same second are distinct.
    pub jti: Uuid,
}

/// A newly issued session.
#[derive(Debug, Clone)]
pub struct IssuedSession {
    pub session_id: Uuid,
    pub access_token: String,
    pub access_expires_at: DateTime<Utc>,
    /// The opaque refresh token. Returned to the caller exactly once; only its
    /// hash is stored.
    pub refresh_token: String,
    pub refresh_expires_at: DateTime<Utc>,
}

/// A session as listed for its owner.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionSummary {
    pub id: Uuid,
    pub user_agent: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: DateTime<Utc>,
    pub revoked: bool,
    pub revoke_reason: Option<RevokeReason>,
    /// Whether this is the session making the request.
    pub current: bool,
}

/// An authentication method attached to an account.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct IdentitySummary {
    pub id: Uuid,
    pub provider: IdentityProvider,
    /// The address or email this method authenticates, where there is one.
    pub label: Option<String>,
    pub email_verified: bool,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

// ─── Request bodies ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    pub display_name: String,
    /// Optional. When absent, one is generated from the display name.
    pub handle: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct VerifyEmailRequest {
    pub token: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ResetPasswordRequest {
    pub token: String,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetPasswordRequest {
    pub current_password: Option<String>,
    pub new_password: String,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateProfileRequest {
    pub display_name: Option<String>,
    pub bio: Option<String>,
    /// Present and empty clears the field; absent leaves it unchanged.
    #[serde(default, deserialize_with = "double_option")]
    pub avatar_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub website_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub github_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub x_url: Option<Option<String>>,
    pub other_links: Option<serde_json::Value>,
    pub skills: Option<Vec<String>>,
}

/// Distinguish an absent JSON field from an explicit `null`.
///
/// Without this, `{"avatar_url": null}` and `{}` are indistinguishable, and one
/// of "clear it" or "leave it alone" becomes unexpressible.
fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

/// The response to a successful sign-in or refresh.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionResponse {
    pub access_token: String,
    pub expires_at: DateTime<Utc>,
    pub user: crate::modules::users::domain::OwnProfile,
}

/// A freshly established session.
///
/// The refresh token is deliberately *not* part of the response body: it belongs
/// in a cookie the client's scripts cannot read. Carrying both here means a
/// handler cannot accidentally serialise the credential into JSON.
#[derive(Debug, Clone)]
pub struct AuthenticatedSession {
    pub response: SessionResponse,
    pub refresh_token: String,
    pub refresh_expires_at: DateTime<Utc>,
}

/// The response to a registration, which does not sign the user in.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RegisterResponse {
    pub user: crate::modules::users::domain::OwnProfile,
    /// Whether a verification email was sent. False when email delivery is not
    /// configured, so a client does not promise something that will not arrive.
    pub verification_email_sent: bool,
}

/// The challenge a wallet must sign.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct WalletChallengeRequest {
    pub address: String,
    pub chain_id: u64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WalletChallengeResponse {
    /// The exact EIP-4361 message to sign. Reconstructed server-side and
    /// revalidated on the way back, never trusted as submitted.
    pub message: String,
    pub nonce: String,
    pub expires_at: DateTime<Utc>,
    pub chain_id: u64,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct WalletVerifyRequest {
    pub message: String,
    pub signature: String,
}

/// A change of the account's own email address.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ChangeEmailRequest {
    pub email: String,
    /// The current password, for accounts that have one. Google and wallet
    /// accounts prove freshness by re-authenticating instead.
    pub password: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_claims_carry_no_authority() {
        let claims = AccessClaims {
            sub: Uuid::now_v7(),
            sid: Uuid::now_v7(),
            iat: 0,
            exp: 0,
            jti: Uuid::now_v7(),
        };

        let json = serde_json::to_string(&claims).expect("serialisable");

        // A token that carried a role would keep granting it after the role was
        // taken away.
        for forbidden in ["role", "admin", "scope", "org"] {
            assert!(
                !json.contains(forbidden),
                "claims must not carry {forbidden}"
            );
        }
    }

    #[test]
    fn an_explicit_null_is_distinguishable_from_an_absent_field() {
        #[derive(Deserialize)]
        struct Body {
            #[serde(default, deserialize_with = "double_option")]
            avatar_url: Option<Option<String>>,
        }

        let absent: Body = serde_json::from_str("{}").expect("parses");
        let explicit: Body = serde_json::from_str(r#"{"avatar_url": null}"#).expect("parses");
        let present: Body =
            serde_json::from_str(r#"{"avatar_url": "https://example.com/a.png"}"#).expect("parses");

        assert_eq!(absent.avatar_url, None, "absent means leave unchanged");
        assert_eq!(explicit.avatar_url, Some(None), "null means clear it");
        assert_eq!(
            present.avatar_url,
            Some(Some("https://example.com/a.png".to_string()))
        );
    }
}
