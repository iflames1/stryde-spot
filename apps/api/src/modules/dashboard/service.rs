//! The signed-in home.
//!
//! Five questions, one answer: what am I waiting to hear about, what am I
//! responsible for, what needs my decision, what have I earned, and what is
//! happening in the organizations I belong to. Everything here is derived from
//! the same facts the rest of the product writes — nothing is cached, counted
//! twice, or remembered in the browser.

use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::authz::Actor;
use crate::config::EscrowConfig;
use crate::domain::{ActivityKind, ApplicationStatus, StrydeStatus};
use crate::error::{AppError, AppResult, codes};
use crate::modules::assignments::service::{AssignmentService, HeldWork};
use crate::modules::dashboard::repo;
use crate::modules::escrow::service::format_money;
use crate::platform::db::Db;

/// How many of each thing a dashboard shows before it points at the full page.
const RECENT: i64 = 5;
/// How much organization activity the overview carries.
const ACTIVITY: i64 = 8;

#[derive(Clone)]
pub struct DashboardService {
    db: Db,
    assignments: AssignmentService,
    /// The rail decides whether earnings can be reported at all, and with which
    /// asset's precision.
    escrow: EscrowConfig,
}

impl DashboardService {
    pub fn new(db: Db, assignments: AssignmentService, escrow: EscrowConfig) -> Self {
        Self {
            db,
            assignments,
            escrow,
        }
    }

    pub async fn overview(&self, actor: &Actor) -> AppResult<DashboardView> {
        let user_id = actor.acting_user().ok_or_else(|| {
            AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to see your dashboard.")
        })?;

        let mut conn = self.db.acquire().await?;

        let (application_total, awaiting_decision) =
            repo::application_counts(&mut conn, user_id).await?;
        let recent_applications = repo::recent_applications(&mut conn, user_id, RECENT).await?;

        let work = self.assignments.for_user(actor, 200).await?;
        let active = work
            .iter()
            .filter(|item| item.assignment_status == crate::domain::AssignmentStatus::Active)
            .count() as i64;
        let awaiting_review = work
            .iter()
            .filter(|item| {
                matches!(
                    item.status,
                    StrydeStatus::Submitted | StrydeStatus::Validating
                )
            })
            .count() as i64;

        let review_count = repo::review_count(&mut conn, user_id).await?;
        let recent_reviews = repo::recent_reviews(&mut conn, user_id, RECENT).await?;

        let earnings = self.earnings(&mut conn, user_id).await?;

        let activity = repo::recent_activity(&mut conn, user_id, ACTIVITY).await?;

        Ok(DashboardView {
            applications: ApplicationsSummary {
                total: application_total,
                awaiting_decision,
                recent: recent_applications
                    .into_iter()
                    .map(|row| {
                        Ok(DashboardApplication {
                            id: row.id,
                            stryde_path: row.stryde_path,
                            title: row.title,
                            organization_name: row.organization_name,
                            status: ApplicationStatus::from_str(&row.status)
                                .map_err(|_| AppError::internal(anyhow::anyhow!("bad status")))?,
                            created_at: row.created_at,
                        })
                    })
                    .collect::<AppResult<Vec<_>>>()?,
            },
            assignments: AssignmentsSummary {
                active,
                awaiting_review,
                recent: work.into_iter().take(RECENT as usize).collect(),
            },
            reviews: ReviewsSummary {
                pending: review_count,
                recent: recent_reviews
                    .into_iter()
                    .map(|row| DashboardReview {
                        submission_id: row.submission_id,
                        revision: row.revision,
                        stryde_id: row.stryde_id,
                        stryde_path: row.stryde_path,
                        title: row.title,
                        organization_name: row.organization_name,
                        contributor_name: row.contributor_name,
                        submitted_at: row.submitted_at,
                    })
                    .collect(),
            },
            earnings,
            activity: activity
                .into_iter()
                .map(|row| {
                    Ok(DashboardActivity {
                        kind: ActivityKind::from_str(&row.kind)
                            .map_err(|_| AppError::internal(anyhow::anyhow!("bad activity")))?,
                        summary: row.summary,
                        actor_handle: row.actor_handle,
                        stryde_id: row.stryde_id,
                        stryde_path: row.stryde_path,
                        title: row.title,
                        organization_slug: row.organization_slug,
                        organization_name: row.organization_name,
                        created_at: row.created_at,
                    })
                })
                .collect::<AppResult<Vec<_>>>()?,
        })
    }

