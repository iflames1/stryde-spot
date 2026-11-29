//! Stryde use cases.
//!
//! Every state change goes through one path: load the row with a lock, authorize
//! against the facts just read, consult the transition table, write with a
//! compare-and-swap on the version, and record the activity and the event in the
//! same transaction. Nothing else in the codebase writes `strydes.status`.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::authz::{Action, Actor, Resource, StrydeView};
use crate::domain::ActivityKind;
use crate::domain::{
    ApplicationMode, RequirementMode, RequirementPolicy, RewardAsset, StrydeKind, StrydeStatus,
    VerificationProvider, Visibility,
};
use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::organizations;
use crate::modules::strydes::domain::{
    self as lifecycle, TransitionError, TransitionFacts, Trigger,
};
use crate::modules::strydes::repo::{
    self, Filter, NewStryde, Requirement, Sort, Stryde, StrydeRow, StrydeUpdate,
};
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::events::{AggregateType, DomainEventDraft, EventType};
use crate::platform::ids;
use crate::platform::pagination::Page;

/// The rest of the story, so a caller sees one document rather than four.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StrydeViewFull {
    pub id: Uuid,
    /// The short public address. `/strydes/{path}`.
    pub path: String,
    pub project_id: Uuid,
    pub project_slug: String,
    pub project_name: String,
    pub organization_id: Uuid,
    pub organization_slug: String,
    pub organization_name: String,
    pub title: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub kind: StrydeKind,
    pub status: StrydeStatus,
    pub visibility: Visibility,
    pub application_mode: ApplicationMode,
    pub capacity: i32,
    pub reward: RewardView,
    pub deadline_at: Option<DateTime<Utc>>,
    pub published_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    /// How many contributors may still be taken on.
    pub slots_remaining: i32,
    pub viewer: ViewerState,
    /// What the viewer may do next. Rendered as the actions that exist rather
    /// than as a set the client has to guess and be refused on.
    pub available_triggers: Vec<Trigger>,
}

/// The reward, or the absence of one.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RewardView {
    pub asset: RewardAsset,
    /// A decimal string. Never a number: a token amount is an integer in the
    /// smallest unit and must survive JSON without becoming a float.
    pub amount: Option<String>,
    pub chain_id: Option<i64>,
    pub token_address: Option<String>,
    pub currency: Option<String>,
    /// A short human-readable form for a card, e.g. `$500`.
    pub display: Option<String>,
}

/// What the requesting actor has to do with this Stryde.
#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct ViewerState {
    pub can_edit: bool,
    pub can_publish: bool,
    /// Whether this viewer holds the work.
    pub is_assignee: bool,
    /// Whether this viewer has a live application.
    pub has_applied: bool,
    /// Whether this viewer may decide the work delivered against this Stryde.
    ///
    /// Present so the interface can offer the review panel and the submission
    /// history to the two audiences entitled to them, without asking the API and
    /// being refused. A contributor holding the work is refused here too, by the
    /// policy rather than by a rule restated in the client.
    pub can_review: bool,
}

impl StrydeViewFull {
    /// Build the view.
    ///
    /// `viewer_role` and `has_applied` are passed in rather than queried here, so
    /// building a view never costs a conversation with the database.
    pub fn build(
        row: &StrydeRow,
        slots_remaining: i32,
        actor: &Actor,
        context: &crate::authz::AuthzContext,
        is_assignee: bool,
        has_applied: bool,
    ) -> Self {
        let stryde = &row.stryde;

        let resource = Resource::Stryde(Box::new(StrydeView {
            id: stryde.id,
            project_id: stryde.project_id,
            organization_id: row.organization_id,
            created_by: stryde.created_by,
            assignee_user_id: is_assignee.then(|| actor.acting_user()).flatten(),
            visibility: stryde.visibility,
            published: stryde.status != StrydeStatus::Draft,
            editable: stryde.status.is_editable(),
            claimable: stryde.is_claimable(),
            applicable: stryde.is_applicable(),
            reward_owed: stryde.has_reward() && stryde.status.is_payable(),
        }));

        let allowed = |action: Action| {
            crate::authz::policy::authorize(actor, action, &resource, context).is_ok()
        };

        let facts = TransitionFacts::new(stryde.has_reward(), stryde.application_mode);

        // Only the triggers this actor is actually permitted to pull. An owner
        // sees Publish, a contributor sees Claim, and nobody is offered an action
        // that would be refused.
        let available_triggers = lifecycle::available_triggers(stryde.status, &facts)
            .into_iter()
            .filter(|trigger| match trigger.required_action() {
                Some(action) => allowed(action),
                None => false,
            })
            .collect();

        Self {
            id: stryde.id,
            path: stryde.path.clone(),
            project_id: stryde.project_id,
            project_slug: row.project_slug.clone(),
            project_name: row.project_name.clone(),
            organization_id: row.organization_id,
            organization_slug: row.organization_slug.clone(),
            organization_name: row.organization_name.clone(),
            title: stryde.title.clone(),
            summary: stryde.summary.clone(),
            description: stryde.description.clone(),
            kind: stryde.kind,
            status: stryde.status,
            visibility: stryde.visibility,
            application_mode: stryde.application_mode,
            capacity: stryde.capacity,
            reward: RewardView {
                asset: stryde.reward_asset,
                amount: stryde.reward_amount.clone(),
                chain_id: stryde.reward_chain_id,
                token_address: stryde.reward_token_address.clone(),
                currency: stryde.reward_currency.clone(),
                display: display_reward(stryde),
            },
            deadline_at: stryde.deadline_at,
            published_at: stryde.published_at,
            completed_at: stryde.completed_at,
            version: stryde.version,
            created_at: stryde.created_at,
            slots_remaining,
            viewer: ViewerState {
                can_edit: allowed(Action::StrydeUpdate),
                can_publish: allowed(Action::StrydePublish),
                is_assignee,
                has_applied,
                can_review: allowed(Action::ReviewDecide),
            },
            available_triggers,
        }
    }
}

/// A compact form for a listing.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StrydeSummary {
    pub id: Uuid,
    /// The short public address. `/strydes/{path}`.
    pub path: String,
    pub project_slug: String,
    pub project_name: String,
    pub organization_slug: String,
    pub organization_name: String,
    pub title: String,
    pub summary: Option<String>,
    pub kind: StrydeKind,
    pub status: StrydeStatus,
    pub application_mode: ApplicationMode,
    pub reward: RewardView,
    pub deadline_at: Option<DateTime<Utc>>,
    pub published_at: Option<DateTime<Utc>>,
    pub slots_remaining: i32,
}

/// A requirement as returned to a client.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RequirementView {
    pub id: Uuid,
    pub provider: VerificationProvider,
    pub method: String,
    /// Provider-shaped configuration, so an agent can act on it without reading
    /// prose.
    pub params: serde_json::Value,
    pub is_required: bool,
    pub mode: RequirementMode,
    /// What the contributor has to do, in one sentence.
    ///
    /// Produced by the same function the creator's preview uses, so the preview
    /// and the requirement a contributor reads are the same words. A second
    /// implementation in the client would be a second thing to keep in step, and
    /// the client is the one that would drift.
    pub summary: String,
    /// Whether a provider settles this or a person does. Named so the interface
    /// can distinguish them without interpreting `mode` itself.
    pub automatic: bool,
    /// The account a contributor has to connect, when one is needed.
    pub connection_required: Option<crate::domain::ConnectionProvider>,
    /// The permissions a check needs, in plain language, so an incremental
    /// authorisation can be explained rather than sprung.
    pub required_access: Vec<String>,
}

impl From<&Requirement> for RequirementView {
    fn from(requirement: &Requirement) -> Self {
        let provider = requirement.provider;
        let method = requirement.method.as_str();
        let connection =
            crate::modules::verification::params::requires_connection(provider, method);

        Self {
            id: requirement.id,
            provider,
            method: requirement.method.clone(),
            params: requirement.params.clone(),
            is_required: requirement.is_required,
            mode: requirement.mode,
            summary: crate::modules::verification::params::summarise(
                provider,
                method,
                &requirement.params,
            ),
            automatic: crate::modules::verification::params::is_automatic(provider, method),
            connection_required: connection,
            // Only meaningful when an account is involved: a scope name describes
            // a permission on a provider, and a manual condition has no provider
            // to hold one.
            required_access: match connection {
                Some(connection) => {
                    crate::modules::verification::params::required_scopes(provider, method)
                        .iter()
                        .map(|scope| {
                            crate::modules::connections::oauth::describe_scope(connection, scope)
                                .to_string()
                        })
                        .collect()
                }
                None => Vec::new(),
            },
        }
    }
}

