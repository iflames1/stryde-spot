//! Request extractors that establish who is asking.
//!
//! Authentication happens here and nowhere else. A handler that takes
//! [`Authorized`] cannot forget to check a token, and a handler that takes
//! [`MaybeActor`] has explicitly opted into unauthenticated callers.
//!
//! The token carries identity only. Roles are read from the database on every
//! request, so a token minted before a role was revoked cannot keep granting it,
//! and a suspended account stops working immediately rather than when its token
//! happens to expire.

use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;

use crate::authz::{AuthzContext, Actor, Resource};
use crate::domain::OrgRole;
use crate::error::{AppError, AppResult, codes};
use crate::http::AppState;
use crate::modules::users::domain::User;

/// The authenticated caller.
#[derive(Debug, Clone)]
pub struct Authorized {
    pub actor: Actor,
    pub user: User,
    /// The session this request arrived on, so a handler can mark it as current
    /// or revoke it.
    pub session_id: uuid::Uuid,
}

impl Authorized {
    pub fn user_id(&self) -> uuid::Uuid {
        self.user.id
    }

    pub fn is_platform_admin(&self) -> bool {
        self.actor.is_platform_admin()
    }

    /// Resolve the memberships needed to authorize an action on a resource.
    ///
    /// The resulting context belongs to this actor, which the policy checks, so a
    /// handler cannot accidentally authorize somebody else's membership.
    pub async fn authz_context(
        &self,
        state: &AppState,
        resource: &Resource,
    ) -> AppResult<AuthzContext> {
        let mut context = AuthzContext::for_user(self.user.id);

        if let Some(organization_id) = resource.organization_id() {
            let mut conn = state.db.acquire().await?;

            if let Some(role) =
                crate::modules::organizations::repo::role_of(&mut conn, organization_id, self.user.id)
                    .await?
            {
                context = context.with_membership(organization_id, role);
            }
        }

        Ok(context)
    }
}

impl FromRequestParts<AppState> for Authorized {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer_token(parts).ok_or_else(|| {
            AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to do that.")
        })?;

        let claims = state.tokens.verify_access(token)?;

        let mut conn = state.db.acquire().await?;

        // The session row is the authority, not the token. A revoked session
        // ends access even while its access token is still within its lifetime.
        let session = crate::modules::auth::repo::find_session(&mut conn, claims.sid)
            .await?
            .ok_or_else(|| ended_session())?;

        if session.revoked_at.is_some() {
            return Err(ended_session());
        }

        if session.expires_at <= state.clock.now() {
            return Err(AppError::unauthenticated(
                codes::SESSION_EXPIRED,
                "Your session has ended. Sign in again.",
            ));
        }

        if session.user_id != claims.sub {
            return Err(ended_session());
        }

        let user = crate::modules::users::repo::find_by_id(&mut conn, claims.sub)
            .await?
            .ok_or_else(|| ended_session())?;

        if !user.is_active() {
            return Err(AppError::forbidden(
                codes::ACCOUNT_SUSPENDED,
                "That account is suspended.",
            ));
        }

        Ok(Self {
            actor: Actor::user(user.id, user.platform_role),
            user,
            session_id: claims.sid,
        })
    }
}

/// The caller, if there is one.
///
/// For endpoints that serve both anonymous and signed-in visitors — a Stryde
/// list that hides drafts from strangers, for instance.
#[derive(Debug, Clone)]
pub struct MaybeActor(pub Actor);

impl FromRequestParts<AppState> for MaybeActor {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        // A malformed or expired token resolves to anonymous rather than an
        // error: a public page must not break because a stale token was
        // presented, and anything that requires identity will say so itself.
        let actor = match Authorized::from_request_parts(parts, state).await {
            Ok(authorized) => authorized.actor,
            Err(_) => Actor::Anonymous,
        };

        Ok(MaybeActor(actor))
    }
}

impl MaybeActor {
    pub fn is_authenticated(&self) -> bool {
        !self.actor.is_anonymous()
    }
}

/// Extract a bearer token from the `Authorization` header.
fn bearer_token(parts: &Parts) -> Option<&str> {
    let raw = parts.headers.get(axum::http::header::AUTHORIZATION)?.to_str().ok()?;

    let (scheme, token) = raw.split_once(' ')?;

    if !scheme.eq_ignore_ascii_case("bearer") || token.trim().is_empty() {
        return None;
    }

    Some(token.trim())
}

fn ended_session() -> AppError {
    AppError::unauthenticated(codes::SESSION_REVOKED, "Your session has ended. Sign in again.")
}

/// Look up a membership role directly, for handlers that need one specific
/// answer without going through the policy.
pub async fn membership_role(
    state: &AppState,
    organization_id: uuid::Uuid,
    user_id: uuid::Uuid,
) -> AppResult<Option<OrgRole>> {
    let mut conn = state.db.acquire().await?;

    crate::modules::organizations::repo::role_of(&mut conn, organization_id, user_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;

    fn parts_with(authorization: Option<&str>) -> Parts {
        let mut builder = Request::builder().uri("/");

        if let Some(value) = authorization {
            builder = builder.header(axum::http::header::AUTHORIZATION, value);
        }

        builder.body(()).expect("valid request").into_parts().0
    }

    #[test]
    fn a_bearer_token_is_read_from_the_header() {
        let parts = parts_with(Some("Bearer abc.def.ghi"));
        assert_eq!(bearer_token(&parts), Some("abc.def.ghi"));
    }

    #[test]
    fn the_scheme_is_case_insensitive() {
        // Some clients send `bearer`, and refusing them would be a pointless
        // interoperability failure.
        assert_eq!(bearer_token(&parts_with(Some("bearer token"))), Some("token"));
        assert_eq!(bearer_token(&parts_with(Some("BEARER token"))), Some("token"));
    }

    #[test]
    fn a_missing_header_yields_nothing() {
        assert_eq!(bearer_token(&parts_with(None)), None);
    }

    #[test]
    fn other_schemes_are_not_accepted() {
        for value in ["Basic dXNlcjpwYXNz", "Token abc", "abc"] {
            assert_eq!(bearer_token(&parts_with(Some(value))), None, "{value}");
        }
    }

    #[test]
    fn an_empty_token_is_not_a_token() {
        assert_eq!(bearer_token(&parts_with(Some("Bearer "))), None);
        assert_eq!(bearer_token(&parts_with(Some("Bearer    "))), None);
    }

    #[test]
    fn surrounding_whitespace_is_trimmed() {
        assert_eq!(
            bearer_token(&parts_with(Some("Bearer   token  "))),
            Some("token")
        );
    }
}

/// Keeps the state parameter referenced so the extractor signatures stay honest
/// about needing it.
#[allow(dead_code)]
fn _state_is_used(state: State<AppState>) -> State<AppState> {
    state
}
