//! Submission use cases.
//!
//! A contributor delivers work against a funded Stryde. Any number of people may
//! do so until every place is filled: the work is not assigned in advance, and a
//! submission is what claims a place. Approval is money — the escrow module owns
//! that half — so this module records what was delivered and who rejected it.

use std::collections::HashMap;
use std::sync::Arc;

use sqlx::Row;
use uuid::Uuid;

use crate::authz::{Action, Actor, AuthzContext};
use crate::domain::{
    ActivityKind, ApplicationMode, EvidenceKind, ReviewDecision, ReviewMode, SubmissionStatus,
    SubmissionVerification,
};
use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::organizations;
use crate::modules::strydes::repo::{self as strydes_repo, StrydeRow};
use crate::modules::strydes::service::resource_of;
use crate::modules::submissions::repo::{self, Submission};
use crate::modules::submissions::{
    EvidenceView, PayoutStatus, ReviewView, SubmissionActions, SubmissionPage, SubmissionView,
};
use crate::modules::verification::repo as verification_repo;
use crate::modules::wallets::repo as wallets_repo;
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::events::{AggregateType, DomainEventDraft, EventType};
use crate::platform::ids;
use crate::platform::pagination::{self, Page};
use serde::Serialize;

/// Mirrors `submissions_summary_length`.
const SUMMARY_MAX: usize = 2000;
/// Mirrors `submissions_content_length`.
const CONTENT_MAX: usize = 20000;
/// Mirrors `reviews_comment_length`.
const COMMENT_MAX: usize = 4000;
/// Mirrors `submission_evidence_label_length`.
const LABEL_MAX: usize = 120;
const URI_MAX: usize = 2048;
/// Enough to evidence every requirement on a Stryde with room to spare.
const EVIDENCE_MAX: usize = 20;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ParticipationRequestView {
    pub id: Uuid,
    pub contributor_handle: String,
    pub contributor_name: String,
    pub avatar_url: Option<String>,
    pub message: Option<String>,
    pub status: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone)]
pub struct SubmissionService {
    db: Db,
    connections: crate::config::ConnectionsConfig,
    /// Where the web application lives; used for the links in notification
    /// emails about participation and submissions.
    web_url: String,
}

impl SubmissionService {
    pub fn new(
        db: Db,
        _clock: Arc<dyn Clock>,
        connections: crate::config::ConnectionsConfig,
        web_url: String,
    ) -> Self {
        Self {
            db,
            connections,
            web_url,
        }
    }

