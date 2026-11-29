//! The escrow use cases.
//!
//! The rule this module exists to enforce: the application reflects the chain,
//! never the other way round. A client hands over a transaction hash; the service
//! reads the receipt and the contract, checks that the confirmed event says what
//! the client claims, and only then writes a row.
//!
//! Every confirmation is idempotent. Repeating the same transaction returns the
//! same view; presenting a different transaction for a step that already
//! happened is a conflict. That is what makes retrying safe when a response is
//! lost, and what prevents two tasks claiming one transfer.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::authz::{Action, Actor};
use crate::config::EscrowConfig;
use crate::domain::{ActivityKind, EscrowState, EscrowTransactionKind, RewardAsset, StrydeStatus};
use crate::error::{AppError, AppResult, codes};
use crate::modules::assignments::repo as assignments_repo;
use crate::modules::escrow::domain::{self, OnChainTask, VerifiedEscrowEvent};
use crate::modules::escrow::gateway::EscrowGateway;
use crate::modules::escrow::repo::{self, EscrowTask, EscrowTransaction, Observation};
use crate::modules::organizations;
use crate::modules::strydes::domain::{TransitionFacts, Trigger};
use crate::modules::strydes::repo::{self as strydes_repo, StrydeRow};
use crate::modules::strydes::service::resource_of;
use crate::modules::submissions::repo as submissions_repo;
use crate::modules::users::repo as users_repo;
use crate::modules::wallets::repo as wallets_repo;
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::events::{AggregateType, DomainEventDraft, EventType};
use crate::platform::ids;

#[derive(Clone)]
pub struct EscrowService {
    db: Db,
    clock: Arc<dyn Clock>,
    config: EscrowConfig,
    gateway: Option<Arc<dyn EscrowGateway>>,
}

impl EscrowService {
    pub fn new(
        db: Db,
        clock: Arc<dyn Clock>,
        config: EscrowConfig,
        gateway: Option<Arc<dyn EscrowGateway>>,
    ) -> Self {
        Self {
            db,
            clock,
            config,
            gateway,
        }
    }

    /// The rail is configured when a contract address and a gateway exist.
    pub fn enabled(&self) -> bool {
        self.config.enabled() && self.gateway.is_some()
    }

    fn gateway(&self) -> AppResult<&Arc<dyn EscrowGateway>> {
        self.gateway.as_ref().ok_or_else(not_configured)
    }

    /// What a client needs in order to build a transaction.
    pub fn config_view(&self) -> EscrowConfigView {
        EscrowConfigView {
            enabled: self.enabled(),
            chain_id: self.config.chain_id,
            rpc_url: self.config.rpc_url.clone(),
            explorer_url: self.config.explorer_url.clone(),
            contract_address: self.config.contract_address.clone(),
            token_address: self.config.token_address.clone(),
            token_symbol: self.config.token_symbol.clone(),
            token_decimals: self.config.token_decimals,
            refund_delay_seconds: self.config.refund_delay_seconds,
            confirmations: self.config.confirmations,
        }
    }

    /// Read the escrow for a Stryde.
    ///
    /// A stale stored observation is refreshed from the chain on read for a
    /// signed-in viewer. This is the reconciliation path that closes the gap
    /// between "the transaction confirmed" and "the row was written", without
    /// making the public GET depend on the network.
    pub async fn view(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<EscrowResponse> {
        let mut conn = self.db.acquire().await?;

        let row = strydes_repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.require_visible(&mut conn, actor, &row).await?;

        let mut task = repo::find_by_stryde(&mut conn, stryde_id).await?;

        // Only a task the contract knows about can be refreshed. A prepared but
        // unfunded one has no on-chain counterpart, and asking for it would log a
        // failure every time somebody opened the page.
        if actor.acting_user().is_some()
            && self.enabled()
            && task.as_ref().is_some_and(|task| {
                !task.state.is_terminal()
                    && task.state != EscrowState::AwaitingFunding
                    && stale(task, self.config.sync_stale_seconds)
            })
        {
            match self.sync_state_only(actor, stryde_id).await {
                Ok(()) => {
                    task = repo::find_by_stryde(&mut conn, stryde_id).await?;
                }
                Err(error) => {
                    // A read must not fail because the chain is briefly down.
                    tracing::warn!(%stryde_id, %error, "escrow state refresh failed");
                }
            }
        }

        self.assemble(&mut conn, actor, &row, task).await
    }

    /// Prepare a task key and record the intended funding.
    pub async fn prepare(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        funder_address: &str,
    ) -> AppResult<EscrowResponse> {
        self.gateway()?;

        let actor_user = actor.acting_user().ok_or_else(|| {
            AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to fund this Stryde.")
        })?;

        let mut tx = self.db.begin().await?;

        let row = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.require_org_admin(&mut tx, actor, &row, Action::StrydeAssign)
            .await?;

        eligibility(&self.config, &row)
            .map_err(|reason| AppError::unprocessable(codes::ESCROW_STATE_CONFLICT, reason))?;

        let normalized = crate::modules::wallets::WalletService::parse_address(funder_address)?;
        let wallet = wallets_repo::find_by_address(&mut tx, self.config.chain_id, &normalized)
            .await?
            .ok_or_else(|| {
                AppError::forbidden(
                    codes::WALLET_NOT_LINKED,
                    "Link the wallet you want to fund from to your StrydeSpot account first.",
                )
            })?;

        if wallet.user_id != actor_user {
            tx.rollback().await?;
            return Err(AppError::forbidden(
                codes::WALLET_NOT_LINKED,
                "That wallet belongs to another account.",
            ));
        }

        let amount =
            row.stryde.reward_amount.clone().ok_or_else(|| {
                AppError::internal(anyhow::anyhow!("escrowed Stryde has no amount"))
            })?;

        let task_key = domain::task_key(stryde_id);

        let contract_address = require_contract(&self.config)?;

        // A preparation made against a contract that has since been replaced is
        // rebound rather than left pointing at an address this deployment can no
        // longer read. That is safe precisely because `awaiting_funding` has no
        // on-chain counterpart: nothing was sent, so there is nothing to preserve
        // beyond the task key, which is derived from the Stryde anyway.
        if let Some(existing) = repo::find_by_stryde(&mut tx, stryde_id).await? {
            if existing.state != EscrowState::AwaitingFunding {
                tx.rollback().await?;
                return self.view(actor, stryde_id).await;
            }

            let rebind = !existing
                .contract_address
                .eq_ignore_ascii_case(&contract_address)
                || existing.chain_id != self.config.chain_id as i64
                || !existing
                    .token_address
                    .eq_ignore_ascii_case(&self.config.token_address)
                || existing.funder_user_id != actor_user
                || !existing.funder_address.eq_ignore_ascii_case(&normalized);

            if !rebind {
                tx.rollback().await?;
                return self.view(actor, stryde_id).await;
            }

            let task = repo::rebind(
                &mut tx,
                existing.id,
                self.config.chain_id as i64,
                &contract_address,
                &self.config.token_address,
                i16::from(self.config.token_decimals),
                &amount,
                actor_user,
                &normalized,
            )
            .await?;

            tx.commit().await?;

            tracing::info!(
                %stryde_id,
                task = %task.task_key,
                contract = %contract_address,
                "escrow preparation rebound to the configured contract"
            );

            return self.view(actor, stryde_id).await;
        }

        let task = repo::insert(
            &mut tx,
            &repo::NewEscrowTask {
                id: ids::new_id(),
                stryde_id,
                chain_id: self.config.chain_id as i64,
                contract_address: require_contract(&self.config)?,
                token_address: self.config.token_address.clone(),
                token_decimals: i16::from(self.config.token_decimals),
                task_key,
                amount,
                funder_user_id: actor_user,
                funder_address: normalized,
            },
        )
        .await?;

        tx.commit().await?;

        tracing::info!(%stryde_id, task = %task.task_key, "escrow prepared");

        self.view(actor, stryde_id).await
    }

    /// Confirm that the funding transaction locked the reward.
    pub async fn confirm_funding(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        tx_hash: &str,
    ) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let mut tx = self.db.begin().await?;

        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.require_org_admin(&mut tx, actor, &stryde, Action::StrydeAssign)
            .await?;

        let task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| {
                AppError::not_found("This Stryde has not been prepared for escrow yet.")
            })?;

