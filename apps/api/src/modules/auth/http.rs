//! Authentication endpoints.
//!
//! The refresh token travels in an `httpOnly` cookie scoped to the auth prefix,
//! so JavaScript can never read it, and the access token is returned in the body
//! for the client to hold in memory. That split is what keeps the long-lived
//! credential out of reach of a script injected into the page.

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};

use crate::error::{AppError, AppResult};
use crate::http::AppState;
use crate::http::extract::Authorized;
use crate::modules::auth::domain::{
    ForgotPasswordRequest, LoginRequest, RegisterRequest, RegisterResponse, ResetPasswordRequest,
    SessionResponse, SetPasswordRequest, UpdateProfileRequest, VerifyEmailRequest,
    WalletChallengeRequest, WalletChallengeResponse, WalletVerifyRequest,
};
use crate::modules::auth::siwe::WalletPurpose;
use crate::modules::users::domain::OwnProfile;

/// The refresh cookie's name and scope.
const REFRESH_COOKIE: &str = "stryde_refresh";
/// Scoped to the auth endpoints, so it is not attached to ordinary API calls.
const REFRESH_PATH: &str = "/api/v1/auth";

fn attach_refresh_cookie(
    jar: CookieJar,
    state: &AppState,
    token: String,
    expires_at: chrono::DateTime<chrono::Utc>,
) -> CookieJar {
    let mut cookie = Cookie::new(REFRESH_COOKIE, token);

    cookie.set_http_only(true);
    cookie.set_path(REFRESH_PATH);
    // Lax rather than Strict: the OAuth callback is a top-level navigation from
    // another site, and Strict would withhold the cookie on the way back.
    cookie.set_same_site(SameSite::Lax);
    // Secure only where it can be honoured. Setting it on a plain-HTTP
    // development host would make the cookie silently never reach the server.
    cookie.set_secure(state.config.environment.is_production());
    cookie.set_expires(
        time::OffsetDateTime::from_unix_timestamp(expires_at.timestamp())
            .unwrap_or(time::OffsetDateTime::UNIX_EPOCH),
    );

    jar.add(cookie)
}

fn clear_refresh_cookie(jar: CookieJar) -> CookieJar {
    jar.remove(Cookie::from(REFRESH_COOKIE))
}

fn refresh_token(jar: &CookieJar) -> AppResult<String> {
    jar.get(REFRESH_COOKIE)
        .map(|cookie| cookie.value().to_string())
        .ok_or_else(|| {
            AppError::unauthenticated(
                crate::error::codes::SESSION_REVOKED,
                "Your session has ended. Sign in again.",
            )
        })
}

/// Create an account with an email and password.
#[utoipa::path(
    post,
    path = "/api/v1/auth/register",
    tag = "auth",
    request_body = RegisterRequest,
    responses(
        (status = 201, description = "Account created; a verification email was sent", body = RegisterResponse),
        (status = 422, description = "Validation failed", body = crate::error::ProblemDetails),
        (status = 409, description = "Email or handle already taken", body = crate::error::ProblemDetails),
    ),
)]
pub async fn register(
    State(state): State<AppState>,
    Json(request): Json<RegisterRequest>,
) -> AppResult<(StatusCode, Json<RegisterResponse>)> {
    let response = state
        .auth
        .register(
            &request.email,
            &request.password,
            &request.display_name,
            request.handle.as_deref(),
        )
        .await?;

    // 201 and deliberately not signed in: verification comes first.
    Ok((StatusCode::CREATED, Json(response)))
}

/// Confirm an email address.
#[utoipa::path(
    post,
    path = "/api/v1/auth/verify-email",
    tag = "auth",
    request_body = VerifyEmailRequest,
    responses(
        (status = 200, description = "Address confirmed", body = OwnProfile),
        (status = 401, description = "The link expired or was already used", body = crate::error::ProblemDetails),
    ),
)]
pub async fn verify_email(
    State(state): State<AppState>,
    Json(request): Json<VerifyEmailRequest>,
) -> AppResult<Json<OwnProfile>> {
    Ok(Json(state.auth.verify_email(&request.token).await?))
}

/// Send a confirmation link again.
///
/// Always accepted, for the same reason the reset request is: the answer must not
/// depend on whether the address has an account.
#[utoipa::path(
    post,
    path = "/api/v1/auth/verify-email/resend",
    tag = "auth",
    request_body = ForgotPasswordRequest,
    responses(
        (status = 202, description = "Accepted, whether or not the address has an account"),
    ),
)]
pub async fn resend_verification(
    State(state): State<AppState>,
    Json(request): Json<ForgotPasswordRequest>,
) -> AppResult<StatusCode> {
    state.auth.resend_verification(&request.email).await?;

    Ok(StatusCode::ACCEPTED)
}

