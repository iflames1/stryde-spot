//! Submissions and reviews: the work delivered, and the decision on it.
//!
//! A contributor submits once per Stryde. A rejection is final, so there is no
//! revision history to keep and no "Revision 2": one person, one delivery.
//!
//! Evidence is deliberately generic. Nothing in this module knows what a GitHub
//! pull request or a transaction hash is: `kind` says what shape an artefact has
//! and `payload` carries whatever a verifier will need. A verification provider
//! added later reads these rows; it does not require a new submission model.

pub mod http;
pub mod repo;
pub mod service;

pub use service::{ReviewRequest, SubmissionQuery, SubmissionService, SubmitRequest};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::{
    EvidenceKind, ReviewDecision, SubmissionStatus, SubmissionVerification, VerificationProvider,
    VerificationStatus,
};

/// What a viewer may do with one submission, from where they stand.
#[derive(Debug, Clone, Copy, serde::Serialize, utoipa::ToSchema)]
pub struct SubmissionActions {
    /// The submission is awaiting a decision and this viewer may decide it.
    pub can_review: bool,
    /// The contributor may ask the worker to retry its automatic payout.
    pub can_request_payout: bool,
}

/// One submission, with its evidence and its decision.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct SubmissionView {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub contributor_user_id: Uuid,
    /// The contributor's handle, so the history reads without a second request.
    pub contributor_handle: Option<String>,
    pub summary: String,
    pub content: Option<String>,
    pub status: SubmissionStatus,
    /// The place this submission was paid from, once approved.
    pub slot_index: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub evidence: Vec<EvidenceView>,
    /// The decision on this submission, once there is one.
    pub review: Option<ReviewView>,
    /// What the verification engine concluded, when anything was checked.
    pub verification: Option<VerificationReport>,
    /// The latest automatic payout job or confirmed payment, when applicable.
    pub payout_status: Option<PayoutStatus>,
    pub actions: SubmissionActions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PayoutStatus {
    Requested,
    Processing,
    Failed,
    Paid,
}

/// The verification results for one submission.
///
/// A report rather than a boolean, and that is the whole point of the design: a
/// contributor needs to know *which* condition failed and why, and a reviewer
/// needs to see what was checked rather than being told a verdict.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct VerificationReport {
    /// The combined verdict: `requirements_met`, `requirements_unmet`,
    /// `manual_review` or `pending`.
    pub status: SubmissionVerification,
    /// One entry per condition, in the order the creator configured them.
    pub conditions: Vec<ConditionResult>,
    /// How many conditions a person still has to decide.
    pub awaiting_review: i64,
    /// Whether any condition failed, so the interface can lead with that.
    pub any_failed: bool,
}

impl VerificationReport {
    /// A report for a submission whose checks are queued and have not run yet.
    ///
    /// Carries no conditions, because none have been recorded, and the stored
    /// verdict, because that is what was actually decided: the checks will run.
    pub fn pending(status: SubmissionVerification) -> Self {
        Self {
            status,
            conditions: Vec::new(),
            awaiting_review: 0,
            any_failed: false,
        }
    }
}

impl From<&[crate::modules::verification::repo::Run]> for VerificationReport {
    fn from(runs: &[crate::modules::verification::repo::Run]) -> Self {
        let conditions: Vec<ConditionResult> = runs.iter().map(ConditionResult::from).collect();

        let any_failed = conditions
            .iter()
            .any(|condition| condition.status == VerificationStatus::Failed);

        let awaiting_review = conditions
            .iter()
            .filter(|condition| condition.status == VerificationStatus::Inconclusive)
            .count() as i64;

        // Derived from the conditions rather than read from the submission row, so
        // a report cannot disagree with the results it is reporting.
        let status = if conditions
            .iter()
            .any(|condition| condition.status == VerificationStatus::Pending)
        {
            SubmissionVerification::Pending
        } else if any_failed {
            SubmissionVerification::RequirementsUnmet
        } else if awaiting_review > 0 {
            SubmissionVerification::ManualReview
        } else {
            SubmissionVerification::RequirementsMet
        };

        Self {
            status,
            conditions,
            awaiting_review,
            any_failed,
        }
    }
}

/// One condition's result.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ConditionResult {
    pub requirement_id: Uuid,
    pub provider: VerificationProvider,
    pub method: String,
    pub status: VerificationStatus,
    /// Why, in words a contributor can act on. Required for a failure.
    pub reason: Option<String>,
    /// Which attempt this is. Above one means it was retried.
    pub attempt: i32,
    /// Whether a retry could change the answer. Drives the "check again" button.
    pub retryable: bool,
    pub observed_at: DateTime<Utc>,
    /// Provider-shaped evidence, kept for the audit. Not rendered as prose.
    pub detail: serde_json::Value,
}

impl From<&crate::modules::verification::repo::Run> for ConditionResult {
    fn from(run: &crate::modules::verification::repo::Run) -> Self {
        Self {
            requirement_id: run.requirement_id,
            provider: run.provider,
            method: run.method.clone(),
            status: run.status,
            reason: run.reason.clone(),
            attempt: run.attempt,
            // Only a transient problem can change on its own. A `failed` condition
            // stays failed until the work changes, and an `inconclusive` one needs a
            // person or a repaired connection rather than another attempt.
            retryable: run.failure_kind == Some(crate::domain::VerificationFailure::Transient),
            observed_at: run.observed_at,
            detail: run.detail.clone(),
        }
    }
}

/// One requirement this submission has evidence against.
///
/// A summary rather than the full requirement, because the requirement list
/// belongs to the Stryde and is already loaded with it.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct EvidenceView {
    pub id: Uuid,
    /// Which requirement this was offered against, when it was offered against
    /// one. Free-form supporting material has none.
    pub requirement_id: Option<Uuid>,
    pub kind: EvidenceKind,
    pub label: Option<String>,
    pub uri: Option<String>,
    pub payload: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

impl From<repo::Evidence> for EvidenceView {
    fn from(evidence: repo::Evidence) -> Self {
        Self {
            id: evidence.id,
            requirement_id: evidence.requirement_id,
            kind: evidence.kind,
            label: evidence.label,
            uri: evidence.uri,
            payload: evidence.payload,
            created_at: evidence.created_at,
        }
    }
}

/// The decision on a submission.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ReviewView {
    pub id: Uuid,
    pub decision: ReviewDecision,
    pub comment: Option<String>,
    pub reviewer_user_id: Option<Uuid>,
    pub reviewer_handle: Option<String>,
    pub reviewer_display_name: Option<String>,
    /// `person` or `stryde_bot`. A closure is attributed to the platform rather
    /// than to an organization member who did not act.
    pub reviewer_kind: ReviewerKind,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewerKind {
    Person,
    StrydeBot,
}

impl From<repo::ReviewRow> for ReviewView {
    fn from(row: repo::ReviewRow) -> Self {
        let kind = match row.review.reviewer_agent_id {
            Some(_) => ReviewerKind::StrydeBot,
            None => ReviewerKind::Person,
        };

        Self {
            id: row.review.id,
            decision: row.review.decision,
            comment: row.review.comment,
            reviewer_user_id: row.review.reviewer_user_id,
            reviewer_handle: row.reviewer_handle,
            reviewer_display_name: row.reviewer_display_name,
            reviewer_kind: kind,
            created_at: row.review.created_at,
        }
    }
}

/// A page of submissions.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct SubmissionPage {
    pub data: Vec<SubmissionView>,
    pub page: crate::platform::pagination::Page,
}