    pub async fn request_participation(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        message: Option<String>,
    ) -> AppResult<()> {
        let user_id = require_user(actor)?;
        let mut tx = self.db.begin().await?;
        let row = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        if row.stryde.application_mode != ApplicationMode::ApprovalRequired {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "This Stryde does not require a participation request.",
            ));
        }
        if row.stryde.created_by == user_id {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "You cannot request to participate in your own Stryde.",
            ));
        }
        if !row.stryde.accepts_submissions() {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "This Stryde is not accepting participation requests.",
            ));
        }
        if let Some(message) = message.as_deref()
            && message.chars().count() > 1000
        {
            return Err(AppError::field(
                "message",
                "A request message must be 1,000 characters or fewer.",
            ));
        }

        sqlx::query(
            "INSERT INTO participation_requests
                (id, stryde_id, contributor_user_id, message)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
        )
        .bind(Uuid::new_v4())
        .bind(stryde_id)
        .bind(user_id)
        .bind(message)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(())
    }

    pub async fn list_participation_requests(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
    ) -> AppResult<Vec<ParticipationRequestView>> {
        let mut conn = self.db.acquire().await?;
        let row = strydes_repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;
        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::ReviewDecide,
            &resource_of(&row, actor, false),
            &context,
        )?;

        let rows = sqlx::query(
            "SELECT r.id, u.handle AS contributor_handle, u.avatar_url,
                    u.display_name AS contributor_name, r.message, r.status, r.created_at
             FROM participation_requests r
             JOIN users u ON u.id = r.contributor_user_id
             WHERE r.stryde_id = $1
             ORDER BY r.created_at DESC
             LIMIT 100",
        )
        .bind(stryde_id)
        .fetch_all(&mut *conn)
        .await?;

        rows.iter()
            .map(|row| {
                Ok(ParticipationRequestView {
                    id: row.try_get("id")?,
                    contributor_handle: row.try_get("contributor_handle")?,
                    contributor_name: row.try_get("contributor_name")?,
                    avatar_url: row.try_get("avatar_url")?,
                    message: row.try_get("message")?,
                    status: row.try_get("status")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(Into::into)
    }

    pub async fn participation_status(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
    ) -> AppResult<Option<String>> {
        let Some(user_id) = actor.acting_user() else {
            return Ok(None);
        };
        let mut conn = self.db.acquire().await?;
        sqlx::query_scalar(
            "SELECT status FROM participation_requests
             WHERE stryde_id = $1 AND contributor_user_id = $2
             ORDER BY CASE status
                 WHEN 'approved' THEN 0
                 WHEN 'pending' THEN 1
                 ELSE 2
             END, created_at DESC
             LIMIT 1",
        )
        .bind(stryde_id)
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(Into::into)
    }

    pub async fn decide_participation(
        &self,
        actor: &Actor,
        request_id: Uuid,
        approved: bool,
        note: Option<String>,
    ) -> AppResult<()> {
        let mut tx = self.db.begin().await?;
        let request = sqlx::query("SELECT stryde_id FROM participation_requests WHERE id = $1")
            .bind(request_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| AppError::not_found("That participation request no longer exists."))?;

        let stryde_id: Uuid = request.try_get("stryde_id")?;

        let row = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let request = sqlx::query(
            "SELECT status, contributor_user_id
             FROM participation_requests
             WHERE id = $1
             FOR UPDATE",
        )
        .bind(request_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::not_found("That participation request no longer exists."))?;
        let status: String = request.try_get("status")?;
        let contributor_user_id: Uuid = request.try_get("contributor_user_id")?;

        if status != "pending" && !(approved && status == "rejected") {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "That participation request has already been decided.",
            ));
        }

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::ReviewDecide,
            &resource_of(&row, actor, false),
            &context,
        )?;

        if approved {
            if !row.stryde.accepts_submissions() {
                return Err(AppError::unprocessable(
                    codes::INVALID_TRANSITION,
                    "This Stryde is not accepting participation requests.",
                ));
            }

            let filled = strydes_repo::count_filled_slots(&mut tx, stryde_id).await? as i32;
            if filled >= row.stryde.capacity {
                return Err(AppError::conflict(
                    codes::CONFLICT,
                    "Every place on this Stryde has been filled.",
                ));
            }
        }

        if approved && status == "rejected" {
            let another_active_request = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (
                    SELECT 1 FROM participation_requests
                    WHERE stryde_id = $1
                      AND contributor_user_id = $2
                      AND id <> $3
                      AND status IN ('pending', 'approved')
                )",
            )
            .bind(stryde_id)
            .bind(contributor_user_id)
            .bind(request_id)
            .fetch_one(&mut *tx)
            .await?;

            if another_active_request {
                return Err(AppError::conflict(
                    codes::CONFLICT,
                    "This contributor has a newer open request. Review that request instead.",
                ));
            }
        }

        let decided = sqlx::query(
            "UPDATE participation_requests
             SET status = $2, decision_note = $3, decided_by = $4, decided_at = now()
             WHERE id = $1
               AND (status = 'pending' OR (status = 'rejected' AND $2 = 'approved'))",
        )
        .bind(request_id)
        .bind(if approved { "approved" } else { "rejected" })
        .bind(note.as_deref())
        .bind(require_user(actor)?)
        .execute(&mut *tx)
        .await?;

        if decided.rows_affected() != 1 {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::CONFLICT,
                "That participation request has already been decided.",
            ));
        }

        // Tell the contributor the outcome, inside the same transaction as the
        // decision, so a retry cannot send a stale or duplicate email.
        self.notify_participation_decision(&mut tx, &row, contributor_user_id, approved, note)
            .await?;

        tx.commit().await?;
        Ok(())
    }

    /// Deliver work.
    ///
    /// Preconditions the API enforces before a row is written: the Stryde is
    /// open, a place remains, the contributor has a payout wallet, every account
    /// the checks need is connected with the right access, and every required
    /// condition checked against a link has evidence.
    pub async fn submit(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        request: SubmitRequest,
    ) -> AppResult<SubmissionView> {
        let user_id = require_user(actor)?;
        let summary = required_text("summary", request.summary, SUMMARY_MAX)?;
        let content = optional_text("content", request.content, CONTENT_MAX)?;
        let evidence = validate_evidence(request.evidence)?;

        let mut tx = self.db.begin().await?;

        let row = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        if row.stryde.created_by == user_id {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "You cannot submit work to your own Stryde.",
            ));
        }

        if row.stryde.application_mode == ApplicationMode::ApprovalRequired {
            let approved = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (
                    SELECT 1 FROM participation_requests
                    WHERE stryde_id = $1
                      AND contributor_user_id = $2
                      AND status = 'approved'
                )",
            )
            .bind(stryde_id)
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;

            if !approved {
                return Err(AppError::unprocessable(
                    codes::INVALID_TRANSITION,
                    "Request approval to participate before submitting work.",
                ));
            }
        }

        if row.stryde.application_mode == ApplicationMode::Invited {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "Invite-only participation is coming soon.",
            ));
        }

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;

        crate::authz::policy::authorize(
            actor,
            Action::SubmissionCreate,
            &resource_of(&row, actor, false),
            &context,
        )?;

        // A contributor is paid to the wallet on their account, so one has to
        // exist before the work is accepted. Asking here is what lets approval pay
        // without another prompt.
        if wallets_repo::payout_wallet(&mut tx, user_id)
            .await?
            .is_none()
        {
            return Err(AppError::forbidden(
                codes::WALLET_NOT_LINKED,
                "Link a wallet before submitting. That is where your reward is paid.",
            ));
        }

        if repo::find_for_contributor(&mut tx, stryde_id, user_id)
            .await?
            .is_some()
        {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "You have already submitted work for this Stryde. Each contributor can submit once.",
            ));
        }

        let filled = strydes_repo::count_filled_slots(&mut tx, stryde_id).await? as i32;

        if filled >= row.stryde.capacity {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "Every place on this Stryde has been filled.",
            ));
        }

        assert_connections_satisfy_requirements(&mut tx, stryde_id, user_id, &self.connections)
            .await?;

        assert_evidence_covers_requirements(&mut tx, stryde_id, &evidence).await?;

        let submission = repo::insert(
            &mut tx,
            ids::new_id(),
            stryde_id,
            user_id,
            &summary,
            content.as_deref(),
        )
        .await?;

        for piece in &evidence {
            repo::insert_evidence(
                &mut tx,
                ids::new_id(),
                submission.id,
                piece.requirement_id,
                piece.kind,
                piece.label.as_deref(),
                piece.uri.as_deref(),
                &piece.payload,
            )
            .await?;
        }

        let verdict = self
            .enqueue_verification(&mut tx, stryde_id, submission.id, user_id)
            .await?;

        activity::record_with_visibility(
            &mut tx,
            stryde_id,
            ActivityKind::Submitted,
            actor,
            "Submitted work".to_string(),
            serde_json::json!({ "submission_id": submission.id }),
            crate::domain::ActivityVisibility::Participants,
        )
        .await?;

        append_event(
            &mut tx,
            EventType::SubmissionCreated,
            submission.id,
            actor,
            serde_json::json!({
                "stryde_id": stryde_id,
            }),
        )
        .await?;

        let view = self
            .assemble(
                &mut tx,
                actor,
                &row,
                &context,
                vec![submission],
                Some(verdict),
            )
            .await?
            .pop()
            .ok_or_else(vanished)?;

        tx.commit().await?;

        Ok(view)
    }

    /// Mark the submission pending and schedule its checks.
    async fn enqueue_verification(
        &self,
        conn: &mut Conn,
        stryde_id: Uuid,
        submission_id: Uuid,
        contributor: Uuid,
    ) -> AppResult<crate::domain::SubmissionVerification> {
        use crate::domain::SubmissionVerification;

        let requirements = verification_repo::requirements_for(conn, stryde_id).await?;

        if requirements.is_empty() {
            verification_repo::set_submission_state(
                conn,
                submission_id,
                SubmissionVerification::ManualReview,
            )
            .await?;

            return Ok(SubmissionVerification::ManualReview);
        }

        verification_repo::set_submission_state(
            conn,
            submission_id,
            SubmissionVerification::Pending,
        )
        .await?;

        crate::platform::jobs::enqueue(
            conn,
            crate::platform::jobs::JobDraft::new(
                crate::platform::jobs::JobKind::VerificationRun,
                crate::workers::VerificationRunPayload {
                    stryde_id,
                    submission_id,
                    contributor_user_id: contributor,
                },
            )
            .idempotent(format!("verification:{submission_id}")),
        )
        .await?;

        Ok(SubmissionVerification::Pending)
    }

    /// One submission, for a caller already authorised to read it.
    pub async fn view_one(&self, actor: &Actor, submission_id: Uuid) -> AppResult<SubmissionView> {
        let mut conn = self.db.acquire().await?;

        let submission = repo::find(&mut conn, submission_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such submission."))?;

        let row = strydes_repo::find_row(&mut conn, submission.stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;
        let is_contributor = is_contributor(&mut conn, &row, actor).await?;

        crate::authz::policy::authorize(
            actor,
            Action::SubmissionRead,
            &resource_of(&row, actor, is_contributor),
            &context,
        )?;

        self.assemble(&mut conn, actor, &row, &context, vec![submission], None)
            .await?
            .pop()
            .ok_or_else(vanished)
    }

    /// Ask the worker to retry this contributor's automatic payout.
    pub async fn request_payout(
        &self,
        actor: &Actor,
        submission_id: Uuid,
    ) -> AppResult<SubmissionView> {
        let user_id = require_user(actor)?;
        let mut tx = self.db.begin().await?;

        let submission = repo::find(&mut tx, submission_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such submission."))?;

        if submission.contributor_user_id != user_id {
            return Err(AppError::not_found("No such submission."));
        }

        let row = strydes_repo::lock_for_update(&mut tx, submission.stryde_id)
            .await?
            .ok_or_else(hidden)?;

        if row.stryde.status.is_terminal() {
            return Err(AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "This Stryde is already complete or cancelled.",
            ));
        }

        if row.stryde.review_mode != ReviewMode::Automatic {
            return Err(AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "This Stryde uses manual review; the organization handles payment.",
            ));
        }

        if submission.verification_status != SubmissionVerification::RequirementsMet {
            return Err(AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "The automatic checks have not all passed yet.",
            ));
        }

        if !(submission.status.is_open() || submission.status == SubmissionStatus::Approved) {
            return Err(AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "This submission is no longer eligible for payout.",
            ));
        }

        let states = repo::payout_states(&mut tx, &[submission_id]).await?;
        if states.get(&submission_id).map(String::as_str) == Some("paid") {
            return Err(AppError::conflict(
                codes::ESCROW_STATE_CONFLICT,
                "This payout has already been confirmed.",
            ));
        }

        crate::platform::jobs::enqueue_or_requeue(
            &mut tx,
            crate::platform::jobs::JobDraft::new(
                crate::platform::jobs::JobKind::EscrowPayout,
                crate::workers::EscrowPayoutPayload { submission_id },
            )
            .idempotent(format!("escrow-payout:{submission_id}")),
        )
        .await?;

        tx.commit().await?;

        tracing::info!(%submission_id, %user_id, "contributor requested an automatic payout retry");

        self.view_one(actor, submission_id).await
    }

    /// Every submission the viewer may read.
    ///
    /// An organization reads the review queue; a contributor reads their own
    /// history. Nobody reads somebody else's delivery.
    pub async fn list(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        query: SubmissionQuery,
    ) -> AppResult<SubmissionPage> {
        let (limit, cursor) = pagination::resolve(query.limit, query.cursor.as_deref())?;

        let mut conn = self.db.acquire().await?;

        let row = strydes_repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;
        let is_contributor = is_contributor(&mut conn, &row, actor).await?;
        let resource = resource_of(&row, actor, is_contributor);

        crate::authz::policy::authorize(actor, Action::StrydeRead, &resource, &context)
            .map_err(|_| hidden())?;

        crate::authz::policy::authorize(actor, Action::SubmissionRead, &resource, &context)?;

        let mut submissions = match actor.acting_user() {
            Some(user_id) if is_contributor && !can_review(&row, actor, &context) => {
                repo::list_for_contributor(&mut conn, stryde_id, user_id).await?
            }
            _ => repo::list_for_stryde(&mut conn, stryde_id, limit, cursor).await?,
        };

        let page = Page::from_items(&submissions, limit, |item| (item.created_at, item.id));
        submissions.truncate(page.count);

        let data = self
            .assemble(&mut conn, actor, &row, &context, submissions, None)
            .await?;

        Ok(SubmissionPage { data, page })
    }

    /// The pending queue, for an organization.
    pub async fn review_queue(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        limit: i64,
    ) -> AppResult<Vec<SubmissionView>> {
        self.list(
            actor,
            stryde_id,
            SubmissionQuery {
                limit: Some(limit),
                cursor: None,
            },
        )
        .await
        .map(|page| {
            page.data
                .into_iter()
                .filter(|view| view.status.awaits_decision())
                .collect()
        })
    }

    /// Reject a submission. Rejection is final for this contributor on this Stryde.
    pub async fn reject(
        &self,
        actor: &Actor,
        submission_id: Uuid,
        comment: Option<String>,
    ) -> AppResult<SubmissionView> {
        let reviewer = require_user(actor)?;
        let comment = optional_text("comment", comment, COMMENT_MAX)?;

        if comment.is_none() {
            return Err(AppError::field(
                "comment",
                "Explain why this submission was not accepted.",
            ));
        }

        let mut tx = self.db.begin().await?;

        let submission = repo::find(&mut tx, submission_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such submission."))?;

        if !submission.status.awaits_decision() {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::CONFLICT,
                "That submission has already been decided.",
            ));
        }

        let row = strydes_repo::lock_for_update(&mut tx, submission.stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;

        crate::authz::policy::authorize(
            actor,
            Action::ReviewDecide,
            &resource_of(&row, actor, false),
            &context,
        )?;

        let decided = repo::decide_status(&mut tx, submission.id, SubmissionStatus::Rejected)
            .await?
            .ok_or_else(|| {
                AppError::conflict(codes::CONFLICT, "That submission has already been decided.")
            })?;

        repo::insert_review(
            &mut tx,
            ids::new_id(),
            submission.id,
            row.stryde.id,
            repo::Reviewer::User(reviewer),
            ReviewDecision::Rejected,
            comment.as_deref(),
        )
        .await?;

        activity::record_with_visibility(
            &mut tx,
            row.stryde.id,
            ActivityKind::Rejected,
            actor,
            "Declined a submission".to_string(),
            serde_json::json!({
                "submission_id": submission.id,
            }),
            crate::domain::ActivityVisibility::Participants,
        )
        .await?;

        append_event(
            &mut tx,
            EventType::ReviewCompleted,
            decided.id,
            actor,
            serde_json::json!({
                "stryde_id": row.stryde.id,
                "submission_id": decided.id,
                "decision": "rejected",
            }),
        )
        .await?;

        // Tell the contributor why, inside the same transaction as the decision.
        self.notify_submission_rejected(
            &mut tx,
            &row,
            &decided,
            comment.as_deref().unwrap_or_default(),
        )
        .await?;

        let view = self
            .assemble(&mut tx, actor, &row, &context, vec![decided], None)
            .await?
            .pop()
            .ok_or_else(vanished)?;

        tx.commit().await?;

        Ok(view)
    }

    /// Attach evidence, decisions and handles to a page of submissions.
    pub(crate) async fn assemble(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
        context: &AuthzContext,
        submissions: Vec<Submission>,
        verdict: Option<crate::domain::SubmissionVerification>,
    ) -> AppResult<Vec<SubmissionView>> {
        if submissions.is_empty() {
            return Ok(Vec::new());
        }

        let ids: Vec<Uuid> = submissions.iter().map(|item| item.id).collect();

        let mut evidence: HashMap<Uuid, Vec<EvidenceView>> = HashMap::new();
        for piece in repo::evidence_for(conn, &ids).await? {
            evidence
                .entry(piece.submission_id)
                .or_default()
                .push(piece.into());
        }

        let mut decisions: HashMap<Uuid, ReviewView> = HashMap::new();
        for review in repo::reviews_for(conn, &ids).await? {
            decisions.insert(review.review.submission_id, review.into());
        }

        let handles = repo::contributor_handles(conn, &ids).await?;

        let verification = verification_repo::latest_for(conn, &ids).await?;
        let mut payout_states = repo::payout_states(conn, &ids).await?;

        let may_decide = can_review(row, actor, context);

        Ok(submissions
            .into_iter()
            .map(|submission| {
                let awaiting = submission.status.awaits_decision();
                let payout_status = payout_states.remove(&submission.id).as_deref().and_then(
                    |status| match status {
                        "requested" => Some(PayoutStatus::Requested),
                        "processing" => Some(PayoutStatus::Processing),
                        "failed" => Some(PayoutStatus::Failed),
                        "paid" => Some(PayoutStatus::Paid),
                        _ => None,
                    },
                );
                let can_request_payout = actor.acting_user()
                    == Some(submission.contributor_user_id)
                    && row.stryde.review_mode == ReviewMode::Automatic
                    && !row.stryde.status.is_terminal()
                    && submission.verification_status == SubmissionVerification::RequirementsMet
                    && (submission.status.is_open()
                        || submission.status == SubmissionStatus::Approved)
                    && !matches!(
                        payout_status,
                        Some(
                            PayoutStatus::Requested | PayoutStatus::Processing | PayoutStatus::Paid
                        )
                    );

                SubmissionView {
                    id: submission.id,
                    stryde_id: submission.stryde_id,
                    contributor_user_id: submission.contributor_user_id,
                    contributor_handle: handles.get(&submission.contributor_user_id).cloned(),
                    summary: submission.summary,
                    content: submission.content,
                    status: submission.status,
                    slot_index: submission.slot_index,
                    created_at: submission.created_at,
                    evidence: evidence.remove(&submission.id).unwrap_or_default(),
                    review: decisions.remove(&submission.id),
                    verification: verification_of(
                        &verification,
                        submission.id,
                        verdict.unwrap_or(submission.verification_status),
                    ),
                    payout_status,
                    actions: SubmissionActions {
                        can_review: awaiting && may_decide,
                        can_request_payout,
                    },
                }
            })
            .collect())
    }

    /// Enqueue a participation-decision email, inside the caller's transaction.
    ///
    /// The Stryde row is already locked by every caller. Only a verified email
    /// gets a message; a missing or unverified one means no message, never an
    /// error.
    async fn notify_participation_decision(
        &self,
        conn: &mut Conn,
        row: &StrydeRow,
        contributor_user_id: Uuid,
        approved: bool,
        note: Option<String>,
    ) -> AppResult<()> {
        let Some((email, display_name)) =
            crate::modules::users::repo::verified_email_of(conn, contributor_user_id).await?
        else {
            return Ok(());
        };

        let message = if approved {
            crate::platform::email::templates::participation_accepted(
                &email,
                &display_name,
                &row.stryde.title,
                &row.stryde.path,
                &self.web_url,
            )
        } else {
            crate::platform::email::templates::participation_rejected(
                &email,
                &display_name,
                &row.stryde.title,
                note.as_deref(),
            )
        };

        crate::workers::enqueue_email(conn, &message)
            .await
            .map_err(AppError::from)?;

        Ok(())
    }

    /// Enqueue a submission-decision email, inside the caller's transaction.
    ///
    /// Only rejection is announced here: an approval is announced by the payout
    /// email, which is sent when the money actually moves.
    async fn notify_submission_rejected(
        &self,
        conn: &mut Conn,
        row: &StrydeRow,
        submission: &Submission,
        comment: &str,
    ) -> AppResult<()> {
        let Some((email, display_name)) =
            crate::modules::users::repo::verified_email_of(conn, submission.contributor_user_id)
                .await?
        else {
            return Ok(());
        };

        let message = crate::platform::email::templates::submission_rejected(
            &email,
            &display_name,
            &row.stryde.title,
            &row.stryde.path,
            comment,
            &self.web_url,
        );

        crate::workers::enqueue_email(conn, &message)
            .await
            .map_err(AppError::from)?;

        Ok(())
    }
}