/// A page of discovered work.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StrydePage {
    pub data: Vec<StrydeSummary>,
    pub page: Page,
}

// ─── Request bodies ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RequirementInput {
    pub provider: VerificationProvider,
    pub method: String,
    /// Provider-shaped configuration. An absent object defaults to `{}` rather
    /// than `null`: `Value`'s own default is Null, and a requirement carrying a
    /// JSON null is a different thing from one carrying no configuration.
    #[serde(default = "empty_object")]
    pub params: serde_json::Value,
    #[serde(default = "yes")]
    pub is_required: bool,
    #[serde(default = "automatic")]
    pub mode: RequirementMode,
}

fn yes() -> bool {
    true
}

fn empty_object() -> serde_json::Value {
    serde_json::json!({})
}

fn automatic() -> RequirementMode {
    RequirementMode::Automatic
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateStrydeRequest {
    pub title: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub kind: StrydeKind,
    #[serde(default = "default_visibility")]
    pub visibility: Visibility,
    #[serde(default = "default_application_mode")]
    pub application_mode: ApplicationMode,
    #[serde(default = "one")]
    pub capacity: i32,
    #[serde(default = "no_reward")]
    pub reward_asset: RewardAsset,
    pub reward_amount: Option<String>,
    pub reward_chain_id: Option<i64>,
    pub reward_token_address: Option<String>,
    pub reward_currency: Option<String>,
    pub deadline_at: Option<DateTime<Utc>>,
    /// How the conditions combine. Defaults to requiring all of them, because a
    /// creator who configured three conditions almost always means all three, and
    /// the alternative has to be chosen deliberately.
    #[serde(default = "default_policy")]
    pub requirement_policy: RequirementPolicy,
    #[serde(default)]
    pub requirements: Vec<RequirementInput>,
}

fn default_policy() -> RequirementPolicy {
    RequirementPolicy::All
}

fn default_visibility() -> Visibility {
    Visibility::Public
}

fn default_application_mode() -> ApplicationMode {
    ApplicationMode::Open
}

fn one() -> i32 {
    1
}

fn no_reward() -> RewardAsset {
    RewardAsset::None
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateStrydeRequest {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub kind: Option<StrydeKind>,
    pub visibility: Option<Visibility>,
    pub application_mode: Option<ApplicationMode>,
    pub capacity: Option<i32>,
    pub reward_asset: Option<RewardAsset>,
    pub reward_amount: Option<String>,
    pub reward_chain_id: Option<i64>,
    pub reward_token_address: Option<String>,
    pub reward_currency: Option<String>,
    pub deadline_at: Option<DateTime<Utc>>,
    /// Present and true removes the deadline.
    #[serde(default)]
    pub clear_deadline: bool,
    /// Present replaces the whole requirement set.
    pub requirements: Option<Vec<RequirementInput>>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct TransitionRequest {
    pub trigger: Trigger,
    /// The version the client last saw. Required, so a transition is a
    /// compare-and-swap rather than a blind write.
    pub version: i32,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
    pub project_id: Option<Uuid>,
    pub organization_id: Option<Uuid>,
    pub kind: Option<StrydeKind>,
    /// Comma-separated. Omitted means every published state.
    pub status: Option<String>,
    pub application_mode: Option<ApplicationMode>,
    pub has_reward: Option<bool>,
    pub reward_asset: Option<RewardAsset>,
    pub deadline_after: Option<DateTime<Utc>>,
    pub q: Option<String>,
    /// Include unlisted work. Honoured only for a member of the owning
    /// organization.
    pub include_unlisted: Option<bool>,
    pub sort: Option<String>,
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Clone)]
pub struct StrydeService {
    db: Db,
    clock: Arc<dyn Clock>,
    /// Whether this deployment can take a reward into escrow.
    ///
    /// A rewarded Stryde waits in `pending_funding` until its money is locked.
    /// Where escrow is not configured there is nothing to lock it with, and
    /// parking every rewarded Stryde in a state that cannot advance would be a
    /// worse answer than the one the deployment can actually keep.
    escrow_available: bool,
}

impl StrydeService {
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            clock,
            escrow_available: true,
        }
    }

    /// Tell the service whether this deployment can escrow a reward.
    pub fn with_escrow(mut self, escrow_available: bool) -> Self {
        self.escrow_available = escrow_available;
        self
    }

    /// Create a draft.
    pub async fn create(
        &self,
        actor: &Actor,
        reference: &organizations::ProjectRef,
        request: CreateStrydeRequest,
    ) -> AppResult<StrydeViewFull> {
        let user_id = require_user(actor)?;

        let mut tx = self.db.begin().await?;

        let (project, organization) =
            organizations::repo::load_project_with_org(&mut tx, reference).await?;

        let context = organizations::authz_context(&mut tx, actor, organization.id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::StrydeCreate,
            &Resource::project(project.id, organization.id),
            &context,
        )?;

        let validated = ValidatedStryde::from_create(&request)?;

        let stryde = repo::insert(
            &mut tx,
            ids::new_id(),
            &NewStryde {
                project_id: project.id,
                created_by: user_id,
                ..validated.into_new_stryde()
            },
        )
        .await?;

        write_requirements(&mut tx, stryde.id, &request.requirements).await?;

        // Written as part of creation rather than defaulted, so the stored policy
        // is the one the creator chose at the moment they chose it.
        repo::set_requirement_policy(&mut tx, stryde.id, request.requirement_policy).await?;

        activity::record(
            &mut tx,
            stryde.id,
            ActivityKind::Created,
            actor,
            format!("Created {}", stryde.title),
            serde_json::json!({ "kind": stryde.kind.as_str() }),
        )
        .await?;

        append_event(
            &mut tx,
            EventType::StrydeCreated,
            &stryde,
            actor,
            serde_json::json!({
                "project_id": project.id,
                "kind": stryde.kind.as_str(),
            }),
        )
        .await?;

        tx.commit().await?;

        self.view_by_id(actor, stryde.id).await
    }

    /// Edit a draft.
    ///
    /// Refused once published: contributors are working to the terms that were
    /// published, and changing them afterwards changes the deal.
    pub async fn update(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        request: UpdateStrydeRequest,
    ) -> AppResult<StrydeViewFull> {
        let mut tx = self.db.begin().await?;

        let row = repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::StrydeUpdate,
            &resource_of(&row, actor, false),
            &context,
        )?;

        let merged = ValidatedStryde::merge(&row.stryde, &request)?;

        let updated = repo::apply_update(&mut tx, stryde_id, row.stryde.version, &merged.update)
            .await?
            .ok_or_else(version_conflict)?;

        if let Some(requirements) = &request.requirements {
            repo::clear_requirements(&mut tx, stryde_id).await?;
            write_requirements(&mut tx, stryde_id, requirements).await?;
        }

        activity::record(
            &mut tx,
            stryde_id,
            ActivityKind::Updated,
            actor,
            "Updated the details".to_string(),
            serde_json::json!({}),
        )
        .await?;

        append_event(
            &mut tx,
            EventType::StrydeUpdated,
            &updated,
            actor,
            serde_json::json!({ "project_id": updated.project_id }),
        )
        .await?;

        tx.commit().await?;

        // The merged rows are already known, so the view is rebuilt from them
        // rather than read back.
        self.view_by_id(actor, stryde_id).await
    }

    /// Publish a draft.
    ///
    /// Requirements are checked first: a Stryde whose requirements name a
    /// provider this build cannot evaluate must not be published, because work
    /// submitted against it could never be verified.
    pub async fn publish(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        version: i32,
    ) -> AppResult<StrydeViewFull> {
        self.apply_trigger(actor, stryde_id, Trigger::Publish, version, None)
            .await
    }

    /// Pull a Stryde through a lifecycle trigger.
    pub async fn transition(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        request: TransitionRequest,
    ) -> AppResult<StrydeViewFull> {
        self.apply_trigger(
            actor,
            stryde_id,
            request.trigger,
            request.version,
            request.note,
        )
        .await
    }

    /// The one path every status change takes.
    ///
    /// Read the row under a lock, authorize against the facts just read, consult
    /// the transition table, write with a compare-and-swap, and record what
    /// happened — all in one transaction. Doing the authorization against the
    /// locked row is what stops a concurrent reassignment being raced past the
    /// check.
    async fn apply_trigger(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        trigger: Trigger,
        version: i32,
        note: Option<String>,
    ) -> AppResult<StrydeViewFull> {
        self.apply_trigger_inner(actor, stryde_id, trigger, Some(version), note, None)
            .await
    }

    /// The transition path, with an optional expected version and an optional
    /// contributor whose assignment is being closed.
    async fn apply_trigger_inner(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        trigger: Trigger,
        expected_version: Option<i32>,
        note: Option<String>,
        assignee: Option<Uuid>,
    ) -> AppResult<StrydeViewFull> {
        let mut tx = self.db.begin().await?;

        self.apply_trigger_within(
            &mut tx,
            actor,
            stryde_id,
            trigger,
            expected_version,
            note,
            assignee,
        )
        .await?;

        tx.commit().await?;

        self.view_by_id(actor, stryde_id).await
    }

    /// The transition, inside a transaction the caller owns.
    ///
    /// Split out from `apply_trigger_inner` so a change that has a cause outside
    /// the Stryde's own row can be written with its effect. Submitting work is
    /// the case that matters: the submission and the status it produces have to
    /// commit together, or a revision exists on a Stryde that still says
    /// `in_progress` and neither a reviewer nor a contributor can act on it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn apply_trigger_within(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        stryde_id: Uuid,
        trigger: Trigger,
        expected_version: Option<i32>,
        note: Option<String>,
        assignee: Option<Uuid>,
    ) -> AppResult<()> {
        self.apply_trigger_within_inner(
            conn,
            actor,
            stryde_id,
            trigger,
            expected_version,
            note,
            assignee,
            false,
        )
        .await
    }

    /// Apply a transition the service owns rather than a client asks for.
    ///
    /// `Complete` and `FailSettlement` are automatic: they are consequences of a
    /// settlement outcome, not decisions. They still go through the transition
    /// table and write the same activity and event; only the client-permission
    /// gate is absent, because there is no client to authorize.
    pub(crate) async fn apply_consequence_within(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        stryde_id: Uuid,
        trigger: Trigger,
        note: Option<String>,
    ) -> AppResult<()> {
        self.apply_trigger_within_inner(conn, actor, stryde_id, trigger, None, note, None, true)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn apply_trigger_within_inner(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        stryde_id: Uuid,
        trigger: Trigger,
        expected_version: Option<i32>,
        note: Option<String>,
        assignee: Option<Uuid>,
        allow_automatic: bool,
    ) -> AppResult<()> {
        let row = repo::lock_for_update(conn, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        // A caller that read a version is compared against it, so a stale view
        // cannot overwrite a decision somebody else made in between. A caller
        // with no version has no stale view to protect against, and uses the
        // version read under the lock.
        if let Some(expected) = expected_version
            && row.stryde.version != expected
        {
            return Err(version_conflict());
        }

        let version = row.stryde.version;

        let context = organizations::authz_context(conn, actor, row.organization_id).await?;

        // Named `current_assignee` rather than `assignee`, because the parameter
        // above carries the contributor whose assignment is being closed. A
        // same-named local would shadow it and silently close whichever
        // assignment happened to be active instead of the one asked for.
        let current_assignee = self.assignee_of(conn, stryde_id).await?;
        let viewer = actor.acting_user();

        let resource = resource_of(
            &row,
            actor,
            current_assignee.is_some() && current_assignee == viewer,
        );

        match trigger.required_action() {
            Some(action) => crate::authz::policy::authorize(actor, action, &resource, &context)?,
            None if allow_automatic => {}
            // An automatic trigger is a consequence the service performs, not a
            // decision a client may ask for.
            None => {
                return Err(AppError::unprocessable(
                    codes::INVALID_TRANSITION,
                    "That is not something you can ask for directly.",
                ));
            }
        }

        // Two transitions carry a precondition the state machine cannot express,
        // because it is about rows other than the Stryde.
        if trigger == Trigger::Publish {
            self.assert_publishable(conn, stryde_id).await?;
        }

        if matches!(trigger, Trigger::Submit | Trigger::Resubmit) {
            self.assert_work_attached(conn, stryde_id).await?;
        }

        let facts = TransitionFacts::new(row.stryde.has_reward(), row.stryde.application_mode)
            .with_escrow_required(
                self.escrow_available
                    && row.stryde.reward_asset == RewardAsset::Erc20
                    && row.stryde.capacity == 1,
            );

        let applied = lifecycle::apply(row.stryde.status, trigger, &facts)
            .map_err(|error: TransitionError| error.into_app_error(stryde_id))?;

        let updated = repo::apply_transition(
            conn,
            stryde_id,
            version,
            applied.to,
            trigger.records_timestamp(),
        )
        .await?
        .ok_or_else(version_conflict)?;

        // Assignment is a consequence of being assigned or claimed, so the row
        // and the Stryde move together.
        match trigger {
            Trigger::Assign | Trigger::Claim => {
                crate::modules::assignments::service::record_assignment(
                    conn,
                    &row,
                    actor,
                    self.clock.now(),
                )
                .await?;
            }
            Trigger::Unassign => match assignee {
                // One contributor stepping back closes only their own row. A
                // multi-slot Stryde keeps its other contributors.
                Some(user_id) => {
                    crate::modules::assignments::service::close_one(
                        conn,
                        stryde_id,
                        user_id,
                        crate::domain::AssignmentStatus::Abandoned,
                    )
                    .await?;
                }
                None => {
                    crate::modules::assignments::service::close_assignment(
                        conn,
                        stryde_id,
                        crate::domain::AssignmentStatus::Abandoned,
                    )
                    .await?;
                }
            },
            Trigger::Complete => {
                crate::modules::assignments::service::close_assignment(
                    conn,
                    stryde_id,
                    crate::domain::AssignmentStatus::Completed,
                )
                .await?;
            }
            _ => {}
        }

        let kind = activity_kind_for(trigger);
        let summary = describe_transition(trigger, note.as_deref());

        activity::record(
            conn,
            stryde_id,
            kind,
            actor,
            summary,
            serde_json::json!({
                "from": applied.from.as_str(),
                "to": applied.to.as_str(),
                "trigger": trigger.as_str(),
            }),
        )
        .await?;

        append_event(
            conn,
            match trigger {
                Trigger::Publish | Trigger::Relist => EventType::StrydePublished,
                Trigger::Cancel | Trigger::ResolveAgainst => EventType::StrydeCancelled,
                Trigger::Expire => EventType::StrydeExpired,
                _ => EventType::StrydeStatusChanged,
            },
            &updated,
            actor,
            serde_json::json!({
                "from": applied.from.as_str(),
                "to": applied.to.as_str(),
                "trigger": trigger.as_str(),
            }),
        )
        .await?;

        Ok(())
    }

    /// Refuse to submit a Stryde with no work attached to it.
    ///
    /// A Stryde in `submitted` with nothing behind it is a state a reviewer
    /// cannot act on and a contributor cannot revise, so the transition is
    /// refused until an actual submission exists. This is the guard that keeps
    /// the status from running ahead of the record it describes; submissions
    /// themselves arrive with the review flow, and until then this is what stops
    /// the state being reached by asking for it directly.
    async fn assert_work_attached(&self, conn: &mut Conn, stryde_id: Uuid) -> AppResult<()> {
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM submissions
                 WHERE stryde_id = $1 AND status = 'submitted'
             )",
        )
        .bind(stryde_id)
        .fetch_one(&mut *conn)
        .await?;

        if !pending {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "There is nothing to review yet. Attach your work before submitting.",
            ));
        }

        Ok(())
    }

    /// Refuse to publish work that could never be verified.
    async fn assert_publishable(&self, conn: &mut Conn, stryde_id: Uuid) -> AppResult<()> {
        let requirements = repo::list_requirements(conn, stryde_id).await?;

        if requirements.is_empty() {
            return Err(AppError::field(
                "requirements",
                "Add at least one requirement, so it is clear what finishing this means.",
            ));
        }

        for requirement in &requirements {
            lifecycle_provider_check(requirement)?;
        }

        Ok(())
    }

    async fn assignee_of(&self, conn: &mut Conn, stryde_id: Uuid) -> AppResult<Option<Uuid>> {
        Ok(crate::modules::assignments::repo::active_assignee(conn, stryde_id).await?)
    }

    /// Begin work on a Stryde the actor holds.
    ///
    /// Goes through the lifecycle rather than only stamping the assignment, so
    /// the status and the assignment cannot disagree: a Stryde left at
    /// `assigned` could never be submitted from.
    pub async fn start_work(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<StrydeViewFull> {
        self.apply_trigger_inner(actor, stryde_id, Trigger::Start, None, None, None)
            .await
    }

    /// Read a Stryde and build the full view for an actor.
    pub async fn view_by_id(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<StrydeViewFull> {
        let mut conn = self.db.acquire().await?;

        let row = repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.assemble(&mut conn, actor, row).await
    }

    /// Read a Stryde by its short public path.
    ///
    /// One way to address a Stryde, not two. A value that is not shaped like a
    /// path is refused before the query, so a request that cannot succeed costs
    /// nothing.
    pub async fn view_by_path(&self, actor: &Actor, path: &str) -> AppResult<StrydeViewFull> {
        if !crate::modules::strydes::path::is_path(path) {
            return Err(AppError::not_found("No such Stryde."));
        }

        let mut conn = self.db.acquire().await?;

        let row = repo::find_row_by_path(&mut conn, path)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.assemble(&mut conn, actor, row).await
    }

    /// Read a Stryde, refusing one the actor may not see.
    ///
    /// A draft belongs to its author and its organization. An unlisted Stryde is
    /// reachable by link but not listed. Anything else is public.
    pub async fn view_visible(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<StrydeViewFull> {
        let mut conn = self.db.acquire().await?;

        let row = repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;
        let assignee = self.assignee_of(&mut conn, stryde_id).await?;

        let viewer = actor.acting_user();

        crate::authz::policy::authorize(
            actor,
            Action::StrydeRead,
            &resource_of(&row, actor, assignee.is_some() && assignee == viewer),
            &context,
        )?;

        // A draft is not merely unreadable by strangers, it is unlisted even for
        // members of the owning organization who are not its author.
        if row.stryde.status == StrydeStatus::Draft
            && actor.acting_user() != Some(row.stryde.created_by)
            && !actor.is_platform_admin()
        {
            let role = context.role_in(row.organization_id);
            if !role.map(|role| role.is_owner()).unwrap_or(false) {
                return Err(hidden());
            }
        }

        self.assemble(&mut conn, actor, row).await
    }

    async fn assemble(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: StrydeRow,
    ) -> AppResult<StrydeViewFull> {
        let context = organizations::authz_context(conn, actor, row.organization_id).await?;

        let slots_remaining =
            crate::modules::assignments::repo::remaining_capacity(conn, &row.stryde).await?;

        let assignee = self.assignee_of(conn, row.stryde.id).await?;
        let viewer = actor.acting_user();

        let has_applied = match viewer {
            Some(user_id) => {
                crate::modules::applications::repo::has_live_application(
                    conn,
                    row.stryde.id,
                    user_id,
                )
                .await?
            }
            None => false,
        };

        Ok(StrydeViewFull::build(
            &row,
            slots_remaining,
            actor,
            &context,
            assignee.is_some() && assignee == viewer,
            has_applied,
        ))
    }

    pub async fn requirements(&self, stryde_id: Uuid) -> AppResult<Vec<RequirementView>> {
        let mut conn = self.db.acquire().await?;

        Ok(repo::list_requirements(&mut conn, stryde_id)
            .await?
            .iter()
            .map(RequirementView::from)
            .collect())
    }

    /// The activity timeline, filtered to what the viewer may see.
    pub async fn timeline(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        limit: i64,
    ) -> AppResult<Vec<activity::ActivityEntry>> {
        let row = {
            let mut conn = self.db.acquire().await?;
            repo::find_row(&mut conn, stryde_id)
                .await?
                .ok_or_else(hidden)?
        };

        let mut conn = self.db.acquire().await?;

        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;

        // A participant sees the parts that name them; a stranger sees only the
        // public half.
        let is_participant = context.is_member_of(row.organization_id)
            || actor.acting_user() == Some(row.stryde.created_by)
            || self.assignee_of(&mut conn, stryde_id).await? == actor.acting_user();

        Ok(activity::list(&mut conn, stryde_id, limit, is_participant).await?)
    }

    /// Discover published work.
    pub async fn search(&self, actor: &Actor, query: SearchQuery) -> AppResult<StrydePage> {
        let (limit, cursor) =
            crate::platform::pagination::resolve(query.limit, query.cursor.as_deref())?;

        let statuses = match &query.status {
            Some(raw) => parse_statuses(raw)?,
            None => repo::BROWSABLE.to_vec(),
        };

        let sort = Sort::parse(query.sort.as_deref());

        let mut conn = self.db.acquire().await?;

        // Unlisted work is only included for a member of the organization that
        // owns it. Asking for it is not enough.
        let include_unlisted = match (
            query.include_unlisted,
            query.organization_id,
            actor.acting_user(),
        ) {
            (Some(true), Some(organization_id), Some(user_id)) => {
                organizations::repo::role_of(&mut conn, organization_id, user_id)
                    .await?
                    .is_some()
            }
            _ => false,
        };

        let filter = Filter {
            project_id: query.project_id,
            organization_id: query.organization_id,
            kind: query.kind,
            statuses,
            application_mode: query.application_mode,
            has_reward: query.has_reward,
            reward_asset: query.reward_asset,
            deadline_after: query.deadline_after,
            search: query
                .q
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
            include_unlisted,
            sort,
            cursor,
            limit,
        };

        let rows = repo::search(&mut conn, &filter).await?;

        // The query fetched one row more than asked for; the page decides whether
        // that means there is more, and which row the cursor names.
        let page = Page::from_items(&rows, limit, |row| repo::sort_key(row, sort));

        let summaries = rows
            .iter()
            .take(limit as usize)
            .map(|row| StrydeSummary {
                id: row.stryde.id,
                path: row.stryde.path.clone(),
                project_slug: row.project_slug.clone(),
                project_name: row.project_name.clone(),
                organization_slug: row.organization_slug.clone(),
                organization_name: row.organization_name.clone(),
                title: row.stryde.title.clone(),
                summary: row.stryde.summary.clone(),
                kind: row.stryde.kind,
                status: row.stryde.status,
                application_mode: row.stryde.application_mode,
                reward: RewardView {
                    asset: row.stryde.reward_asset,
                    amount: row.stryde.reward_amount.clone(),
                    chain_id: row.stryde.reward_chain_id,
                    token_address: row.stryde.reward_token_address.clone(),
                    currency: row.stryde.reward_currency.clone(),
                    display: display_reward(&row.stryde),
                },
                deadline_at: row.stryde.deadline_at,
                published_at: row.stryde.published_at,
                // A listing does not pay for a capacity query per row; the detail
                // view has the exact figure.
                slots_remaining: row.stryde.capacity,
            })
            .collect();

        Ok(StrydePage {
            data: summaries,
            page,
        })
    }

    /// A project's work, for its page.
    ///
    /// A member of the owning organization also sees the work that is not open
    /// yet: a draft, and a published Stryde whose reward is still to be funded.
    /// Without that, publishing a Stryde and leaving its page would lose it —
    /// there is nothing else that links to `pending_funding`.
    pub async fn for_project(
        &self,
        actor: &Actor,
        reference: &organizations::ProjectRef,
        limit: i64,
    ) -> AppResult<Vec<StrydeSummary>> {
        let mut conn = self.db.acquire().await?;

        let project = organizations::repo::find_project_by_ref(&mut conn, reference)
            .await?
            .ok_or_else(|| AppError::not_found("No such project."))?;

        let is_member = match actor.acting_user() {
            Some(user_id) => {
                organizations::repo::role_of(&mut conn, project.organization_id, user_id)
                    .await?
                    .is_some()
            }
            None => false,
        };

        let statuses: Vec<StrydeStatus> = if is_member {
            let mut statuses = vec![StrydeStatus::Draft, StrydeStatus::PendingFunding];
            statuses.extend_from_slice(repo::BROWSABLE);
            statuses
        } else {
            repo::BROWSABLE.to_vec()
        };

        let rows = repo::list_for_project(&mut conn, project.id, &statuses, limit).await?;

        Ok(rows
            .iter()
            .map(|row| StrydeSummary {
                id: row.stryde.id,
                path: row.stryde.path.clone(),
                project_slug: row.project_slug.clone(),
                project_name: row.project_name.clone(),
                organization_slug: row.organization_slug.clone(),
                organization_name: row.organization_name.clone(),
                title: row.stryde.title.clone(),
                summary: row.stryde.summary.clone(),
                kind: row.stryde.kind,
                status: row.stryde.status,
                application_mode: row.stryde.application_mode,
                reward: RewardView {
                    asset: row.stryde.reward_asset,
                    amount: row.stryde.reward_amount.clone(),
                    chain_id: row.stryde.reward_chain_id,
                    token_address: row.stryde.reward_token_address.clone(),
                    currency: row.stryde.reward_currency.clone(),
                    display: display_reward(&row.stryde),
                },
                deadline_at: row.stryde.deadline_at,
                published_at: row.stryde.published_at,
                slots_remaining: row.stryde.capacity,
            })
            .collect())
    }
}

/// Build the authorization resource for a Stryde row.
/// The Stryde facts the policy consults, for a caller that has just locked the
/// row. Shared because a Stryde is authorized about from more than one module,
/// and a second copy of this mapping is a second place for it to drift.
pub(crate) fn resource_of(row: &StrydeRow, actor: &Actor, is_assignee: bool) -> Resource {
    Resource::Stryde(Box::new(StrydeView {
        id: row.stryde.id,
        project_id: row.stryde.project_id,
        organization_id: row.organization_id,
        created_by: row.stryde.created_by,
        assignee_user_id: is_assignee.then(|| actor.acting_user()).flatten(),
        visibility: row.stryde.visibility,
        published: row.stryde.status != StrydeStatus::Draft,
        editable: row.stryde.status.is_editable(),
        claimable: row.stryde.is_claimable(),
        applicable: row.stryde.is_applicable(),
        reward_owed: row.stryde.has_reward() && row.stryde.status.is_payable(),
    }))
}

/// Write a set of requirements, validating each against its provider's contract.
async fn write_requirements(
    conn: &mut Conn,
    stryde_id: Uuid,
    inputs: &[RequirementInput],
) -> AppResult<()> {
    for (position, input) in inputs.iter().enumerate() {
        let method = validate_method(&input.method)?;

        // The `(provider, method)` pair is checked against the catalog, so a
        // Stryde cannot be given a requirement nothing can evaluate.
        lifecycle_provider_check_parts(input.provider, &method)?;

        // The provider owns the shape of its own condition. Validating here rather
        // than at submission is what keeps an unverifiable Stryde unpublished: a
        // creator finds out while configuring, not a contributor after working.
        let params =
            crate::modules::verification::params::validate(input.provider, &method, &input.params)?;

        repo::insert_requirement(
            conn,
            ids::new_id(),
            stryde_id,
            input.provider,
            &method,
            &params,
            input.is_required,
            input.mode,
            position as i32,
        )
        .await?;
    }

    Ok(())
}

/// Whether this build can check a condition.
///
/// Answered from the verification catalog, which is the same table the creator's
/// form is built from. A condition is therefore configurable if and only if
/// something can evaluate it, and the two cannot drift: there is one list.
///
/// Registered unconditionally, including the providers whose OAuth client this
/// deployment may not have configured. Those are different questions: whether a
/// *contributor* can connect an account is a deployment decision, while whether a
/// *condition* exists is a fact about this build. A provider registered only when
/// configured would make the same Stryde valid on one deployment and invalid on
/// another, and would refuse a requirement already attached to published work.
fn supported_providers() -> Vec<VerificationProvider> {
    crate::modules::verification::registry::default_registry().providers()
}

fn lifecycle_provider_check(requirement: &Requirement) -> AppResult<()> {
    lifecycle_provider_check_parts(requirement.provider, &requirement.method)
}

fn lifecycle_provider_check_parts(provider: VerificationProvider, method: &str) -> AppResult<()> {
    if crate::modules::verification::params::is_supported(provider, method) {
        return Ok(());
    }

    if !supported_providers().contains(&provider) {
        return Err(AppError::unprocessable(
            codes::REQUIREMENT_UNSUPPORTED,
            format!("StrydeSpot cannot verify `{provider}` requirements yet."),
        ));
    }

    Err(AppError::unprocessable(
        codes::REQUIREMENT_UNSUPPORTED,
        format!(
            "`{provider}` cannot check `{method}`. Choose one of the conditions StrydeSpot offers for it."
        ),
    ))
}

fn validate_method(method: &str) -> AppResult<String> {
    let method = method.trim().to_lowercase();

    let valid = (3..=50).contains(&method.len())
        && method.starts_with(|c: char| c.is_ascii_lowercase())
        && method
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');

    if !valid {
        return Err(AppError::field(
            "method",
            "A method must be lowercase letters, numbers and underscores.",
        ));
    }

    Ok(method)
}

fn parse_statuses(raw: &str) -> AppResult<Vec<StrydeStatus>> {
    let mut statuses = Vec::new();

    for part in raw
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let status = StrydeStatus::from_db(part).map_err(|_| {
            AppError::field(
                "status",
                format!(
                    "`{part}` is not a Stryde status. Valid values: {}.",
                    StrydeStatus::ALL
                        .iter()
                        .map(|status| status.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        })?;

        statuses.push(status);
    }

    if statuses.is_empty() {
        return Ok(repo::BROWSABLE.to_vec());
    }

    Ok(statuses)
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

/// Hide a private Stryde rather than admit it exists.
fn hidden() -> AppError {
    AppError::not_found("No such Stryde.")
}

/// The settlement stablecoin on Aevum Testnet. Recognised here so a listing can
/// show `$500` rather than `500000000 tokens`.
const AEVUM_TUSD8: &str = "0x456569838f1d43009a91eba4263147afd7233483";

/// A short human-readable reward, for a card.
///
/// Money is presented as an amount of dollars: the settlement asset is a
/// stablecoin, and a contributor deciding whether to apply cares about the value,
/// not the token that carries it. The token itself stays in the stored reward and
/// in the payment flow.
pub(crate) fn display_reward(stryde: &Stryde) -> Option<String> {
    let amount = stryde.reward_amount.as_ref()?;

    // A token amount is an integer in the smallest unit. Rendering it for a
    // human means applying the token's decimals; rendering it verbatim would
    // turn $500 into 500000000.
    if stryde.reward_asset == RewardAsset::Erc20 {
        let is_tusd8 = stryde.reward_chain_id == Some(44005)
            && stryde
                .reward_token_address
                .as_deref()
                .is_some_and(|address| address.eq_ignore_ascii_case(AEVUM_TUSD8));

        if is_tusd8 {
            return Some(format!(
                "${}",
                format_money(format_units(amount, 6).as_str())
            ));
        }

        return Some(format!("{amount} tokens"));
    }

    match stryde.reward_asset {
        RewardAsset::None => None,
        RewardAsset::Fiat => {
            let currency = stryde.reward_currency.as_deref().unwrap_or("");
            if currency.eq_ignore_ascii_case("USD") || currency.is_empty() {
                return Some(format!("${}", format_money(amount)));
            }
            Some(format!("{amount} {currency}"))
        }
        RewardAsset::Native => {
            let unit = stryde
                .reward_chain_id
                .and_then(|id| crate::http::chains::chain_by_id(id as u64))
                .map(|chain| chain.native_currency.symbol)
                .unwrap_or("");
            if unit.is_empty() {
                Some(amount.clone())
            } else {
                Some(format!("{amount} {unit}"))
            }
        }
        RewardAsset::Erc20 => unreachable!("handled above"),
    }
}

/// An amount of money with whole cents, once there is a fractional part.
fn format_money(units: &str) -> String {
    match units.split_once('.') {
        Some((_, fraction)) if fraction.len() >= 2 => units.to_string(),
        Some((whole, fraction)) => format!("{whole}.{fraction:0<2}"),
        None => units.to_string(),
    }
}

/// Render a smallest-unit amount with decimals, trimming trailing zeroes.
fn format_units(amount: &str, decimals: usize) -> String {
    if decimals == 0 {
        return amount.to_string();
    }

    let mut digits = amount.to_string();
    if digits.len() <= decimals {
        digits = format!("{}{}", "0".repeat(decimals + 1 - digits.len()), digits);
    }

    let (whole, fraction) = digits.split_at(digits.len() - decimals);
    let fraction = fraction.trim_end_matches('0');

    if fraction.is_empty() {
        whole.to_string()
    } else {
        format!("{whole}.{fraction}")
    }
}

fn describe_transition(trigger: Trigger, note: Option<&str>) -> String {
    let base = match trigger {
        Trigger::Publish => "Published".to_string(),
        Trigger::Relist => "Listed again".to_string(),
        Trigger::Pause => "Paused".to_string(),
        Trigger::Resume => "Reopened".to_string(),
        Trigger::Cancel => "Cancelled".to_string(),
        Trigger::Assign => "Assigned".to_string(),
        Trigger::Claim => "Claimed".to_string(),
        Trigger::Unassign => "Released".to_string(),
        Trigger::Start => "Started".to_string(),
        Trigger::Submit | Trigger::Resubmit => "Submitted work".to_string(),
        Trigger::RequestChanges => "Requested changes".to_string(),
        Trigger::Approve => "Approved".to_string(),
        Trigger::Reject => "Rejected".to_string(),
        Trigger::Expire => "Expired".to_string(),
        Trigger::ReleasePayment => "Releasing payment".to_string(),
        Trigger::ConfirmFunding => "Opened for contributors".to_string(),
        Trigger::Complete => "Completed".to_string(),
        Trigger::FailSettlement | Trigger::RaiseDispute => "Disputed".to_string(),
        Trigger::ResolveForContributor => "Resolved for the contributor".to_string(),
        Trigger::ResolveAgainst => "Resolved against the contributor".to_string(),
        Trigger::Reopen => "Reopened".to_string(),
        Trigger::BeginValidation => "Reviewing".to_string(),
    };

    match note {
        Some(note) if !note.trim().is_empty() => format!("{base}: {}", note.trim()),
        _ => base,
    }
}

fn activity_kind_for(trigger: Trigger) -> ActivityKind {
    match trigger {
        Trigger::Publish => ActivityKind::Published,
        Trigger::Relist => ActivityKind::Relisted,
        Trigger::Pause => ActivityKind::Paused,
        Trigger::Resume => ActivityKind::Resumed,
        Trigger::Cancel => ActivityKind::Cancelled,
        Trigger::Expire => ActivityKind::Expired,
        Trigger::Assign => ActivityKind::Assigned,
        Trigger::Claim => ActivityKind::Assigned,
        Trigger::Unassign => ActivityKind::Unassigned,
        Trigger::Start => ActivityKind::Started,
        Trigger::Submit | Trigger::Resubmit => ActivityKind::Submitted,
        Trigger::RequestChanges => ActivityKind::ChangesRequested,
        Trigger::Approve => ActivityKind::Approved,
        Trigger::Reject => ActivityKind::Rejected,
        Trigger::RaiseDispute | Trigger::FailSettlement => ActivityKind::Disputed,
        Trigger::Complete | Trigger::ResolveForContributor => ActivityKind::Completed,
        Trigger::ResolveAgainst => ActivityKind::Cancelled,
        Trigger::Reopen => ActivityKind::Relisted,
        // Automatic steps are not separate events on a timeline; the trigger that
        // caused them is.
        Trigger::BeginValidation => ActivityKind::Submitted,
        Trigger::ReleasePayment => ActivityKind::Approved,
        // The funding itself is recorded by the escrow module; this entry is the
        // work becoming available, which is what a reader of the timeline cares
        // about.
        Trigger::ConfirmFunding => ActivityKind::Resumed,
    }
}

async fn append_event(
    conn: &mut Conn,
    event_type: EventType,
    stryde: &Stryde,
    actor: &Actor,
    payload: serde_json::Value,
) -> AppResult<()> {
    crate::platform::events::append(
        conn,
        DomainEventDraft::new(
            event_type,
            AggregateType::Stryde,
            stryde.id,
            activity::actor_ref(actor),
            payload,
        ),
    )
    .await?;

    Ok(())
}

// ─── Validation ───────────────────────────────────────────────────────────────

/// A request that has been checked and can be written.
///
/// Construction is the validation, so a validated value cannot be built from an
/// invalid request and the write path has nothing left to check.
struct ValidatedStryde {
    title: String,
    summary: Option<String>,
    description: Option<String>,
    kind: StrydeKind,
    visibility: Visibility,
    application_mode: ApplicationMode,
    capacity: i32,
    reward_asset: RewardAsset,
    reward_amount: Option<String>,
    reward_chain_id: Option<i64>,
    reward_token_address: Option<String>,
    reward_currency: Option<String>,
    deadline_at: Option<DateTime<Utc>>,
    update: StrydeUpdate,
}

impl ValidatedStryde {
    fn from_create(request: &CreateStrydeRequest) -> AppResult<Self> {
        let title = validate_title(&request.title)?;
        let summary = validate_optional(&request.summary, 280, "summary")?;
        let description = validate_optional(&request.description, 20000, "description")?;
        let capacity = validate_capacity(request.capacity)?;

        let reward = RewardRules::resolve(
            request.reward_asset,
            request.reward_amount.as_deref(),
            request.reward_chain_id,
            request.reward_token_address.as_deref(),
            request.reward_currency.as_deref(),
        )?;

        validate_deadline(request.deadline_at)?;

        Ok(Self {
            title,
            summary,
            description,
            kind: request.kind,
            visibility: request.visibility,
            application_mode: request.application_mode,
            capacity,
            reward_asset: reward.asset,
            reward_amount: reward.amount,
            reward_chain_id: reward.chain_id,
            reward_token_address: reward.token_address,
            reward_currency: reward.currency,
            deadline_at: request.deadline_at,
            update: StrydeUpdate::default(),
        })
    }

    /// Apply a patch on top of the stored row.
    ///
    /// The reward fields are resolved as a whole from the merged result rather
    /// than field by field, because the database enforces the four assets as one
    /// invariant and a patch that changed only the asset could otherwise leave a
    /// combination the constraint refuses.
    fn merge(current: &Stryde, request: &UpdateStrydeRequest) -> AppResult<Self> {
        let title = match &request.title {
            Some(title) => validate_title(title)?,
            None => current.title.clone(),
        };

        let kind = request.kind.unwrap_or(current.kind);
        let visibility = request.visibility.unwrap_or(current.visibility);
        let application_mode = request.application_mode.unwrap_or(current.application_mode);

        let capacity = match request.capacity {
            Some(capacity) => validate_capacity(capacity)?,
            None => current.capacity,
        };

        // A patch that says nothing about the reward leaves the stored one
        // exactly as it is. Re-resolving it would make an existing row un-editable
        // the moment a network leaves the platform: the amount is still valid
        // data, but the chain it names is no longer served, and renaming a title
        // has no business being refused for that.
        //
        // A patch that does touch the reward is resolved as a whole, as before,
        // so a new combination still cannot be half-applied.
        let touches_reward = request.reward_asset.is_some()
            || request.reward_amount.is_some()
            || request.reward_chain_id.is_some()
            || request.reward_token_address.is_some()
            || request.reward_currency.is_some();

        let reward = if touches_reward {
            let reward_asset = request.reward_asset.unwrap_or(current.reward_asset);

            let amount = request
                .reward_amount
                .clone()
                .or_else(|| current.reward_amount.clone());
            let chain_id = request.reward_chain_id.or(current.reward_chain_id);
            let token_address = request
                .reward_token_address
                .clone()
                .or_else(|| current.reward_token_address.clone());
            let currency = request
                .reward_currency
                .clone()
                .or_else(|| current.reward_currency.clone());

            RewardRules::resolve(
                reward_asset,
                amount.as_deref(),
                chain_id,
                token_address.as_deref(),
                currency.as_deref(),
            )?
        } else {
            RewardRules {
                asset: current.reward_asset,
                amount: current.reward_amount.clone(),
                chain_id: current.reward_chain_id,
                token_address: current.reward_token_address.clone(),
                currency: current.reward_currency.clone(),
            }
        };

        let deadline_at = if request.clear_deadline {
            None
        } else {
            request.deadline_at.or(current.deadline_at)
        };

        validate_deadline(deadline_at)?;

        let summary = match &request.summary {
            Some(value) => Some(validate_optional(&Some(value.clone()), 280, "summary")?),
            None => Some(current.summary.clone()),
        };

        let description = match &request.description {
            Some(value) => Some(validate_optional(
                &Some(value.clone()),
                20000,
                "description",
            )?),
            None => Some(current.description.clone()),
        };

        let update = StrydeUpdate {
            title: Some(title.clone()),
            summary,
            description,
            kind: Some(kind),
            visibility: Some(visibility),
            application_mode: Some(application_mode),
            capacity: Some(capacity),
            reward_asset: Some(reward.asset),
            reward_amount: Some(reward.amount.clone()),
            reward_chain_id: Some(reward.chain_id),
            reward_token_address: Some(reward.token_address.clone()),
            reward_currency: Some(reward.currency.clone()),
            deadline_at: Some(deadline_at),
            clear_deadline: request.clear_deadline,
        };

        Ok(Self {
            title,
            summary: None,
            description: None,
            kind,
            visibility,
            application_mode,
            capacity,
            reward_asset: reward.asset,
            reward_amount: reward.amount,
            reward_chain_id: reward.chain_id,
            reward_token_address: reward.token_address,
            reward_currency: reward.currency,
            deadline_at,
            update,
        })
    }

    fn into_new_stryde(self) -> NewStryde {
        NewStryde {
            project_id: Uuid::nil(),
            created_by: Uuid::nil(),
            title: self.title,
            summary: self.summary,
            description: self.description,
            kind: self.kind,
            visibility: self.visibility,
            application_mode: self.application_mode,
            capacity: self.capacity,
            reward_asset: self.reward_asset,
            reward_amount: self.reward_amount,
            reward_chain_id: self.reward_chain_id,
            reward_token_address: self.reward_token_address,
            reward_currency: self.reward_currency,
            deadline_at: self.deadline_at,
        }
    }
}

/// The reward, resolved as one value.
struct RewardRules {
    asset: RewardAsset,
    amount: Option<String>,
    chain_id: Option<i64>,
    token_address: Option<String>,
    currency: Option<String>,
}

impl RewardRules {
    /// Apply the same rule the `strydes_reward_complete` constraint enforces,
    /// so an invalid combination is a field error naming the problem rather than
    /// a constraint violation naming a constraint.
    fn resolve(
        asset: RewardAsset,
        amount: Option<&str>,
        chain_id: Option<i64>,
        token_address: Option<&str>,
        currency: Option<&str>,
    ) -> AppResult<Self> {
        let amount = amount.map(str::trim).filter(|value| !value.is_empty());

        match asset {
            RewardAsset::None => {
                if amount.is_some() {
                    return Err(AppError::field(
                        "reward_amount",
                        "Remove the amount, or choose what the reward is paid in.",
                    ));
                }

                Ok(Self {
                    asset,
                    amount: None,
                    chain_id: None,
                    token_address: None,
                    currency: None,
                })
            }
            RewardAsset::Native => {
                let amount = require_amount(amount)?;
                let chain_id = require_chain(chain_id)?;

                Ok(Self {
                    asset,
                    amount: Some(amount),
                    chain_id: Some(chain_id),
                    token_address: None,
                    currency: None,
                })
            }
            RewardAsset::Erc20 => {
                let amount = require_amount(amount)?;
                let chain_id = require_chain(chain_id)?;

                let token_address = token_address
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        AppError::field(
                            "reward_token_address",
                            "Say which token the reward is paid in.",
                        )
                    })?;

                let token_address = crate::platform::crypto::address_to_string(
                    crate::platform::crypto::normalize_address(token_address)?,
                );

                Ok(Self {
                    asset,
                    amount: Some(amount),
                    chain_id: Some(chain_id),
                    token_address: Some(token_address),
                    currency: None,
                })
            }
            RewardAsset::Fiat => {
                let amount = require_amount(amount)?;

                let currency = currency
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        AppError::field("reward_currency", "Say which currency the reward is in.")
                    })?
                    .to_uppercase();

                if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_alphabetic()) {
                    return Err(AppError::field(
                        "reward_currency",
                        "Use a three-letter currency code, such as USD.",
                    ));
                }

                Ok(Self {
                    asset,
                    amount: Some(amount),
                    chain_id: None,
                    token_address: None,
                    currency: Some(currency),
                })
            }
        }
    }
}