        if let Some(existing) =
            repo::find_transaction(&mut tx, task.id, EscrowTransactionKind::Fund).await?
        {
            tx.rollback().await?;
            return idempotent_or_conflict(existing, tx_hash, self, actor, stryde_id).await;
        }

        let event = gateway
            .verify_event(tx_hash, EscrowTransactionKind::Fund, &task.task_key)
            .await?;

        assert_event(&event, &task, EscrowTransactionKind::Fund)?;
        assert_actor(&event, &task.funder_address, "funding")?;
        assert_amount(&event, &task.amount)?;
        assert_sender(&event, &task.funder_address, "funding")?;

        let chain = gateway.get_task(&task.task_key).await?;
        assert_chain_funder(&chain, &task)?;
        assert_at_least(&chain.state, EscrowState::Funded, "funding")?;

        record_transaction(&mut tx, &task, &event).await?;

        repo::observe(
            &mut tx,
            task.id,
            &Observation {
                state: Some(merge_state(task.state, chain.state)),
                funder_address: Some(chain.funder.clone()),
                funded_at: timestamp(chain.funded_at),
                funded_block: Some(event.block_number as i64),
                last_synced_block: Some(event.block_number as i64),
                ..Observation::default()
            },
        )
        .await?;

        // The reward is locked, so the work may now be offered. The transition
        // is the service's consequence of a verified funding, never something the
        // browser can ask for.
        self.open_when_funded(
            &mut tx,
            actor,
            &stryde,
            merge_state(task.state, chain.state),
        )
        .await?;

        activity(
            &mut tx,
            stryde_id,
            ActivityKind::EscrowFunded,
            actor,
            format!(
                "Escrowed ${}",
                format_money(&task.amount, task.token_decimals)
            ),
            serde_json::json!({
                "task_key": task.task_key,
                "amount": task.amount,
                "tx_hash": event.tx_hash,
            }),
        )
        .await?;

        event_out(
            &mut tx,
            EventType::EscrowFunded,
            stryde_id,
            actor,
            &task,
            &event,
        )
        .await?;

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    /// Confirm that the funder assigned the chosen contributor on-chain.
    pub async fn confirm_assignment(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        tx_hash: &str,
    ) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let mut tx = self.db.begin().await?;

        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.require_org_admin(&mut tx, actor, &stryde, Action::StrydeAssign)
            .await?;

        let task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;

        if let Some(existing) =
            repo::find_transaction(&mut tx, task.id, EscrowTransactionKind::Assign).await?
        {
            tx.rollback().await?;
            return idempotent_or_conflict(existing, tx_hash, self, actor, stryde_id).await;
        }

        let contributor_user_id = assignments_repo::active_assignee(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| {
                AppError::unprocessable(
                    codes::ESCROW_STATE_CONFLICT,
                    "Choose a contributor in StrydeSpot first, then assign them on-chain.",
                )
            })?;

        let wallet = wallets_repo::payout_wallet(&mut tx, contributor_user_id)
            .await?
            .ok_or_else(|| {
                AppError::unprocessable(
                    codes::ESCROW_STATE_CONFLICT,
                    "The contributor has not linked a payout wallet yet.",
                )
            })?;

        let event = gateway
            .verify_event(tx_hash, EscrowTransactionKind::Assign, &task.task_key)
            .await?;

        assert_event(&event, &task, EscrowTransactionKind::Assign)?;
        assert_actor(&event, &wallet.address, "assignment")?;
        assert_sender(&event, &task.funder_address, "assignment")?;

        let chain = gateway.get_task(&task.task_key).await?;
        assert_chain_funder(&chain, &task)?;
        assert_at_least(&chain.state, EscrowState::Assigned, "assignment")?;

        if chain.contributor.as_deref() != Some(wallet.address.as_str()) {
            return Err(mismatch(
                "The contract assigned a different contributor than StrydeSpot recorded.",
            ));
        }

        record_transaction(&mut tx, &task, &event).await?;

        repo::observe(
            &mut tx,
            task.id,
            &Observation {
                state: Some(merge_state(task.state, chain.state)),
                contributor_user_id: Some(contributor_user_id),
                contributor_address: Some(wallet.address.clone()),
                assigned_at: timestamp(chain.assigned_at),
                last_synced_block: Some(event.block_number as i64),
                ..Observation::default()
            },
        )
        .await?;

        activity(
            &mut tx,
            stryde_id,
            ActivityKind::EscrowAssigned,
            actor,
            format!("Escrow contributor assigned: {}", wallet.short_address()),
            serde_json::json!({
                "task_key": task.task_key,
                "contributor_address": wallet.address,
                "tx_hash": event.tx_hash,
            }),
        )
        .await?;

        event_out(
            &mut tx,
            EventType::EscrowAssigned,
            stryde_id,
            actor,
            &task,
            &event,
        )
        .await?;

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    /// Confirm the contributor's on-chain evidence commitment.
    pub async fn confirm_evidence(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        tx_hash: &str,
    ) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let mut tx = self.db.begin().await?;

        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        let task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;