/// Sign in with an email and password.
#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Signed in", body = SessionResponse),
        (status = 401, description = "Incorrect credentials", body = crate::error::ProblemDetails),
    ),
)]
pub async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: axum::http::HeaderMap,
    Json(request): Json<LoginRequest>,
) -> AppResult<(CookieJar, Json<SessionResponse>)> {
    // The session is issued by the service; the cookie is transport, so the
    // service hands back the credential and the handler decides how to carry it.
    let session = state
        .auth
        .login(
            &request.email,
            &request.password,
            user_agent(&headers),
            None,
        )
        .await?;

    let jar = attach_refresh_cookie(
        jar,
        &state,
        session.refresh_token,
        session.refresh_expires_at,
    );

    Ok((jar, Json(session.response)))
}

/// Exchange the refresh cookie for a new session.
pub async fn refresh(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: axum::http::HeaderMap,
) -> AppResult<(CookieJar, Json<SessionResponse>)> {
    let token = refresh_token(&jar)?;

    let session = state
        .auth
        .refresh_with_token(&token, user_agent(&headers), None)
        .await?;

    let jar = attach_refresh_cookie(
        jar,
        &state,
        session.refresh_token,
        session.refresh_expires_at,
    );

    Ok((jar, Json(session.response)))
}

/// End the current session.
pub async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
) -> AppResult<(CookieJar, StatusCode)> {
    if let Ok(token) = refresh_token(&jar) {
        state.auth.logout(&token).await?;
    }

    // Logging out without a session is not an error: the caller wanted to be
    // signed out, and they are.
    Ok((clear_refresh_cookie(jar), StatusCode::NO_CONTENT))
}

/// Request a password reset link.
///
/// Always accepted. Reporting that an address has no account would turn this
/// into a way to discover who is registered.
pub async fn forgot_password(
    State(state): State<AppState>,
    Json(request): Json<ForgotPasswordRequest>,
) -> AppResult<StatusCode> {
    state.auth.request_password_reset(&request.email).await?;

    Ok(StatusCode::ACCEPTED)
}

/// Consume a reset link and set a new password.
pub async fn reset_password(
    State(state): State<AppState>,
    Json(request): Json<ResetPasswordRequest>,
) -> AppResult<(CookieJar, StatusCode)> {
    state
        .auth
        .reset_password(&request.token, &request.password)
        .await?;

    // Every session was revoked by the reset, so the caller's cookie is now
    // meaningless; clearing it makes that visible rather than leaving a stale
    // value behind.
    Ok((
        CookieJar::new().remove(Cookie::from(REFRESH_COOKIE)),
        StatusCode::NO_CONTENT,
    ))
}

/// Ask for a message to sign with a wallet.
#[utoipa::path(
    post,
    path = "/api/v1/auth/wallet/challenge",
    tag = "auth",
    request_body = WalletChallengeRequest,
    responses(
        (status = 200, description = "A message to sign", body = WalletChallengeResponse),
        (status = 422, description = "Unsupported chain or malformed address", body = crate::error::ProblemDetails),
    ),
)]
pub async fn wallet_challenge(
    State(state): State<AppState>,
    Json(request): Json<WalletChallengeRequest>,
) -> AppResult<Json<WalletChallengeResponse>> {
    let (message, nonce, expires_at) = state
        .auth
        .wallet_challenge(&request.address, request.chain_id, WalletPurpose::SignIn)
        .await?;

    Ok(Json(WalletChallengeResponse {
        message,
        nonce,
        expires_at,
        chain_id: request.chain_id,
    }))
}

/// Sign in with a wallet signature, creating the account if it is new.
pub async fn wallet_verify(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: axum::http::HeaderMap,
    Json(request): Json<WalletVerifyRequest>,
) -> AppResult<(CookieJar, Json<SessionResponse>)> {
    let session = state
        .auth
        .wallet_sign_in_with_signature(
            &request.message,
            &request.signature,
            user_agent(&headers),
            None,
        )
        .await?;

    let jar = attach_refresh_cookie(
        jar,
        &state,
        session.refresh_token,
        session.refresh_expires_at,
    );

    Ok((jar, Json(session.response)))
}