/// Validate a decimal amount and check it fits the asset's precision.
fn require_amount(amount: Option<&str>) -> AppResult<String> {
    let amount = amount
        .ok_or_else(|| AppError::field("reward_amount", "Say how much the reward is worth."))?;

    if amount.starts_with('-') || amount.starts_with('+') {
        return Err(AppError::field(
            "reward_amount",
            "A reward must be a positive amount.",
        ));
    }

    // The column is `numeric(78, 0)`. Refusing here turns an amount the
    // database cannot hold into a field error rather than a failed insert.
    if amount.len() > 78 {
        return Err(AppError::field(
            "reward_amount",
            "That amount is too large.",
        ));
    }

    let (whole, fraction) = match amount.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (amount, None),
    };

    if whole.is_empty() || !whole.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::field(
            "reward_amount",
            "A reward must be a number, written as digits.",
        ));
    }

    if let Some(fraction) = fraction
        && (fraction.is_empty() || !fraction.chars().all(|c| c.is_ascii_digit()))
    {
        return Err(AppError::field(
            "reward_amount",
            "A reward must be a number, written as digits.",
        ));
    }

    if whole.trim_start_matches('0').is_empty() && fraction.unwrap_or("0").chars().all(|c| c == '0')
    {
        return Err(AppError::field(
            "reward_amount",
            "A reward must be greater than zero.",
        ));
    }

    // A whole number in the smallest unit, because that is what the column
    // stores: a decimal point would be a figure the schema cannot hold, and for
    // a token it is a value no transfer could express.
    if fraction.is_some() {
        return Err(AppError::field(
            "reward_amount",
            "Give the amount as a whole number in the smallest unit — no decimal point.",
        ));
    }

    Ok(amount.to_string())
}

