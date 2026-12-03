//! Verification: does this evidence satisfy this requirement?
//!
//! The question is small and the answers are not, which is why the shape here is
//! a trait with four result states rather than a boolean.
//!
//! Three rules hold throughout, and each is the reason for a piece of the design
//! rather than a preference:
//!
//! 1. **A provider answers a question; it does not make a decision.** Nothing here
//!    writes a status, changes a submission, or moves a Stryde. The engine decides
//!    what an answer means, in one place, so "what does approving mean" has one
//!    answer.
//! 2. **`Inconclusive` is not `Failed`.** A private repository, an expired token,
//!    or a rate limit is a fact about us, not a verdict on somebody's work.
//!    Collapsing the two would reject work for a reason the contributor cannot fix
//!    and did not cause.
//! 3. **Every attempt is recorded.** What was checked, against what, by whom, and
//!    with what result is answerable after the fact, because a later phase will
//!    have an approver and possibly an AI reviewer reading exactly that.

pub mod engine;
pub mod github;
pub mod http;
pub mod human;
pub mod params;
pub mod registry;
pub mod repo;
pub mod x;

pub use engine::{Evaluation, VerificationEngine, catalog};
pub use registry::VerificationRegistry;

use chrono::{DateTime, Utc};

use crate::domain::{EvidenceKind, VerificationFailure, VerificationStatus};

/// One requirement, as the engine needs to see it.
#[derive(Debug, Clone)]
pub struct Requirement {
    pub id: uuid::Uuid,
    pub provider: crate::domain::VerificationProvider,
    pub method: String,
    pub params: serde_json::Value,
    pub is_required: bool,
    pub mode: crate::domain::RequirementMode,
}

/// One piece of submitted evidence.
#[derive(Debug, Clone)]
pub struct Evidence {
    pub id: uuid::Uuid,
    pub requirement_id: Option<uuid::Uuid>,
    pub kind: EvidenceKind,
    pub uri: Option<String>,
    pub payload: serde_json::Value,
}

/// What a provider may consult while answering.
///
/// A token rather than a connection id, so a provider cannot read the credential
/// table or refresh anything itself: it receives exactly what the engine decided
/// it needs, and it is a `Secret` so that logging it takes deliberate effort.
pub struct VerificationContext<'a> {
    pub http: &'a reqwest::Client,
    /// The contributor's access token for this provider, when the requirement
    /// needs one and the account has connected it.
    pub access_token: Option<&'a crate::platform::crypto::Secret<String>>,
    /// The provider account name associated with the contributor's token.
    pub account_handle: Option<&'a str>,
    pub now: DateTime<Utc>,
}

/// What a provider answered.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub status: VerificationStatus,
    /// Provider-shaped, stored verbatim. This is the audit record of what the
    /// provider actually said, and it is never summarised into prose.
    pub detail: serde_json::Value,
    /// The contributor-facing explanation, when the result needs one. Required
    /// for `Failed`, because a failure without a reason is not actionable.
    pub reason: Option<String>,
    /// Why a non-settled result happened, so a retry can decide what to do
    /// without re-reading the provider's error.
    pub failure: Option<VerificationFailure>,
}

impl Outcome {
    pub fn passed(detail: serde_json::Value) -> Self {
        Self {
            status: VerificationStatus::Passed,
            detail,
            reason: None,
            failure: None,
        }
    }

    /// The check ran and the requirement is not satisfied.
    ///
    /// The reason is not optional: this is the one result that tells a
    /// contributor their work is not good enough, and doing so without saying why
    /// is not actionable feedback.
    pub fn failed(reason: impl Into<String>, detail: serde_json::Value) -> Self {
        Self {
            status: VerificationStatus::Failed,
            detail,
            reason: Some(reason.into()),
            failure: Some(VerificationFailure::Permanent),
        }
    }

    /// The check could not be completed.
    pub fn inconclusive(failure: VerificationFailure, reason: impl Into<String>) -> Self {
        Self {
            status: VerificationStatus::Inconclusive,
            detail: serde_json::Value::Null,
            reason: Some(reason.into()),
            failure: Some(failure),
        }
    }

    /// The check has not finished. Retried with backoff.
    pub fn pending(failure: VerificationFailure, reason: impl Into<String>) -> Self {
        Self {
            status: VerificationStatus::Pending,
            detail: serde_json::Value::Null,
            reason: Some(reason.into()),
            failure: Some(failure),
        }
    }
}

/// The connection a condition needs, from the catalog.
///
/// Free functions rather than trait methods, and that is the point: which
/// account a condition needs and which permissions it needs are properties of the
/// *condition*, described in one table that the creator's form, the validation at
/// creation and the engine all read. Declaring them a second time on the provider
/// made it possible for the two to disagree, and the stub in the integration suite
/// proved they could: the catalog said `github/pr_merged` needs a GitHub
/// account while the provider said it needed none, and the engine believed the
/// catalog. One source, or the disagreement is invisible until production.
pub fn requires_connection(
    provider: crate::domain::VerificationProvider,
    method: &str,
) -> Option<crate::domain::ConnectionProvider> {
    params::requires_connection(provider, method)
}

/// The permissions a condition needs.
pub fn required_scopes(
    provider: crate::domain::VerificationProvider,
    method: &str,
) -> &'static [&'static str] {
    params::required_scopes(provider, method)
}

/// Whether a condition is checked against a link the contributor supplies.
pub fn requires_evidence(provider: crate::domain::VerificationProvider, method: &str) -> bool {
    params::requires_evidence(provider, method)
}

/// A provider's answer to a requirement.
///
/// Providers never return `Result`: a failure to *check* is a result, not an
/// error, and forcing it into `?` is how an implementation ends up describing a
/// provider outage as failed work. The only `Err` a caller sees from the engine is
/// one the engine raised itself.
#[async_trait::async_trait]
pub trait VerificationProvider: Send + Sync {
    /// The identifier that appears in `stryde_requirements.provider`.
    fn provider(&self) -> crate::domain::VerificationProvider;

    /// Methods this provider can evaluate.
    fn supports(&self, method: &str) -> bool;

    /// Whether this provider judges the work itself rather than checking a fact.
    ///
    /// A human requirement always routes to a person, whatever the evidence says.
    fn is_manual(&self) -> bool {
        false
    }

    async fn verify(
        &self,
        ctx: &VerificationContext<'_>,
        requirement: &Requirement,
        evidence: &[Evidence],
    ) -> Outcome;
}
