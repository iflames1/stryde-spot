//! The signed-in home.
//!
//! What am I waiting to hear about, what needs my decision, what have I earned,
//! and what is happening in the organizations I belong to. Derived from the same
//! facts the rest of the product writes.

use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::authz::Actor;
use crate::config::EscrowConfig;
use crate::domain::{ActivityKind, SubmissionStatus};
use crate::error::{AppError, AppResult, codes};
use crate::modules::dashboard::repo;
use crate::modules::escrow::service::format_money;
use crate::platform::db::Db;

const RECENT: i64 = 5;
const ACTIVITY: i64 = 8;

#[derive(Clone)]
pub struct DashboardService {
    db: Db,
    escrow: EscrowConfig,
}

impl DashboardService {
    pub fn new(db: Db, escrow: EscrowConfig) -> Self {
        Self { db, escrow }
    }

    pub async fn overview(&self, actor: &Actor) -> AppResult<DashboardView> {
        let user_id = actor.acting_user().ok_or_else(|| {
            AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to see your dashboard.")
        })?;

        let mut conn = self.db.acquire().await?;

        let (total, open, approved) = repo::submission_counts(&mut conn, user_id).await?;
        let recent = repo::recent_submissions(&mut conn, user_id, RECENT).await?;

        let review_count = repo::review_count(&mut conn, user_id).await?;
        let recent_reviews = repo::recent_reviews(&mut conn, user_id, RECENT).await?;

        let earnings = self.earnings(&mut conn, user_id).await?;

        let activity = repo::recent_activity(&mut conn, user_id, ACTIVITY).await?;

        Ok(DashboardView {
            submissions: SubmissionsSummary {
                total,
                open,
                approved,
                recent: recent
                    .into_iter()
                    .map(|row| {
                        Ok(DashboardSubmission {
                            id: row.submission_id,
                            revision: row.revision,
                            stryde_id: row.stryde_id,
                            stryde_path: row.stryde_path,
                            title: row.title,
                            organization_name: row.organization_name,
                            status: SubmissionStatus::from_str(&row.status).map_err(|_| {
                                AppError::internal(anyhow::anyhow!("unknown submission status"))
                            })?,
                            reward_display: row.reward_display,
                            slots_filled: row.slots_filled,
                            capacity: row.capacity,
                            created_at: row.created_at,
                        })
                    })
                    .collect::<AppResult<Vec<_>>>()?,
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

        let decimals = i16::from(self.escrow.token_decimals);

        let recent = rows
            .into_iter()
            .map(|row| DashboardEarning {
                stryde_id: row.stryde_id,
                stryde_path: row.stryde_path,
                title: row.title,
                organization_name: row.organization_name,
                state: if row.state == "paid" {
                    "settled".to_string()
                } else {
                    "pending".to_string()
                },
                amount: row.amount.clone(),
                amount_display: format!("${}", format_money(&row.amount, row.token_decimals)),
                at: row.updated_at,
            })
            .collect();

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
    pub submissions: SubmissionsSummary,
    pub reviews: ReviewsSummary,
    pub earnings: EarningsSummary,
    pub activity: Vec<DashboardActivity>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SubmissionsSummary {
    pub total: i64,
    pub open: i64,
    pub approved: i64,
    pub recent: Vec<DashboardSubmission>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardSubmission {
    pub id: Uuid,
    pub revision: i32,
    pub stryde_id: Uuid,
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
    pub status: SubmissionStatus,
    pub reward_display: Option<String>,
    pub slots_filled: i32,
    pub capacity: i32,
    pub created_at: DateTime<Utc>,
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