/// Begin Google sign-in.
///
/// Returns the URL to send the browser to rather than redirecting, so a client
/// that is not a browser — or a test — can drive the flow.
pub async fn google_start(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<GoogleStartQuery>,
) -> AppResult<Json<serde_json::Value>> {
    let url = state.auth.google_start(query.return_to).await?;

    Ok(Json(serde_json::json!({ "authorization_url": url })))
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct GoogleStartQuery {
    /// Where to send the browser once the flow finishes.
    pub return_to: Option<String>,
}

/// Complete Google sign-in.
///
/// A browser navigation, not a JSON call: the state and code arrive in the
/// query string and the answer has to send the browser back to the web app,
/// which restores the session from the refresh cookie and continues. The
/// credential never appears in the URL; the cookie set here carries it.
pub async fn google_callback(
    State(state): State<AppState>,
    jar: CookieJar,
    headers: axum::http::HeaderMap,
    axum::extract::Query(query): axum::extract::Query<GoogleCallbackQuery>,
) -> Response {
    match state
        .auth
        .google_callback(&query.state, &query.code, user_agent(&headers), None)
        .await
    {
        Ok((session, return_to)) => {
            let jar = attach_refresh_cookie(
                jar,
                &state,
                session.refresh_token,
                session.refresh_expires_at,
            );

            let target = success_target(&state.config.api.web_url, return_to.as_deref());

            (
                [(header::CACHE_CONTROL, "no-store")],
                jar,
                Redirect::to(&target),
            )
                .into_response()
        }
        Err(error) => {
            let target = failure_target(&state.config.api.web_url, &error);
            tracing::warn!(error = %error, "google sign-in failed");

            (
                [(header::CACHE_CONTROL, "no-store")],
                jar,
                Redirect::to(&target),
            )
                .into_response()
        }
    }
}

/// The web app's callback URL for a completed sign-in.
///
/// Where the visitor was heading is the value the start of the flow received,
/// because that is what the person chose; the callback query string never
/// carries it — Google does not echo it — and a redirect from an API URL that
/// nobody controls is not a place to trust navigation directions from.
fn success_target(web_url: &str, stored_return_to: Option<&str>) -> String {
    let mut target = format!("{}/auth/google/callback", web_url);

    if let Some(return_to) = stored_return_to
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        target.push_str(&format!(
            "?return_to={}",
            crate::modules::auth::google::urlencode(return_to)
        ));
    }

    target
}

