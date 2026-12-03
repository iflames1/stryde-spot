//! Router assembly.
//!
//! The layer order is deliberate and worth reading top to bottom: the request
//! context is established first so every later layer can log a request id, the
//! security headers wrap everything including error responses, and rate limiting
//! sits before the cheap static surfaces so it cannot be bypassed by hitting
//! them.

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, Method, header};
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post};
use serde::Serialize;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::config::Environment;
use crate::http::AppState;
use crate::http::chains::{Chain, SUPPORTED_CHAINS};
use crate::platform::db;
use crate::platform::request;

/// Build the application.
pub fn build(state: AppState) -> Router {
    let mut router: Router<AppState> = Router::new()
        .merge(health_routes())
        .nest("/api/v1", api_v1());

    if state.config.environment.is_development() {
        // The interactive reference is a development affordance. Exposing it in
        // production would publish the full surface to anyone who guesses the
        // path, which is not information the API needs to volunteer.
        router = router.merge(docs_routes());
    }

    // Layers are applied innermost first, so reading this list top to bottom
    // gives the order a request passes through them on the way out:
    // rate limit, CORS, tracing, security headers, request context.
    router
        // Axum's own 404 and 405 responses have empty bodies. The API's error
        // contract promises a problem document for every failure, so both are
        // replaced: a client should never have to special-case "an error that
        // is not an error document".
        .fallback(unmatched_route)
        .method_not_allowed_fallback(method_not_allowed)
        .with_state(state.clone())
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::http::middleware::rate_limit::middleware,
        ))
        .layer(cors_layer(&state))
        .layer(TraceLayer::new_for_http())
        .layer(axum::middleware::from_fn_with_state(
            state.config.environment,
            crate::http::middleware::security_headers::middleware,
        ))
        .layer(axum::middleware::from_fn(request::middleware))
}

/// An unmatched path.
async fn unmatched_route() -> crate::error::AppError {
    crate::error::AppError::not_found("No such endpoint.")
}

/// A known path, reached with the wrong method.
async fn method_not_allowed() -> crate::error::AppError {
    crate::error::AppError::method_not_allowed("That endpoint does not accept this method.")
}

/// Liveness and readiness.
///
/// Kept outside `/api/v1` because a probe is not part of the product's contract
/// and must never be versioned away from a platform that is asking about this
/// process.
fn health_routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(liveness))
        .route("/ready", get(readiness))
}

fn api_v1() -> Router<AppState> {
    Router::new()
        .merge(metadata_routes())
        .merge(auth_routes())
        .merge(account_routes())
        .merge(user_routes())
        .merge(organization_routes())
        .merge(stryde_routes())
        .merge(escrow_routes())
}

/// The escrow rail.
///
/// Reads are public for a published Stryde, because the chain is public. Every
/// write verifies a confirmed transaction rather than trusting the caller.
fn escrow_routes() -> Router<AppState> {
    use crate::modules::escrow::http as escrow;
    use axum::routing::{get, post};

    Router::new()
        .route("/escrow/config", get(escrow::config))
        .route(
            "/strydes/{stryde_id}/escrow",
            get(escrow::view).post(escrow::prepare),
        )
        .route(
            "/strydes/{stryde_id}/escrow/funding",
            post(escrow::confirm_funding),
        )
        .route(
            "/strydes/{stryde_id}/escrow/payout",
            post(escrow::confirm_payout),
        )
        .route(
            "/strydes/{stryde_id}/escrow/refund",
            post(escrow::confirm_refund),
        )
        .route(
            "/strydes/{stryde_id}/escrow/reconcile",
            post(escrow::reconcile),
        )
}

