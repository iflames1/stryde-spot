//! Error taxonomy and the HTTP representation of failure.
//!
//! Every failure the API can produce is one of a small number of variants. Each
//! maps to a status, to a stable machine-readable `code`, and to a message that
//! is safe to show a client. Internal failures are logged with their cause and
//! answered with a generic message, so a database error never becomes a user's
//! error message.
//!
//! Responses follow RFC 9457 (`application/problem+json`).

use std::fmt;
use std::time::Duration;

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// Stable error codes. These are part of the API contract: clients branch on
/// them, so they are renamed only with a version change. The human-readable
/// `detail` beside them is free to change at any time.
pub mod codes {
    pub const VALIDATION_FAILED: &str = "validation_failed";
    pub const MALFORMED_REQUEST: &str = "malformed_request";
    pub const METHOD_NOT_ALLOWED: &str = "method_not_allowed";

    pub const INVALID_CREDENTIALS: &str = "invalid_credentials";
    pub const NOT_AUTHENTICATED: &str = "not_authenticated";
    pub const SESSION_EXPIRED: &str = "session_expired";
    pub const SESSION_REVOKED: &str = "session_revoked";
    pub const EMAIL_NOT_VERIFIED: &str = "email_not_verified";
    pub const ACCOUNT_SUSPENDED: &str = "account_suspended";
    pub const METHOD_UNAVAILABLE: &str = "method_unavailable";
    pub const INVALID_TOKEN: &str = "invalid_token";
    pub const WALLET_SIGNATURE_INVALID: &str = "wallet_signature_invalid";
    pub const WALLET_NONCE_INVALID: &str = "wallet_nonce_invalid";

    pub const FORBIDDEN: &str = "forbidden";
    pub const NOT_ORGANIZATION_MEMBER: &str = "not_organization_member";
    pub const INSUFFICIENT_ROLE: &str = "insufficient_role";

    pub const NOT_FOUND: &str = "not_found";

    pub const CONFLICT: &str = "conflict";
    pub const EMAIL_ALREADY_REGISTERED: &str = "email_already_registered";
    pub const WALLET_ALREADY_LINKED: &str = "wallet_already_linked";
    pub const SLUG_TAKEN: &str = "slug_taken";
    pub const HANDLE_TAKEN: &str = "handle_taken";
    pub const VERSION_CONFLICT: &str = "version_conflict";
    pub const LAST_AUTH_METHOD: &str = "last_auth_method";
    pub const LAST_OWNER: &str = "last_owner";

    pub const INVALID_TRANSITION: &str = "invalid_transition";
    pub const REQUIREMENT_UNSUPPORTED: &str = "requirement_unsupported";

    pub const ESCROW_UNAVAILABLE: &str = "escrow_unavailable";
    pub const ESCROW_TRANSACTION_INVALID: &str = "escrow_transaction_invalid";
    pub const ESCROW_STATE_CONFLICT: &str = "escrow_state_conflict";
    pub const WALLET_NOT_LINKED: &str = "wallet_not_linked";
    pub const PAYOUT_WALLET_INVALID: &str = "payout_wallet_invalid";
    pub const CONNECTION_REQUIRED: &str = "connection_required";
    pub const SUBMISSION_CLOSED: &str = "submission_closed";

    pub const RATE_LIMITED: &str = "rate_limited";
    pub const UNAVAILABLE: &str = "unavailable";
    pub const INTERNAL: &str = "internal_error";
}

/// A failure reason: a stable code plus a safe explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorCause {
    pub code: String,
    pub detail: String,
}

impl ErrorCause {
    pub fn new(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
        }
    }
}

impl fmt::Display for ErrorCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.detail)
    }
}

/// One field-level validation problem, addressed by its JSON path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct FieldError {
    /// Dotted path to the offending field, e.g. `reward_amount`.
    pub field: String,
    pub message: String,
}

impl FieldError {
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

/// Every failure the API can produce.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// One or more fields are invalid. Carries all of them so a client can fix
    /// a form in one round-trip.
    #[error("validation failed")]
    Validation(Vec<FieldError>),

    #[error("{0}")]
    BadRequest(ErrorCause),

    /// A known path reached with a method it does not accept.
    #[error("{0}")]
    MethodNotAllowed(ErrorCause),

