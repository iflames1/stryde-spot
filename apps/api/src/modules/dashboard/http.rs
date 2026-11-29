//! The signed-in home endpoint.

use axum::Json;
use axum::extract::State;

use crate::error::AppResult;
use crate::http::AppState;
use crate::http::extract::Authorized;
use crate::modules::dashboard::service::DashboardView;

/// Everything a signed-in account needs at a glance.
#[utoipa::path(
    get,
    path = "/api/v1/me/dashboard",
    tag = "account",
    responses(
        (status = 200, description = "The caller's overview", body = DashboardView),
        (status = 401, description = "Not signed in", body = crate::error::ProblemDetails),
    ),
)]
pub async fn overview(
    State(state): State<AppState>,
    authorized: Authorized,
) -> AppResult<Json<DashboardView>> {
    Ok(Json(state.dashboard.overview(&authorized.actor).await?))
}