/// Work: discovery is public, everything else needs an account.
fn stryde_routes() -> Router<AppState> {
    use crate::modules::strydes::http as strydes;
    use crate::modules::submissions::http as submissions;

    Router::new()
        .route("/strydes", get(strydes::search))
        .route(
            "/strydes/{reference}",
            get(strydes::get)
                .patch(strydes::update)
                .delete(strydes::discard),
        )
        .route(
            "/strydes/{stryde_id}/transitions",
            post(strydes::transition),
        )
        .route(
            "/strydes/{stryde_id}/requirements",
            get(strydes::requirements),
        )
        .route("/strydes/{stryde_id}/timeline", get(strydes::timeline))
        .route("/strydes/{stryde_id}/events", get(strydes::events))
        .route("/strydes/{stryde_id}/cancel", post(strydes::cancel))
        .route(
            "/strydes/{stryde_id}/participation",
            get(submissions::participation_status),
        )
        .route(
            "/strydes/{stryde_id}/participation-requests",
            get(submissions::list_participation_requests).post(submissions::request_participation),
        )
        .route(
            "/participation-requests/{request_id}",
            post(submissions::decide_participation),
        )
        .route(
            "/strydes/{stryde_id}/submissions",
            get(submissions::list).post(submissions::submit),
        )
        .route("/submissions/{submission_id}", get(submissions::get))
        .route(
            "/submissions/{submission_id}/approve",
            post(submissions::approve),
        )
        .route(
            "/submissions/{submission_id}/reject",
            post(submissions::reject),
        )
        .route(
            "/submissions/{submission_id}/payout",
            post(submissions::request_payout),
        )
        .route(
            "/submissions/{submission_id}/verify",
            post(crate::modules::verification::http::reverify),
        )
        .route(
            "/verification/conditions",
            get(crate::modules::verification::http::conditions),
        )
        .route(
            "/verification/preview",
            post(crate::modules::verification::http::preview),
        )
        .route(
            "/verification/github-repository",
            post(crate::modules::verification::http::check_github_repository),
        )
        .route(
            "/me/dashboard",
            get(crate::modules::dashboard::http::overview),
        )
        .route(
            "/organizations/{organization}/projects/{project}/strydes",
            get(strydes::for_project).post(strydes::create),
        )
}

fn metadata_routes() -> Router<AppState> {
    Router::new()
        .route("/chains", get(list_chains))
        .route("/openapi.json", get(openapi))
}

/// Sign-in. Rate limited as its own class, because credential submission and a
/// Stryde list are not the same kind of request.
fn auth_routes() -> Router<AppState> {
    use crate::modules::auth::http as auth;

    Router::new()
        .route("/auth/register", post(auth::register))
        .route("/auth/verify-email", post(auth::verify_email))
        .route("/auth/verify-email/resend", post(auth::resend_verification))
        .route("/auth/login", post(auth::login))
        .route("/auth/refresh", post(auth::refresh))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/password/forgot", post(auth::forgot_password))
        .route("/auth/password/reset", post(auth::reset_password))
        .route("/auth/wallet/challenge", post(auth::wallet_challenge))
        .route("/auth/wallet/verify", post(auth::wallet_verify))
        .route("/auth/google/start", get(auth::google_start))
        .route("/auth/google/callback", get(auth::google_callback))
}

/// The signed-in user's own account.
fn account_routes() -> Router<AppState> {
    use crate::modules::auth::http as auth;

    Router::new()
        .route("/me", get(auth::me).patch(auth::update_me))
        .route(
            "/me/sessions",
            get(auth::list_sessions).delete(auth::revoke_all_sessions),
        )
        .route("/me/sessions/{session_id}", delete(auth::revoke_session))
        .route("/me/identities", get(auth::list_identities))
        .route(
            "/me/identities/{identity_id}",
            delete(auth::unlink_identity),
        )
        .route("/me/password", post(auth::set_password))
        .route("/me/wallets", get(auth::list_wallets))
        .route(
            "/me/wallets/link/challenge",
            post(auth::link_wallet_challenge),
        )
        .route("/me/wallets/link/verify", post(auth::link_wallet_verify))
        .route("/me/wallets/{wallet_id}", delete(auth::remove_wallet))
        .route(
            "/me/wallets/{wallet_id}/primary",
            post(auth::set_primary_wallet),
        )
        .merge(connection_routes())
}