    #[error("{0}")]
    Unauthenticated(ErrorCause),

    #[error("{0}")]
    Forbidden(ErrorCause),

    #[error("{0}")]
    NotFound(ErrorCause),

    #[error("{0}")]
    Conflict(ErrorCause),

    /// Syntactically valid but semantically rejected — an illegal state
    /// transition, an unsupported requirement.
    #[error("{0}")]
    Unprocessable(ErrorCause),

    #[error("{cause}")]
    RateLimited {
        retry_after: Duration,
        cause: ErrorCause,
    },

    #[error("{0}")]
    Unavailable(ErrorCause),

    /// A bug or an infrastructure failure. The cause is logged; the client sees
    /// only that something went wrong, plus the request id to quote.
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    pub fn bad_request(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::BadRequest(ErrorCause::new(code, detail))
    }

    pub fn method_not_allowed(detail: impl Into<String>) -> Self {
        Self::MethodNotAllowed(ErrorCause::new(codes::METHOD_NOT_ALLOWED, detail))
    }

    pub fn unauthenticated(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Unauthenticated(ErrorCause::new(code, detail))
    }

    pub fn forbidden(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Forbidden(ErrorCause::new(code, detail))
    }

    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::NotFound(ErrorCause::new(codes::NOT_FOUND, detail))
    }

    pub fn conflict(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Conflict(ErrorCause::new(code, detail))
    }

    pub fn unprocessable(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Unprocessable(ErrorCause::new(code, detail))
    }

    pub fn rate_limited(retry_after: Duration, detail: impl Into<String>) -> Self {
        Self::RateLimited {
            retry_after,
            cause: ErrorCause::new(codes::RATE_LIMITED, detail),
        }
    }

    pub fn unavailable(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Unavailable(ErrorCause::new(code, detail))
    }

    pub fn internal(error: impl Into<anyhow::Error>) -> Self {
        Self::Internal(error.into())
    }

    /// A validation failure touching exactly one field.
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Validation(vec![FieldError::new(field, message)])
    }

    pub fn status(&self) -> StatusCode {
        match self {
            AppError::Validation(_) => StatusCode::UNPROCESSABLE_ENTITY,
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::MethodNotAllowed(_) => StatusCode::METHOD_NOT_ALLOWED,
            AppError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
            AppError::Forbidden(_) => StatusCode::FORBIDDEN,
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::Unprocessable(_) => StatusCode::UNPROCESSABLE_ENTITY,
            AppError::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
            AppError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &str {
        match self {
            AppError::Validation(_) => codes::VALIDATION_FAILED,
            AppError::BadRequest(c)
            | AppError::MethodNotAllowed(c)
            | AppError::Unauthenticated(c)
            | AppError::Forbidden(c)
            | AppError::NotFound(c)
            | AppError::Conflict(c)
            | AppError::Unprocessable(c)
            | AppError::Unavailable(c)
            | AppError::RateLimited { cause: c, .. } => &c.code,
            AppError::Internal(_) => codes::INTERNAL,
        }
    }

    fn title(&self) -> &'static str {
        match self {
            AppError::Validation(_) => "Validation failed",
            AppError::BadRequest(_) => "Bad request",
            AppError::MethodNotAllowed(_) => "Method not allowed",
            AppError::Unauthenticated(_) => "Authentication required",
            AppError::Forbidden(_) => "Forbidden",
            AppError::NotFound(_) => "Not found",
            AppError::Conflict(_) => "Conflict",
            AppError::Unprocessable(_) => "Unprocessable",
            AppError::RateLimited { .. } => "Too many requests",
            AppError::Unavailable(_) => "Service unavailable",
            AppError::Internal(_) => "Internal server error",
        }
    }

    /// The message a client sees.
    ///
    /// Public so tests can assert on what the user is actually told, rather than
    /// on the enum's `Display`, which is deliberately terse because it also
    /// appears in internal log context.
    pub fn detail(&self) -> String {
        match self {
            AppError::Validation(fields) => {
                if fields.len() == 1 {
                    fields[0].message.clone()
                } else {
                    format!("{} fields failed validation", fields.len())
                }
            }
            AppError::BadRequest(c)
            | AppError::MethodNotAllowed(c)
            | AppError::Unauthenticated(c)
            | AppError::Forbidden(c)
            | AppError::NotFound(c)
            | AppError::Conflict(c)
            | AppError::Unprocessable(c)
            | AppError::Unavailable(c)
            | AppError::RateLimited { cause: c, .. } => c.detail.clone(),
            AppError::Internal(_) => {
                "Something went wrong on our side. Quote the request id if you contact support."
                    .to_string()
            }
        }
    }

    /// The field-level problems, if this is a validation failure.
    ///
    /// Public because a caller that catches an error rather than rendering it,
    /// such as a test or a batch job, has no other way to read which field was
    /// wrong. An empty vector means this was not a validation failure.
    pub fn field_errors(&self) -> Vec<FieldError> {
        match self {
            AppError::Validation(fields) => fields.clone(),
            _ => Vec::new(),
        }
    }

    fn fields(&self) -> Vec<FieldError> {
        self.field_errors()
    }
}

