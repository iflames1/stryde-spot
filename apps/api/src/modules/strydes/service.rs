//! Stryde use cases.
//!
//! A Stryde is created as a funded draft, opened when its reward is locked, and
//! completed when every place has been paid. Everything about one contributor's
//! progress lives on their submission; this module only owns the Stryde, its
//! terms and its four transitions.

use std::collections::HashSet;
use std::str::FromStr;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::authz::{Action, Actor, AuthzContext, Resource, StrydeView};
use crate::domain::{
    ActivityKind, ApplicationMode, RequirementMode, RequirementPolicy, ReviewMode, RewardAsset,
    StrydeKind, StrydeStatus, VerificationProvider, Visibility,
};
use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::organizations;
use crate::modules::strydes::domain::{self as lifecycle, Trigger};
use crate::modules::strydes::repo::{
    self, Filter, NewStryde, Requirement, Sort, Stryde, StrydeRow, StrydeUpdate,
};
use crate::modules::wallets::repo as wallets_repo;
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::events::{AggregateType, DomainEventDraft, EventType};
use crate::platform::ids;
use crate::platform::pagination::Page;

/// The whole Stryde, as a client reads it.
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
    pub application_mode: ApplicationMode,
    pub visibility: Visibility,
    /// How a delivered submission is decided.
    pub review_mode: ReviewMode,
    /// How many places the reward funds.
    pub capacity: i32,
    /// How many places are allocated or paid.
    pub slots_filled: i32,
    /// How many places remain.
    pub slots_remaining: i32,
    pub reward: RewardView,
    pub deadline_at: Option<DateTime<Utc>>,
    pub published_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub viewer: ViewerState,
    /// The lifecycle actions this viewer may take. Cancellation is deliberately
    /// not here: it is a refund flow with its own endpoint.
    pub available_triggers: Vec<Trigger>,
}

/// The reward for one place, and the total the funder locked.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RewardView {
    pub asset: RewardAsset,
    /// A decimal string in the smallest unit. Never a number.
    pub amount: Option<String>,
    pub chain_id: Option<i64>,
    pub token_address: Option<String>,
    pub currency: Option<String>,
    /// A short human-readable form for one place, e.g. `$500`.
    pub display: Option<String>,
    /// A short human-readable form for every place, e.g. `$1,500`.
    pub total_display: Option<String>,
}

/// What the requesting actor has to do with this Stryde.
#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct ViewerState {
    pub can_edit: bool,
    pub can_publish: bool,
    pub can_pause: bool,
    /// Whether this viewer may decide submissions.
    pub can_review: bool,
    /// Whether this viewer may cancel (and refund) this Stryde.
    pub can_cancel: bool,
    /// Whether this viewer has delivered work here.
    pub is_contributor: bool,
    /// Whether this viewer has a submission waiting for a decision.
    pub has_live_submission: bool,
    /// Whether the viewer is signed in at all.
    pub signed_in: bool,
    /// Whether the viewer has a wallet that could receive a payout. A
    /// contributor is asked for one before submitting.
    pub has_payout_wallet: bool,
}

impl StrydeViewFull {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        row: &StrydeRow,
        slots_filled: i32,
        actor: &Actor,
        context: &AuthzContext,
        viewer: ViewerState,
    ) -> Self {
        let stryde = &row.stryde;

        let resource = Resource::Stryde(Box::new(StrydeView {
            id: stryde.id,
            project_id: stryde.project_id,
            organization_id: row.organization_id,
            created_by: stryde.created_by,
            visibility: stryde.visibility,
            published: stryde.status != StrydeStatus::Draft,
            editable: stryde.status.is_editable(),
            accepts_submissions: stryde.accepts_submissions(),
            viewer_is_contributor: viewer.is_contributor,
        }));

        let allowed = |action: Action| {
            crate::authz::policy::authorize(actor, action, &resource, context).is_ok()
        };

        let available_triggers = lifecycle::available_triggers(stryde.status)
            .into_iter()
            // Cancellation runs through the refund flow, not the generic
            // transition endpoint, so it is never offered as a bare button.
            .filter(|trigger| !matches!(trigger, Trigger::Cancel))
            .filter(|trigger| match trigger.required_action() {
                Some(action) => allowed(action),
                None => false,
            })
            .collect();

        let remaining = (stryde.capacity - slots_filled).max(0);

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
            application_mode: stryde.application_mode,
            visibility: stryde.visibility,
            review_mode: stryde.review_mode,
            capacity: stryde.capacity,
            slots_filled,
            slots_remaining: remaining,
            reward: RewardView {
                asset: stryde.reward_asset,
                amount: stryde.reward_amount.clone(),
                chain_id: stryde.reward_chain_id,
                token_address: stryde.reward_token_address.clone(),
                currency: stryde.reward_currency.clone(),
                display: display_reward(stryde),
                total_display: display_total(stryde),
            },
            deadline_at: stryde.deadline_at,
            published_at: stryde.published_at,
            completed_at: stryde.completed_at,
            version: stryde.version,
            created_at: stryde.created_at,
            viewer,
            available_triggers,
        }
    }
}

