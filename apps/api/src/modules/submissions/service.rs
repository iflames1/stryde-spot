//! Submission use cases.
//!
//! A contributor delivers work against a funded Stryde. Any number of people may
//! do so until every place is filled: the work is not assigned in advance, and a
//! submission is what claims a place. Approval is money — the escrow module owns
//! that half — so this module records what was delivered and who rejected it.

use std::collections::HashMap;
use std::sync::Arc;

use uuid::Uuid;

use crate::authz::{Action, Actor, AuthzContext};
use crate::domain::{ActivityKind, EvidenceKind, ReviewDecision, SubmissionStatus};
use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::organizations;
use crate::modules::strydes::repo::{self as strydes_repo, StrydeRow};
use crate::modules::strydes::service::resource_of;
use crate::modules::submissions::repo::{self, Submission};
use crate::modules::submissions::{
    EvidenceView, ReviewView, SubmissionActions, SubmissionPage, SubmissionView,
};
use crate::modules::verification::repo as verification_repo;
use crate::modules::wallets::repo as wallets_repo;
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::events::{AggregateType, DomainEventDraft, EventType};
use crate::platform::ids;
use crate::platform::pagination::{self, Page};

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

#[derive(Clone)]
pub struct SubmissionService {
    db: Db,
}

impl SubmissionService {
    pub fn new(db: Db, _clock: Arc<dyn Clock>) -> Self {
        Self { db }
    }

    /// Deliver work.
    ///
    /// Preconditions the API enforces before a row is written: the Stryde is
    /// open, a place remains, the contributor has a payout wallet, and every
    /// required condition checked against a link has evidence.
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

        if repo::find_live(&mut tx, stryde_id, user_id)
            .await?
            .is_some()
        {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "Your last submission is still waiting on a decision.",
            ));
        }

        let filled = strydes_repo::count_filled_slots(&mut tx, stryde_id).await? as i32;

        if filled >= row.stryde.capacity {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "Every place on this Stryde has been filled.",
            ));
        }

        assert_evidence_covers_requirements(&mut tx, stryde_id, &evidence).await?;

        let revision = repo::next_revision(&mut tx, stryde_id, user_id).await?;

        let submission = repo::insert(
            &mut tx,
            ids::new_id(),
            stryde_id,
            user_id,
            revision,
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
            format!("Submitted revision {revision}"),
            serde_json::json!({ "submission_id": submission.id, "revision": revision }),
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
                "revision": revision,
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

    /// Mark the revision pending and schedule its checks.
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

    /// Reject a submission. The contributor may try again while places remain.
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
                "Say why it was not accepted, so the next attempt can be right.",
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
            reviewer,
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
                "revision": submission.revision,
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

        let may_decide = can_review(row, actor, context);

        Ok(submissions
            .into_iter()
            .map(|submission| {
                let awaiting = submission.status.awaits_decision();

                SubmissionView {
                    id: submission.id,
                    stryde_id: submission.stryde_id,
                    revision: submission.revision,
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
                    actions: SubmissionActions {
                        can_review: awaiting && may_decide,
                    },
                }
            })
            .collect())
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
    /// Required for a rejection, so the next attempt can be right.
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