/// RFC 9457 problem document. `instance` and `request_id` are filled from the
/// active request so that a client-visible error can always be correlated with
/// the log line that explains it.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ProblemDetails {
    #[serde(rename = "type")]
    pub type_uri: String,
    pub title: String,
    pub status: u16,
    pub code: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<FieldError>,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        let context = crate::platform::request::RequestContext::current();

        // Internal failures are the only ones whose cause is not already a
        // client-appropriate message, so they are the only ones logged here.
        // Everything else is an expected outcome and is recorded by the tracing
        // span, not duplicated as an error log.
        if let AppError::Internal(error) = &self {
            match &context {
                Some(ctx) => tracing::error!(
                    request_id = %ctx.request_id,
                    method = %ctx.method,
                    path = %ctx.path,
                    error = ?error,
                    "request failed"
                ),
                None => tracing::error!(error = ?error, "request failed"),
            }
        }

        let body = ProblemDetails {
            type_uri: format!("https://strydespot.io/errors/{}", self.code()),
            title: self.title().to_string(),
            status: status.as_u16(),
            code: self.code().to_string(),
            detail: self.detail(),
            instance: context.as_ref().map(|ctx| ctx.path.clone()),
            request_id: context.map(|ctx| ctx.request_id),
            errors: self.fields(),
        };

        let mut response = (status, Json(body)).into_response();

        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );

        // A 401 tells the client how to proceed, rather than only that it
        // failed. `invalid_token` means refresh; a bare challenge means
        // authenticate from scratch.
        if status == StatusCode::UNAUTHORIZED {
            let challenge = match self.code() {
                codes::SESSION_EXPIRED | codes::SESSION_REVOKED | codes::INVALID_TOKEN => {
                    format!(
                        "Bearer error=\"invalid_token\", error_description=\"{}\"",
                        self.code()
                    )
                }
                _ => "Bearer".to_string(),
            };
            if let Ok(value) = HeaderValue::from_str(&challenge) {
                response
                    .headers_mut()
                    .insert(header::WWW_AUTHENTICATE, value);
            }
        }

        if let AppError::RateLimited { retry_after, .. } = &self {
            let seconds = retry_after.as_secs().max(1).to_string();
            if let Ok(value) = HeaderValue::from_str(&seconds) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
        }

        response
    }
}

// ─── Conversions from infrastructure errors ───────────────────────────────────
//
// Infrastructure failures are always internal: a client is told that something
// went wrong, never that a unique constraint or a connection pool failed.

impl From<sqlx::Error> for AppError {
    fn from(error: sqlx::Error) -> Self {
        AppError::Internal(anyhow::Error::new(error).context("database error"))
    }
}

/// Turn a unique-index violation into the field error that caused it.
///
/// A uniqueness check before the write is the ordinary path, and it produces a
/// good message. This exists for the case that check cannot cover: two requests
/// passing it at the same moment. Without this the loser of that race is told
/// the server broke, when the truth is that somebody used the name a moment
/// earlier and a different name will do.
///
/// Each entry is a constraint name, the field it is about, and what to say. The
/// constraints are named explicitly, so an unexpected violation still surfaces as
/// an internal error rather than being blamed on a field that had nothing to do
/// with it.
pub fn map_unique_violation(error: sqlx::Error, known: &[(&str, &str, &str)]) -> AppError {
    let Some(constraint) = error
        .as_database_error()
        .filter(|database| database.code().as_deref() == Some("23505"))
        .and_then(|database| database.constraint())
    else {
        return AppError::from(error);
    };

    match known
        .iter()
        .find(|(name, _, _)| *name == constraint)
        .map(|(_, field, message)| (*field, *message))
    {
        Some((field, message)) => AppError::field(field, message),
        None => AppError::from(error),
    }
}