/// A compact form for a listing.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StrydeSummary {
    pub id: Uuid,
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
    pub review_mode: ReviewMode,
    pub capacity: i32,
    pub reward: RewardView,
    pub deadline_at: Option<DateTime<Utc>>,
    pub published_at: Option<DateTime<Utc>>,
}

/// A requirement as returned to a client.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RequirementView {
    pub id: Uuid,
    pub provider: VerificationProvider,
    pub method: String,
    pub params: serde_json::Value,
    pub is_required: bool,
    pub mode: RequirementMode,
    /// What the contributor has to do, in one sentence.
    pub summary: String,
    /// Whether a provider settles this or a person does.
    pub automatic: bool,
    /// Whether the contributor has to supply a link for this check.
    pub requires_evidence: bool,
    pub connection_required: Option<crate::domain::ConnectionProvider>,
    pub required_access: Vec<String>,
    /// The permission identifiers a connection needs, so a client can ask for
    /// exactly those instead of mapping the words above back to identifiers.
    pub required_scopes: Vec<String>,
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
            requires_evidence: crate::modules::verification::params::requires_evidence(
                provider, method,
            ),
            connection_required: connection,
            required_scopes: match connection {
                Some(_) => crate::modules::verification::params::required_scopes(provider, method)
                    .iter()
                    .map(|scope| scope.to_string())
                    .collect(),
                None => Vec::new(),
            },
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

/// Create a Stryde and fund it.
///
/// The reward is mandatory and always settled in the escrowed token. The wallet
/// named here must already be linked to the caller; the handler prepares the
/// escrow task immediately afterwards with the same address.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateStrydeRequest {
    pub title: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub kind: StrydeKind,
    pub application_mode: ApplicationMode,
    #[serde(default = "default_visibility")]
    pub visibility: Visibility,
    /// How many places the reward funds.
    #[serde(default = "one")]
    pub capacity: i32,
    /// The reward for one place, as a whole number in the smallest unit.
    pub reward_amount: String,
    pub reward_chain_id: Option<i64>,
    pub reward_token_address: Option<String>,
    /// The wallet the organization will fund from. Must be linked to the caller.
    pub funder_address: String,
    pub deadline_at: Option<DateTime<Utc>>,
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