/// Accounts connected for verification, which are not sign-in methods.
///
/// A separate group from `/me/identities` on purpose. An identity is how somebody
/// signs in; a connection is what they have allowed us to read. Keeping them in
/// one route would invite the two to be treated as one thing, which is exactly the
/// conflation the storage model avoids.
fn connection_routes() -> Router<AppState> {
    use crate::modules::connections::http as connections;

    Router::new()
        .route("/me/connections", get(connections::list))
        .route("/me/connections/{provider}/start", post(connections::start))
        .route(
            "/me/connections/{provider}/callback",
            get(connections::callback),
        )
        .route("/me/connections/{provider}", delete(connections::unlink))
}

fn user_routes() -> Router<AppState> {
    Router::new().route(
        "/users/{handle}",
        get(crate::modules::users::http::get_profile),
    )
}

fn organization_routes() -> Router<AppState> {
    use crate::modules::organizations::http as orgs;

    Router::new()
        .route("/organizations", post(orgs::create_organization))
        .route("/me/organizations", get(orgs::my_organizations))
        .route("/organizations/{reference}", get(orgs::get_organization))
        .route(
            "/organizations/{reference}/update",
            patch(orgs::update_organization),
        )
        .route(
            "/organizations/{reference}/archive",
            post(orgs::archive_organization),
        )
        .route(
            "/organizations/{reference}/members",
            get(orgs::list_members).post(orgs::add_member),
        )
        .route(
            "/organizations/{reference}/members/{user_id}",
            delete(orgs::remove_member),
        )
        .route(
            "/organizations/{reference}/members/{user_id}/role",
            patch(orgs::change_member_role),
        )
        .route(
            "/organizations/{reference}/projects",
            post(orgs::create_project),
        )
        .route("/projects", get(orgs::list_projects))
        .route(
            "/organizations/{organization}/projects/{project}",
            get(orgs::get_project)
                .patch(orgs::update_project)
                .delete(orgs::archive_project),
        )
}

/// The interactive reference.
///
/// The specification is embedded in the page rather than fetched from
/// `/api/v1/openapi.json`, so the reference works even when the document
/// endpoint is the thing being debugged.
fn docs_routes() -> Router<AppState> {
    let html = Arc::new(utoipa_scalar::Scalar::new(api_document()).to_html());

    Router::new().route(
        "/docs",
        get(move || {
            let html = html.clone();
            async move { axum::response::Html((*html).clone()) }
        }),
    )
}