impl From<redis::RedisError> for AppError {
    fn from(error: redis::RedisError) -> Self {
        AppError::Internal(anyhow::Error::new(error).context("cache error"))
    }
}

impl From<reqwest::Error> for AppError {
    fn from(error: reqwest::Error) -> Self {
        AppError::Internal(anyhow::Error::new(error).context("outbound request failed"))
    }
}

impl From<jsonwebtoken::errors::Error> for AppError {
    fn from(error: jsonwebtoken::errors::Error) -> Self {
        AppError::Internal(anyhow::Error::new(error).context("token encoding failed"))
    }
}

/// Result alias used throughout the API.
pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    async fn body_of(error: AppError) -> (StatusCode, serde_json::Value) {
        let response = error.into_response();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("reading the body should succeed");
        let json = serde_json::from_slice(&bytes).expect("the body should be JSON");
        (status, json)
    }

    #[test]
    fn status_and_code_pair_up_as_documented() {
        assert_eq!(AppError::not_found("x").status(), StatusCode::NOT_FOUND);
        assert_eq!(
            AppError::forbidden(codes::FORBIDDEN, "x").status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            AppError::field("title", "too short").status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            AppError::internal(anyhow::anyhow!("boom")).code(),
            codes::INTERNAL
        );
    }

    #[tokio::test]
    async fn problem_document_carries_the_contract_fields() {
        let error = AppError::field("email", "must be a valid email address");
        let (status, body) = body_of(error).await;

        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["code"], codes::VALIDATION_FAILED);
        assert_eq!(body["status"], 422);
        assert_eq!(body["errors"][0]["field"], "email");
        assert_eq!(
            body["type"], "https://strydespot.io/errors/validation_failed",
            "the type URI is derived from the code so clients can match on either"
        );
    }

    #[tokio::test]
    async fn internal_errors_do_not_leak_their_cause() {
        let error = AppError::internal(anyhow::anyhow!(
            "duplicate key value violates unique constraint \"wallets_chain_id_address_key\""
        ));
        let (status, body) = body_of(error).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        let rendered = serde_json::to_string(&body).expect("serialisable");
        assert!(!rendered.contains("wallets_chain_id_address_key"));
        assert!(!rendered.contains("duplicate key"));
        assert_eq!(body["code"], codes::INTERNAL);
    }

    #[tokio::test]
    async fn a_wrong_method_is_reported_as_405() {
        let error = AppError::method_not_allowed("That endpoint does not accept this method.");
        let (status, body) = body_of(error).await;

        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(body["code"], codes::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn rate_limited_reports_retry_after() {
        let error = AppError::rate_limited(Duration::from_secs(42), "Too many sign-in attempts.");
        let response = error.into_response();

        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "42");
    }

    #[tokio::test]
    async fn unauthenticated_requests_get_a_bearer_challenge() {
        let error = AppError::unauthenticated(codes::SESSION_EXPIRED, "Your session has ended.");
        let response = error.into_response();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let challenge = response.headers()[header::WWW_AUTHENTICATE]
            .to_str()
            .expect("header is ASCII");
        assert!(challenge.starts_with("Bearer"));
        assert!(challenge.contains("invalid_token"));
    }

    #[tokio::test]
    async fn a_plain_authentication_failure_gets_a_bare_challenge() {
        let error =
            AppError::unauthenticated(codes::INVALID_CREDENTIALS, "Incorrect email or password.");
        let response = error.into_response();

        assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    }

    #[tokio::test]
    async fn content_type_marks_the_body_as_a_problem() {
        let response = AppError::not_found("No such Stryde.").into_response();

        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
    }

    #[tokio::test]
    async fn multiple_field_errors_are_all_returned() {
        let error = AppError::Validation(vec![
            FieldError::new("title", "must be at least 8 characters"),
            FieldError::new("reward_amount", "must be greater than zero"),
        ]);
        let (_, body) = body_of(error).await;

        assert_eq!(body["errors"].as_array().expect("array").len(), 2);
    }
}