/// Whether the actor may decide work on this Stryde.
pub(crate) fn can_review(row: &StrydeRow, actor: &Actor, context: &AuthzContext) -> bool {
    crate::authz::policy::authorize(
        actor,
        Action::ReviewDecide,
        &resource_of(row, actor, false),
        context,
    )
    .is_ok()
}

async fn is_contributor(conn: &mut Conn, row: &StrydeRow, actor: &Actor) -> AppResult<bool> {
    match actor.acting_user() {
        Some(user_id) => Ok(strydes_repo::has_any_submission(conn, row.stryde.id, user_id).await?),
        None => Ok(false),
    }
}

/// Every required condition that needs a connected account must have one.
///
/// This is a hard prerequisite rather than advice: an automatic check cannot
/// pass without the credential it reads, so accepting the work would mean telling
/// a contributor their delivery was received and then failing it for a reason
/// they were never given a chance to fix.
///
/// A provider the deployment cannot connect is skipped. That is a deployment
/// gap, not something the contributor can resolve, and the engine already routes
/// an unresolvable check to a person.
async fn assert_connections_satisfy_requirements(
    conn: &mut Conn,
    stryde_id: Uuid,
    contributor: Uuid,
    config: &crate::config::ConnectionsConfig,
) -> AppResult<()> {
    use crate::domain::ConnectionProvider;

    let requirements = strydes_repo::list_requirements(conn, stryde_id).await?;

    // One row per provider, carrying every scope the Stryde's checks need. A
    // Stryde with two GitHub checks asks for GitHub once.
    let mut needed: HashMap<ConnectionProvider, Vec<&'static str>> = HashMap::new();

    for requirement in requirements.iter().filter(|item| item.is_required) {
        let Some(provider) = crate::modules::verification::params::requires_connection(
            requirement.provider,
            &requirement.method,
        ) else {
            continue;
        };

        if !config.for_provider(provider).is_configured() {
            continue;
        }

        let scopes = crate::modules::verification::params::required_scopes(
            requirement.provider,
            &requirement.method,
        );

        let entry = needed.entry(provider).or_default();
        for scope in scopes {
            if !entry.contains(scope) {
                entry.push(scope);
            }
        }
    }

    for (provider, scopes) in needed {
        let name = provider.display_name();

        let Some(connection) =
            crate::modules::connections::repo::find_for_user(conn, contributor, provider).await?
        else {
            return Err(AppError::unprocessable(
                codes::CONNECTION_REQUIRED,
                format!("Connect {name} before submitting. This Stryde checks work on {name}."),
            ));
        };

        if !connection.status.is_usable() {
            return Err(AppError::unprocessable(
                codes::CONNECTION_REQUIRED,
                format!(
                    "Reconnect {name} before submitting. Your {name} connection is no longer working."
                ),
            ));
        }

        let missing: Vec<String> = scopes
            .iter()
            .filter(|scope| !connection.scopes.iter().any(|have| have == *scope))
            .map(|scope| {
                crate::modules::connections::oauth::describe_scope(provider, scope).to_string()
            })
            .collect();

        if !missing.is_empty() {
            return Err(AppError::unprocessable(
                codes::CONNECTION_REQUIRED,
                format!(
                    "Reconnect {name} and allow {}. This Stryde's check needs it.",
                    join_access(&missing)
                ),
            ));
        }
    }

    Ok(())
}