/// Liveness: the process is up and able to answer.
///
/// Deliberately does not touch dependencies. A liveness probe that fails when
/// the database is briefly unavailable causes the orchestrator to kill a
/// perfectly healthy process, which makes an outage worse rather than better.
async fn liveness() -> impl IntoResponse {
    axum::Json(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Readiness: this instance can serve traffic.
///
/// This one does check dependencies, because the question it answers is whether
/// to send traffic here.
async fn readiness(State(state): State<AppState>) -> impl IntoResponse {
    let database = db::health(&state.db).await.is_ok();
    let cache = state.cache.health().await.is_ok();

    let status = if database && cache {
        axum::http::StatusCode::OK
    } else {
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    };

    (
        status,
        axum::Json(serde_json::json!({
            "status": if status.is_success() { "ready" } else { "not_ready" },
            "database": database,
            "cache": cache,
        })),
    )
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct ChainList {
    data: Vec<Chain>,
}

/// Every network the platform serves.
///
/// Public and unauthenticated on purpose: a client that does not yet have an
/// account still needs to know which network to switch to.
#[utoipa::path(
    get,
    path = "/api/v1/chains",
    tag = "metadata",
    responses(
        (status = 200, description = "Supported networks", body = ChainList),
    ),
)]
async fn list_chains() -> impl IntoResponse {
    axum::Json(ChainList {
        data: SUPPORTED_CHAINS.to_vec(),
    })
}

/// The OpenAPI document, generated from the handler types so it cannot drift
/// from the implementation.
#[derive(utoipa::OpenApi)]
#[openapi(
    info(
        title = "StrydeSpot API",
        description = "Where opportunities get discovered, funded, and completed.\n\n\
                       The web application consumes this API; external agents and partner projects will \
                       consume it too. Errors follow RFC 9457 and carry a stable machine-readable `code`.",
        version = "1.0.0"
    ),
    paths(
        list_chains,
        crate::modules::strydes::http::create,
        crate::modules::strydes::http::search,
        crate::modules::strydes::http::transition,
        crate::modules::strydes::http::cancel,
        crate::modules::strydes::http::events,
        crate::modules::submissions::http::submit,
        crate::modules::submissions::http::list,
        crate::modules::submissions::http::list_participation_requests,
        crate::modules::submissions::http::participation_status,
        crate::modules::submissions::http::request_participation,
        crate::modules::submissions::http::decide_participation,
        crate::modules::submissions::http::approve,
        crate::modules::submissions::http::reject,
        crate::modules::submissions::http::request_payout,
        crate::modules::verification::http::conditions,
        crate::modules::verification::http::preview,
        crate::modules::verification::http::reverify,
        crate::modules::connections::http::list,
        crate::modules::connections::http::start,
        crate::modules::connections::http::callback,
        crate::modules::connections::http::unlink,
        crate::modules::users::http::get_profile,
        crate::modules::auth::http::register,
        crate::modules::auth::http::verify_email,
        crate::modules::auth::http::resend_verification,
        crate::modules::auth::http::login,
        crate::modules::auth::http::set_password,
        crate::modules::auth::http::wallet_challenge,
        crate::modules::escrow::http::config,
        crate::modules::escrow::http::view,
        crate::modules::escrow::http::prepare,
        crate::modules::escrow::http::confirm_funding,
        crate::modules::escrow::http::confirm_payout,
        crate::modules::escrow::http::confirm_refund,
        crate::modules::escrow::http::reconcile,
        crate::modules::dashboard::http::overview,
    ),
    components(schemas(
        Chain,
        crate::http::chains::NativeCurrency,
        ChainList,
        crate::error::ProblemDetails,
        crate::error::FieldError,
        crate::domain::StrydeStatus,
        crate::domain::StrydeKind,
        crate::domain::RewardAsset,
        crate::domain::Visibility,
        crate::domain::ReviewMode,
        crate::domain::ApplicationMode,
        crate::domain::VerificationProvider,
        crate::domain::RequirementMode,
        crate::domain::OrgRole,
        crate::domain::PlatformRole,
        crate::modules::strydes::service::StrydeViewFull,
        crate::modules::strydes::service::StrydeSummary,
        crate::modules::strydes::service::StrydePage,
        crate::modules::strydes::service::RewardView,
        crate::modules::strydes::service::ViewerState,
        crate::modules::strydes::service::RequirementView,
        crate::modules::strydes::service::CreateStrydeRequest,
        crate::modules::strydes::service::RequirementInput,
        crate::modules::strydes::service::TransitionRequest,
        crate::modules::strydes::domain::Trigger,
        crate::modules::submissions::SubmissionView,
        crate::modules::submissions::SubmissionPage,
        crate::modules::submissions::EvidenceView,
        crate::modules::submissions::ReviewView,
        crate::modules::submissions::SubmissionActions,
        crate::modules::submissions::VerificationReport,
        crate::modules::submissions::ConditionResult,
        crate::modules::verification::engine::ConditionCatalog,
        crate::modules::verification::engine::ConditionOption,
        crate::modules::verification::engine::ConditionField,
        crate::modules::verification::engine::Group,
        crate::modules::verification::http::PreviewRequest,
        crate::modules::verification::http::PreviewCondition,
        crate::modules::verification::http::PreviewResponse,
        crate::modules::verification::http::PreviewedCondition,
        crate::modules::verification::params::FieldKind,
        crate::modules::connections::ConnectionView,
        crate::modules::connections::ConnectionsResponse,
        crate::modules::connections::AvailableProvider,
        crate::modules::connections::http::StartResponse,
        crate::domain::ConnectionProvider,
        crate::domain::ConnectionStatus,
        crate::domain::VerificationStatus,
        crate::domain::SubmissionVerification,
        crate::modules::submissions::service::SubmitRequest,
        crate::modules::submissions::service::EvidenceInput,
        crate::modules::submissions::service::ReviewRequest,
        crate::modules::submissions::service::ParticipationRequestView,
        crate::modules::submissions::http::ParticipationRequestInput,
        crate::modules::submissions::http::ParticipationDecisionInput,
        crate::domain::EvidenceKind,
        crate::domain::ReviewDecision,
        crate::domain::SubmissionStatus,
        crate::modules::dashboard::service::DashboardView,
        crate::modules::dashboard::service::SubmissionsSummary,
        crate::modules::dashboard::service::DashboardSubmission,
        crate::modules::dashboard::service::ReviewsSummary,
        crate::modules::dashboard::service::DashboardReview,
        crate::modules::dashboard::service::EarningsSummary,
        crate::modules::dashboard::service::DashboardEarning,
        crate::modules::dashboard::service::DashboardActivity,
        crate::modules::users::domain::PublicProfile,
        crate::modules::users::domain::OwnProfile,
        crate::modules::auth::domain::SessionResponse,
        crate::modules::auth::domain::RegisterResponse,
        crate::modules::auth::domain::WalletChallengeResponse,
        crate::platform::pagination::Page,
        crate::domain::EscrowState,
        crate::domain::EscrowTransactionKind,
        crate::modules::escrow::service::EscrowConfigView,
        crate::modules::escrow::service::EscrowResponse,
        crate::modules::escrow::service::EscrowView,
        crate::modules::escrow::service::EscrowViewer,
        crate::modules::escrow::service::EscrowActions,
        crate::modules::escrow::service::PayoutInstruction,
        crate::modules::escrow::service::PayoutCall,
        crate::modules::escrow::service::SlotView,
        crate::modules::escrow::service::EscrowTransactionView,
        crate::modules::escrow::service::EscrowExplorerView,
        crate::modules::escrow::http::PrepareRequest,
        crate::modules::escrow::http::TransactionRequest,
        crate::modules::escrow::http::PayoutRequest,
    ))
)]
pub struct ApiDoc;

/// The generated document.
pub fn api_document() -> utoipa::openapi::OpenApi {
    <ApiDoc as utoipa::OpenApi>::openapi()
}

async fn openapi() -> impl IntoResponse {
    axum::Json(api_document())
}

/// CORS.
///
/// An explicit origin list rather than `any`, because the refresh token travels
/// in a cookie and a wildcard origin would be a credential-leaking mistake
/// waiting for someone to enable credentials.
fn cors_layer(state: &AppState) -> CorsLayer {
    let origins: Vec<HeaderValue> = state
        .config
        .api
        .cors_origins
        .iter()
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
            header::HeaderName::from_static("idempotency-key"),
            header::HeaderName::from_static(request::REQUEST_ID_HEADER_STR),
        ])
        .allow_credentials(true)
        .max_age(std::time::Duration::from_secs(600))
}

/// Whether the environment serves the interactive reference.
pub fn serves_docs(environment: Environment) -> bool {
    environment.is_development()
}

/// The whole router as an `Arc`, for tests that want to share one build.
pub fn build_shared(state: AppState) -> Arc<Router> {
    Arc::new(build(state))
}
