//! Submission and review use cases.
//!
//! Two use cases, and both change the Stryde's status as well as writing their
//! own row. Neither does so by hand: a submission inserts its revision and then
//! pulls the lifecycle trigger the Stryde is in a position to accept, and a
//! review records its decision and then does the same. What a trigger *means*
//! stays in one table.

use std::collections::HashMap;
use std::sync::Arc;

use uuid::Uuid;

use crate::authz::{Action, Actor, AuthzContext};
use crate::domain::{EvidenceKind, ReviewDecision, StrydeStatus};
use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::assignments;
use crate::modules::organizations;
use crate::modules::strydes::domain::{self as lifecycle, TransitionFacts, Trigger};
use crate::modules::strydes::repo::{self as strydes_repo, StrydeRow};
use crate::modules::strydes::service::{StrydeService, resource_of};
use crate::modules::submissions::repo::{self, Submission};
use crate::modules::submissions::{
    EvidenceView, ReviewView, SubmissionActions, SubmissionPage, SubmissionView,
};
use crate::modules::verification::repo as verification_repo;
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
/// Enough to evidence every requirement on a Stryde with room to spare, and few
/// enough that a submission stays reviewable.
const EVIDENCE_MAX: usize = 20;

#[derive(Clone)]
pub struct SubmissionService {
    db: Db,
    /// The transition path lives with the Stryde, because the status does. This
    /// service drives it rather than reimplementing it, so the two cannot drift
    /// into disagreeing about what submitting means.
    strydes: StrydeService,
}