/// "a, b and c" — for a sentence rather than a list.
fn join_access(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        _ => {
            let (last, rest) = items.split_last().expect("more than one item");
            format!("{} and {last}", rest.join(", "))
        }
    }
}

/// The reason every remaining submission gets when a Stryde completes.
///
/// It acknowledges the work before it explains the outcome, and it deliberately
/// does not use the word "rejected": the contributor did nothing wrong, the
/// places simply ran out.
pub const COMPLETION_CLOSURE: &str = "This Stryde is complete and every place has been filled, so we weren't able to select your submission. Thank you for the work you put in.";

/// Close the submissions a completed Stryde can no longer decide.
///
/// Called inside the transaction that completes the Stryde, after the transition
/// succeeds, so no submission is left waiting on a decision nobody can make.
/// Idempotent: a second call finds nothing pending and does nothing.
///
/// `row` is the completed Stryde and `web_url` is the web origin used to build
/// the notification links. Each closed contributor with a verified email is
/// told, inside the same transaction.
pub async fn close_pending_for_completion(
    conn: &mut Conn,
    row: &StrydeRow,
    web_url: &str,
) -> AppResult<usize> {
    let stryde_id = row.stryde.id;
    let pending = repo::list_pending_for_completion(conn, stryde_id).await?;

    let mut closed = 0;

    for submission in pending {
        let Some(decided) =
            repo::decide_status(conn, submission.id, SubmissionStatus::Rejected).await?
        else {
            // Decided by somebody else in the meantime. Their decision stands.
            continue;
        };

        repo::insert_review(
            conn,
            ids::new_id(),
            submission.id,
            stryde_id,
            repo::Reviewer::Bot,
            ReviewDecision::Rejected,
            Some(COMPLETION_CLOSURE),
        )
        .await?;

        if let Some((email, display_name)) =
            crate::modules::users::repo::verified_email_of(conn, decided.contributor_user_id)
                .await?
        {
            let message = crate::platform::email::templates::submission_closed_on_completion(
                &email,
                &display_name,
                &row.stryde.title,
                &row.stryde.path,
                web_url,
            );

            crate::workers::enqueue_email(conn, &message)
                .await
                .map_err(AppError::from)?;
        }

        activity::record_with_visibility(
            conn,
            stryde_id,
            ActivityKind::Rejected,
            &Actor::System,
            "Closed a submission when the Stryde completed".to_string(),
            serde_json::json!({ "submission_id": submission.id }),
            crate::domain::ActivityVisibility::Participants,
        )
        .await?;

        append_event(
            conn,
            EventType::ReviewCompleted,
            decided.id,
            &Actor::System,
            serde_json::json!({
                "stryde_id": stryde_id,
                "submission_id": decided.id,
                "decision": "rejected",
                "reason": "stryde_completed",
            }),
        )
        .await?;

        closed += 1;
    }

    Ok(closed)
}

