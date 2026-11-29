//! Assignment use cases and the transition hooks the Stryde service calls.

use chrono::{DateTime, Utc};
use std::sync::Arc;
use uuid::Uuid;

use crate::authz::Actor;
use crate::domain::{AssignmentOrigin, AssignmentStatus};
use crate::error::{AppError, AppResult, codes};
use crate::modules::assignments::repo;
use crate::modules::strydes::repo::StrydeRow;
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::ids;

/// Record the assignment that taking the work on implies.
///
/// Called from the Stryde transition path rather than from an endpoint, so the
/// assignment and the status cannot disagree: a Stryde in `assigned` always has
/// an active assignment, because they are written in the same transaction.
pub async fn record_assignment(
    conn: &mut Conn,
    row: &StrydeRow,
    actor: &Actor,
    _now: DateTime<Utc>,
) -> AppResult<Uuid> {
    let assignee = match actor {
        Actor::User { id, .. } => *id,
        // An agent acts for a person, and the work belongs to that person.
        Actor::Agent { owner_id, .. } => *owner_id,
        _ => {
            return Err(AppError::internal(anyhow::anyhow!(
                "an assignment was recorded for an actor with no account: {}",
                actor.descriptor()
            )));
        }
    };

    // The unique index on `(stryde_id, assignee_user_id) WHERE status = 'active'`
    // is the backstop; this check exists to give a clear message rather than a
    // constraint violation.
    if repo::has_active(conn, row.stryde.id, assignee).await? {
        return Err(AppError::conflict(
            codes::CONFLICT,
            "You already hold this piece of work.",
        ));
    }

    // Capacity is a count, so it cannot be a constraint. The caller holds the
    // Stryde row lock, which is what makes this stable.
    let remaining = repo::remaining_capacity(conn, &row.stryde).await?;
    if remaining <= 0 {
        return Err(AppError::conflict(
            codes::CONFLICT,
            "Every place on this Stryde has been taken.",
        ));
    }

    let origin = if row.stryde.created_by == assignee {
        AssignmentOrigin::Direct
    } else {
        AssignmentOrigin::Claim
    };

    let assignment = repo::insert(
        conn,
        ids::new_id(),
        row.stryde.id,
        assignee,
        actor.acting_user(),
        origin,
        None,
    )
    .await?;

    Ok(assignment.id)
}

/// Record the assignment an accepted application produces.
///
/// Separate from [`record_assignment`] because the origin differs: this one is
/// traceable to the application that earned it, which is the difference between
/// "we chose you" and "you took it".
pub async fn record_application_assignment(
    conn: &mut Conn,
    row: &StrydeRow,
    assignee: Uuid,
    actor: &Actor,
    application_id: Uuid,
) -> AppResult<Uuid> {
    if repo::has_active(conn, row.stryde.id, assignee).await? {
        return Err(AppError::conflict(
            codes::CONFLICT,
            "They already hold this piece of work.",
        ));
    }

    let remaining = repo::remaining_capacity(conn, &row.stryde).await?;
    if remaining <= 0 {
        return Err(AppError::conflict(
            codes::CONFLICT,
            "Every place on this Stryde has been taken.",
        ));
    }

    let assignment = repo::insert(
        conn,
        ids::new_id(),
        row.stryde.id,
        assignee,
        actor.acting_user(),
        AssignmentOrigin::Application,
        Some(application_id),
    )
    .await?;

    Ok(assignment.id)
}

/// Close one contributor's assignment.
pub async fn close_one(
    conn: &mut Conn,
    stryde_id: Uuid,
    user_id: Uuid,
    status: AssignmentStatus,
) -> AppResult<u64> {
    Ok(repo::close_one(conn, stryde_id, user_id, status).await?)
}

/// Close every active assignment on a Stryde.
pub async fn close_assignment(
    conn: &mut Conn,
    stryde_id: Uuid,
    status: AssignmentStatus,
) -> AppResult<u64> {
    Ok(repo::close_all(conn, stryde_id, status).await?)
}

/// Assignments held by an actor.
#[derive(Clone)]
pub struct AssignmentService {
    db: Db,
    clock: Arc<dyn Clock>,
}

impl AssignmentService {
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Start work on an assignment the actor holds.
    ///
    /// Goes through the lifecycle rather than only stamping the assignment: the
    /// Stryde has to reach `in_progress`, or work could never be submitted from
    /// it and the assignment would silently disagree with the status.
    pub async fn start(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<()> {
        let user_id = require_user(actor)?;

        // Checked before the transition so the refusal names the reason a person
        // can act on, rather than a lifecycle guard.
        {
            let mut conn = self.db.acquire().await?;
            if !repo::has_active(&mut conn, stryde_id, user_id).await? {
                return Err(AppError::forbidden(
                    codes::FORBIDDEN,
                    "Only the contributor on this Stryde can start it.",
                ));
            }
        }

        let service = crate::modules::strydes::service::StrydeService::new(
            self.db.clone(),
            self.clock.clone(),
        );

        service.start_work(actor, stryde_id).await.map(|_| ())
    }

    /// Give the work back.
    ///
    /// The contributor holds a live row, so this both closes it and returns the
    /// Stryde to the pool — the two in one transaction, because a Stryde that
    /// says `open` while somebody still holds an assignment would let a second
    /// contributor be counted against a slot that is already taken.
    pub async fn abandon(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<()> {
        let user_id = require_user(actor)?;

        crate::modules::strydes::service::release_work(&self.db, actor, stryde_id, user_id).await
    }

    pub async fn for_user(&self, actor: &Actor, limit: i64) -> AppResult<Vec<HeldWork>> {
        let user_id = require_user(actor)?;
        let mut conn = self.db.acquire().await?;

        let assignments = repo::list_for_user(&mut conn, user_id).await?;

        let mut held = Vec::new();

        for assignment in assignments.into_iter().take(limit as usize) {
            if let Some(row) =
                crate::modules::strydes::repo::find_row(&mut conn, assignment.stryde_id).await?
            {
                held.push(HeldWork {
                    stryde_id: row.stryde.id,
                    path: row.stryde.path.clone(),
                    title: row.stryde.title.clone(),
                    project_slug: row.project_slug.clone(),
                    organization_name: row.organization_name.clone(),
                    status: row.stryde.status,
                    assignment_status: assignment.status,
                    reward_display: crate::modules::strydes::service::display_reward(&row.stryde),
                    created_at: assignment.created_at,
                });
            }
        }

        Ok(held)
    }
}

/// A row in a contributor's dashboard.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct HeldWork {
    pub stryde_id: Uuid,
    /// The short public path. `/strydes/{path}` is the only address a Stryde has.
    pub path: String,
    pub title: String,
    pub project_slug: String,
    pub organization_name: String,
    pub status: crate::domain::StrydeStatus,
    pub assignment_status: AssignmentStatus,
    pub reward_display: Option<String>,
    pub created_at: DateTime<Utc>,
}

fn require_user(actor: &Actor) -> AppResult<Uuid> {
    actor
        .acting_user()
        .ok_or_else(|| AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to do that."))
}