fn one() -> i32 {
    1
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateStrydeRequest {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub kind: Option<StrydeKind>,
    pub application_mode: Option<ApplicationMode>,
    pub visibility: Option<Visibility>,
    pub capacity: Option<i32>,
    pub reward_amount: Option<String>,
    pub reward_chain_id: Option<i64>,
    pub reward_token_address: Option<String>,
    pub deadline_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub clear_deadline: bool,
    /// Present replaces the whole requirement set.
    pub requirements: Option<Vec<RequirementInput>>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct TransitionRequest {
    pub trigger: Trigger,
    pub version: i32,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CancelRequest {
    /// The version the client last saw.
    pub version: i32,
}

#[derive(Debug, Clone, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
    pub project_id: Option<Uuid>,
    pub organization_id: Option<Uuid>,
    pub kind: Option<StrydeKind>,
    /// Comma-separated. Omitted means every browsable state.
    pub status: Option<String>,
    pub review_mode: Option<ReviewMode>,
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
    github_repository_checker: Arc<dyn GithubRepositoryChecker>,
    /// Kept so tests can build a service that behaves as if a rail exists.
    escrow_available: bool,
    /// Where the web application lives; used for the links in notification
    /// emails about Stryde completion.
    web_url: String,
}

#[async_trait::async_trait]
pub trait GithubRepositoryChecker: Send + Sync {
    async fn ensure_public(&self, repository: &str) -> AppResult<()>;
}

struct GithubApiRepositoryChecker {
    http: reqwest::Client,
}

#[async_trait::async_trait]
impl GithubRepositoryChecker for GithubApiRepositoryChecker {
    async fn ensure_public(&self, repository: &str) -> AppResult<()> {
        crate::modules::verification::github::ensure_public_repository(&self.http, repository).await
    }
}

impl StrydeService {
    pub fn new(db: Db, _clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            github_repository_checker: Arc::new(GithubApiRepositoryChecker {
                http: reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(10))
                    .build()
                    .unwrap_or_default(),
            }),
            escrow_available: true,
            web_url: String::new(),
        }
    }

    /// Attach the web origin used to build links in notification emails.
    pub fn with_web_url(mut self, web_url: impl Into<String>) -> Self {
        self.web_url = web_url.into();
        self
    }

    pub fn with_github_repository_checker(
        mut self,
        checker: Arc<dyn GithubRepositoryChecker>,
    ) -> Self {
        self.github_repository_checker = checker;
        self
    }

    pub fn with_escrow(mut self, escrow_available: bool) -> Self {
        self.escrow_available = escrow_available;
        self
    }

    /// Check that a GitHub repository is publicly accessible before it is saved.
    pub async fn check_github_repository(&self, repository: &str) -> AppResult<()> {
        self.github_repository_checker
            .ensure_public(repository)
            .await
    }

    /// Create a draft.
    ///
    /// Nothing is on-chain yet: the handler prepares the escrow with the same
    /// funder address and deletes the draft if that fails.
    pub async fn create(
        &self,
        actor: &Actor,
        reference: &organizations::ProjectRef,
        request: CreateStrydeRequest,
    ) -> AppResult<StrydeViewFull> {
        let user_id = require_user(actor)?;

        if !self.escrow_available {
            return Err(AppError::unavailable(
                codes::ESCROW_UNAVAILABLE,
                "Rewards are not available on this deployment.",
            ));
        }

        let new = validate_create(&request)?;

        if has_github_repository_condition(&request.requirements) {
            self.authorize_create_preflight(actor, reference).await?;
            self.validate_public_github_requirements(&request.requirements)
                .await?;
        }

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

        let stryde = repo::insert(
            &mut tx,
            ids::new_id(),
            &NewStryde {
                project_id: project.id,
                created_by: user_id,
                ..new
            },
        )
        .await?;

        write_requirements(&mut tx, stryde.id, &request.requirements).await?;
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
            stryde.id,
            actor,
            serde_json::json!({
                "project_id": project.id,
                "kind": stryde.kind.as_str(),
                "capacity": stryde.capacity,
            }),
        )
        .await?;

        tx.commit().await?;

        self.view_by_id(actor, stryde.id).await
    }

    /// Edit a draft. Refused once published.
    pub async fn update(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        request: UpdateStrydeRequest,
    ) -> AppResult<StrydeViewFull> {
        if let Some(requirements) = &request.requirements
            && has_github_repository_condition(requirements)
        {
            self.authorize_update_preflight(actor, stryde_id, &request)
                .await?;
            self.validate_public_github_requirements(requirements)
                .await?;
        }

        let mut tx = self.db.begin().await?;

        let row = repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::StrydeUpdate,
            &resource_of(&row, actor, false),
            &context,
        )?;

        let update = validate_update(&row.stryde, &request)?;

        let updated = repo::apply_update(&mut tx, stryde_id, row.stryde.version, &update)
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
            updated.id,
            actor,
            serde_json::json!({ "project_id": updated.project_id }),
        )
        .await?;

        tx.commit().await?;

        self.view_by_id(actor, stryde_id).await
    }

    async fn authorize_create_preflight(
        &self,
        actor: &Actor,
        reference: &organizations::ProjectRef,
    ) -> AppResult<()> {
        let mut conn = self.db.acquire().await?;
        let (project, organization) =
            organizations::repo::load_project_with_org(&mut conn, reference).await?;
        let context = organizations::authz_context(&mut conn, actor, organization.id).await?;

        crate::authz::policy::authorize(
            actor,
            Action::StrydeCreate,
            &Resource::project(project.id, organization.id),
            &context,
        )
    }

    async fn authorize_update_preflight(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        request: &UpdateStrydeRequest,
    ) -> AppResult<()> {
        let mut conn = self.db.acquire().await?;
        let row = repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;
        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;

        crate::authz::policy::authorize(
            actor,
            Action::StrydeUpdate,
            &resource_of(&row, actor, false),
            &context,
        )?;
        validate_update(&row.stryde, request)?;

        Ok(())
    }

    async fn validate_public_github_requirements(
        &self,
        requirements: &[RequirementInput],
    ) -> AppResult<()> {
        let mut checked = HashSet::new();

        for requirement in requirements.iter().filter(|requirement| {
            requirement.provider == VerificationProvider::Github
                && crate::modules::verification::params::requires_evidence(
                    requirement.provider,
                    &requirement.method,
                )
        }) {
            let params = crate::modules::verification::params::validate(
                requirement.provider,
                &requirement.method,
                &requirement.params,
            )?;
            let repository = params
                .get("repository")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| {
                    AppError::field("params", "A GitHub condition needs a repository.")
                })?;

            if checked.insert(repository.to_ascii_lowercase()) {
                self.check_github_repository(repository).await?;
            }
        }

        Ok(())
    }

    /// Open a funded draft.
    pub async fn publish(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        version: i32,
    ) -> AppResult<StrydeViewFull> {
        self.apply_trigger(actor, stryde_id, Trigger::Publish, version, None)
            .await
    }

    /// Pull a client-invocable lifecycle trigger.
    pub async fn transition(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        request: TransitionRequest,
    ) -> AppResult<StrydeViewFull> {
        if matches!(request.trigger, Trigger::Cancel) {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "Cancelling a Stryde is a refund; use the cancel endpoint.",
            ));
        }

        self.apply_trigger(
            actor,
            stryde_id,
            request.trigger,
            request.version,
            request.note,
        )
        .await
    }

    /// Cancel without moving money. Used for a draft whose task was never funded.
    pub async fn cancel_unfunded(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        version: i32,
    ) -> AppResult<StrydeViewFull> {
        self.apply_trigger(actor, stryde_id, Trigger::Cancel, version, None)
            .await
    }

    /// Begin a cancellation.
    ///
    /// A draft that was never funded is cancelled outright. A funded Stryde is
    /// refunded on-chain, so the caller signs a transaction and confirms it
    /// through the escrow endpoint; the status does not move here.
    pub async fn begin_cancel(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        version: i32,
    ) -> AppResult<(StrydeViewFull, bool)> {
        let mut conn = self.db.acquire().await?;

        let row = repo::lock_for_update(&mut conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        if row.stryde.version != version {
            return Err(version_conflict());
        }

        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::StrydeCancel,
            &resource_of(&row, actor, false),
            &context,
        )?;

        if row.stryde.status.is_terminal() {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "This Stryde is already finished.",
            ));
        }

        match repo::escrow_state(&mut conn, stryde_id).await?.as_deref() {
            Some("settled") => Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "Every place has already been paid, so there is nothing to refund.",
            )),
            Some("funded") => {
                if repo::has_pending_submission(&mut conn, stryde_id).await? {
                    return Err(AppError::unprocessable(
                        codes::INVALID_TRANSITION,
                        "A submission is waiting for a decision. Decide it before cancelling.",
                    ));
                }
                let view = self.assemble(&mut conn, actor, row).await?;
                Ok((view, true))
            }
            _ => {
                // Never funded, or already refunded: cancelling moves no money.
                drop(conn);
                let view = self.cancel_unfunded(actor, stryde_id, version).await?;
                Ok((view, false))
            }
        }
    }

    /// Delete a draft that has not been funded. Used when funding fails while
    /// creating it, and by the discard button.
    pub async fn discard_draft(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<()> {
        let mut tx = self.db.begin().await?;

        let row = repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::StrydeUpdate,
            &resource_of(&row, actor, false),
            &context,
        )?;

        if row.stryde.status != StrydeStatus::Draft {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "Only a draft can be discarded.",
            ));
        }

        if repo::escrow_state(&mut tx, stryde_id).await?.as_deref() == Some("funded") {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "This draft is funded; cancel it to get the reward back.",
            ));
        }

        repo::delete_draft(&mut tx, stryde_id).await?;

        tx.commit().await?;

        Ok(())
    }

    /// Whether a compensated cancel needs an on-chain refund.
    pub async fn cancel_requires_refund(&self, stryde_id: Uuid) -> AppResult<bool> {
        let mut conn = self.db.acquire().await?;

        match repo::escrow_state(&mut conn, stryde_id).await? {
            Some(state) => Ok(state == "funded"),
            None => Ok(false),
        }
    }

    /// Refuse to cancel while delivered work awaits a decision.
    pub async fn assert_cancellable(&self, stryde_id: Uuid) -> AppResult<()> {
        let mut conn = self.db.acquire().await?;

        if repo::has_pending_submission(&mut conn, stryde_id).await? {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "A submission is waiting for a decision. Decide it before cancelling.",
            ));
        }

        Ok(())
    }

    async fn apply_trigger(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        trigger: Trigger,
        version: i32,
        note: Option<String>,
    ) -> AppResult<StrydeViewFull> {
        let mut tx = self.db.begin().await?;

        self.apply_trigger_within(&mut tx, actor, stryde_id, trigger, Some(version), note)
            .await?;

        tx.commit().await?;

        self.view_by_id(actor, stryde_id).await
    }

    /// The one path a client-invoked status change takes.
    pub(crate) async fn apply_trigger_within(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        stryde_id: Uuid,
        trigger: Trigger,
        expected_version: Option<i32>,
        note: Option<String>,
    ) -> AppResult<()> {
        self.apply_trigger_inner(
            conn,
            actor,
            stryde_id,
            trigger,
            expected_version,
            note,
            false,
        )
        .await
    }

    /// Complete a Stryde whose every place has been paid.
    pub(crate) async fn complete_within(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        stryde_id: Uuid,
    ) -> AppResult<()> {
        self.apply_trigger_inner(conn, actor, stryde_id, Trigger::Complete, None, None, true)
            .await?;

        // Nobody can decide work on a finished Stryde, so the remaining
        // submissions are closed here, in the same transaction as the
        // completion. Leaving them pending would show contributors work that is
        // waiting on a decision that will never come.
        let row = repo::find_row(conn, stryde_id).await?.ok_or_else(hidden)?;

        crate::modules::submissions::service::close_pending_for_completion(
            conn,
            &row,
            &self.web_url,
        )
        .await?;

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn apply_trigger_inner(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        stryde_id: Uuid,
        trigger: Trigger,
        expected_version: Option<i32>,
        note: Option<String>,
        allow_automatic: bool,
    ) -> AppResult<()> {
        let row = repo::lock_for_update(conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        if let Some(expected) = expected_version
            && row.stryde.version != expected
        {
            return Err(version_conflict());
        }

        let version = row.stryde.version;

        let context = organizations::authz_context(conn, actor, row.organization_id).await?;
        let resource = resource_of(&row, actor, false);

        match trigger.required_action() {
            Some(action) => crate::authz::policy::authorize(actor, action, &resource, &context)?,
            None if allow_automatic => {}
            None => {
                return Err(AppError::unprocessable(
                    codes::INVALID_TRANSITION,
                    "That is not something you can ask for directly.",
                ));
            }
        }

        if trigger == Trigger::Publish {
            self.assert_publishable(conn, stryde_id).await?;
        }

        let applied = lifecycle::apply(row.stryde.status, trigger)
            .map_err(|e| e.into_app_error(stryde_id))?;

        let updated = repo::apply_transition(
            conn,
            stryde_id,
            version,
            applied.to,
            trigger.records_timestamp(),
        )
        .await?
        .ok_or_else(version_conflict)?;

        let (kind, summary) = describe(trigger, note.as_deref());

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
                Trigger::Publish => EventType::StrydePublished,
                Trigger::Cancel => EventType::StrydeCancelled,
                _ => EventType::StrydeStatusChanged,
            },
            updated.id,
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

    /// Refuse to offer a draft whose reward is not locked or whose requirements
    /// could never be checked.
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

        if self.escrow_available {
            match repo::escrow_state(conn, stryde_id).await?.as_deref() {
                Some("funded") => {}
                Some(_) => {
                    return Err(AppError::unprocessable(
                        codes::ESCROW_STATE_CONFLICT,
                        "The reward is not locked yet. Fund this Stryde before publishing it.",
                    ));
                }
                None => {
                    return Err(AppError::unprocessable(
                        codes::ESCROW_STATE_CONFLICT,
                        "This Stryde has no escrow task yet.",
                    ));
                }
            }
        }

        Ok(())
    }

    /// Read a Stryde.
    pub async fn view_by_id(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<StrydeViewFull> {
        let mut conn = self.db.acquire().await?;

        let row = repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        self.assemble(&mut conn, actor, row).await
    }

    /// Read a Stryde by its short public path.
    pub async fn view_by_path(&self, actor: &Actor, path: &str) -> AppResult<StrydeViewFull> {
        let mut conn = self.db.acquire().await?;

        let row = repo::find_row_by_path(&mut conn, path)
            .await?
            .ok_or_else(hidden)?;

        self.assemble(&mut conn, actor, row).await
    }

    /// Build the full view for one actor.
    pub async fn assemble(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: StrydeRow,
    ) -> AppResult<StrydeViewFull> {
        let context = organizations::authz_context(conn, actor, row.organization_id).await?;

        let viewer_user = actor.acting_user();

        let is_contributor = match viewer_user {
            Some(user_id) => repo::has_any_submission(conn, row.stryde.id, user_id).await?,
            None => false,
        };

        let has_live_submission = match viewer_user {
            Some(user_id) => repo::has_live_submission(conn, row.stryde.id, user_id).await?,
            None => false,
        };

        let has_payout_wallet = match viewer_user {
            Some(user_id) => wallets_repo::payout_wallet(conn, user_id).await?.is_some(),
            None => false,
        };

        // The viewer flags are computed from the same resource the policy uses,
        // so a control offered by the interface cannot be refused by the API.
        let resource = resource_of(&row, actor, is_contributor);
        let allowed = |action: Action| {
            crate::authz::policy::authorize(actor, action, &resource, &context).is_ok()
        };

        let viewer = ViewerState {
            can_edit: allowed(Action::StrydeUpdate),
            can_publish: allowed(Action::StrydePublish),
            can_pause: allowed(Action::StrydePause),
            can_review: allowed(Action::ReviewDecide),
            can_cancel: allowed(Action::StrydeCancel),
            is_contributor,
            has_live_submission,
            signed_in: viewer_user.is_some(),
            has_payout_wallet,
        };

        let filled = repo::count_filled_slots(conn, row.stryde.id).await? as i32;

        Ok(StrydeViewFull::build(&row, filled, actor, &context, viewer))
    }

    /// A Stryde's requirements.
    pub async fn requirements(&self, stryde_id: Uuid) -> AppResult<Vec<RequirementView>> {
        let mut conn = self.db.acquire().await?;

        Ok(repo::list_requirements(&mut conn, stryde_id)
            .await?
            .iter()
            .map(RequirementView::from)
            .collect())
    }

    /// What has happened so far.
    pub async fn timeline(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        limit: i64,
    ) -> AppResult<Vec<activity::ActivityEntry>> {
        let mut conn = self.db.acquire().await?;

        let row = repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(hidden)?;

        let context = organizations::authz_context(&mut conn, actor, row.organization_id).await?;

        let is_participant = context.is_member_of(row.organization_id)
            || actor.acting_user() == Some(row.stryde.created_by)
            || match actor.acting_user() {
                Some(user_id) => repo::has_any_submission(&mut conn, stryde_id, user_id).await?,
                None => false,
            };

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
            has_reward: None,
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

        let page = Page::from_items(&rows, limit, |row| repo::sort_key(row, sort));

        let data = rows
            .iter()
            .take(limit as usize)
            .filter(|row| {
                query
                    .review_mode
                    .is_none_or(|mode| row.stryde.review_mode == mode)
            })
            .map(summary_of)
            .collect();

        Ok(StrydePage { data, page })
    }

    /// A project's work.
    pub async fn for_project(
        &self,
        actor: &Actor,
        reference: &organizations::ProjectRef,
        limit: i64,
    ) -> AppResult<Vec<StrydeSummary>> {
        let mut conn = self.db.acquire().await?;

        let (project, organization) =
            organizations::repo::load_project_with_org(&mut conn, reference).await?;

        let is_member = match actor.acting_user() {
            Some(user_id) => organizations::repo::role_of(&mut conn, organization.id, user_id)
                .await?
                .is_some(),
            None => false,
        };

        let statuses = if is_member {
            StrydeStatus::ALL.to_vec()
        } else {
            repo::BROWSABLE.to_vec()
        };

        let rows = repo::list_for_project(&mut conn, project.id, &statuses, limit).await?;

        Ok(rows
            .into_iter()
            .filter(|row| is_member || row.stryde.visibility == Visibility::Public)
            .map(|row| summary_of(&row))
            .collect())
    }
}

// ─── Helpers ──────────────────────────────────────────────────────────────────

/// The Stryde facts the policy consults.
pub(crate) fn resource_of(row: &StrydeRow, actor: &Actor, is_contributor: bool) -> Resource {
    Resource::Stryde(Box::new(StrydeView {
        id: row.stryde.id,
        project_id: row.stryde.project_id,
        organization_id: row.organization_id,
        created_by: row.stryde.created_by,
        visibility: row.stryde.visibility,
        published: row.stryde.status != StrydeStatus::Draft,
        editable: row.stryde.status.is_editable(),
        accepts_submissions: row.stryde.accepts_submissions(),
        viewer_is_contributor: is_contributor && actor.acting_user().is_some(),
    }))
}

fn summary_of(row: &StrydeRow) -> StrydeSummary {
    StrydeSummary {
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
        review_mode: row.stryde.review_mode,
        capacity: row.stryde.capacity,
        reward: RewardView {
            asset: row.stryde.reward_asset,
            amount: row.stryde.reward_amount.clone(),
            chain_id: row.stryde.reward_chain_id,
            token_address: row.stryde.reward_token_address.clone(),
            currency: row.stryde.reward_currency.clone(),
            display: display_reward(&row.stryde),
            total_display: display_total(&row.stryde),
        },
        deadline_at: row.stryde.deadline_at,
        published_at: row.stryde.published_at,
    }
}

/// Who decides a submission: a person, or the checks.
///
/// Derived from the conditions rather than chosen, because it is a consequence of
/// them. A required manual or hybrid condition means a person has to decide,
/// whatever the checks say; if every required condition is automatic, the work can
/// be paid as soon as they pass. This is the same rule the verification engine
/// applies when it builds a verdict, so the stored flag cannot disagree with the
/// verdict the worker sees.
///
/// The value is fixed when the Stryde is created and re-derived when a draft's
/// conditions change. It decides one thing outside this module: whether the escrow
/// task lets the platform wallet settle it (see `prepare` in `escrow`).
fn derived_review_mode(requirements: &[RequirementInput]) -> ReviewMode {
    let required: Vec<&RequirementInput> = requirements
        .iter()
        .filter(|requirement| requirement.is_required)
        .collect();

    if required.is_empty() {
        // Nothing required means nothing to auto-approve against, so a person
        // decides even though no condition names one.
        return ReviewMode::Manual;
    }

    let needs_a_person = required.iter().any(|requirement| {
        matches!(
            requirement.mode,
            RequirementMode::Manual | RequirementMode::Hybrid
        )
    });

    if needs_a_person {
        ReviewMode::Manual
    } else {
        ReviewMode::Automatic
    }
}

fn has_github_repository_condition(requirements: &[RequirementInput]) -> bool {
    requirements.iter().any(|requirement| {
        requirement.provider == VerificationProvider::Github
            && crate::modules::verification::params::requires_evidence(
                requirement.provider,
                &requirement.method,
            )
    })
}

fn validate_create(request: &CreateStrydeRequest) -> AppResult<NewStryde> {
    if request.application_mode == ApplicationMode::Invited {
        return Err(AppError::field(
            "application_mode",
            "Invite-only Strydes are coming soon.",
        ));
    }
    let title = validate_title(&request.title)?;
    let summary = validate_optional(&request.summary, 280, "summary")?;
    let description = validate_optional(&request.description, 20_000, "description")?;
    let capacity = validate_capacity(request.capacity)?;
    let (amount, chain_id, token) = validate_reward(
        &request.reward_amount,
        request.reward_chain_id,
        request.reward_token_address.as_deref(),
    )?;
    validate_deadline(request.deadline_at)?;

    Ok(NewStryde {
        project_id: Uuid::nil(),
        created_by: Uuid::nil(),
        title,
        summary,
        description,
        kind: request.kind,
        application_mode: request.application_mode,
        visibility: request.visibility,
        review_mode: derived_review_mode(&request.requirements),
        capacity,
        reward_asset: RewardAsset::Erc20,
        reward_amount: Some(amount),
        reward_chain_id: Some(chain_id),
        reward_token_address: Some(token),
        reward_currency: None,
        deadline_at: request.deadline_at,
    })
}

fn validate_update(current: &Stryde, request: &UpdateStrydeRequest) -> AppResult<StrydeUpdate> {
    if request.application_mode == Some(ApplicationMode::Invited) {
        return Err(AppError::field(
            "application_mode",
            "Invite-only Strydes are coming soon.",
        ));
    }
    // A reward may be edited while the Stryde is a draft and nothing has been
    // allocated, which is the only state `PATCH` is accepted in.
    let title = match &request.title {
        Some(value) => Some(validate_title(value)?),
        None => None,
    };

    if let Some(capacity) = request.capacity {
        validate_capacity(capacity)?;
    }

    let () = match (
        &request.reward_amount,
        request.reward_chain_id,
        &request.reward_token_address,
    ) {
        (None, None, None) => (),
        (Some(amount), chain, token) => {
            let _ = validate_reward(
                amount,
                chain.or(current.reward_chain_id),
                token.as_deref().or(current.reward_token_address.as_deref()),
            )?;
        }
        _ => {
            return Err(AppError::field(
                "reward_amount",
                "Set the amount, network and token together.",
            ));
        }
    };

    let summary = match &request.summary {
        Some(value) => Some(validate_optional(&Some(value.clone()), 280, "summary")?),
        None => None,
    };

    let description = match &request.description {
        Some(value) => Some(validate_optional(
            &Some(value.clone()),
            20_000,
            "description",
        )?),
        None => None,
    };

    let deadline_at = if request.clear_deadline {
        Some(None)
    } else {
        request.deadline_at.map(Some)
    };

    if let Some(Some(deadline)) = &deadline_at {
        validate_deadline(Some(*deadline))?;
    }

    Ok(StrydeUpdate {
        title,
        summary,
        description,
        kind: request.kind,
        application_mode: request.application_mode,
        visibility: request.visibility,
        // Replacing the conditions can change who decides: a manual condition
        // means a person reviews, so the Stryde can no longer pay automatically.
        review_mode: request
            .requirements
            .as_ref()
            .map(|requirements| derived_review_mode(requirements)),
        capacity: request.capacity,
        reward_asset: request.reward_amount.as_ref().map(|_| RewardAsset::Erc20),
        reward_amount: request.reward_amount.clone().map(Some),
        reward_chain_id: request.reward_chain_id.map(Some),
        reward_token_address: request.reward_token_address.clone().map(Some),
        reward_currency: None,
        deadline_at,
        clear_deadline: request.clear_deadline,
    })
}

/// Validate a reward and normalise the token address.
fn validate_reward(
    amount: &str,
    chain_id: Option<i64>,
    token: Option<&str>,
) -> AppResult<(String, i64, String)> {
    let amount = require_amount(Some(amount))?;

    let chain_id = chain_id.ok_or_else(|| {
        AppError::field(
            "reward_chain_id",
            "Say which network the reward is paid on.",
        )
    })?;

    if !crate::http::chains::is_supported(chain_id as u64) {
        return Err(AppError::field(
            "reward_chain_id",
            "StrydeSpot does not pay on that network yet.",
        ));
    }

    let token = token
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            AppError::field(
                "reward_token_address",
                "Say which token the reward is paid in.",
            )
        })?;

    let token = crate::platform::crypto::address_to_string(
        crate::platform::crypto::normalize_address(token)?,
    );

    Ok((amount, chain_id, token))
}

