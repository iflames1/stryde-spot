//! HTTP contract tests.
//!
//! These run against a real Postgres and a real Redis, because the contract they
//! assert is partly about the middleware stack working with real dependencies —
//! readiness has to actually reach the database, and the header set has to
//! survive the whole stack. A mocked dependency here would test the mock.
//!
//! Requires `DATABASE_URL` and `REDIS_URL`. CI provides both.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use stryde_api::config::{Config, EnvSource};
use stryde_api::error::codes;
use stryde_api::http::bootstrap::{self, Dependencies};
use stryde_api::http::{AppState, router};
use stryde_api::platform::cache::Cache;
use stryde_api::platform::clock::SystemClock;
use stryde_api::platform::db;
use stryde_api::platform::email::LogEmailSender;
use stryde_api::platform::events::EventBus;
use stryde_api::workers;
use tower::ServiceExt;

const TEST_SECRET: &str = "integration-test-secret-that-is-long-enough-to-pass";

fn configuration() -> Config {
    // Deployed environments provide real variables; locally, the same `.env` the
    // server reads is used, so `cargo test` needs no extra setup.
    let _ = dotenvy::dotenv();

    let database_url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL must be set to run the integration tests");
    let redis_url =
        std::env::var("REDIS_URL").expect("REDIS_URL must be set to run the integration tests");

    Config::from_source(EnvSource::from_pairs([
        ("DATABASE_URL", database_url.as_str()),
        ("REDIS_URL", redis_url.as_str()),
        ("JWT_SECRET", TEST_SECRET),
        ("ENVIRONMENT", "test"),
        ("WORKER_INSTANCE_ID", "integration-tests"),
    ]))
    .expect("configuration should load")
}

/// Assemble real dependencies. Panics rather than returning a `Result`, so a
/// broken environment fails the test loudly instead of silently skipping it.
async fn state() -> AppState {
    let config = Arc::new(configuration());

    let database = db::connect(&config.database)
        .await
        .expect("the database must be reachable");
    let cache = Cache::connect(&config.redis.url).expect("a valid cache URL");
    // The connection is lazy, so the integration suite proves it is genuinely
    // reachable rather than merely configured.
    cache.health().await.expect("the cache must be reachable");

    let email: Arc<dyn stryde_api::platform::email::EmailSender> =
        Arc::new(LogEmailSender::new(config.email.from.clone()));
    let clock: Arc<dyn stryde_api::platform::clock::Clock> = Arc::new(SystemClock);

    let engine =
        bootstrap::verification_engine(&config, database.clone(), cache.clone(), clock.clone());

    bootstrap::assemble(Dependencies {
        config,
        db: database,
        cache,
        clock,
        email: email.clone(),
        events: Arc::new(EventBus::empty()),
        jobs: Arc::new(workers::build_registry(email, engine)),
    })
}

async fn get(state: &AppState, path: &str) -> axum::response::Response {
    router::build(state.clone())
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("the router should answer")
}