fn require_chain(chain_id: Option<i64>) -> AppResult<i64> {
    let chain_id = chain_id.ok_or_else(|| {
        AppError::field(
            "reward_chain_id",
            "Say which network the reward is paid on.",
        )
    })?;

    if chain_id <= 0 {
        return Err(AppError::field(
            "reward_chain_id",
            "That is not a valid network.",
        ));
    }

    if !crate::http::chains::is_supported(chain_id as u64) {
        return Err(AppError::field(
            "reward_chain_id",
            "StrydeSpot does not pay on that network yet.",
        ));
    }

    Ok(chain_id)
}

fn validate_title(raw: &str) -> AppResult<String> {
    let title = raw.trim().to_string();

    if title.chars().count() < 8 {
        return Err(AppError::field(
            "title",
            "Give this at least eight characters, so it is clear what the work is.",
        ));
    }

    if title.chars().count() > 160 {
        return Err(AppError::field(
            "title",
            "A title may be at most 160 characters.",
        ));
    }

    Ok(title)
}

fn validate_capacity(capacity: i32) -> AppResult<i32> {
    if capacity < 1 {
        return Err(AppError::field(
            "capacity",
            "At least one contributor must be able to take this on.",
        ));
    }

    if capacity > 1000 {
        return Err(AppError::field(
            "capacity",
            "A single Stryde may not take on more than 1000 contributors.",
        ));
    }

    Ok(capacity)
}