    /// What the escrow recorded for this contributor.
    ///
    /// Settled is money that moved; everything between funding and settlement is
    /// money that will move if the work is approved. A rail this deployment does
    /// not serve reports no earnings rather than a made-up currency.
    async fn earnings(
        &self,
        conn: &mut crate::platform::db::Conn,
        user_id: Uuid,
    ) -> AppResult<EarningsSummary> {
        if self.escrow.contract_address.is_none() {
            return Ok(EarningsSummary::empty());
        }

        let (paid, pending) = repo::earning_totals(
            conn,
            user_id,
            self.escrow.chain_id as i64,
            &self.escrow.token_address,
        )
        .await?;

        let rows = repo::earnings(
            conn,
            user_id,
            self.escrow.chain_id as i64,
            &self.escrow.token_address,
            RECENT,
        )
        .await?;

        let recent = rows
            .into_iter()
            .map(|row| DashboardEarning {
                stryde_id: row.stryde_id,
                stryde_path: row.stryde_path,
                title: row.title,
                organization_name: row.organization_name,
                state: row.state,
                amount: row.amount.clone(),
                amount_display: format!("${}", format_money(&row.amount, row.token_decimals)),
                at: row.updated_at,
            })
            .collect();

        let decimals = i16::from(self.escrow.token_decimals);

        Ok(EarningsSummary {
            paid_display: format!("${}", format_money(&paid, decimals)),
            pending_display: format!("${}", format_money(&pending, decimals)),
            paid_amount: paid,
            pending_amount: pending,
            recent,
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardView {
    pub applications: ApplicationsSummary,
    pub assignments: AssignmentsSummary,
    /// Submissions waiting on the caller's decision as an organization
    /// administrator. A contributor's own work waiting on review appears under
    /// `assignments.awaiting_review`.
    pub reviews: ReviewsSummary,
    pub earnings: EarningsSummary,
    pub activity: Vec<DashboardActivity>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApplicationsSummary {
    pub total: i64,
    pub awaiting_decision: i64,
    pub recent: Vec<DashboardApplication>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardApplication {
    pub id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
    pub status: ApplicationStatus,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AssignmentsSummary {
    pub active: i64,
    /// Held work whose latest submission is waiting on a decision.
    pub awaiting_review: i64,
    pub recent: Vec<HeldWork>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReviewsSummary {
    pub pending: i64,
    pub recent: Vec<DashboardReview>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardReview {
    pub submission_id: Uuid,
    pub revision: i32,
    pub stryde_id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
    pub contributor_name: String,
    pub submitted_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EarningsSummary {
    /// Minor units, as a decimal string. Kept beside the display form so a
    /// client never parses money out of a formatted label.
    pub paid_amount: String,
    pub paid_display: String,
    pub pending_amount: String,
    pub pending_display: String,
    pub recent: Vec<DashboardEarning>,
}

impl EarningsSummary {
    fn empty() -> Self {
        Self {
            paid_amount: "0".to_string(),
            paid_display: "$0".to_string(),
            pending_amount: "0".to_string(),
            pending_display: "$0".to_string(),
            recent: Vec::new(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardEarning {
    pub stryde_id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
    /// `settled` is paid; anything else that is still live is pending.
    pub state: String,
    pub amount: String,
    pub amount_display: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardActivity {
    pub kind: ActivityKind,
    pub summary: String,
    pub actor_handle: Option<String>,
    pub stryde_id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_slug: String,
    pub organization_name: String,
    pub created_at: DateTime<Utc>,
}
