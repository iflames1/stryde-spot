//! Application use cases.

use std::sync::Arc;

use uuid::Uuid;

use crate::authz::{Action, Actor, Resource, StrydeView};
use crate::domain::ActivityKind;
use crate::domain::{ApplicationStatus, StrydeStatus};
use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::applications::repo::Application;
use crate::modules::applications::{AppliedWith, repo};
use crate::modules::organizations;
use crate::modules::strydes::domain::Trigger;
use crate::modules::strydes::repo::{self as strydes_repo, StrydeRow};
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::events::{AggregateType, DomainEventDraft, EventType};
use crate::platform::ids;
use crate::platform::pagination::Cursor;

/// The maximum length of an application message.
const MESSAGE_MAX: usize = 2000;

#[derive(Clone)]
pub struct ApplicationService {
    db: Db,
    clock: Arc<dyn Clock>,
}

impl ApplicationService {
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Apply for work.
    pub async fn apply(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        message: Option<String>,
    ) -> AppResult<Application> {
        let user_id = require_user(actor)?;

        let message = match message {
            Some(raw) => {
                let trimmed = raw.trim().to_string();
                if trimmed.is_empty() {
                    None
                } else if trimmed.chars().count() > MESSAGE_MAX {
                    return Err(AppError::field(
                        "message",
                        format!("Keep it under {MESSAGE_MAX} characters."),
                    ));
                } else {
                    Some(trimmed)
                }
            }
            None => None,
        };

        let mut tx = self.db.begin().await?;

        // The lock is what makes the "one live application" rule hold under
        // concurrency: two requests from the same person serialize here, and the
        // second sees the first's row.
        let row = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;

        crate::authz::policy::authorize(actor, Action::StrydeApply, &resource_of(&row), &context)?;

        // Somebody cannot apply for their own work: they already own it.
        if row.stryde.created_by == user_id {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::CONFLICT,
                "This is your own Stryde.",
            ));
        }

        if repo::has_live_application(&mut tx, stryde_id, user_id).await? {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::CONFLICT,
                "You already have an application open on this Stryde.",
            ));
        }

        let application = repo::insert(
            &mut tx,
            ids::new_id(),
            stryde_id,
            user_id,
            message.as_deref(),
        )
        .await?;

        activity::record_with_visibility(
            &mut tx,
            stryde_id,
            ActivityKind::Applied,
            actor,
            "Applied for this work".to_string(),
            serde_json::json!({ "application_id": application.id }),
            crate::domain::ActivityVisibility::Participants,
        )
        .await?;

        append_event(
            &mut tx,
            EventType::ApplicationCreated,
            application.id,
            actor,
            serde_json::json!({ "stryde_id": stryde_id, "application_id": application.id }),
        )
        .await?;

        tx.commit().await?;

        Ok(application)
    }

    /// Claim work directly.
    ///
    /// A claim is not an application that was auto-accepted: it takes the work
    /// on immediately, through the same transition the review path uses, so the
    /// status and the assignment are written together.
    pub async fn claim(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        version: i32,
        message: Option<String>,
    ) -> AppResult<Uuid> {
        let user_id = require_user(actor)?;

        // Refuse before taking any lock, so a Stryde that is not self-service
        // never reaches the transition path at all and the message names the
        // reason rather than a guard.
        {
            let mut conn = self.db.acquire().await?;
            let row = strydes_repo::lock_for_update(&mut conn, stryde_id)
                .await?
                .ok_or_else(hidden)?;

            if row.stryde.created_by == user_id {
                return Err(AppError::conflict(
                    codes::CONFLICT,
                    "This is your own Stryde.",
                ));
            }

            if row.stryde.application_mode != crate::domain::ApplicationMode::Open {
                return Err(AppError::unprocessable(
                    codes::INVALID_TRANSITION,
                    "This Stryde takes applications rather than direct claims. Apply instead.",
                ));
            }
        }

        let mut tx = self.db.begin().await?;

        let row = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;

        crate::authz::policy::authorize(actor, Action::StrydeClaim, &resource_of(&row), &context)?;

        if user_id != row.stryde.created_by {
            let remaining =
                crate::modules::assignments::repo::remaining_capacity(&mut tx, &row.stryde).await?;
            if remaining <= 0 {
                tx.rollback().await?;
                return Err(AppError::conflict(
                    codes::CONFLICT,
                    "Every place on this Stryde has been taken.",
                ));
            }
        }

        // A claim from an approval-required Stryde was refused above; this is the
        // belt to that braces, so the lifecycle remains the authority on what a
        // claim does.
        let assignment_id = crate::modules::assignments::service::record_assignment(
            &mut tx,
            &row,
            actor,
            self.clock.now(),
        )
        .await?;

        let facts = crate::modules::strydes::domain::TransitionFacts::new(
            row.stryde.has_reward(),
            row.stryde.application_mode,
        );

        let applied =
            crate::modules::strydes::domain::apply(row.stryde.status, Trigger::Claim, &facts)
                .map_err(|error| error.into_app_error(stryde_id))?;

        strydes_repo::apply_transition(
            &mut tx,
            stryde_id,
            version,
            applied.to,
            Trigger::Claim.records_timestamp(),
        )
        .await?
        .ok_or_else(version_conflict)?;

        if let Some(message) = message.filter(|value| !value.trim().is_empty()) {
            let _ = message;
        }

        activity::record_with_visibility(
            &mut tx,
            stryde_id,
            ActivityKind::Assigned,
            actor,
            "Took this on".to_string(),
            serde_json::json!({ "assignment_id": assignment_id }),
            crate::domain::ActivityVisibility::Participants,
        )
        .await?;

        append_event(
            &mut tx,
            EventType::StrydeStatusChanged,
            stryde_id,
            actor,
            serde_json::json!({ "trigger": "claim", "to": applied.to.as_str() }),
        )
        .await?;

        tx.commit().await?;

        Ok(assignment_id)
    }

    /// Applications on a Stryde, for its owner.
    pub async fn list(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        status: Option<ApplicationStatus>,
        limit: i64,
        cursor: Option<Cursor>,
    ) -> AppResult<Vec<AppliedWith>> {
        let mut conn = self.db.acquire().await?;

        let row = strydes_repo::lock_for_update(&mut conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;

        // Who applied to a Stryde is for its owners. A stranger must not be able
        // to enumerate the people interested in work.
        crate::authz::policy::authorize(actor, Action::StrydeAssign, &resource_of(&row), &context)?;

        let rows = repo::list_for_stryde(&mut conn, stryde_id, status, limit, cursor).await?;

        Ok(rows.into_iter().map(AppliedWith::from).collect())
    }

    /// Accept an application, filling a place.
    pub async fn accept(
        &self,
        actor: &Actor,
        application_id: Uuid,
        note: Option<String>,
    ) -> AppResult<Application> {
        let decider = require_user(actor)?;

        let mut tx = self.db.begin().await?;

        let application = repo::find(&mut tx, application_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such application."))?;

        let row = strydes_repo::lock_for_update(&mut tx, application.stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;

        crate::authz::policy::authorize(actor, Action::StrydeAssign, &resource_of(&row), &context)?;

        if application.status != ApplicationStatus::Pending {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::CONFLICT,
                "That application has already been decided.",
            ));
        }

        // Accepting a contributor has to move the Stryde into a state that
        // reflects it. Which trigger does that depends on where the Stryde is:
        // from `open` it is an assignment, and from elsewhere it is already
        // holding somebody.
        let facts = crate::modules::strydes::domain::TransitionFacts::new(
            row.stryde.has_reward(),
            row.stryde.application_mode,
        );

        let trigger = if row.stryde.status.accepts_new_work() {
            Trigger::Assign
        } else {
            // Already in flight. A second contributor can still be added, which
            // is what a capacity greater than one means, but the status does not
            // change.
            Trigger::BeginValidation
        };

        if trigger == Trigger::Assign {
            let remaining =
                crate::modules::assignments::repo::remaining_capacity(&mut tx, &row.stryde).await?;

            if remaining <= 0 {
                tx.rollback().await?;
                return Err(AppError::conflict(
                    codes::CONFLICT,
                    "Every place on this Stryde has been taken.",
                ));
            }
        }

        let decided = repo::decide(
            &mut tx,
            application_id,
            ApplicationStatus::Accepted,
            decider,
            note.as_deref(),
        )
        .await?
        .ok_or_else(|| {
            AppError::conflict(
                codes::CONFLICT,
                "That application has already been decided.",
            )
        })?;

        if trigger == Trigger::Assign {
            crate::modules::assignments::service::record_application_assignment(
                &mut tx,
                &row,
                application.applicant_user_id,
                actor,
                application.id,
            )
            .await?;

            let applied =
                crate::modules::strydes::domain::apply(row.stryde.status, Trigger::Assign, &facts)
                    .map_err(|error| error.into_app_error(row.stryde.id))?;

            strydes_repo::apply_transition(
                &mut tx,
                row.stryde.id,
                row.stryde.version,
                applied.to,
                Trigger::Assign.records_timestamp(),
            )
            .await?
            .ok_or_else(version_conflict)?;

            // Once the places are full, nobody else is waiting on a decision.
            let remaining =
                crate::modules::assignments::repo::remaining_capacity(&mut tx, &row.stryde).await?;

            if remaining <= 0 {
                repo::close_remaining(&mut tx, row.stryde.id, decider, "This Stryde was filled.")
                    .await?;
            }
        }

        activity::record_with_visibility(
            &mut tx,
            row.stryde.id,
            ActivityKind::ApplicationAccepted,
            actor,
            "Accepted a contributor".to_string(),
            serde_json::json!({ "application_id": application_id }),
            crate::domain::ActivityVisibility::Participants,
        )
        .await?;

        append_event(
            &mut tx,
            EventType::ApplicationAccepted,
            application_id,
            actor,
            serde_json::json!({
                "stryde_id": row.stryde.id,
                "applicant_user_id": application.applicant_user_id,
            }),
        )
        .await?;

        tx.commit().await?;

        Ok(decided)
    }

    /// Reject an application.
    pub async fn reject(
        &self,
        actor: &Actor,
        application_id: Uuid,
        note: Option<String>,
    ) -> AppResult<Application> {
        self.decide(actor, application_id, ApplicationStatus::Rejected, note)
            .await
    }

    async fn decide(
        &self,
        actor: &Actor,
        application_id: Uuid,
        status: ApplicationStatus,
        note: Option<String>,
    ) -> AppResult<Application> {
        let decider = require_user(actor)?;

        let mut tx = self.db.begin().await?;

        let application = repo::find(&mut tx, application_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such application."))?;

        let row = strydes_repo::lock_for_update(&mut tx, application.stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;

        crate::authz::policy::authorize(actor, Action::StrydeAssign, &resource_of(&row), &context)?;

        let decided = repo::decide(&mut tx, application_id, status, decider, note.as_deref())
            .await?
            .ok_or_else(|| {
                AppError::conflict(
                    codes::CONFLICT,
                    "That application has already been decided.",
                )
            })?;

        activity::record_with_visibility(
            &mut tx,
            application.stryde_id,
            ActivityKind::ApplicationRejected,
            actor,
            "Declined an application".to_string(),
            serde_json::json!({ "application_id": application_id }),
            crate::domain::ActivityVisibility::Participants,
        )
        .await?;

        tx.commit().await?;

        Ok(decided)
    }

    /// Withdraw the actor's own application.
    pub async fn withdraw(&self, actor: &Actor, application_id: Uuid) -> AppResult<Application> {
        let user_id = require_user(actor)?;

        let mut tx = self.db.begin().await?;

        let withdrawn = repo::withdraw(&mut tx, application_id, user_id)
            .await?
            .ok_or_else(|| {
                // Either it is not theirs, or it was already decided. One
                // message, so a caller cannot probe for other people's
                // applications.
                AppError::not_found("No application of yours to withdraw.")
            })?;

        activity::record_with_visibility(
            &mut tx,
            withdrawn.stryde_id,
            ActivityKind::ApplicationWithdrawn,
            actor,
            "Withdrew an application".to_string(),
            serde_json::json!({ "application_id": application_id }),
            crate::domain::ActivityVisibility::Participants,
        )
        .await?;

        tx.commit().await?;

        Ok(withdrawn)
    }

    /// The actor's own applications.
    pub async fn mine(&self, actor: &Actor, limit: i64) -> AppResult<Vec<Application>> {
        let user_id = require_user(actor)?;
        let mut conn = self.db.acquire().await?;

        Ok(repo::list_for_user(&mut conn, user_id, limit).await?)
    }

    /// How many applications await a decision, for a review queue badge.
    pub async fn pending_count(&self, conn: &mut Conn, stryde_id: Uuid) -> AppResult<i64> {
        Ok(repo::count_pending(conn, stryde_id).await?)
    }
}

fn resource_of(row: &StrydeRow) -> Resource {
    Resource::Stryde(Box::new(StrydeView {
        id: row.stryde.id,
        project_id: row.stryde.project_id,
        organization_id: row.organization_id,
        created_by: row.stryde.created_by,
        assignee_user_id: None,
        visibility: row.stryde.visibility,
        published: row.stryde.status != StrydeStatus::Draft,
        editable: row.stryde.status.is_editable(),
        claimable: row.stryde.is_claimable(),
        applicable: row.stryde.is_applicable(),
        reward_owed: row.stryde.has_reward() && row.stryde.status.is_payable(),
    }))
}

fn require_user(actor: &Actor) -> AppResult<Uuid> {
    actor
        .acting_user()
        .ok_or_else(|| AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to do that."))
}

fn version_conflict() -> AppError {
    AppError::conflict(
        codes::VERSION_CONFLICT,
        "This Stryde changed while you were looking at it. Reload and try again.",
    )
}

fn hidden() -> AppError {
    AppError::not_found("No such Stryde.")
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