fn validate_deadline(deadline: Option<DateTime<Utc>>) -> AppResult<()> {
    if let Some(deadline) = deadline
        && deadline <= Utc::now()
    {
        // Compared against the wall clock rather than the injected one: a
        // deadline in the past is a person mistyping a date, and the check is
        // about plausibility rather than about business rules.
        return Err(AppError::field(
            "deadline_at",
            "A deadline has to be in the future.",
        ));
    }

    Ok(())
}

fn validate_optional(value: &Option<String>, max: usize, field: &str) -> AppResult<Option<String>> {
    match value {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();

            if trimmed.is_empty() {
                return Ok(None);
            }

            if trimmed.chars().count() > max {
                return Err(AppError::field(
                    field,
                    format!("A {field} may be at most {max} characters."),
                ));
            }

            Ok(Some(trimmed.to_string()))
        }
    }
}

/// Give work back, returning the Stryde to the pool.
///
/// The assignment is closed and the status moves in one transaction, because a
/// Stryde that says `open` while somebody still holds an assignment would let a
/// second contributor be counted against a slot that is already taken.
pub async fn release_work(db: &Db, actor: &Actor, stryde_id: Uuid, user_id: Uuid) -> AppResult<()> {
    let service = StrydeService::new(db.clone(), Arc::new(crate::platform::clock::SystemClock));

    service
        .apply_trigger_inner(
            actor,
            stryde_id,
            Trigger::Unassign,
            None,
            None,
            Some(user_id),
        )
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> CreateStrydeRequest {
        serde_json::from_str(json).expect("parses")
    }

    /// A row written when the platform still served another network.
    fn legacy_stryde() -> Stryde {
        Stryde {
            id: Uuid::nil(),
            path: "aaaaaaaa".to_string(),
            project_id: Uuid::nil(),
            created_by: Uuid::nil(),
            title: "Merge a pull request".to_string(),
            summary: None,
            description: None,
            kind: StrydeKind::Task,
            status: StrydeStatus::Open,
            visibility: Visibility::Public,
            application_mode: ApplicationMode::Open,
            capacity: 1,
            reward_asset: RewardAsset::Native,
            reward_amount: Some("500".to_string()),
            reward_chain_id: Some(968),
            reward_token_address: None,
            reward_currency: None,
            deadline_at: None,
            published_at: None,
            assigned_at: None,
            submitted_at: None,
            completed_at: None,
            cancelled_at: None,
            version: 1,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn renaming_a_stryde_keeps_a_reward_on_a_retired_network() {
        let request = UpdateStrydeRequest {
            title: Some("Merge a pull request carefully".to_string()),
            ..Default::default()
        };

        let merged = ValidatedStryde::merge(&legacy_stryde(), &request)
            .expect("a title change does not touch the reward");

        assert_eq!(merged.reward_asset, RewardAsset::Native);
        assert_eq!(merged.reward_amount.as_deref(), Some("500"));
        assert_eq!(merged.reward_chain_id, Some(968));
    }

    #[test]
    fn changing_a_reward_on_a_retired_network_still_has_to_move_it() {
        let request = UpdateStrydeRequest {
            reward_amount: Some("600".to_string()),
            ..Default::default()
        };

        assert!(
            ValidatedStryde::merge(&legacy_stryde(), &request).is_err(),
            "a reward that is being changed has to name a network we serve"
        );
    }

    /// `serde_json::Value`'s default is `Null`, which is a different thing from
    /// an empty object and would be stored as one.
    #[test]
    fn an_absent_requirement_params_defaults_to_an_object() {
        let request = parse(
            r#"{"title":"A valid title here","kind":"task","requirements":[{"provider":"human","method":"manual_approval"}]}"#,
        );

        assert_eq!(request.requirements[0].params, serde_json::json!({}));
        assert!(request.requirements[0].params.is_object());
    }

    #[test]
    fn a_requirement_defaults_to_required_and_automatic() {
        let request = parse(
            r#"{"title":"A valid title here","kind":"task","requirements":[{"provider":"human","method":"manual_approval"}]}"#,
        );

        assert!(request.requirements[0].is_required);
        assert_eq!(request.requirements[0].mode, RequirementMode::Automatic);
    }

    #[test]
    fn a_title_has_to_say_something() {
        assert!(validate_title("short").is_err());
        assert!(validate_title("Add wallet connect").is_ok());
        assert!(validate_title(&"a".repeat(161)).is_err());
    }

    #[test]
    fn capacity_is_bounded_at_both_ends() {
        assert!(validate_capacity(0).is_err());
        assert!(validate_capacity(-1).is_err());
        assert!(validate_capacity(1).is_ok());
        assert!(validate_capacity(1001).is_err());
    }

    #[test]
    fn a_deadline_in_the_past_is_refused() {
        let past = Utc::now() - chrono::Duration::hours(1);
        assert!(validate_deadline(Some(past)).is_err());
        assert!(validate_deadline(Some(Utc::now() + chrono::Duration::hours(1))).is_ok());
        assert!(validate_deadline(None).is_ok());
    }

    /// The reward is resolved as one value, because the database enforces the
    /// four assets as one invariant.
    #[test]
    fn a_reward_needs_an_amount_and_a_network() {
        assert!(RewardRules::resolve(RewardAsset::None, None, None, None, None).is_ok());
        assert!(RewardRules::resolve(RewardAsset::Native, None, Some(44005), None, None).is_err());
        assert!(RewardRules::resolve(RewardAsset::Native, Some("5"), None, None, None).is_err());
        assert!(
            RewardRules::resolve(RewardAsset::Native, Some("5"), Some(44005), None, None).is_ok()
        );
    }

    #[test]
    fn an_amount_beyond_the_column_is_refused() {
        assert!(require_amount(Some(&"9".repeat(79))).is_err());
        assert!(require_amount(Some(&"9".repeat(78))).is_ok());
    }

    #[test]
    fn an_amount_may_not_be_negative_or_fractional() {
        for bad in ["-5", "+5", "1.5", "abc", "0", ""] {
            assert!(
                RewardRules::resolve(RewardAsset::Native, Some(bad), Some(44005), None, None)
                    .is_err(),
                "{bad} should be refused"
            );
        }

        assert!(
            RewardRules::resolve(RewardAsset::Native, Some("500"), Some(44005), None, None).is_ok()
        );
    }

    #[test]
    fn a_reward_on_an_unsupported_network_is_refused() {
        // Ethereum mainnet is not a StrydeSpot chain.
        assert!(RewardRules::resolve(RewardAsset::Native, Some("5"), Some(1), None, None).is_err());
    }

    #[test]
    fn a_token_reward_needs_a_token_address() {
        assert!(
            RewardRules::resolve(RewardAsset::Erc20, Some("5"), Some(44005), None, None).is_err()
        );
        assert!(
            RewardRules::resolve(
                RewardAsset::Erc20,
                Some("5"),
                Some(44005),
                Some("0xabc0000000000000000000000000000000000001"),
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn a_fiat_reward_needs_a_three_letter_currency() {
        assert!(RewardRules::resolve(RewardAsset::Fiat, Some("50000"), None, None, None).is_err());
        assert!(
            RewardRules::resolve(RewardAsset::Fiat, Some("50000"), None, None, Some("usd")).is_ok()
        );

        let resolved =
            RewardRules::resolve(RewardAsset::Fiat, Some("50000"), None, None, Some("usd"))
                .expect("resolves");
        assert_eq!(
            resolved.currency.as_deref(),
            Some("USD"),
            "a currency code is stored uppercase, matching the constraint"
        );

        assert!(
            RewardRules::resolve(
                RewardAsset::Fiat,
                Some("50000"),
                None,
                None,
                Some("dollars")
            )
            .is_err()
        );
    }

    #[test]
    fn an_amount_with_no_reward_is_refused_rather_than_ignored() {
        // Silently dropping it would leave the author believing there is a
        // reward when there is not.
        assert!(RewardRules::resolve(RewardAsset::None, Some("500"), None, None, None).is_err());
    }

    #[test]
    fn a_status_filter_lists_the_valid_values_when_it_is_wrong() {
        let error = parse_statuses("almost-open").expect_err("must be refused");
        assert!(error.detail().contains("open"));
    }

    #[test]
    fn an_omitted_status_filter_means_the_browsable_states() {
        let statuses = parse_statuses("").expect("resolves");
        assert_eq!(statuses, repo::BROWSABLE.to_vec());
    }

    #[test]
    fn a_draft_is_never_browsable() {
        assert!(
            !repo::BROWSABLE.contains(&StrydeStatus::Draft),
            "unfinished work must not appear in discovery"
        );
        assert!(!repo::BROWSABLE.contains(&StrydeStatus::Completed));
    }

    #[test]
    fn token_amounts_render_with_their_decimals() {
        assert_eq!(format_units("1", 6), "0.000001");
        assert_eq!(format_units("1000000", 6), "1");
        assert_eq!(format_units("1500000", 6), "1.5");
        assert_eq!(format_units("1000000000000000000", 18), "1");
    }
}