        let contributor_user_id = task.contributor_user_id.ok_or_else(|| {
            AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "No contributor has been assigned to the escrow yet.",
            )
        })?;

        self.require_actor(
            &mut tx,
            actor,
            &stryde,
            contributor_user_id,
            Action::SubmissionCreate,
        )
        .await?;

        // The same transaction presented twice is idempotent. A *different* one
        // is a new commitment for a new revision, which the contract allows, so
        // the history records both rather than refusing the second.
        if let Some(existing) =
            repo::find_transaction_by_hash(&mut tx, task.chain_id, tx_hash).await?
        {
            tx.rollback().await?;
            if existing.escrow_task_id != task.id {
                return Err(AppError::conflict(
                    codes::ESCROW_STATE_CONFLICT,
                    "That transaction is already recorded for another escrow task.",
                ));
            }
            return self.view(actor, stryde_id).await;
        }

        // Anchoring happens with delivery, not after approval: the organization
        // then approves and pays in one action. A change request produces a new
        // revision, which re-anchors the commitment, and the contract permits
        // that until settlement.
        if stryde.stryde.status.is_terminal() {
            return Err(AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "This Stryde is closed. Evidence can no longer be anchored.",
            ));
        }

        let (submission, expected_hash) = latest_evidence(&mut tx, stryde_id).await?;

        assert_at_least(&task.state, EscrowState::Assigned, "anchor evidence")?;

        let event = gateway
            .verify_event(tx_hash, EscrowTransactionKind::Evidence, &task.task_key)
            .await?;

        assert_event(&event, &task, EscrowTransactionKind::Evidence)?;
        assert_actor(
            &event,
            task.contributor_address
                .as_deref()
                .ok_or_else(|| AppError::internal(anyhow::anyhow!("escrow has no contributor")))?,
            "evidence",
        )?;
        assert_sender(
            &event,
            task.contributor_address
                .as_deref()
                .ok_or_else(|| AppError::internal(anyhow::anyhow!("escrow has no contributor")))?,
            "evidence",
        )?;

        if event.evidence_hash.as_deref() != Some(expected_hash.as_str()) {
            return Err(mismatch(
                "The evidence hash on-chain does not match the submission in StrydeSpot.",
            ));
        }

        let chain = gateway.get_task(&task.task_key).await?;
        assert_chain_funder(&chain, &task)?;
        assert_at_least(&chain.state, EscrowState::EvidenceSubmitted, "evidence")?;

        if chain.evidence_hash.as_deref() != Some(expected_hash.as_str()) {
            return Err(mismatch(
                "The contract holds a different evidence hash than the submission.",
            ));
        }

        record_transaction(&mut tx, &task, &event).await?;

        repo::observe(
            &mut tx,
            task.id,
            &Observation {
                state: Some(merge_state(task.state, chain.state)),
                submission_id: Some(submission.id),
                evidence_hash: Some(expected_hash.clone()),
                evidence_at: timestamp(chain.evidence_at),
                last_synced_block: Some(event.block_number as i64),
                ..Observation::default()
            },
        )
        .await?;

        activity(
            &mut tx,
            stryde_id,
            ActivityKind::EscrowEvidenceSubmitted,
            actor,
            format!(
                "Evidence anchored on-chain at revision {}",
                submission.revision
            ),
            serde_json::json!({
                "task_key": task.task_key,
                "submission_id": submission.id,
                "revision": submission.revision,
                "evidence_hash": expected_hash,
                "tx_hash": event.tx_hash,
            }),
        )
        .await?;

        event_out(
            &mut tx,
            EventType::EscrowEvidenceSubmitted,
            stryde_id,
            actor,
            &task,
            &event,
        )
        .await?;

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    /// Approve the submitted revision.
    ///
    /// The first half of "approve and pay": the review decision is recorded in
    /// its own transaction, so a wallet that never signs the settlement leaves
    /// the work approved — a state the organization can retry, not a state that
    /// has lost a decision.
    pub async fn approve(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<EscrowResponse> {
        let submission = {
            let mut conn = self.db.acquire().await?;

            let row = strydes_repo::find_row(&mut conn, stryde_id)
                .await?
                .ok_or_else(|| AppError::not_found("No such Stryde."))?;

            self.require_org_admin(&mut conn, actor, &row, Action::ReviewDecide)
                .await?;

            let pending = submissions_repo::list_for_stryde(&mut conn, stryde_id, 1, None)
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| {
                    AppError::unprocessable(
                        codes::ESCROW_STATE_CONFLICT,
                        "There is nothing submitted to approve.",
                    )
                })?;

            if pending.status != crate::domain::SubmissionStatus::Submitted {
                return Err(AppError::unprocessable(
                    codes::ESCROW_STATE_CONFLICT,
                    "That revision has already been decided.",
                ));
            }

            pending
        };

        crate::modules::submissions::service::SubmissionService::new(
            self.db.clone(),
            self.clock.clone(),
        )
        .review(
            actor,
            submission.id,
            crate::modules::submissions::service::ReviewRequest {
                decision: crate::domain::ReviewDecision::Approved,
                comment: None,
            },
        )
        .await?;

        self.view(actor, stryde_id).await
    }

    /// Confirm settlement, and move the Stryde to completed.
    pub async fn confirm_settlement(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        tx_hash: &str,
    ) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let mut tx = self.db.begin().await?;

        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.require_org_admin(&mut tx, actor, &stryde, Action::PaymentRelease)
            .await?;

        let task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;

        if let Some(existing) =
            repo::find_transaction(&mut tx, task.id, EscrowTransactionKind::Settle).await?
        {
            tx.rollback().await?;
            return idempotent_or_conflict(existing, tx_hash, self, actor, stryde_id).await;
        }

        if !matches!(
            stryde.stryde.status,
            StrydeStatus::Approved | StrydeStatus::PaymentPending | StrydeStatus::Cancelled
        ) {
            return Err(AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "Approve the submitted work in StrydeSpot before releasing the funds.",
            ));
        }

        // Settlement pays for one specific commitment: the evidence of the
        // revision that was approved. Recomputed from the database rather than
        // trusted from the stored hash, so a re-anchored revision cannot change
        // what the funds are paying for.
        let approved = approved_evidence(&mut tx, stryde_id).await?;

        match &approved {
            Some((submission, hash)) => {
                if task.submission_id != Some(submission.id) {
                    return Err(AppError::unprocessable(
                        codes::ESCROW_STATE_CONFLICT,
                        "The anchored evidence does not match the approved revision.",
                    ));
                }

                if task.evidence_hash.as_deref() != Some(hash.as_str()) {
                    return Err(AppError::unprocessable(
                        codes::ESCROW_STATE_CONFLICT,
                        "The anchored evidence hash is not the one that was approved.",
                    ));
                }
            }
            None => {
                return Err(AppError::unprocessable(
                    codes::ESCROW_STATE_CONFLICT,
                    "There is no approved submission to pay for.",
                ));
            }
        }

        let expected_hash = &approved
            .as_ref()
            .map(|(_, hash)| hash.clone())
            .expect("checked above");

        assert_at_least(&task.state, EscrowState::EvidenceSubmitted, "settle")?;

        let contributor = task.contributor_address.as_deref().ok_or_else(|| {
            AppError::internal(anyhow::anyhow!(
                "an escrow with evidence has no contributor"
            ))
        })?;

        let event = gateway
            .verify_event(tx_hash, EscrowTransactionKind::Settle, &task.task_key)
            .await?;

        assert_event(&event, &task, EscrowTransactionKind::Settle)?;
        assert_actor(&event, contributor, "settlement")?;
        assert_amount(&event, &task.amount)?;
        assert_sender(&event, &task.funder_address, "settlement")?;

        let chain = gateway.get_task(&task.task_key).await?;

        if chain.state != EscrowState::Settled {
            return Err(mismatch(
                "The contract has not settled this task, whatever the receipt says.",
            ));
        }

        assert_chain_funder(&chain, &task)?;

        if chain.contributor.as_deref() != Some(contributor) {
            return Err(mismatch(
                "The contract settled to a different contributor than StrydeSpot recorded.",
            ));
        }

        if chain.evidence_hash.as_deref() != Some(expected_hash.as_str()) {
            return Err(mismatch(
                "The contract settled against different evidence than the approved revision.",
            ));
        }

        record_transaction(&mut tx, &task, &event).await?;

        repo::observe(
            &mut tx,
            task.id,
            &Observation {
                state: Some(EscrowState::Settled),
                last_synced_block: Some(event.block_number as i64),
                ..Observation::default()
            },
        )
        .await?;

        if matches!(
            stryde.stryde.status,
            StrydeStatus::Approved | StrydeStatus::PaymentPending
        ) {
            self.complete_stryde(&mut tx, actor, &stryde).await?;
        }

        activity(
            &mut tx,
            stryde_id,
            ActivityKind::EscrowSettled,
            actor,
            format!(
                "Released ${} to the contributor",
                format_money(&task.amount, task.token_decimals)
            ),
            serde_json::json!({
                "task_key": task.task_key,
                "amount": task.amount,
                "contributor_address": contributor,
                "tx_hash": event.tx_hash,
            }),
        )
        .await?;

        event_out(
            &mut tx,
            EventType::EscrowSettled,
            stryde_id,
            actor,
            &task,
            &event,
        )
        .await?;

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    /// Confirm that the funder reclaimed the locked funds.
    pub async fn confirm_refund(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        tx_hash: &str,
    ) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let mut tx = self.db.begin().await?;

        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.require_org_admin(&mut tx, actor, &stryde, Action::PaymentRelease)
            .await?;

        let task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;

        if let Some(existing) =
            repo::find_transaction(&mut tx, task.id, EscrowTransactionKind::Refund).await?
        {
            tx.rollback().await?;
            return idempotent_or_conflict(existing, tx_hash, self, actor, stryde_id).await;
        }

        let event = gateway
            .verify_event(tx_hash, EscrowTransactionKind::Refund, &task.task_key)
            .await?;

        assert_event(&event, &task, EscrowTransactionKind::Refund)?;
        assert_actor(&event, &task.funder_address, "refund")?;
        assert_amount(&event, &task.amount)?;
        assert_sender(&event, &task.funder_address, "refund")?;

        let chain = gateway.get_task(&task.task_key).await?;

        if chain.state != EscrowState::Refunded {
            return Err(mismatch(
                "The contract has not refunded this task, whatever the receipt says.",
            ));
        }

        assert_chain_funder(&chain, &task)?;

        record_transaction(&mut tx, &task, &event).await?;

        repo::observe(
            &mut tx,
            task.id,
            &Observation {
                state: Some(EscrowState::Refunded),
                last_synced_block: Some(event.block_number as i64),
                ..Observation::default()
            },
        )
        .await?;

        self.cancel_stryde_if_possible(&mut tx, actor, &stryde)
            .await?;

        activity(
            &mut tx,
            stryde_id,
            ActivityKind::EscrowRefunded,
            actor,
            format!(
                "Escrow refunded: ${}",
                format_money(&task.amount, task.token_decimals)
            ),
            serde_json::json!({
                "task_key": task.task_key,
                "amount": task.amount,
                "funder_address": task.funder_address,
                "tx_hash": event.tx_hash,
            }),
        )
        .await?;

        event_out(
            &mut tx,
            EventType::EscrowRefunded,
            stryde_id,
            actor,
            &task,
            &event,
        )
        .await?;

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    /// Re-read the contract and the task's logs, then repair the stored state.
    ///
    /// This is the recovery path for "the transaction succeeded but the response
    /// never arrived". It records any transitions that are missing from the
    /// transaction history and finalises the Stryde if the chain says settled.
    pub async fn reconcile(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let actor_user = actor.acting_user().ok_or_else(|| {
            AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to reconcile escrow.")
        })?;

        let mut tx = self.db.begin().await?;

        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.require_visible(&mut tx, actor, &stryde).await?;

        let task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;

        let is_contributor = task.contributor_user_id == Some(actor_user)
            || assignments_repo::has_active(&mut tx, stryde_id, actor_user).await?;

        self.require_actor(
            &mut tx,
            actor,
            &stryde,
            if is_contributor {
                actor_user
            } else {
                Uuid::nil()
            },
            Action::StrydeRead,
        )
        .await?;

        let events = gateway
            .task_events(&task.task_key, task.funded_block.unwrap_or(0).max(0) as u64)
            .await?;

        for event in &events {
            if repo::find_transaction(&mut tx, task.id, event.kind)
                .await?
                .is_none()
                && repo::find_transaction_by_hash(&mut tx, task.chain_id, &event.tx_hash)
                    .await?
                    .is_none()
            {
                record_transaction(&mut tx, &task, event).await?;
            }
        }

        let chain = gateway.get_task(&task.task_key).await?;
        let latest_block = events.iter().map(|event| event.block_number).max();
        let funded_block = events
            .iter()
            .find(|event| event.kind == EscrowTransactionKind::Fund)
            .map(|event| event.block_number as i64)
            .or(task.funded_block);
        let (submission_id, evidence_hash) = reconcile_evidence(&mut tx, stryde_id, &chain).await?;

        let merged = merge_state(task.state, chain.state);

        repo::observe(
            &mut tx,
            task.id,
            &Observation {
                state: Some(merged),
                funder_address: Some(chain.funder.clone()),
                contributor_user_id: task.contributor_user_id,
                contributor_address: chain
                    .contributor
                    .clone()
                    .or_else(|| task.contributor_address.clone()),
                submission_id,
                evidence_hash,
                funded_at: timestamp(chain.funded_at),
                assigned_at: timestamp(chain.assigned_at),
                evidence_at: timestamp(chain.evidence_at),
                funded_block,
                last_synced_block: latest_block.map(|block| block as i64),
            },
        )
        .await?;

        // A chain that is already settled must finish the Stryde even if the
        // confirmation response was lost.
        if merged == EscrowState::Settled
            && matches!(
                stryde.stryde.status,
                StrydeStatus::Approved | StrydeStatus::PaymentPending
            )
        {
            self.complete_stryde(&mut tx, actor, &stryde).await?;
        }

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    /// Refresh only the contract state, for a read path.
    async fn sync_state_only(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<()> {
        let gateway = self.gateway()?.clone();

        let mut tx = self.db.begin().await?;

        let Some(task) = repo::lock_by_stryde(&mut tx, stryde_id).await? else {
            tx.rollback().await?;
            return Ok(());
        };

        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        let chain = gateway.get_task(&task.task_key).await?;
        let (submission_id, evidence_hash) = reconcile_evidence(&mut tx, stryde_id, &chain).await?;
        let merged = merge_state(task.state, chain.state);

        repo::observe(
            &mut tx,
            task.id,
            &Observation {
                state: Some(merged),
                funder_address: Some(chain.funder.clone()),
                contributor_address: chain.contributor.clone(),
                submission_id,
                evidence_hash,
                funded_at: timestamp(chain.funded_at),
                assigned_at: timestamp(chain.assigned_at),
                evidence_at: timestamp(chain.evidence_at),
                ..Observation::default()
            },
        )
        .await?;

        // A confirmation that was lost between the wallet and the API is repaired
        // here, and it must repair the Stryde's own state as well: a funded task
        // whose work is still `pending_funding` would be visible to nobody.
        self.open_when_funded(&mut tx, actor, &stryde, merged)
            .await?;

        tx.commit().await?;
        Ok(())
    }

    /// Open a Stryde whose reward has just been locked.
    ///
    /// Publishing a rewarded Stryde parks it in `pending_funding`. This is the
    /// only path that takes it out, and it runs after a funding transaction has
    /// been verified against the contract — not when the browser says it sent
    /// one.
    async fn open_when_funded(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
        state: EscrowState,
    ) -> AppResult<()> {
        if row.stryde.status != StrydeStatus::PendingFunding
            || state.rank() < EscrowState::Funded.rank()
        {
            return Ok(());
        }

        crate::modules::strydes::service::StrydeService::new(self.db.clone(), self.clock.clone())
            .apply_consequence_within(conn, actor, row.stryde.id, Trigger::ConfirmFunding, None)
            .await
    }

    async fn complete_stryde(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
    ) -> AppResult<()> {
        let mut current = row.stryde.status;

        if current == StrydeStatus::Approved {
            let facts = TransitionFacts::new(row.stryde.has_reward(), row.stryde.application_mode);
            crate::modules::strydes::domain::apply(current, Trigger::ReleasePayment, &facts)
                .map_err(|error| error.into_app_error(row.stryde.id))?;

            crate::modules::strydes::service::StrydeService::new(
                self.db.clone(),
                self.clock.clone(),
            )
            .apply_trigger_within(
                conn,
                actor,
                row.stryde.id,
                Trigger::ReleasePayment,
                None,
                None,
                None,
            )
            .await?;

            current = StrydeStatus::PaymentPending;
        }

        if current == StrydeStatus::PaymentPending {
            crate::modules::strydes::service::StrydeService::new(
                self.db.clone(),
                self.clock.clone(),
            )
            .apply_consequence_within(conn, actor, row.stryde.id, Trigger::Complete, None)
            .await?;
        }

        Ok(())
    }

    async fn cancel_stryde_if_possible(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
    ) -> AppResult<()> {
        let facts = TransitionFacts::new(row.stryde.has_reward(), row.stryde.application_mode);

        if !crate::modules::strydes::domain::permits(row.stryde.status, Trigger::Cancel, &facts) {
            return Ok(());
        }

        crate::modules::strydes::service::StrydeService::new(self.db.clone(), self.clock.clone())
            .apply_trigger_within(
                conn,
                actor,
                row.stryde.id,
                Trigger::Cancel,
                None,
                Some("Escrow refunded on-chain.".to_string()),
                None,
            )
            .await?;

        Ok(())
    }

    async fn require_visible(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
    ) -> AppResult<()> {
        let is_assignee = match actor.acting_user() {
            Some(user_id) => assignments_repo::has_active(conn, row.stryde.id, user_id).await?,
            None => false,
        };

        let context = organizations::authz_context(conn, actor, row.organization_id).await?;

        crate::authz::policy::authorize(
            actor,
            Action::StrydeRead,
            &resource_of(row, actor, is_assignee),
            &context,
        )
    }

    async fn require_org_admin(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
        action: Action,
    ) -> AppResult<()> {
        let context = organizations::authz_context(conn, actor, row.organization_id).await?;

        crate::authz::policy::authorize(actor, action, &resource_of(row, actor, false), &context)
    }

    async fn require_actor(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
        assignee: Uuid,
        action: Action,
    ) -> AppResult<()> {
        let user_id = actor.acting_user().ok_or_else(|| {
            AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to do that.")
        })?;

        let is_assignee = assignee == user_id
            || assignments_repo::has_active(conn, row.stryde.id, user_id).await?;

        let context = organizations::authz_context(conn, actor, row.organization_id).await?;

        crate::authz::policy::authorize(
            actor,
            action,
            &resource_of(row, actor, is_assignee),
            &context,
        )
    }

    async fn assemble(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        stryde: &StrydeRow,
        task: Option<EscrowTask>,
    ) -> AppResult<EscrowResponse> {
        let context = organizations::authz_context(conn, actor, stryde.organization_id).await?;

        let is_assignee = match actor.acting_user() {
            Some(user_id) => assignments_repo::has_active(conn, stryde.stryde.id, user_id).await?,
            None => false,
        };

        let resource = resource_of(stryde, actor, is_assignee);
        let allowed = |action: Action| {
            crate::authz::policy::authorize(actor, action, &resource, &context).is_ok()
        };

        let org_admin = allowed(Action::StrydeAssign);
        let can_settle = allowed(Action::PaymentRelease);

        let mut assignee_user_id = task.as_ref().and_then(|task| task.contributor_user_id);

        // The contributor chosen in StrydeSpot, before the choice is pushed
        // on-chain. Without it the organization that has just accepted somebody
        // is told to "choose a contributor" and has no control that can do it.
        if assignee_user_id.is_none() {
            assignee_user_id = assignments_repo::active_assignee(conn, stryde.stryde.id).await?;
        }

        // A reconciled assignment may only have an address. Resolve it to the
        // account that owns that wallet, so the interface names the right person
        // rather than whoever happens to hold the application-side assignment.
        if assignee_user_id.is_none()
            && let Some(address) = task
                .as_ref()
                .and_then(|task| task.contributor_address.as_deref())
            && let Some(wallet) =
                wallets_repo::find_by_address(conn, self.config.chain_id, address).await?
        {
            assignee_user_id = Some(wallet.user_id);
        }

        if assignee_user_id.is_none() && is_assignee {
            assignee_user_id = actor.acting_user();
        }

        let assignee = match assignee_user_id {
            Some(user_id) => {
                let user = users_repo::find_by_id(conn, user_id).await?;
                let wallet = wallets_repo::payout_wallet(conn, user_id).await?;

                user.map(|user| AssigneeView {
                    user_id,
                    handle: user.handle,
                    display_name: user.display_name,
                    wallet_address: wallet.as_ref().map(|wallet| wallet.address.clone()),
                    wallet_short: wallet.as_ref().map(|wallet| wallet.short_address()),
                })
            }
            None => None,
        };

        let latest = submissions_repo::list_for_stryde(conn, stryde.stryde.id, 1, None)
            .await?
            .into_iter()
            .next();

        let pending_submission = match latest {
            Some(submission)
                if matches!(
                    submission.status,
                    crate::domain::SubmissionStatus::Submitted
                        | crate::domain::SubmissionStatus::Approved
                ) =>
            {
                let evidence = submissions_repo::evidence_for(conn, &[submission.id]).await?;
                let hash = domain::evidence_hash(
                    stryde.stryde.id,
                    submission.id,
                    submission.revision,
                    &domain::evidence_digest(&evidence),
                );

                Some(PendingSubmissionView {
                    id: submission.id,
                    revision: submission.revision,
                    status: submission.status,
                    evidence_hash: hash,
                    created_at: submission.created_at,
                })
            }
            _ => None,
        };

        let is_contributor = actor.acting_user().is_some()
            && (assignee_user_id == actor.acting_user() || is_assignee);

        let now = self.clock.now();

        let escrow = match task {
            Some(task) => {
                let transactions = repo::list_transactions(conn, task.id).await?;

                let refund_available = match (task.state, task.assigned_at) {
                    (EscrowState::Funded, _) => true,
                    (EscrowState::Assigned, Some(assigned_at)) => {
                        now >= assigned_at
                            + chrono::Duration::seconds(self.config.refund_delay_seconds as i64)
                    }
                    _ => false,
                };

                let live = !stryde.stryde.status.is_terminal();
                let rail = self.enabled();

                // A commitment that is not the latest revision's needs anchoring.
                // Re-anchoring is legitimate: a change request produces a new
                // revision, and the contract allows the commitment to follow it.
                let evidence_outstanding = pending_submission.as_ref().is_some_and(|submission| {
                    task.evidence_hash.as_deref().is_none_or(|anchored| {
                        !anchored.eq_ignore_ascii_case(&submission.evidence_hash)
                    })
                });

                let anchored_is = |status: crate::domain::SubmissionStatus| {
                    pending_submission.as_ref().is_some_and(|submission| {
                        submission.status == status
                            && task.evidence_hash.as_deref().is_some_and(|anchored| {
                                anchored.eq_ignore_ascii_case(&submission.evidence_hash)
                            })
                    })
                };

                let actions = EscrowActions {
                    can_fund: rail
                        && org_admin
                        && live
                        && task.state == EscrowState::AwaitingFunding,
                    can_confirm_funding: rail
                        && org_admin
                        && live
                        && task.state == EscrowState::AwaitingFunding,
                    can_confirm_assignment: rail
                        && org_admin
                        && live
                        && task.state == EscrowState::Funded
                        && assignee
                            .as_ref()
                            .is_some_and(|assignee| assignee.wallet_address.is_some()),
                    can_confirm_evidence: rail
                        && is_contributor
                        && live
                        && matches!(
                            task.state,
                            EscrowState::Assigned | EscrowState::EvidenceSubmitted
                        )
                        && evidence_outstanding,
                    // One action for the organization: record the approval and
                    // pay. Offered only when the anchored commitment is the one
                    // the pending revision produced, so the two cannot disagree.
                    can_approve_and_pay: rail
                        && org_admin
                        && live
                        && task.state == EscrowState::EvidenceSubmitted
                        && anchored_is(crate::domain::SubmissionStatus::Submitted)
                        && matches!(
                            stryde.stryde.status,
                            StrydeStatus::Submitted | StrydeStatus::Validating
                        ),
                    can_settle: rail
                        && org_admin
                        && task.state == EscrowState::EvidenceSubmitted
                        && anchored_is(crate::domain::SubmissionStatus::Approved)
                        && matches!(
                            stryde.stryde.status,
                            StrydeStatus::Approved
                                | StrydeStatus::PaymentPending
                                | StrydeStatus::Cancelled
                        ),
                    can_refund: rail && org_admin && refund_available,
                    can_reconcile: rail
                        && !task.state.is_terminal()
                        && (org_admin || is_contributor),
                };

                Some(EscrowView {
                    stryde_id: task.stryde_id,
                    task_key: task.task_key.clone(),
                    chain_id: task.chain_id,
                    contract_address: task.contract_address.clone(),
                    token_address: task.token_address.clone(),
                    token_symbol: self.config.token_symbol.clone(),
                    token_decimals: task.token_decimals,
                    amount: task.amount.clone(),
                    // Presented as money, like every other amount in the
                    // product. The token and its decimals remain on `token_*`
                    // fields for the transaction itself.
                    amount_display: format!("${}", format_money(&task.amount, task.token_decimals)),
                    state: task.state,
                    funder_address: task.funder_address.clone(),
                    contributor_address: task.contributor_address.clone(),
                    evidence_hash: task.evidence_hash.clone(),
                    submission_id: task.submission_id,
                    funded_at: task.funded_at,
                    assigned_at: task.assigned_at,
                    evidence_at: task.evidence_at,
                    last_synced_at: task.last_synced_at,
                    transactions: transactions
                        .iter()
                        .map(|entry| transaction_view(entry, &self.config))
                        .collect(),
                    settlement_evidence_hash: task
                        .evidence_hash
                        .clone()
                        .filter(|_| actions.can_settle || actions.can_approve_and_pay),
                    settlement_submission_id: task
                        .submission_id
                        .filter(|_| actions.can_settle || actions.can_approve_and_pay),
                    actions,
                    assignee: assignee.clone(),
                    pending_submission,
                    explorer: EscrowExplorerView {
                        contract_url: Some(self.config.address_url(&task.contract_address)),
                        token_url: Some(self.config.address_url(&task.token_address)),
                        funder_url: Some(self.config.address_url(&task.funder_address)),
                        contributor_url: task
                            .contributor_address
                            .as_deref()
                            .map(|address| self.config.address_url(address)),
                    },
                })
            }
            None => None,
        };

        let ineligible_reason = eligibility(&self.config, stryde).err();
        let has_escrow = escrow.is_some();

        Ok(EscrowResponse {
            config: self.config_view(),
            escrow,
            eligible: org_admin
                && self.config.enabled()
                && !has_escrow
                && ineligible_reason.is_none(),
            ineligible_reason: if org_admin { ineligible_reason } else { None },
            viewer: EscrowViewer {
                is_organization_admin: org_admin,
                is_contributor,
                can_settle_reward: can_settle,
            },
        })
    }
}

// ─── View types ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowConfigView {
    pub enabled: bool,
    pub chain_id: u64,
    pub rpc_url: String,
    pub explorer_url: String,
    pub contract_address: Option<String>,
    pub token_address: String,
    pub token_symbol: String,
    pub token_decimals: u8,
    pub refund_delay_seconds: u64,
    pub confirmations: u64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowResponse {
    pub config: EscrowConfigView,
    pub escrow: Option<EscrowView>,
    /// Whether this viewer can prepare an escrow task now.
    pub eligible: bool,
    /// Why not, when `eligible` is false and the viewer is an administrator.
    pub ineligible_reason: Option<String>,
    pub viewer: EscrowViewer,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowViewer {
    pub is_organization_admin: bool,
    pub is_contributor: bool,
    pub can_settle_reward: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowView {
    pub stryde_id: Uuid,
    pub task_key: String,
    pub chain_id: i64,
    pub contract_address: String,
    pub token_address: String,
    pub token_symbol: String,
    pub token_decimals: i16,
    pub amount: String,
    pub amount_display: String,
    pub state: EscrowState,
    pub funder_address: String,
    pub contributor_address: Option<String>,
    pub evidence_hash: Option<String>,
    pub submission_id: Option<Uuid>,
    pub funded_at: Option<DateTime<Utc>>,
    pub assigned_at: Option<DateTime<Utc>>,
    pub evidence_at: Option<DateTime<Utc>>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub transactions: Vec<EscrowTransactionView>,
    pub actions: EscrowActions,
    pub assignee: Option<AssigneeView>,
    pub pending_submission: Option<PendingSubmissionView>,
    /// The hash a settlement transaction must name. Present only when paying is
    /// possible, so a client cannot construct a settle call from a stale value.
    pub settlement_evidence_hash: Option<String>,
    /// The revision a settlement would pay for.
    pub settlement_submission_id: Option<Uuid>,
    pub explorer: EscrowExplorerView,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowActions {
    pub can_fund: bool,
    pub can_confirm_funding: bool,
    pub can_confirm_assignment: bool,
    pub can_confirm_evidence: bool,
    /// Approve the submitted revision and release its reward in one action.
    pub can_approve_and_pay: bool,
    pub can_settle: bool,
    pub can_refund: bool,
    pub can_reconcile: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AssigneeView {
    pub user_id: Uuid,
    pub handle: String,
    pub display_name: String,
    pub wallet_address: Option<String>,
    pub wallet_short: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PendingSubmissionView {
    pub id: Uuid,
    pub revision: i32,
    pub status: crate::domain::SubmissionStatus,
    /// The exact hash the contributor must sign on-chain.
    pub evidence_hash: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowTransactionView {
    pub kind: EscrowTransactionKind,
    pub tx_hash: String,
    pub block_number: i64,
    pub explorer_url: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowExplorerView {
    pub contract_url: Option<String>,
    pub token_url: Option<String>,
    pub funder_url: Option<String>,
    pub contributor_url: Option<String>,
}

fn transaction_view(entry: &EscrowTransaction, config: &EscrowConfig) -> EscrowTransactionView {
    EscrowTransactionView {
        kind: entry.kind,
        tx_hash: entry.tx_hash.clone(),
        block_number: entry.block_number,
        explorer_url: config.transaction_url(&entry.tx_hash),
        created_at: entry.created_at,
    }
}

// ─── Checks and pure helpers ─────────────────────────────────────────────────

fn eligibility(config: &EscrowConfig, row: &StrydeRow) -> Result<(), String> {
    if !config.enabled() {
        return Err("Escrow is not configured on this deployment.".to_string());
    }

    if row.stryde.status == StrydeStatus::Draft {
        return Err("Publish the Stryde before funding it.".to_string());
    }

    if row.stryde.status.is_terminal() {
        return Err("This Stryde is already finished.".to_string());
    }

    if row.stryde.capacity != 1 {
        return Err(
            "Escrow funds one contributor per task. Set the capacity to one place.".to_string(),
        );
    }

    if row.stryde.reward_asset != RewardAsset::Erc20 {
        return Err("Escrow pays an ERC-20 token. Choose a token reward.".to_string());
    }

    if row.stryde.reward_chain_id != Some(config.chain_id as i64) {
        return Err(format!(
            "Escrow settles on chain {}. Choose that network for the reward.",
            config.chain_id
        ));
    }

    if row
        .stryde
        .reward_token_address
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
        != Some(config.token_address.as_str())
    {
        return Err(format!(
            "Escrow holds {} only. Set the reward token to {}.",
            config.token_symbol, config.token_address
        ));
    }

    if row
        .stryde
        .reward_amount
        .as_deref()
        .is_none_or(|amount| amount.parse::<alloy_primitives::U256>().is_err())
    {
        return Err("The reward amount is not a whole number.".to_string());
    }

    Ok(())
}

fn not_configured() -> AppError {
    AppError::unavailable(
        codes::ESCROW_UNAVAILABLE,
        "Escrow is not configured on this deployment.",
    )
}

fn require_contract(config: &EscrowConfig) -> AppResult<String> {
    config.contract_address.clone().ok_or_else(not_configured)
}

fn mismatch(detail: &str) -> AppError {
    AppError::unprocessable(codes::ESCROW_TRANSACTION_INVALID, detail)
}

fn assert_event(
    event: &VerifiedEscrowEvent,
    task: &EscrowTask,
    kind: EscrowTransactionKind,
) -> AppResult<()> {
    if event.kind != kind {
        return Err(mismatch("That is a different kind of escrow transaction."));
    }

    if !event.task_key.eq_ignore_ascii_case(&task.task_key) {
        return Err(mismatch(
            "That transaction belongs to a different escrow task.",
        ));
    }

    Ok(())
}

fn assert_actor(event: &VerifiedEscrowEvent, expected: &str, step: &str) -> AppResult<()> {
    if event
        .actor_address
        .as_deref()
        .is_none_or(|address| !address.eq_ignore_ascii_case(expected))
    {
        return Err(mismatch(&format!(
            "The {step} event names a different wallet than StrydeSpot expected."
        )));
    }

    Ok(())
}

fn assert_sender(event: &VerifiedEscrowEvent, expected: &str, step: &str) -> AppResult<()> {
    if event
        .from_address
        .as_deref()
        .is_none_or(|address| !address.eq_ignore_ascii_case(expected))
    {
        return Err(mismatch(&format!(
            "The {step} transaction was not sent by the expected wallet."
        )));
    }

    Ok(())
}

fn assert_amount(event: &VerifiedEscrowEvent, expected: &str) -> AppResult<()> {
    if event.amount.as_deref() != Some(expected) {
        return Err(mismatch(
            "The amount in that transaction does not match the funded amount.",
        ));
    }

    Ok(())
}

fn assert_chain_funder(chain: &OnChainTask, task: &EscrowTask) -> AppResult<()> {
    if !chain.funder.eq_ignore_ascii_case(&task.funder_address) {
        return Err(mismatch(
            "The contract records a different funder than StrydeSpot expected.",
        ));
    }

    if chain.amount != task.amount {
        return Err(mismatch(
            "The contract holds a different amount than the Stryde reward.",
        ));
    }

    Ok(())
}

fn assert_at_least(actual: &EscrowState, expected: EscrowState, step: &str) -> AppResult<()> {
    if actual.rank() < expected.rank() {
        return Err(AppError::unprocessable(
            codes::ESCROW_STATE_CONFLICT,
            format!(
                "Cannot {step}: the contract reports {}, which is behind {}.",
                actual.as_str(),
                expected.as_str()
            ),
        ));
    }

    Ok(())
}

fn merge_state(stored: EscrowState, observed: EscrowState) -> EscrowState {
    if observed.rank() >= stored.rank() {
        observed
    } else {
        stored
    }
}

fn timestamp(seconds: u64) -> Option<DateTime<Utc>> {
    if seconds == 0 {
        return None;
    }

    DateTime::<Utc>::from_timestamp(seconds as i64, 0)
}

fn stale(task: &EscrowTask, stale_after_seconds: u64) -> bool {
    match task.last_synced_at {
        None => true,
        Some(at) => Utc::now() - at >= chrono::Duration::seconds(stale_after_seconds as i64),
    }
}

/// The approved revision and the hash it commits to, if there is one.
async fn approved_evidence(
    conn: &mut Conn,
    stryde_id: Uuid,
) -> AppResult<Option<(submissions_repo::Submission, String)>> {
    let submission = submissions_repo::list_for_stryde(conn, stryde_id, 1, None)
        .await?
        .into_iter()
        .next()
        .filter(|submission| submission.status == crate::domain::SubmissionStatus::Approved);

    let Some(submission) = submission else {
        return Ok(None);
    };

    let evidence = submissions_repo::evidence_for(conn, &[submission.id]).await?;
    let hash = domain::evidence_hash(
        stryde_id,
        submission.id,
        submission.revision,
        &domain::evidence_digest(&evidence),
    );

    Ok(Some((submission, hash)))
}

/// The latest submission and the hash it commits to.
async fn latest_evidence(
    conn: &mut Conn,
    stryde_id: Uuid,
) -> AppResult<(submissions_repo::Submission, String)> {
    let submission = submissions_repo::list_for_stryde(conn, stryde_id, 1, None)
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| {
            AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "Submit your work in StrydeSpot before anchoring the evidence.",
            )
        })?;

    if !matches!(
        submission.status,
        crate::domain::SubmissionStatus::Submitted | crate::domain::SubmissionStatus::Approved
    ) {
        return Err(AppError::unprocessable(
            codes::ESCROW_STATE_CONFLICT,
            "The latest submission is not waiting for review or approved.",
        ));
    }

    let evidence = submissions_repo::evidence_for(conn, &[submission.id]).await?;
    let hash = domain::evidence_hash(
        stryde_id,
        submission.id,
        submission.revision,
        &domain::evidence_digest(&evidence),
    );

    Ok((submission, hash))
}

async fn reconcile_evidence(
    conn: &mut Conn,
    stryde_id: Uuid,
    chain: &OnChainTask,
) -> AppResult<(Option<Uuid>, Option<String>)> {
    let Some(chain_hash) = chain.evidence_hash.clone() else {
        return Ok((None, None));
    };

    if let Ok((submission, expected)) = latest_evidence(conn, stryde_id).await
        && expected.eq_ignore_ascii_case(&chain_hash)
    {
        return Ok((Some(submission.id), Some(chain_hash)));
    }

    Ok((None, Some(chain_hash)))
}

async fn record_transaction(
    conn: &mut Conn,
    task: &EscrowTask,
    event: &VerifiedEscrowEvent,
) -> AppResult<()> {
    if let Some(existing) =
        repo::find_transaction_by_hash(conn, task.chain_id, &event.tx_hash).await?
        && existing.escrow_task_id != task.id
    {
        return Err(AppError::conflict(
            codes::ESCROW_STATE_CONFLICT,
            "That transaction is already recorded against another escrow task.",
        ));
    }

    repo::insert_transaction(
        conn,
        ids::new_id(),
        task.id,
        task.chain_id,
        &event.tx_hash,
        event.kind,
        event.block_number as i64,
        event.from_address.as_deref(),
    )
    .await
    .map_err(|error| {
        // The row lock prevents this for one task; a cross-task race on the same
        // hash is still possible, and it is a conflict rather than a server
        // fault.
        match error
            .as_database_error()
            .and_then(|database| database.constraint())
        {
            Some("escrow_transactions_chain_tx_key")
            | Some("escrow_transactions_task_kind_key") => AppError::conflict(
                codes::ESCROW_STATE_CONFLICT,
                "That transaction is already recorded for an escrow task.",
            ),
            _ => AppError::from(error),
        }
    })?;

    Ok(())
}

async fn idempotent_or_conflict(
    existing: EscrowTransaction,
    tx_hash: &str,
    service: &EscrowService,
    actor: &Actor,
    stryde_id: Uuid,
) -> AppResult<EscrowResponse> {
    if existing.tx_hash.eq_ignore_ascii_case(tx_hash) {
        return service.view(actor, stryde_id).await;
    }

    Err(AppError::conflict(
        codes::ESCROW_STATE_CONFLICT,
        "This escrow step already has a confirmed transaction. Reconcile to refresh its state.",
    ))
}

async fn activity(
    conn: &mut Conn,
    stryde_id: Uuid,
    kind: ActivityKind,
    actor: &Actor,
    summary: String,
    detail: serde_json::Value,
) -> AppResult<()> {
    crate::modules::activity::record(conn, stryde_id, kind, actor, summary, detail).await?;
    Ok(())
}

async fn event_out(
    conn: &mut Conn,
    event_type: EventType,
    stryde_id: Uuid,
    actor: &Actor,
    task: &EscrowTask,
    event: &VerifiedEscrowEvent,
) -> AppResult<()> {
    crate::platform::events::append(
        conn,
        DomainEventDraft::new(
            event_type,
            AggregateType::Stryde,
            stryde_id,
            crate::modules::activity::actor_ref(actor),
            serde_json::json!({
                "task_key": task.task_key,
                "tx_hash": event.tx_hash,
                "block_number": event.block_number,
                "transition": event.kind.as_str(),
            }),
        ),
    )
    .await?;

    Ok(())
}

/// Render a smallest-unit amount with the token's decimals.
pub fn format_units(amount: &str, decimals: i16) -> String {
    let decimals = decimals.max(0) as usize;
    let negative = amount.starts_with('-');
    let digits = amount.trim_start_matches('-');

    let mut padded = digits.to_string();
    if padded.len() <= decimals {
        padded = format!("{}{}", "0".repeat(decimals + 1 - padded.len()), padded);
    }

    let split = padded.len() - decimals;
    let (whole, fraction) = padded.split_at(split);
    let fraction = fraction.trim_end_matches('0');

    let rendered = if fraction.is_empty() {
        whole.to_string()
    } else {
        format!("{whole}.{fraction}")
    };

    if negative {
        format!("-{rendered}")
    } else {
        rendered
    }
}

/// An amount of money, as the interface writes it.
///
/// The settlement asset is a stablecoin, so the amount is dollars. A fractional
/// amount keeps both cents (`$125.50`) and a whole one stays whole (`$500`),
/// which is how people write money and how the value was entered.
pub fn format_money(amount: &str, decimals: i16) -> String {
    let units = format_units(amount, decimals);

    match units.split_once('.') {
        Some((_, fraction)) if fraction.len() >= 2 => units,
        Some((whole, fraction)) => format!("{whole}.{fraction:0<2}"),
        None => units,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_render_with_six_decimals() {
        assert_eq!(format_units("500000000", 6), "500");
        assert_eq!(format_units("500500000", 6), "500.5");
        assert_eq!(format_units("1", 6), "0.000001");
        assert_eq!(format_units("0", 6), "0");
        assert_eq!(format_units("123456789", 6), "123.456789");
    }

    #[test]
    fn money_keeps_the_cents_it_has() {
        assert_eq!(format_money("500000000", 6), "500");
        assert_eq!(format_money("125500000", 6), "125.50");
        assert_eq!(format_money("125550000", 6), "125.55");
        assert_eq!(format_money("1500000", 6), "1.50");
    }

    #[test]
    fn amounts_render_at_other_precisions() {
        assert_eq!(format_units("1000000000000000000", 18), "1");
        assert_eq!(format_units("150", 0), "150");
    }

    #[test]
    fn state_only_moves_forward() {
        assert_eq!(
            merge_state(EscrowState::Funded, EscrowState::Assigned),
            EscrowState::Assigned
        );
        assert_eq!(
            merge_state(EscrowState::EvidenceSubmitted, EscrowState::Assigned),
            EscrowState::EvidenceSubmitted
        );
        assert_eq!(
            merge_state(EscrowState::Settled, EscrowState::Funded),
            EscrowState::Settled
        );
    }

    #[test]
    fn the_chain_timestamps_become_none_at_zero() {
        assert!(timestamp(0).is_none());
        assert!(timestamp(1_700_000_000).is_some());
    }
}
