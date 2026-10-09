//! Submissions and reviews: the work delivered, and the decision on it.
//!
//! A submission is one *revision*, not a mutable record. Requesting changes does
//! not edit the revision the reviewer just read — it closes that one and the
//! contributor opens the next. That is what makes "here is what you asked me to
//! change, and here is the revision that changed it" a fact in the data rather
//! than a claim in a comment, and it is why revision history survives a
//! resubmission instead of being overwritten by it.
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

use crate::domain::{EvidenceKind, ReviewDecision, SubmissionStatus};

/// What a viewer may do with one revision, from where they stand.
#[derive(Debug, Clone, Copy, serde::Serialize, utoipa::ToSchema)]
pub struct SubmissionActions {
    /// The revision is awaiting a decision and this viewer may decide it.
    pub can_review: bool,
}

/// One revision, with its evidence and its decision.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct SubmissionView {
    pub id: Uuid,
    pub stryde_id: Uuid,
    pub revision: i32,
    pub submitted_by: Uuid,
    /// The contributor's handle, so the history reads without a second request.
    pub submitted_by_handle: Option<String>,
    pub summary: String,
    pub content: Option<String>,
    pub status: SubmissionStatus,
    pub created_at: DateTime<Utc>,
    pub evidence: Vec<EvidenceView>,
    /// The decision on this revision, once there is one.
    pub review: Option<ReviewView>,
    pub actions: SubmissionActions,
}

/// One requirement this revision has evidence against.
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

/// The decision on a revision.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ReviewView {
    pub id: Uuid,
    pub decision: ReviewDecision,
    pub comment: Option<String>,
    pub reviewer_user_id: Option<Uuid>,
    pub reviewer_handle: Option<String>,
    pub reviewer_display_name: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl From<repo::ReviewRow> for ReviewView {
    fn from(row: repo::ReviewRow) -> Self {
        Self {
            id: row.review.id,
            decision: row.review.decision,
            comment: row.review.comment,
            reviewer_user_id: row.review.reviewer_user_id,
            reviewer_handle: row.reviewer_handle,
            reviewer_display_name: row.reviewer_display_name,
            created_at: row.review.created_at,
        }
    }
}

/// A page of revisions.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct SubmissionPage {
    pub data: Vec<SubmissionView>,
    pub page: crate::platform::pagination::Page,
}
