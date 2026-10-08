//! Response headers that constrain what a client may do with our answers.
//!
//! This is an API that returns JSON, so the policy is the strictest one
//! available: nothing may be loaded as a document, framed, or sniffed. The web
//! application sets its own, looser policy for its own pages.

use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

use crate::config::Environment;

const CONTENT_SECURITY_POLICY: HeaderName = HeaderName::from_static("content-security-policy");
const PERMISSIONS_POLICY: HeaderName = HeaderName::from_static("permissions-policy");
const HSTS: HeaderName = HeaderName::from_static("strict-transport-security");

/// Values are constants rather than formatted strings, so they cannot fail to
/// parse at request time.
const CSP_VALUE: HeaderValue =
    HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'; base-uri 'none'");
const NOSNIFF_VALUE: HeaderValue = HeaderValue::from_static("nosniff");
const FRAME_VALUE: HeaderValue = HeaderValue::from_static("DENY");
const REFERRER_VALUE: HeaderValue = HeaderValue::from_static("no-referrer");
const PERMISSIONS_VALUE: HeaderValue = HeaderValue::from_static(
    "accelerometer=(), camera=(), geolocation=(), microphone=(), payment=()",
);
const HSTS_VALUE: HeaderValue = HeaderValue::from_static("max-age=31536000; includeSubDomains");

/// Apply the API's security headers to every response.
///
/// HSTS is omitted outside production: sending it over plain HTTP on a
/// development host would pin `localhost` to HTTPS in the developer's browser
/// and is difficult to undo.
pub async fn middleware(
    axum::extract::State(environment): axum::extract::State<Environment>,
    request: Request,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();

    headers.insert(&CONTENT_SECURITY_POLICY, CSP_VALUE);
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, NOSNIFF_VALUE);
    headers.insert(header::X_FRAME_OPTIONS, FRAME_VALUE);
    headers.insert(header::REFERRER_POLICY, REFERRER_VALUE);
    headers.insert(&PERMISSIONS_POLICY, PERMISSIONS_VALUE);

    if environment.is_production() {
        headers.insert(&HSTS, HSTS_VALUE);
    }

    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request as HttpRequest, StatusCode};
    use axum::routing::get;
    use tower::ServiceExt;

    fn app(environment: Environment) -> Router {
        Router::new().route("/thing", get(|| async { "ok" })).layer(
            axum::middleware::from_fn_with_state(environment, middleware),
        )
    }

    async fn fetch(environment: Environment) -> Response {
        app(environment)
            .oneshot(
                HttpRequest::builder()
                    .uri("/thing")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await
            .expect("request should succeed")
    }

    #[tokio::test]
    async fn hardening_headers_are_always_present() {
        let response = fetch(Environment::Development).await;
        let headers = response.headers();

        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            headers[&CONTENT_SECURITY_POLICY],
            "default-src 'none'; frame-ancestors 'none'; base-uri 'none'"
        );
        assert!(headers.contains_key(&PERMISSIONS_POLICY));
    }

    #[tokio::test]
    async fn hsts_is_only_sent_in_production() {
        assert!(
            !fetch(Environment::Development)
                .await
                .headers()
                .contains_key(&HSTS)
        );
        assert!(!fetch(Environment::Test).await.headers().contains_key(&HSTS));
        assert!(
            fetch(Environment::Production)
                .await
                .headers()
                .contains_key(&HSTS)
        );
    }

    #[tokio::test]
    async fn the_response_body_is_untouched() {
        let response = fetch(Environment::Development).await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .expect("body");
        assert_eq!(&body[..], b"ok");
    }
}