/// Every required condition that is checked against a link must have evidence.
///
/// Conditions a person decides need only the submission itself, and provider
/// checks that read connected-account activity ask for no link, so neither may
/// block a delivery here.
async fn assert_evidence_covers_requirements(
    conn: &mut Conn,
    stryde_id: Uuid,
    evidence: &[ValidatedEvidence],
) -> AppResult<()> {
    let requirements = strydes_repo::list_requirements(conn, stryde_id).await?;

    let offered: std::collections::HashSet<Uuid> = evidence
        .iter()
        .filter_map(|piece| piece.requirement_id)
        .collect();

    let missing: Vec<&crate::modules::strydes::repo::Requirement> = requirements
        .iter()
        .filter(|requirement| {
            requirement.is_required
                && crate::modules::verification::requires_evidence(
                    requirement.provider,
                    &requirement.method,
                )
                && !offered.contains(&requirement.id)
        })
        .collect();

    if !missing.is_empty() {
        let names = missing
            .iter()
            .map(|requirement| {
                crate::modules::verification::params::summarise(
                    requirement.provider,
                    &requirement.method,
                    &requirement.params,
                )
            })
            .collect::<Vec<_>>()
            .join(" ");

        return Err(AppError::field(
            "evidence",
            format!("Attach evidence for: {names}"),
        ));
    }

    for requirement in requirements.iter().filter(|requirement| {
        requirement.is_required
            && requirement.provider == crate::domain::VerificationProvider::Github
            && crate::modules::verification::requires_evidence(
                requirement.provider,
                &requirement.method,
            )
    }) {
        let piece = evidence
            .iter()
            .find(|piece| piece.requirement_id == Some(requirement.id));
        let target = piece.and_then(|piece| {
            piece
                .uri
                .as_deref()
                .and_then(crate::modules::verification::github::read_reference)
                .or_else(|| {
                    piece
                        .payload
                        .get("url")
                        .and_then(serde_json::Value::as_str)
                        .and_then(crate::modules::verification::github::read_reference)
                })
        });

        let expected_repository = requirement
            .params
            .get("repository")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let artifact = if requirement.method.starts_with("issue_") {
            "issue"
        } else {
            "pull request"
        };
        let link_pattern = if artifact == "issue" {
            "issues/123"
        } else {
            "pull/123"
        };
        let example = format!("https://github.com/{expected_repository}/{link_pattern}");

        let Some(target) = target else {
            return Err(AppError::field(
                "evidence",
                format!("Add the full GitHub {artifact} URL, for example {example}."),
            ));
        };

        let actual_repository = format!("{}/{}", target.owner, target.repository);
        let expected_kind = if artifact == "issue" {
            crate::modules::verification::github::ReferenceKind::Issue
        } else {
            crate::modules::verification::github::ReferenceKind::PullRequest
        };

        if target.kind != expected_kind {
            return Err(AppError::field(
                "evidence",
                format!("Add a full {artifact} URL, for example {example}."),
            ));
        }

        if !actual_repository.eq_ignore_ascii_case(expected_repository) {
            return Err(AppError::field(
                "evidence",
                format!("Link a {artifact} in {expected_repository}, for example {example}."),
            ));
        }
    }

    Ok(())
}

