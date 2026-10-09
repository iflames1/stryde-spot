//! Public user endpoints.

use axum::Json;
use axum::extract::{Path, State};

use crate::error::AppResult;
use crate::http::AppState;
use crate::modules::users::domain::PublicProfile;

/// A public profile.
///
/// Unauthenticated on purpose: browsing who is behind a project must not require
/// an account. Only the public view is returned, so an address or a platform role
/// cannot leak through it.
#[utoipa::path(
    get,
    path = "/api/v1/users/{handle}",
    tag = "users",
    params(("handle" = String, Path, description = "The account's handle")),
    responses(
        (status = 200, description = "The public profile", body = PublicProfile),
        (status = 404, description = "No such account", body = crate::error::ProblemDetails),
    ),
)]
pub async fn get_profile(
    State(state): State<AppState>,
    Path(handle): Path<String>,
) -> AppResult<Json<PublicProfile>> {
    Ok(Json(state.users.public_profile(&handle).await?))
}