impl SubmissionService {
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self {
            strydes: StrydeService::new(db.clone(), clock),
            db,
        }
    }

    /// Deliver work, as a new revision.
    ///
    /// The same call serves a first submission and a resubmission: which one it
    /// is follows from where the Stryde stands, not from what the client asked
    /// for. A contributor who has been asked for changes is resubmitting whether
    /// they think of it that way or not, and a client should not be able to
    /// disagree with the Stryde about which is happening.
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
        let is_assignee = assignments::repo::has_active(&mut tx, stryde_id, user_id).await?;

        crate::authz::policy::authorize(
            actor,
            Action::SubmissionCreate,
            &resource_of(&row, actor, is_assignee),
            &context,
        )?;

        // Read under the lock, so the assignment cannot be closed between the
        // authorization above and the write below.
        let assignment = assignments::repo::list_active(&mut tx, stryde_id)
            .await?
            .into_iter()
            .find(|assignment| assignment.assignee_user_id == user_id)
            .ok_or_else(not_the_contributor)?;

        // One open revision at a time. Two would both be "the current one", and
        // a reviewer could approve the revision the contributor replaced.
        if repo::find_pending(&mut tx, assignment.id).await?.is_some() {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::CONFLICT,
                "Your last revision is still waiting on a decision.",
            ));
        }

        let trigger = if row.stryde.status == StrydeStatus::ChangesRequested {
            Trigger::Resubmit
        } else {
            Trigger::Submit
        };

        let revision = repo::next_revision(&mut tx, assignment.id).await?;

        let submission = repo::insert(
            &mut tx,
            ids::new_id(),
            stryde_id,
            assignment.id,
            user_id,
            revision,
            &summary,
            content.as_deref(),
        )
        .await?;

        for piece in evidence {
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

        // The revision now exists, so the status has to follow it. This is also
        // what makes the "nothing to review yet" guard on `submit` pass: a line
        // earlier that guard would have refused the transition.
        self.strydes
            .apply_trigger_within(&mut tx, actor, stryde_id, trigger, None, None, None)
            .await?;

        // Verification is queued rather than run here. A Stryde's conditions are
        // outbound calls to GitHub and X, and doing them inside this transaction
        // would hold the Stryde's row lock across a sequence of network requests
        // that may each take seconds. The submission is marked `pending` now so
        // the interface can say so truthfully, and the job settles it.
        //
        // The idempotency key is the submission, so a retried request cannot queue
        // the same check twice.
        let verdict = self
            .enqueue_verification(&mut tx, stryde_id, submission.id, user_id)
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

        // The revision read above carries the verdict it had when it was written,
        // which was `not_run`. The verdict this request decided is the one to
        // report, so it is passed in rather than re-read: a second query would
        // only be able to confirm what is already known.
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
    ///
    /// The submission is written as `pending` in the same transaction that queued
    /// the job, so there is no window in which a submission exists with no verdict
    /// and nothing scheduled to produce one.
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
            // Nothing to check. Not a failure and not a pass: a Stryde with no
            // conditions is one a person decides entirely.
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

    /// One revision, for a caller that has already authorised the read.
    ///
    /// Used by the re-verification endpoint, which returns the whole revision
    /// rather than only the results so the client renders one consistent document
    /// instead of merging a partial answer into state it already had.
    pub async fn view_one(&self, actor: &Actor, submission_id: Uuid) -> AppResult<SubmissionView> {
        let mut conn = self.db.acquire().await?;

        let submission = repo::find(&mut conn, submission_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such submission."))?;

        let row = strydes_repo::find_row(&mut conn, submission.stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;
        let is_assignee = is_assignee(&mut conn, &row, actor).await?;

        crate::authz::policy::authorize(
            actor,
            Action::SubmissionRead,
            &resource_of(&row, actor, is_assignee),
            &context,
        )?;

        self.assemble(&mut conn, actor, &row, &context, vec![submission], None)
            .await?
            .pop()
            .ok_or_else(vanished)
    }

    /// Every revision delivered against a Stryde, newest first.
    ///
    /// The whole history rather than the current revision, because a request for
    /// changes is only actionable next to the revision it was made against.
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
        let is_assignee = is_assignee(&mut conn, &row, actor).await?;
        let resource = resource_of(&row, actor, is_assignee);

        // Two questions, answered in order, because they have different answers.
        //
        // `StrydeRead` first, so a draft or a private Stryde is reported as
        // missing rather than as forbidden: whether it exists is not something a
        // stranger is owed. Then `SubmissionRead`, whose refusal is passed
        // through unchanged — once somebody can see the Stryde, hiding it would
        // be a lie, and `401` or `403` is the honest answer for work that is not
        // theirs to read.
        crate::authz::policy::authorize(actor, Action::StrydeRead, &resource, &context)
            .map_err(|_| hidden())?;

        crate::authz::policy::authorize(actor, Action::SubmissionRead, &resource, &context)?;

        let mut submissions = repo::list_for_stryde(&mut conn, stryde_id, limit, cursor).await?;
        let page = Page::from_items(&submissions, limit, |item| (item.created_at, item.id));

        // The repository fetched one row more than the page, so the extra row
        // yields `has_more` without a second count. It is not part of the page.
        submissions.truncate(page.count);

        let data = self
            .assemble(&mut conn, actor, &row, &context, submissions, None)
            .await?;

        Ok(SubmissionPage { data, page })
    }

    /// Decide a revision.
    ///
    /// Approval is not payment. It records that the work is accepted, which is
    /// what moves the Stryde to `approved`; settling the reward and reaching
    /// `completed` is a later phase, and that difference is visible in the
    /// status the caller gets back.
    pub async fn review(
        &self,
        actor: &Actor,
        submission_id: Uuid,
        request: ReviewRequest,
    ) -> AppResult<SubmissionView> {
        let reviewer = require_user(actor)?;
        let comment = optional_text("comment", request.comment, COMMENT_MAX)?;

        if request.decision.requires_comment() && comment.is_none() {
            return Err(AppError::field(
                "comment",
                "Say what has to change, so it can be acted on.",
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
                "That revision has already been decided.",
            ));
        }

        // The Stryde is locked before the decision is recorded, so a reviewer's
        // read of the work and the status it moves to cannot be interleaved with
        // a resubmission by the contributor.
        let row = strydes_repo::lock_for_update(&mut tx, submission.stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;
        let is_assignee = assignments::repo::has_active(&mut tx, row.stryde.id, reviewer).await?;

        crate::authz::policy::authorize(
            actor,
            Action::ReviewDecide,
            &resource_of(&row, actor, is_assignee),
            &context,
        )?;

        // The guard is the predicate inside the update: two reviewers deciding
        // at once both read `submitted`, but only one update matches, so a
        // revision cannot be approved and rejected in the same breath.
        let decided = repo::decide_status(
            &mut tx,
            submission.id,
            request.decision.resulting_submission_status(),
        )
        .await?
        .ok_or_else(|| {
            AppError::conflict(codes::CONFLICT, "That revision has already been decided.")
        })?;

        let review = repo::insert_review(
            &mut tx,
            ids::new_id(),
            submission.id,
            row.stryde.id,
            reviewer,
            request.decision,
            comment.as_deref(),
        )
        .await?;

        self.begin_validation(&mut tx, &row).await?;

        // The comment is passed as the transition's note, which puts it on the
        // timeline beside the status change it explains. Entries for
        // `changes_requested`, `rejected` and `approved` default to participants
        // only, so recording feedback does not publish it.
        self.strydes
            .apply_trigger_within(
                &mut tx,
                actor,
                row.stryde.id,
                trigger_for(request.decision),
                None,
                comment,
                None,
            )
            .await?;

        append_event(
            &mut tx,
            EventType::ReviewCompleted,
            review.id,
            actor,
            serde_json::json!({
                "stryde_id": row.stryde.id,
                "submission_id": decided.id,
                "revision": decided.revision,
                "decision": request.decision.as_str(),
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

    /// Move `submitted` to `validating`.
    ///
    /// A consequence of delivery rather than a decision anybody makes, which is
    /// exactly why `Trigger::BeginValidation` carries no action and cannot be
    /// asked for through the transitions endpoint.
    ///
    /// In Phase 2 the validation step is a person reading the work, so it begins
    /// and ends inside the review transaction: the Stryde sits in `submitted`
    /// while it waits, which is what the contributor should see, and `validating`
    /// is occupied only for the instant the decision takes. A verification
    /// provider added later moves this call to wherever it starts its check,
    /// without anything else about submissions changing.
    async fn begin_validation(&self, conn: &mut Conn, row: &StrydeRow) -> AppResult<()> {
        if row.stryde.status != StrydeStatus::Submitted {
            return Ok(());
        }

        let facts = TransitionFacts::new(row.stryde.has_reward(), row.stryde.application_mode);

        let applied = lifecycle::apply(row.stryde.status, Trigger::BeginValidation, &facts)
            .map_err(|error| error.into_app_error(row.stryde.id))?;

        strydes_repo::apply_transition(
            conn,
            row.stryde.id,
            row.stryde.version,
            applied.to,
            Trigger::BeginValidation.records_timestamp(),
        )
        .await?
        .ok_or_else(version_conflict)?;

        Ok(())
    }

    /// Attach evidence, decisions and names to a page of revisions.
    ///
    /// A fixed number of queries for the whole page rather than four per
    /// revision: a history is exactly where a per-row query becomes an N+1.
    async fn assemble(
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

        // The latest attempt per condition, so a reviewer reads the current answer
        // rather than every retry. The full history stays in the table.
        let verification = verification_repo::latest_for(conn, &ids).await?;

        // Asked once, because the answer is about this Stryde and this viewer,
        // not about the revision. A contributor holding the work is refused by
        // the policy rather than by a condition here, so "who reviews" has one
        // definition.
        let may_decide = crate::authz::policy::authorize(
            actor,
            Action::ReviewDecide,
            &resource_of(row, actor, is_assignee(conn, row, actor).await?),
            context,
        )
        .is_ok();

        Ok(submissions
            .into_iter()
            .map(|submission| {
                let awaiting = submission.status.awaits_decision();

                SubmissionView {
                    id: submission.id,
                    stryde_id: submission.stryde_id,
                    revision: submission.revision,
                    submitted_by: submission.submitted_by,
                    submitted_by_handle: handles.get(&submission.submitted_by).cloned(),
                    summary: submission.summary,
                    content: submission.content,
                    status: submission.status,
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

/// The verification report for one revision.
///
/// Returned beside the revision rather than behind its own endpoint, because the
/// question "did it pass" is asked at the same moment as "what was submitted",
/// and two requests would let the interface render one without the other.
fn verification_of(
    runs: &HashMap<Uuid, Vec<crate::modules::verification::repo::Run>>,
    submission_id: Uuid,
    stored: crate::domain::SubmissionVerification,
) -> Option<crate::modules::submissions::VerificationReport> {
    use crate::domain::SubmissionVerification;

    // `not_run` is the only state with nothing to report: the Stryde has no
    // conditions, so nothing will ever run.
    //
    // Every other state gets a report, even before any run exists. A submission
    // whose checks were just queued has a verdict of `pending` and no results yet,
    // and answering with nothing would tell the contributor their work is being
    // checked by staying silent about it.
    if stored == SubmissionVerification::NotRun {
        return None;
    }

    Some(match runs.get(&submission_id) {
        Some(runs) => crate::modules::submissions::VerificationReport::from(runs.as_slice()),
        None => crate::modules::submissions::VerificationReport::pending(stored),
    })
}

/// Whether the actor holds this work.
async fn is_assignee(conn: &mut Conn, row: &StrydeRow, actor: &Actor) -> AppResult<bool> {
    match actor.acting_user() {
        Some(user_id) => Ok(assignments::repo::has_active(conn, row.stryde.id, user_id).await?),
        None => Ok(false),
    }
}

fn trigger_for(decision: ReviewDecision) -> Trigger {
    match decision {
        ReviewDecision::Approved => Trigger::Approve,
        ReviewDecision::Rejected => Trigger::Reject,
        ReviewDecision::ChangesRequested => Trigger::RequestChanges,
    }
}

// ─── Requests ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Deserialize, utoipa::ToSchema)]
pub struct SubmitRequest {
    /// What was done, in the contributor's words.
    pub summary: String,
    /// Anything longer, such as the notes a reviewer needs to follow the work.
    pub content: Option<String>,
    #[serde(default)]
    pub evidence: Vec<EvidenceInput>,
}

/// One piece of supporting material.
///
/// `kind` says what shape the artefact is and `payload` carries whatever a
/// verifier will need. Nothing here names a provider: a GitHub pull request is a
/// `url` with a payload, not a special case in the submission model.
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
    /// Required for anything other than approval, so a refusal is actionable.
    pub comment: Option<String>,
}

/// `serde_json::Value`'s default is `Null`, which is a different thing from
/// `{}` and does not satisfy the evidence constraint's intent.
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
            // One-based, because it is the number somebody counting their own
            // evidence has just used.
            let number = index + 1;

            let label = optional_text("evidence", piece.label, LABEL_MAX)?;
            let uri = optional_text("evidence", piece.uri, URI_MAX)?;

            // Evidence has to point somewhere or say something. Mirrors
            // `submission_evidence_substantive`, so the refusal is a field error
            // naming the piece rather than a database error naming a constraint.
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

fn not_the_contributor() -> AppError {
    AppError::forbidden(
        codes::FORBIDDEN,
        "Only the contributor assigned to this Stryde can do that.",
    )
}

fn hidden() -> AppError {
    AppError::not_found("No such Stryde.")
}

fn vanished() -> AppError {
    AppError::internal(anyhow::anyhow!(
        "a submission disappeared partway through the request that read it"
    ))
}

fn version_conflict() -> AppError {
    AppError::conflict(
        codes::VERSION_CONFLICT,
        "This Stryde changed while you were looking at it. Reload and try again.",
    )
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