fn require_amount(amount: Option<&str>) -> AppResult<String> {
    let amount = amount
        .ok_or_else(|| AppError::field("reward_amount", "Say how much the reward is worth."))?;

    if amount.starts_with('-') || amount.starts_with('+') {
        return Err(AppError::field(
            "reward_amount",
            "A reward must be a positive amount.",
        ));
    }

    if amount.len() > 78 {
        return Err(AppError::field(
            "reward_amount",
            "That amount is too large.",
        ));
    }

    if let Some((whole, fraction)) = amount.split_once('.') {
        let _ = (whole, fraction);
        return Err(AppError::field(
            "reward_amount",
            "Give the amount as a whole number in the smallest unit — no decimal point.",
        ));
    }

    if !amount.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::field(
            "reward_amount",
            "A reward must be a number, written as digits.",
        ));
    }

    if amount.trim_start_matches('0').is_empty() {
        return Err(AppError::field(
            "reward_amount",
            "A reward must be greater than zero.",
        ));
    }

    Ok(amount.to_string())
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
            "At least one place has to be funded.",
        ));
    }

    if capacity > 32 {
        return Err(AppError::field(
            "capacity",
            "A single Stryde may fund at most 32 places.",
        ));
    }

    Ok(capacity)
}

fn validate_deadline(deadline: Option<DateTime<Utc>>) -> AppResult<()> {
    if let Some(deadline) = deadline
        && deadline <= Utc::now()
    {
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

async fn write_requirements(
    conn: &mut Conn,
    stryde_id: Uuid,
    inputs: &[RequirementInput],
) -> AppResult<()> {
    for (position, input) in inputs.iter().enumerate() {
        let method = validate_method(&input.method)?;

        lifecycle_provider_check_parts(input.provider, &method)?;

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

fn validate_method(method: &str) -> AppResult<String> {
    let trimmed = method.trim();

    if trimmed.is_empty() || trimmed.len() > 60 {
        return Err(AppError::field(
            "requirements",
            "A requirement method must be a short identifier.",
        ));
    }

    Ok(trimmed.to_string())
}

fn lifecycle_provider_check(requirement: &Requirement) -> AppResult<()> {
    lifecycle_provider_check_parts(requirement.provider, &requirement.method)
}

fn lifecycle_provider_check_parts(provider: VerificationProvider, method: &str) -> AppResult<()> {
    if crate::modules::verification::params::is_supported(provider, method) {
        return Ok(());
    }

    Err(AppError::field(
        "requirements",
        "That condition cannot be checked by this deployment.",
    ))
}

fn parse_statuses(raw: &str) -> AppResult<Vec<StrydeStatus>> {
    raw.split(',')
        .map(|value| {
            StrydeStatus::from_str(value.trim()).map_err(|_| {
                AppError::field(
                    "status",
                    format!("`{}` is not a Stryde status.", value.trim()),
                )
            })
        })
        .collect()
}

fn describe(trigger: Trigger, note: Option<&str>) -> (ActivityKind, String) {
    let kind = match trigger {
        Trigger::Publish => ActivityKind::Published,
        Trigger::Pause => ActivityKind::Paused,
        Trigger::Resume => ActivityKind::Resumed,
        Trigger::Cancel => ActivityKind::Cancelled,
        Trigger::Complete => ActivityKind::Completed,
    };

    let summary = match trigger {
        Trigger::Publish => "Published".to_string(),
        Trigger::Pause => "Paused submissions".to_string(),
        Trigger::Resume => "Resumed submissions".to_string(),
        Trigger::Cancel => "Cancelled".to_string(),
        Trigger::Complete => "Completed".to_string(),
    };

    let summary = match note {
        Some(note) if !note.trim().is_empty() => format!("{summary}: {}", note.trim()),
        _ => summary,
    };

    (kind, summary)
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
    stryde_id: Uuid,
    actor: &Actor,
    payload: serde_json::Value,
) -> AppResult<()> {
    crate::platform::events::append(
        conn,
        DomainEventDraft::new(
            event_type,
            AggregateType::Stryde,
            stryde_id,
            activity::actor_ref(actor),
            payload,
        ),
    )
    .await?;

    Ok(())
}

/// The reward for one place, as money.
pub(crate) fn display_reward(stryde: &Stryde) -> Option<String> {
    let amount = stryde.reward_amount.as_ref()?;

    if stryde.reward_asset == RewardAsset::Erc20
        && stryde.reward_chain_id == Some(44005)
        && stryde
            .reward_token_address
            .as_deref()
            .is_some_and(|address| {
                address.eq_ignore_ascii_case(crate::modules::escrow::AEVUM_TUSD8)
            })
    {
        return Some(format!(
            "${}",
            crate::modules::escrow::service::format_money(amount, 6)
        ));
    }

    Some(amount.clone())
}

/// The reward for every place, as money.
pub(crate) fn display_total(stryde: &Stryde) -> Option<String> {
    let amount = stryde.reward_amount.as_ref()?;

    if stryde.reward_asset == RewardAsset::Erc20
        && stryde.reward_chain_id == Some(44005)
        && stryde
            .reward_token_address
            .as_deref()
            .is_some_and(|address| {
                address.eq_ignore_ascii_case(crate::modules::escrow::AEVUM_TUSD8)
            })
    {
        let total = amount
            .parse::<alloy_primitives::U256>()
            .ok()?
            .checked_mul(alloy_primitives::U256::from(stryde.capacity as u64))?;

        return Some(format!(
            "${}",
            crate::modules::escrow::service::format_money(&total.to_string(), 6)
        ));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requirement(provider: VerificationProvider, mode: RequirementMode) -> RequirementInput {
        RequirementInput {
            provider,
            method: "manual_approval".to_string(),
            params: serde_json::json!({}),
            is_required: true,
            mode,
        }
    }

    #[test]
    fn a_stryde_with_a_manual_condition_is_reviewed_by_a_person() {
        let requirements = [requirement(
            VerificationProvider::Human,
            RequirementMode::Manual,
        )];

        assert_eq!(derived_review_mode(&requirements), ReviewMode::Manual);
    }

    #[test]
    fn a_stryde_whose_required_conditions_are_all_automatic_can_pay_itself() {
        let requirements = [requirement(
            VerificationProvider::Github,
            RequirementMode::Automatic,
        )];

        assert_eq!(derived_review_mode(&requirements), ReviewMode::Automatic);
    }

    /// Automatic checks may sit beside a manual one; the person still decides.
    #[test]
    fn one_manual_condition_keeps_a_stryde_manual_even_beside_automatic_checks() {
        let requirements = [
            requirement(VerificationProvider::Github, RequirementMode::Automatic),
            requirement(VerificationProvider::Human, RequirementMode::Manual),
        ];

        assert_eq!(derived_review_mode(&requirements), ReviewMode::Manual);
    }

    /// A hybrid condition is gated by a provider but confirmed by a person, so it
    /// is not automatic either.
    #[test]
    fn a_hybrid_condition_still_needs_a_person() {
        let requirements = [requirement(
            VerificationProvider::Github,
            RequirementMode::Hybrid,
        )];

        assert_eq!(derived_review_mode(&requirements), ReviewMode::Manual);
    }

    /// Nothing required means nothing to approve against, so a person decides.
    #[test]
    fn optional_conditions_alone_never_pay_automatically() {
        let mut optional = requirement(VerificationProvider::Github, RequirementMode::Automatic);
        optional.is_required = false;

        assert_eq!(derived_review_mode(&[optional]), ReviewMode::Manual);
        assert_eq!(derived_review_mode(&[]), ReviewMode::Manual);
    }
}