async fn post(state: &AppState, path: &str) -> axum::response::Response {
    router::build(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("the router should answer")
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("a body");

    serde_json::from_slice(&bytes).expect("the body should be JSON")
}

#[tokio::test]
async fn liveness_is_reported_with_the_package_version() {
    let state = state().await;
    let response = get(&state, "/health").await;

    assert_eq!(response.status(), StatusCode::OK);

    let body = body_json(response).await;
    assert_eq!(body["status"], "ok");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn readiness_reports_both_dependencies() {
    let state = state().await;

    // The assertion that proves the database and cache configurations actually
    // work, rather than merely parsing.
    let response = get(&state, "/ready").await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = body_json(response).await;
    assert_eq!(body["status"], "ready");
    assert_eq!(body["database"], true);
    assert_eq!(body["cache"], true);
}

#[tokio::test]
async fn the_chain_metadata_describes_the_settlement_network() {
    let state = state().await;
    let response = get(&state, "/api/v1/chains").await;

    assert_eq!(response.status(), StatusCode::OK);

    let body = body_json(response).await;
    let chains = body["data"].as_array().expect("a list of chains");
    assert_eq!(chains.len(), 1, "only the settlement network is served");

    let aevum = chains
        .iter()
        .find(|c| c["chain_id"] == 44005)
        .expect("QDay Aevum 44005");
    assert_eq!(aevum["rpc_url"], "https://rpc-test.qday.info");
    assert_eq!(aevum["explorer_url"], "https://explorer-test.qday.info");
    assert_eq!(aevum["native_currency"]["symbol"], "tQDAY");
    assert_eq!(aevum["testnet"], true);
}

#[tokio::test]
async fn the_escrow_config_is_public_and_can_be_disabled() {
    let state = state().await;
    let response = get(&state, "/api/v1/escrow/config").await;

    assert_eq!(response.status(), StatusCode::OK);

    let body = body_json(response).await;
    assert_eq!(body["chain_id"], 44005);
    assert_eq!(
        body["token_address"],
        "0x456569838f1d43009a91eba4263147afd7233483"
    );
    assert_eq!(body["token_decimals"], 6);
    // The integration configuration sets no contract address, so the rail is
    // reported as unavailable rather than pretending to work.
    assert_eq!(body["enabled"], false);
    assert_eq!(body["contract_address"], serde_json::Value::Null);
}

#[tokio::test]
async fn the_openapi_document_describes_the_surface() {
    let state = state().await;
    let response = get(&state, "/api/v1/openapi.json").await;

    assert_eq!(response.status(), StatusCode::OK);

    let body = body_json(response).await;
    assert_eq!(body["info"]["title"], "StrydeSpot API");
    assert!(body["paths"]["/api/v1/chains"].is_object());
    assert!(body["paths"]["/api/v1/escrow/config"].is_object());
    assert!(body["paths"]["/api/v1/strydes/{stryde_id}/escrow"].is_object());
    assert!(body["paths"]["/api/v1/strydes/{stryde_id}/escrow/settlement"].is_object());
    assert!(body["paths"]["/api/v1/strydes/{stryde_id}/escrow/approve"].is_object());

    // The shared vocabulary is part of the published contract, so a client can
    // generate types for Stryde states and reward assets.
    let schemas = body["components"]["schemas"]
        .as_object()
        .expect("schema components");
    for expected in [
        "StrydeStatus",
        "RewardAsset",
        "ProblemDetails",
        "Chain",
        "OrgRole",
        "EscrowState",
        "EscrowResponse",
        "EscrowTransactionKind",
    ] {
        assert!(
            schemas.contains_key(expected),
            "the document should describe `{expected}`"
        );
    }
}

#[tokio::test]
async fn every_response_carries_a_request_id_and_hardening_headers() {
    let state = state().await;
    let response = get(&state, "/health").await;
    let headers = response.headers();

    assert!(
        headers.get("x-request-id").is_some_and(|v| !v.is_empty()),
        "a caller must always be able to quote a request id"
    );
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
    assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
    assert!(headers.contains_key("content-security-policy"));

    // The test environment is not production, so HSTS must not be pinned onto a
    // plain-HTTP host.
    assert!(!headers.contains_key("strict-transport-security"));
}

#[tokio::test]
async fn an_inbound_request_id_is_echoed_back() {
    let state = state().await;

    let response = router::build(state)
        .oneshot(
            Request::builder()
                .uri("/health")
                .header("x-request-id", "trace-from-a-client")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("the router should answer");

    assert_eq!(response.headers()["x-request-id"], "trace-from-a-client");
}

#[tokio::test]
async fn an_unknown_path_is_a_problem_document() {
    let state = state().await;
    let response = get(&state, "/api/v1/does-not-exist").await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json",
        "the error contract says every failure is a problem document"
    );

    let body = body_json(response).await;
    assert_eq!(body["code"], codes::NOT_FOUND);
    assert_eq!(body["status"], 404);
    assert_eq!(body["instance"], "/api/v1/does-not-exist");
    assert!(
        body["request_id"].is_string(),
        "the document must carry the id that also appears in the response header"
    );
}

#[tokio::test]
async fn a_wrong_method_is_a_problem_document_reporting_405() {
    let state = state().await;

    let response = router::build(state)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/chains")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await
        .expect("the router should answer");

    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);

    let body = body_json(response).await;
    assert_eq!(body["code"], codes::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn the_interactive_reference_is_not_served_outside_development() {
    // These tests run with ENVIRONMENT=test, which is not development, so the
    // reference must not be reachable. This is the assertion that keeps a
    // production deploy from publishing the full surface.
    let state = state().await;
    let response = get(&state, "/docs").await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_rate_limiter_refuses_once_the_budget_is_spent() {
    use stryde_api::http::middleware::rate_limit::Class;
    use stryde_api::platform::cache::keys;

    let state = state().await;

    // Requests built directly against the router carry no peer address, so the
    // limiter counts them against a single subject. That is what makes this
    // testable without a socket.
    let subject = "unknown";
    let key = keys::rate_limit(Class::Auth.as_str(), subject);
    state.cache.delete(&key).await.expect("clearing counters");

    for _ in 0..Class::Auth.limit() {
        state
            .cache
            .increment(&key, Class::Auth.window())
            .await
            .expect("incrementing the counter");
    }

    // A request in the class the budget was spent on must now be refused.
    let response = post(&state, "/api/v1/auth/login").await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(
        response.headers().contains_key(header::RETRY_AFTER),
        "a refusal must tell the caller when to try again"
    );

    let body = body_json(response).await;
    assert_eq!(body["code"], codes::RATE_LIMITED);

    // A request in a *different* class is unaffected: budgets are per class, not
    // global.
    let response = get(&state, "/api/v1/chains").await;
    assert_eq!(response.status(), StatusCode::OK);

    state.cache.delete(&key).await.expect("clearing counters");
}

/// Post a JSON body, which the contract tests above do not need but the preview
/// endpoint does.
async fn post_json(
    state: &AppState,
    path: &str,
    body: serde_json::Value,
) -> axum::response::Response {
    router::build(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .expect("valid request"),
        )
        .await
        .expect("the router should answer")
}

#[tokio::test]
async fn the_preview_writes_the_requirement_in_the_contributors_words() {
    let state = state().await;

    let response = post_json(
        &state,
        "/api/v1/verification/preview",
        serde_json::json!({
            "conditions": [
                {
                    "provider": "x",
                    "method": "post_created",
                    "params": { "must_contain": ["@stackswars"], "within_hours": 24 }
                },
                {
                    "provider": "github",
                    "method": "pr_merged",
                    "params": { "repository": "acme/core", "base_branch": "dev" }
                }
            ]
        }),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    let first = body["data"][0]["summary"]
        .as_str()
        .expect("a sentence for the first condition");

    // The creator's own value is in the sentence, rather than a placeholder
    // describing the field they filled in.
    assert!(
        first.contains("@stackswars"),
        "the summary names what was actually asked for, got: {first}"
    );
    assert!(
        first.contains("24 hours"),
        "and the window that was set, got: {first}"
    );

    assert_eq!(body["data"][0]["valid"], true);
    assert_eq!(body["data"][1]["valid"], true);
    assert!(
        body["data"][1]["summary"]
            .as_str()
            .expect("a sentence")
            .contains("acme/core"),
        "a GitHub condition reads the same way"
    );
}

#[tokio::test]
async fn the_preview_reports_what_it_cannot_check_rather_than_guessing() {
    let state = state().await;

    let response = post_json(
        &state,
        "/api/v1/verification/preview",
        serde_json::json!({
            "conditions": [
                { "provider": "github", "method": "something_invented", "params": {} }
            ]
        }),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(
        body["data"][0]["valid"], false,
        "an unknown method is not described as if it were real"
    );
    assert!(body["data"][0]["problem"].is_string());
}

#[tokio::test]
async fn a_confirmation_link_can_be_opened_twice() {
    use stryde_api::modules::users::domain::NewUser;
    use stryde_api::platform::crypto::sha256_hex;
    use stryde_api::platform::ids;

    let state = state().await;
    let mut conn = state.db.acquire().await.expect("a connection");

    let suffix = stryde_api::modules::users::domain::random_suffix(8);
    let user = stryde_api::modules::users::repo::insert(
        &mut conn,
        ids::new_id(),
        &NewUser {
            handle: format!("link-{suffix}"),
            display_name: format!("Link {suffix}"),
            primary_email: Some(format!("link-{suffix}@example.com")),
            // Unverified: confirming is what this test is about.
            email_verified_at: None,
        },
    )
    .await
    .expect("a user");

    let raw = format!("confirmation-{suffix}");
    stryde_api::modules::auth::repo::insert_verification_token(
        &mut conn,
        ids::new_id(),
        user.id,
        stryde_api::domain::VerificationTokenPurpose::EmailVerification,
        &sha256_hex(&raw),
        user.primary_email.as_deref(),
        chrono::Utc::now() + chrono::Duration::hours(24),
    )
    .await
    .expect("a token");

    let first = state.auth.verify_email(&raw).await;
    assert!(first.is_ok(), "the link confirms the address: {first:?}");

    // The same link again. A person clicking twice, a scanner following it first,
    // or a client re-opening it must not be told they did something wrong.
    let second = state.auth.verify_email(&raw).await;
    assert!(
        second.is_ok(),
        "re-opening a spent confirmation link still reports success: {second:?}"
    );

    assert_eq!(
        first.expect("a profile").id,
        second.expect("a profile").id,
        "and it is the same account"
    );
}

#[tokio::test]
async fn a_link_that_is_not_ours_is_refused() {
    let state = state().await;

    let refused = state
        .auth
        .verify_email("not-a-token-anybody-was-sent")
        .await
        .expect_err("a made-up token");

    assert_eq!(
        refused.status(),
        StatusCode::UNAUTHORIZED,
        "an unknown token is a refusal, not a server failure"
    );
}