/// The web app's callback URL for a failed sign-in, naming the failure.
fn failure_target(web_url: &str, error: &AppError) -> String {
    format!(
        "{}/auth/google/callback?error=1&reason={}:{}",
        web_url,
        error.code(),
        crate::modules::auth::google::urlencode(&error.detail())
    )
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct GoogleCallbackQuery {
    pub state: String,
    pub code: String,
}

// ─── The signed-in user's own account ─────────────────────────────────────────

/// The requesting user's own account.
pub async fn me(authorized: Authorized) -> AppResult<Json<OwnProfile>> {
    Ok(Json(OwnProfile::from(&authorized.user)))
}

/// Update the requesting user's own account.
pub async fn update_me(
    State(state): State<AppState>,
    authorized: Authorized,
    Json(request): Json<UpdateProfileRequest>,
) -> AppResult<Json<OwnProfile>> {
    let update = crate::modules::users::domain::ProfileUpdate {
        display_name: request.display_name,
        bio: request.bio.map(Some),
        avatar_url: request.avatar_url,
        website_url: request.website_url,
        github_url: request.github_url,
        x_url: request.x_url,
        other_links: request.other_links,
        skills: request.skills,
    };

    Ok(Json(
        state
            .users
            .update_profile(authorized.user_id(), update)
            .await?,
    ))
}

/// Sessions belonging to the requesting user.
pub async fn list_sessions(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<Json<Vec<crate::modules::auth::domain::SessionSummary>>> {
    Ok(Json(
        state
            .auth
            .list_sessions(authorized.user_id(), Some(authorized.session_id))
            .await?,
    ))
}

/// Revoke one session.
pub async fn revoke_session(
    State(state): State<AppState>,
    authorized: Authorized,
    axum::extract::Path(session_id): axum::extract::Path<uuid::Uuid>,
) -> AppResult<StatusCode> {
    state
        .auth
        .revoke_session(session_id, authorized.user_id())
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Revoke every session, including the current one.
pub async fn revoke_all_sessions(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<(CookieJar, StatusCode)> {
    state.auth.revoke_all_sessions(authorized.user_id()).await?;

    Ok((
        CookieJar::new().remove(Cookie::from(REFRESH_COOKIE)),
        StatusCode::NO_CONTENT,
    ))
}

/// Authentication methods on the requesting user's account.
pub async fn list_identities(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<Json<Vec<crate::modules::auth::domain::IdentitySummary>>> {
    Ok(Json(
        state.auth.list_identities(authorized.user_id()).await?,
    ))
}

/// Remove an authentication method.
pub async fn unlink_identity(
    State(state): State<AppState>,
    authorized: Authorized,
    axum::extract::Path(identity_id): axum::extract::Path<uuid::Uuid>,
) -> AppResult<StatusCode> {
    state
        .auth
        .unlink_identity(authorized.user_id(), identity_id)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Add password sign-in or change the current password.
#[utoipa::path(
    post,
    path = "/api/v1/me/password",
    tag = "auth",
    request_body = SetPasswordRequest,
    responses(
        (status = 204, description = "Password sign-in added or updated"),
        (status = 401, description = "Current password is incorrect"),
        (status = 422, description = "A verified email or valid password is required"),
    ),
)]
pub async fn set_password(
    State(state): State<AppState>,
    authorized: Authorized,
    Json(request): Json<SetPasswordRequest>,
) -> AppResult<StatusCode> {
    state
        .auth
        .set_password(
            authorized.user_id(),
            authorized.session_id,
            request.current_password.as_deref(),
            &request.new_password,
        )
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

// ─── Wallets ──────────────────────────────────────────────────────────────────

/// Wallets owned by the requesting user.
pub async fn list_wallets(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<Json<Vec<crate::modules::wallets::repo::WalletView>>> {
    Ok(Json(state.wallets.list(&authorized.actor).await?))
}

/// Ask for a message to sign in order to link a wallet.
pub async fn link_wallet_challenge(
    State(state): State<AppState>,
    Json(request): Json<WalletChallengeRequest>,
) -> AppResult<Json<WalletChallengeResponse>> {
    let (message, nonce, expires_at) = state
        .auth
        .wallet_challenge(
            &request.address,
            request.chain_id,
            WalletPurpose::LinkWallet,
        )
        .await?;

    Ok(Json(WalletChallengeResponse {
        message,
        nonce,
        expires_at,
        chain_id: request.chain_id,
    }))
}

/// Link a wallet to the requesting user's account.
pub async fn link_wallet_verify(
    State(state): State<AppState>,
    authorized: Authorized,
    Json(request): Json<WalletVerifyRequest>,
) -> AppResult<Json<OwnProfile>> {
    Ok(Json(
        state
            .auth
            .link_wallet(&request.message, &request.signature, &authorized.actor)
            .await?,
    ))
}

/// Make one wallet primary.
pub async fn set_primary_wallet(
    State(state): State<AppState>,
    authorized: Authorized,
    axum::extract::Path(wallet_id): axum::extract::Path<uuid::Uuid>,
) -> AppResult<Json<crate::modules::wallets::repo::WalletView>> {
    Ok(Json(
        state
            .wallets
            .set_primary(&authorized.actor, wallet_id)
            .await?,
    ))
}

/// Remove a wallet.
pub async fn remove_wallet(
    State(state): State<AppState>,
    authorized: Authorized,
    axum::extract::Path(wallet_id): axum::extract::Path<uuid::Uuid>,
) -> AppResult<StatusCode> {
    state.wallets.remove(&authorized.actor, wallet_id).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// The user agent, truncated.
///
/// Recorded so a person can recognise a device in their session list, and cut
/// short because it is client-supplied and could be arbitrarily long.
fn user_agent(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(200).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_completed_google_sign_in_lands_back_on_the_web_app() {
        let target = success_target("http://localhost:3000", Some("/strydes"));

        assert_eq!(
            target,
            "http://localhost:3000/auth/google/callback?return_to=%2Fstrydes"
        );
    }

    #[test]
    fn a_completed_google_sign_in_without_return_to_lands_on_the_plain_callback() {
        let target = success_target("http://localhost:3000", None);

        assert_eq!(target, "http://localhost:3000/auth/google/callback");
    }

    #[test]
    fn a_completed_google_sign_in_with_a_blank_return_to_lands_on_the_plain_callback() {
        let target = success_target("http://localhost:3000", Some("  "));

        assert_eq!(target, "http://localhost:3000/auth/google/callback");
    }

    #[test]
    fn a_failed_google_sign_in_names_the_failure_in_the_callback_query() {
        let error = AppError::unauthenticated(
            crate::error::codes::INVALID_TOKEN,
            "That sign-in link has expired. Start again.",
        );

        let target = failure_target("http://localhost:3000", &error);

        assert!(
            target.starts_with("http://localhost:3000/auth/google/callback?error=1&reason="),
            "got: {target}"
        );
        assert!(
            target.contains("That%20sign-in%20link%20has%20expired.%20Start%20again."),
            "the reason a person sees must survive the round trip, got: {target}"
        );
    }
}