/// The verification report for one submission.
fn verification_of(
    runs: &HashMap<Uuid, Vec<crate::modules::verification::repo::Run>>,
    submission_id: Uuid,
    stored: crate::domain::SubmissionVerification,
) -> Option<crate::modules::submissions::VerificationReport> {
    use crate::domain::SubmissionVerification;

    if stored == SubmissionVerification::NotRun {
        return None;
    }

    Some(match runs.get(&submission_id) {
        Some(runs) => crate::modules::submissions::VerificationReport::from(runs.as_slice()),
        None => crate::modules::submissions::VerificationReport::pending(stored),
    })
}

// ─── Requests ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Deserialize, utoipa::ToSchema)]
pub struct SubmitRequest {
    /// What was done, in the contributor's words.
    pub summary: String,
    /// Anything longer, such as notes a reviewer needs to follow the work.
    pub content: Option<String>,
    #[serde(default)]
    pub evidence: Vec<EvidenceInput>,
}

/// One piece of supporting material.
#[derive(Debug, Clone, serde::Deserialize, utoipa::ToSchema)]
pub struct EvidenceInput {
    /// The requirement this is offered against, when it is offered against one.
    pub requirement_id: Option<Uuid>,
    pub kind: EvidenceKind,
    pub label: Option<String>,
    pub uri: Option<String>,
    #[serde(default = "empty_object")]
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, serde::Deserialize, utoipa::IntoParams)]
pub struct SubmissionQuery {
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize, utoipa::ToSchema)]
pub struct ReviewRequest {
    pub decision: ReviewDecision,
    /// Required for a rejection and shown to the contributor as its reason.
    pub comment: Option<String>,
}

