//! Applications: a contributor's expression of interest.
//!
//! Distinct from an assignment, which records responsibility. Accepting an
//! application creates an assignment rather than turning the application into
//! one, so the record of what somebody asked for is never overwritten by the
//! record of what they were given.

pub mod repo;
pub mod service;

pub use service::ApplicationService;

use crate::domain::ApplicationStatus;

/// An application as returned to a client, with its applicant named.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct AppliedWith {
    pub id: uuid::Uuid,
    pub stryde_id: uuid::Uuid,
    pub applicant_user_id: uuid::Uuid,
    pub applicant_handle: String,
    pub applicant_display_name: String,
    pub applicant_avatar_url: Option<String>,
    pub message: Option<String>,
    pub status: ApplicationStatus,
    pub decision_note: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub decided_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl From<repo::ApplicationRow> for AppliedWith {
    fn from(row: repo::ApplicationRow) -> Self {
        Self {
            id: row.application.id,
            stryde_id: row.application.stryde_id,
            applicant_user_id: row.application.applicant_user_id,
            applicant_handle: row.applicant_handle,
            applicant_display_name: row.applicant_display_name,
            applicant_avatar_url: row.applicant_avatar_url,
            message: row.application.message,
            status: row.application.status,
            decision_note: row.application.decision_note,
            created_at: row.application.created_at,
            decided_at: row.application.decided_at,
        }
    }
}
