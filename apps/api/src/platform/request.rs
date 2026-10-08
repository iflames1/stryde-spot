//! Per-request context and the middleware that establishes it.
//!
//! The context is stored in a task-local rather than threaded through every
//! handler signature. Two things need it without being passed it: the error
//! layer, which has to put the request id in a problem document, and the log
//! span, which has to put it on every line. Threading it manually would mean
//! every handler remembering to do both.

use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use uuid::Uuid;

/// Returned on every response so a user can quote it and support can find the
/// matching log lines.
pub const REQUEST_ID_HEADER_STR: &str = "x-request-id";
pub const REQUEST_ID_HEADER: HeaderName = HeaderName::from_static(REQUEST_ID_HEADER_STR);

tokio::task_local! {
    static REQUEST_CONTEXT: RequestContext;
}

/// Identity of the request currently being handled.
#[derive(Debug, Clone)]
pub struct RequestContext {
    pub request_id: String,
    pub method: String,
    pub path: String,
}

impl RequestContext {
    /// The active request's context, or `None` outside a request — which is the
    /// case in unit tests that call a handler directly.
    pub fn current() -> Option<Self> {
        REQUEST_CONTEXT.try_with(Clone::clone).ok()
    }
}

/// Build the context, make it available to the rest of the request, and stamp
/// it on the response.
pub async fn middleware(mut request: Request, next: Next) -> Response {
    let request_id = inbound_request_id(&request).unwrap_or_else(|| Uuid::now_v7().to_string());

    let context = RequestContext {
        request_id: request_id.clone(),
        method: request.method().to_string(),
        path: request.uri().path().to_string(),
    };

    // Also exposed as an extension so handlers that want to echo the id can take
    // `Extension<RequestContext>` rather than reaching into a task-local.
    request.extensions_mut().insert(context.clone());

    let mut response = REQUEST_CONTEXT.scope(context, next.run(request)).await;

    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }

    response
}

/// Honour a caller-supplied request id so a trace can cross service boundaries,
/// but only if it looks like an id. Anything else is discarded rather than
/// logged, because log lines are parsed and a header is attacker-controlled.
fn inbound_request_id(request: &Request) -> Option<String> {
    let raw = request.headers().get(&REQUEST_ID_HEADER)?.to_str().ok()?;
    let valid = !raw.is_empty()
        && raw.len() <= 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));

    valid.then(|| raw.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request as HttpRequest, StatusCode};
    use axum::routing::get;
    use tower::ServiceExt;

    fn app() -> Router {
        Router::new()
            .route(
                "/ctx",
                get(|| async {
                    RequestContext::current()
                        .map(|ctx| format!("{} {}", ctx.method, ctx.path))
                        .unwrap_or_else(|| "none".to_string())
                }),
            )
            .layer(axum::middleware::from_fn(middleware))
    }

    #[tokio::test]
    async fn context_is_available_inside_the_handler() {
        let response = app()
            .oneshot(
                HttpRequest::builder()
                    .uri("/ctx")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await
            .expect("request should succeed");

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .expect("body");
        assert_eq!(&body[..], b"GET /ctx");
    }

    #[tokio::test]
    async fn a_request_id_is_always_returned() {
        let response = app()
            .oneshot(
                HttpRequest::builder()
                    .uri("/ctx")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await
            .expect("request should succeed");

        let id = response
            .headers()
            .get(&REQUEST_ID_HEADER)
            .expect("a request id header");
        assert!(!id.is_empty());
    }

    #[tokio::test]
    async fn a_well_formed_inbound_request_id_is_preserved() {
        let response = app()
            .oneshot(
                HttpRequest::builder()
                    .uri("/ctx")
                    .header("x-request-id", "trace-abc.123")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await
            .expect("request should succeed");

        assert_eq!(response.headers()[&REQUEST_ID_HEADER], "trace-abc.123");
    }

    #[tokio::test]
    async fn a_hostile_inbound_request_id_is_replaced() {
        let response = app()
            .oneshot(
                HttpRequest::builder()
                    .uri("/ctx")
                    .header("x-request-id", "bad id with spaces and \"quotes\"")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await
            .expect("request should succeed");

        let id = response.headers()[&REQUEST_ID_HEADER]
            .to_str()
            .expect("header is ASCII");
        assert_ne!(id, "bad id with spaces and \"quotes\"");
        assert!(Uuid::parse_str(id).is_ok(), "replaced with a generated id");
    }
}