fn empty_object() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

// ─── Validation ───────────────────────────────────────────────────────────────

struct ValidatedEvidence {
    requirement_id: Option<Uuid>,
    kind: EvidenceKind,
    label: Option<String>,
    uri: Option<String>,
    payload: serde_json::Value,
}

fn required_text(field: &'static str, value: String, max: usize) -> AppResult<String> {
    let trimmed = value.trim().to_string();

    if trimmed.is_empty() {
        return Err(AppError::field(field, "This is required."));
    }

    if trimmed.chars().count() > max {
        return Err(AppError::field(
            field,
            format!("Keep it under {max} characters."),
        ));
    }

    Ok(trimmed)
}

fn optional_text(
    field: &'static str,
    value: Option<String>,
    max: usize,
) -> AppResult<Option<String>> {
    let Some(raw) = value else {
        return Ok(None);
    };

    let trimmed = raw.trim();

    if trimmed.is_empty() {
        return Ok(None);
    }

    if trimmed.chars().count() > max {
        return Err(AppError::field(
            field,
            format!("Keep it under {max} characters."),
        ));
    }

    Ok(Some(trimmed.to_string()))
}

fn validate_evidence(input: Vec<EvidenceInput>) -> AppResult<Vec<ValidatedEvidence>> {
    if input.len() > EVIDENCE_MAX {
        return Err(AppError::field(
            "evidence",
            format!("Attach at most {EVIDENCE_MAX} pieces of evidence."),
        ));
    }

    input
        .into_iter()
        .enumerate()
        .map(|(index, piece)| {
            let number = index + 1;

            let label = optional_text("evidence", piece.label, LABEL_MAX)?;
            let uri = optional_text("evidence", piece.uri, URI_MAX)?;

            let substantive = uri.is_some()
                || piece.kind == EvidenceKind::Text
                || piece.payload != empty_object();

            if !substantive {
                return Err(AppError::field(
                    "evidence",
                    format!("Evidence {number} needs a link or a description."),
                ));
            }

            Ok(ValidatedEvidence {
                requirement_id: piece.requirement_id,
                kind: piece.kind,
                label,
                uri,
                payload: piece.payload,
            })
        })
        .collect()
}

// ─── Shared ───────────────────────────────────────────────────────────────────

fn require_user(actor: &Actor) -> AppResult<Uuid> {
    actor
        .acting_user()
        .ok_or_else(|| AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to do that."))
}

fn hidden() -> AppError {
    AppError::not_found("No such Stryde.")
}

fn vanished() -> AppError {
    AppError::internal(anyhow::anyhow!("a submission vanished mid-request"))
}

async fn append_event(
    conn: &mut Conn,
    event_type: EventType,
    aggregate_id: Uuid,
    actor: &Actor,
    payload: serde_json::Value,
) -> AppResult<()> {
    crate::platform::events::append(
        conn,
        DomainEventDraft::new(
            event_type,
            AggregateType::Stryde,
            aggregate_id,
            activity::actor_ref(actor),
            payload,
        ),
    )
    .await?;

    Ok(())
}
