//! Connected-account endpoints.
//!
//! The flow is a popup rather than a full-page redirect, because a contributor
//! connecting GitHub in the middle of reading a Stryde's requirements should not
//! lose their place. The web app calls `start`, opens the returned URL in a
//! window, and the provider sends that window back to `callback` here.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;

use crate::domain::ConnectionProvider;
use crate::error::{AppError, AppResult};
use crate::http::AppState;
use crate::http::extract::Authorized;
use crate::modules::connections::ConnectionsResponse;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct StartQuery {
    /// Scopes a Stryde needs beyond the defaults, so a call can ask for exactly
    /// the additional permission it needs. Comma separated.
    pub scopes: Option<String>,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct StartResponse {
    /// Where to send the browser. Opened in a popup by the web app.
    pub authorize_url: String,
    /// Echoed so a client that is not a browser can complete the flow itself.
    pub state: String,
}

/// What the viewer has connected, and what this deployment can connect.
#[utoipa::path(
    get,
    path = "/api/v1/me/connections",
    tag = "connections",
    responses(
        (status = 200, description = "Connected and available accounts", body = ConnectionsResponse),
        (status = 401, description = "Not signed in", body = crate::error::ProblemDetails),
    ),
)]
pub async fn list(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<Json<ConnectionsResponse>> {
    Ok(Json(state.connections.list(&authorized.actor).await?))
}

/// Begin connecting an account.
///
/// Returns where to send the browser rather than redirecting, so the caller can
/// choose a popup, a new tab, or a full-page redirect.
#[utoipa::path(
    post,
    path = "/api/v1/me/connections/{provider}/start",
    tag = "connections",
    params(
        ("provider" = String, Path, description = "github or x"),
        StartQuery,
    ),
    responses(
        (status = 200, description = "Where to authorise", body = StartResponse),
        (status = 401, description = "Not signed in", body = crate::error::ProblemDetails),
        (status = 503, description = "This deployment cannot connect that provider", body = crate::error::ProblemDetails),
    ),
)]
pub async fn start(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(provider): Path<String>,
    Query(query): Query<StartQuery>,
) -> AppResult<Json<StartResponse>> {
    let provider = parse_provider(&provider)?;

    let extra: Vec<String> = query
        .scopes
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
        .map(str::to_string)
        .collect();

    let authorize_url = state
        .connections
        .start(&authorized.actor, provider, &extra)
        .await?;

    // The state is inside the URL; the client does not need to know it, but a
    // non-browser client that wants to poll the result does.
    let state_value = authorize_url
        .split("state=")
        .nth(1)
        .and_then(|rest| rest.split('&').next())
        .unwrap_or_default()
        .to_string();

    Ok(Json(StartResponse {
        authorize_url,
        state: state_value,
    }))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    /// Present when the user declined, or the provider refused.
    pub error: Option<String>,
    pub error_description: Option<String>,
}

/// The provider's redirect target.
///
/// Unauthenticated on purpose: this is a browser redirect from GitHub or X and
/// carries no bearer token. See [`ConnectionService::complete`] for why that is
/// safe, and note that the state is consumed whatever the outcome, so a declined
/// authorisation cannot be retried with the same value.
///
/// Answers with a redirect rather than JSON, because the request came from a
/// browser navigation. The popup lands on a small page that closes itself.
#[utoipa::path(
    get,
    path = "/api/v1/me/connections/{provider}/callback",
    tag = "connections",
    params(
        ("provider" = String, Path, description = "github or x"),
        CallbackQuery,
    ),
    responses(
        (status = 303, description = "Back to the app, with the outcome in the query string"),
    ),
)]
pub async fn callback(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    Query(query): Query<CallbackQuery>,
) -> Response {
    // A declined authorisation is not an error worth a problem document: the
    // user chose it, and the app should say so plainly and offer to try again.
    if let Some(error) = query.error {
        tracing::info!(provider = %provider, error = %error, "the user declined an authorisation");
        return back_to_app(&state, &provider, "declined", None);
    }

    let (Some(code), Some(state_value)) = (query.code.as_deref(), query.state.as_deref()) else {
        return back_to_app(&state, &provider, "failed", Some("invalid_request"));
    };

    match state.connections.complete(code, state_value).await {
        Ok(outcome) => {
            tracing::info!(
                provider = %outcome.connection.provider,
                user_id = %outcome.user_id,
                handle = ?outcome.connection.handle,
                "connected an account"
            );
            back_to_app(&state, &provider, "connected", None)
        }
        Err(error) => {
            tracing::warn!(provider = %provider, error = %error, "connecting an account failed");
            back_to_app(&state, &provider, "failed", Some(error.code()))
        }
    }
}

/// Forget an authorisation.
#[utoipa::path(
    delete,
    path = "/api/v1/me/connections/{provider}",
    tag = "connections",
    params(("provider" = String, Path, description = "github or x")),
    responses(
        (status = 204, description = "Disconnected"),
        (status = 404, description = "Nothing was connected", body = crate::error::ProblemDetails),
    ),
)]
pub async fn unlink(
    State(state): State<AppState>,
    authorized: Authorized,
    Path(provider): Path<String>,
) -> AppResult<StatusCode> {
    state
        .connections
        .unlink(&authorized.actor, parse_provider(&provider)?)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Send the popup back to the web app with the outcome in the query string.
///
/// The outcome is a closed set of words rather than a problem document: this is a
/// window that has to close itself, and rendering an error into it would strand
/// the user on an API page. The app renders the real message, because it knows
/// what the user was trying to do.
fn back_to_app(state: &AppState, provider: &str, outcome: &str, reason: Option<&str>) -> Response {
    let mut target = format!(
        "{}/connections/callback?provider={}&status={}",
        state.config.api.web_url,
        urlencode(provider),
        urlencode(outcome)
    );

    if let Some(reason) = reason {
        target.push_str(&format!("&reason={}", urlencode(reason)));
    }

    // A redirect rather than a rendered page: the app owns the messaging and the
    // window that has to close.
    ([(header::CACHE_CONTROL, "no-store")], Redirect::to(&target)).into_response()
}

fn parse_provider(raw: &str) -> AppResult<ConnectionProvider> {
    use std::str::FromStr;

    ConnectionProvider::from_str(raw).map_err(|_| {
        AppError::not_found(format!(
            "There is no provider called `{raw}`. The supported ones are github and x."
        ))
    })
}

fn urlencode(value: &str) -> String {
    crate::modules::connections::oauth::urlencode(value)
}
