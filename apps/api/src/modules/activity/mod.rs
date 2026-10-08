//! The activity timeline and the shared actor translation.
//!
//! Every meaningful change to a Stryde writes one row here, in the same
//! transaction as the change itself. That is what keeps the timeline from being
//! a narration that can disagree with the state it narrates.
//!
//! This module also owns the one place an [`Actor`] becomes an [`ActorRef`],
//! because two representations of "who did this" that drift apart would make the
//! audit trail ambiguous.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::Row;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::authz::Actor;
use crate::domain::{ActivityKind, ActivityVisibility};
use crate::error::AppResult;
use crate::platform::db::Conn;
use crate::platform::events::{ActorRef, ActorType};
use crate::platform::ids;

/// Translate an authorization actor into an attributable reference.
pub fn actor_ref(actor: &Actor) -> ActorRef {
    match actor {
        Actor::User { id, .. } => ActorRef::user(*id),
        Actor::Agent { id, .. } => ActorRef::agent(*id),
        // Anonymous actors are not recorded as having done anything. Should one
        // somehow reach a write path, the change is attributed to the platform
        // rather than to nobody.
        Actor::Anonymous | Actor::System => ActorRef::system(),
    }
}

/// Write a timeline entry.
pub async fn record(
    conn: &mut Conn,
    stryde_id: Uuid,
    kind: ActivityKind,
    actor: &Actor,
    summary: impl Into<String>,
    detail: impl Serialize,
) -> AppResult<Uuid> {
    record_with_visibility(
        conn,
        stryde_id,
        kind,
        actor,
        summary,
        detail,
        kind.default_visibility(),
    )
    .await
}

/// Write a timeline entry with an explicit audience.
pub async fn record_with_visibility(
    conn: &mut Conn,
    stryde_id: Uuid,
    kind: ActivityKind,
    actor: &Actor,
    summary: impl Into<String>,
    detail: impl Serialize,
    visibility: ActivityVisibility,
) -> AppResult<Uuid> {
    let id = ids::new_id();
    let actor = actor_ref(actor);
    let summary = truncate(summary.into(), 500);

    sqlx::query(
        "INSERT INTO stryde_activities
             (id, stryde_id, kind, actor_type, actor_id, summary, detail, visibility)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(stryde_id)
    .bind(kind.as_str())
    .bind(actor.actor_type.as_str())
    .bind(actor.actor_id)
    .bind(summary)
    .bind(sqlx::types::Json(
        serde_json::to_value(detail).unwrap_or(serde_json::Value::Null),
    ))
    .bind(visibility.as_str())
    .execute(&mut *conn)
    .await?;

    Ok(id)
}

/// A timeline entry as read back.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActivityEntry {
    pub id: Uuid,
    pub kind: ActivityKind,
    pub actor_type: ActorType,
    pub actor_id: Option<Uuid>,
    /// The actor's handle, when they are a person and visibility permits naming
    /// them.
    pub actor_handle: Option<String>,
    pub summary: String,
    pub detail: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

pub async fn list(
    conn: &mut Conn,
    stryde_id: Uuid,
    limit: i64,
    include_non_public: bool,
) -> sqlx::Result<Vec<ActivityEntry>> {
    let rows = sqlx::query(
        "SELECT a.id, a.kind, a.actor_type, a.actor_id, u.handle AS actor_handle,
                a.summary, a.detail, a.created_at
         FROM stryde_activities a
         LEFT JOIN users u ON u.id = a.actor_id AND a.actor_type = 'user'
         WHERE a.stryde_id = $1
           AND ($3 OR a.visibility = 'public')
         ORDER BY a.created_at DESC, a.id DESC
         LIMIT $2",
    )
    .bind(stryde_id)
    .bind(limit)
    .bind(include_non_public)
    .fetch_all(&mut *conn)
    .await?;

    rows.into_iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let actor_type: String = row.try_get("actor_type")?;

            Ok(ActivityEntry {
                id: row.try_get("id")?,
                kind: ActivityKind::from_str(&kind).map_err(|_| {
                    sqlx::Error::Decode(format!("unknown activity kind `{kind}`").into())
                })?,
                actor_type: match actor_type.as_str() {
                    "user" => ActorType::User,
                    "agent" => ActorType::Agent,
                    _ => ActorType::System,
                },
                actor_id: row.try_get("actor_id")?,
                actor_handle: row.try_get("actor_handle")?,
                summary: row.try_get("summary")?,
                detail: row.try_get("detail")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect()
}

/// Cut a string to a code-point boundary without splitting a character.
///
/// `char_indices` rather than a byte slice, because slicing a multi-byte
/// character panics.
fn truncate(mut value: String, max: usize) -> String {
    if value.chars().count() <= max {
        return value;
    }

    let cut = value
        .char_indices()
        .nth(max)
        .map(|(index, _)| index)
        .unwrap_or(value.len());

    value.truncate(cut);
    value
}

use std::str::FromStr;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::PlatformRole;

    #[test]
    fn a_user_actor_becomes_an_attributable_reference() {
        let id = Uuid::now_v7();
        let actor = Actor::user(id, PlatformRole::User);
        let reference = actor_ref(&actor);

        assert_eq!(reference.actor_type, ActorType::User);
        assert_eq!(reference.actor_id, Some(id));
    }

    #[test]
    fn an_agent_actor_is_recorded_as_an_agent_not_as_its_owner() {
        let agent = Uuid::now_v7();
        let owner = Uuid::now_v7();
        let actor = Actor::agent(agent, owner, PlatformRole::User, Vec::new());

        let reference = actor_ref(&actor);

        assert_eq!(reference.actor_type, ActorType::Agent);
        assert_eq!(
            reference.actor_id,
            Some(agent),
            "an agent's actions must not be attributed to the person who created it"
        );
    }

    #[test]
    fn an_anonymous_actor_is_never_attributed_to_a_person() {
        assert_eq!(actor_ref(&Actor::Anonymous).actor_id, None);
        assert_eq!(actor_ref(&Actor::Anonymous).actor_type, ActorType::System);
    }

    #[test]
    fn summaries_are_cut_on_a_character_boundary() {
        // A naive byte slice would panic on the multi-byte character.
        let long = "é".repeat(600);
        let cut = truncate(long, 500);

        assert_eq!(cut.chars().count(), 500);
        assert!(cut.chars().all(|c| c == 'é'));
    }

    #[test]
    fn a_short_summary_is_left_alone() {
        assert_eq!(truncate("Published".to_string(), 500), "Published");
    }
}
