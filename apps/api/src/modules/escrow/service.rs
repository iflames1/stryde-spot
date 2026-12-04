//! The escrow use cases.
//!
//! The rule this module exists to enforce: the application reflects the chain,
//! never the other way round. A client hands over a transaction hash; the service
//! reads the receipt and the contract, checks that the confirmed event says what
//! the client claims, and only then writes a row.
//!
//! Every confirmation is idempotent. Repeating the same transaction returns the
//! same view; presenting a different one for a step that already happened is a
//! conflict. That is what makes retrying safe when a response is lost.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::authz::{Action, Actor};
use crate::config::EscrowConfig;
use crate::domain::{ActivityKind, EscrowState, EscrowTransactionKind, ReviewMode};
use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::escrow::domain::{self, OnChainTask, VerifiedEscrowEvent};
use crate::modules::escrow::gateway::EscrowGateway;
use crate::modules::escrow::repo::{self, EscrowSlot, EscrowTask, EscrowTransaction, Observation};
use crate::modules::escrow::signer::{PlatformSigner, UnsignedTransaction};
use crate::modules::organizations;
use crate::modules::strydes::domain::Trigger;
use crate::modules::strydes::repo::{self as strydes_repo, StrydeRow};
use crate::modules::strydes::service::resource_of;
use crate::modules::submissions::repo as submissions_repo;
use crate::modules::wallets::repo as wallets_repo;
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::events::{AggregateType, DomainEventDraft, EventType};
use crate::platform::ids;

/// The settlement asset on QDay Aevum Testnet.
pub const AEVUM_TUSD8: &str = "0x456569838f1d43009A91ebA4263147Afd7233483";

#[derive(Clone)]
pub struct EscrowService {
    db: Db,
    clock: Arc<dyn Clock>,
    config: EscrowConfig,
    gateway: Option<Arc<dyn EscrowGateway>>,
    /// Where the web application lives; used for the links in payment and
    /// completion emails.
    web_url: String,
    /// Present only in the worker. The HTTP process never constructs one with a
    /// key, which is what keeps a request handler unable to move money.
    signer: Option<Arc<PlatformSigner>>,
}

impl EscrowService {
    pub fn new(
        db: Db,
        clock: Arc<dyn Clock>,
        config: EscrowConfig,
        gateway: Option<Arc<dyn EscrowGateway>>,
        web_url: String,
    ) -> Self {
        Self {
            db,
            clock,
            config,
            gateway,
            web_url,
            signer: None,
        }
    }

    /// Give this service the platform key. Used by the worker only.
    pub fn with_signer(mut self, signer: Arc<PlatformSigner>) -> Self {
        self.signer = Some(signer);
        self
    }

    pub fn signer(&self) -> Option<&Arc<PlatformSigner>> {
        self.signer.as_ref()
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
            confirmations: self.config.confirmations,
            operator_address: self.config.operator_address.clone().or_else(|| {
                self.signer
                    .as_ref()
                    .map(|signer| signer.address().to_string())
            }),
        }
    }

    /// Read the escrow for a Stryde.
    pub async fn view(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<EscrowResponse> {
        let mut conn = self.db.acquire().await?;

        let row = strydes_repo::find_row(&mut conn, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        self.require_visible(&mut conn, actor, &row).await?;

        let mut task = repo::find_by_stryde(&mut conn, stryde_id).await?;

        // A prepared but unfunded task has no on-chain counterpart, so asking for
        // it would log a failure on every page view.
        if actor.acting_user().is_some()
            && self.enabled()
            && task.as_ref().is_some_and(|task| {
                task.state == EscrowState::Funded && stale(task, self.config.sync_stale_seconds)
            })
        {
            match self.sync_state_only(actor, stryde_id).await {
                Ok(()) => task = repo::find_by_stryde(&mut conn, stryde_id).await?,
                Err(error) => {
                    tracing::warn!(%stryde_id, %error, "escrow state refresh failed");
                }
            }
        }

        self.assemble(&mut conn, actor, &row, task).await
    }

    /// Prepare a task for a Stryde being created, or re-bind an unfunded one.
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

        self.require_org_admin(&mut tx, actor, &row).await?;

        eligibility(&self.config, &row, self.config.chain_id)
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
            return Err(AppError::forbidden(
                codes::WALLET_NOT_LINKED,
                "That wallet belongs to another account.",
            ));
        }

        let amount = row
            .stryde
            .reward_amount
            .clone()
            .ok_or_else(|| AppError::internal(anyhow::anyhow!("a Stryde without a reward")))?;

        let task_key = domain::task_key(stryde_id);
        let contract_address = require_contract(&self.config)?;
        let operator_may_pay = row.stryde.review_mode == ReviewMode::Automatic;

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
                || existing.amount_per_slot != amount
                || existing.slots != row.stryde.capacity
                || existing.operator_may_pay != operator_may_pay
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
                row.stryde.capacity,
                operator_may_pay,
                actor_user,
                &normalized,
            )
            .await?;

            tx.commit().await?;

            tracing::info!(%stryde_id, task = %task.task_key, "escrow preparation rebound");

            return self.view(actor, stryde_id).await;
        }

        let task = repo::insert(
            &mut tx,
            &repo::NewEscrowTask {
                id: ids::new_id(),
                stryde_id,
                chain_id: self.config.chain_id as i64,
                contract_address,
                token_address: self.config.token_address.clone(),
                token_decimals: i16::from(self.config.token_decimals),
                task_key,
                amount_per_slot: amount,
                slots: row.stryde.capacity,
                operator_may_pay,
                funder_user_id: actor_user,
                funder_address: normalized,
            },
        )
        .await?;

        tx.commit().await?;

        tracing::info!(%stryde_id, task = %task.task_key, "escrow prepared");

        self.view(actor, stryde_id).await
    }

    /// Confirm that the funding transaction locked every place.
    pub async fn confirm_funding(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        tx_hash: &str,
    ) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let (stryde, task) = {
            let mut tx = self.db.begin().await?;
            let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
                .await?
                .ok_or_else(|| AppError::not_found("No such Stryde."))?;
            self.require_org_admin(&mut tx, actor, &stryde).await?;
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

            tx.commit().await?;
            (stryde, task)
        };

        let event = gateway
            .verify_event(tx_hash, EscrowTransactionKind::Fund, &task.task_key)
            .await?;

        assert_event(&event, &task, EscrowTransactionKind::Fund)?;
        assert_address(
            event.actor_address.as_deref(),
            &task.funder_address,
            "funding",
        )?;
        assert_address(
            event.from_address.as_deref(),
            &task.funder_address,
            "funding",
        )?;
        assert_amount(event.amount.as_deref(), &task.amount_per_slot)?;

        let chain = gateway.get_task(&task.task_key).await?;
        assert_chain_matches(&chain, &task)?;

        // Who settles this Stryde is derived from its conditions, and the task was
        // prepared from the same value. If the two disagree, the conditions were
        // edited after preparation and the transaction in hand would lock money
        // under terms this Stryde no longer has.
        if chain.operator_may_pay != (stryde.stryde.review_mode == ReviewMode::Automatic) {
            return Err(mismatch(
                "The Stryde's conditions changed since its escrow was prepared. Open it again and fund the new task.",
            ));
        }

        if chain.state != EscrowState::Funded && chain.state != EscrowState::Settled {
            return Err(mismatch(
                "The contract does not report this task as funded.",
            ));
        }

        let mut tx = self.db.begin().await?;
        let current_stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;
        self.require_org_admin(&mut tx, actor, &current_stryde)
            .await?;
        let current_task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| {
                AppError::not_found("This Stryde has not been prepared for escrow yet.")
            })?;

        if let Some(existing) =
            repo::find_transaction(&mut tx, current_task.id, EscrowTransactionKind::Fund).await?
        {
            tx.rollback().await?;
            return idempotent_or_conflict(existing, tx_hash, self, actor, stryde_id).await;
        }

        if current_task.id != task.id
            || current_task.task_key != task.task_key
            || current_task.funder_address != task.funder_address
            || current_task.amount_per_slot != task.amount_per_slot
            || current_task.slots != task.slots
            || current_task.operator_may_pay != task.operator_may_pay
            || current_stryde.stryde.review_mode != stryde.stryde.review_mode
        {
            return Err(AppError::conflict(
                codes::ESCROW_STATE_CONFLICT,
                "The escrow terms changed while the transaction was being checked. Try again.",
            ));
        }

        if chain.operator_may_pay != (current_stryde.stryde.review_mode == ReviewMode::Automatic) {
            return Err(mismatch(
                "The Stryde's conditions changed since escrow was prepared. Open it again and fund the new task.",
            ));
        }

        record_transaction(&mut tx, &current_task, &event).await?;

        repo::observe(
            &mut tx,
            current_task.id,
            &Observation {
                state: Some(EscrowState::Funded),
                funder_address: Some(chain.funder.clone()),
                funded_at: timestamp(chain.funded_at),
                funded_block: Some(event.block_number as i64),
                last_synced_block: Some(event.block_number as i64),
            },
        )
        .await?;

        // Funding is what makes a Stryde publishable: the money is locked, so the
        // work can be opened without a window where it promises an unfunded reward.
        crate::modules::strydes::service::StrydeService::new(self.db.clone(), self.clock.clone())
            .with_web_url(&self.web_url)
            .apply_trigger_within(&mut tx, actor, stryde_id, Trigger::Publish, None, None)
            .await?;

        activity(
            &mut tx,
            stryde_id,
            ActivityKind::EscrowFunded,
            actor,
            format!(
                "Locked {} for {} place(s)",
                money(&current_task.amount_per_slot, current_task.token_decimals),
                current_task.slots
            ),
            serde_json::json!({
                    "task_key": current_task.task_key,
                    "amount_per_slot": current_task.amount_per_slot,
                    "slots": current_task.slots,
                "tx_hash": event.tx_hash,
            }),
        )
        .await?;

        event_out(
            &mut tx,
            EventType::EscrowFunded,
            stryde_id,
            actor,
            &current_task,
            &event,
        )
        .await?;

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    /// Approve a submission and allocate a place for it.
    ///
    /// The response names the exact `paySlot` call the organization signs. The
    /// money moves when that transaction is confirmed through `confirm_payout`.
    pub async fn approve(
        &self,
        actor: &Actor,
        submission_id: Uuid,
    ) -> AppResult<PayoutInstruction> {
        let mut tx = self.db.begin().await?;

        let submission = submissions_repo::find(&mut tx, submission_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such submission."))?;

        let row = strydes_repo::lock_for_update(&mut tx, submission.stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        let context = organizations::authz_context(&mut tx, actor, row.organization_id).await?;
        crate::authz::policy::authorize(
            actor,
            Action::ReviewDecide,
            &resource_of(&row, actor, false),
            &context,
        )?;

        let instruction = self
            .approve_within(&mut tx, actor, &row, submission_id)
            .await?;

        tx.commit().await?;

        Ok(instruction)
    }

    /// Approve and, when the platform is allowed to, pay.
    ///
    /// This is the worker's entry point for automatic review. It is the only
    /// method here that signs.
    pub async fn autopay(&self, submission_id: Uuid) -> AppResult<Option<PayoutInstruction>> {
        let signer = self.signer.clone().ok_or_else(|| {
            AppError::internal(anyhow::anyhow!("the worker has no settlement key"))
        })?;

        let actor = Actor::System;

        let mut tx = self.db.begin().await?;

        let submission = submissions_repo::find(&mut tx, submission_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such submission."))?;

        let row = strydes_repo::lock_for_update(&mut tx, submission.stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        if row.stryde.review_mode != ReviewMode::Automatic {
            tx.rollback().await?;
            return Ok(None);
        }

        if submission.verification_status != crate::domain::SubmissionVerification::RequirementsMet
        {
            tx.rollback().await?;
            return Ok(None);
        }

        let instruction = self
            .approve_within(&mut tx, &actor, &row, submission_id)
            .await?;

        tx.commit().await?;

        // A retry rebroadcasts the same signed transaction until the chain
        // confirms it; it never signs a second payout for this slot.
        if let Some(slot) = {
            let mut conn = self.db.acquire().await?;
            repo::find_slot_for_submission(&mut conn, submission_id).await?
        } {
            if slot.state == "paid" {
                return Ok(Some(instruction));
            }

            if let Some(raw) = slot.signed_transaction.as_deref() {
                let tx_hash = slot.tx_hash.as_deref().ok_or_else(|| {
                    AppError::internal(anyhow::anyhow!(
                        "a signed payout transaction is missing its transaction hash"
                    ))
                })?;
                self.broadcast_and_confirm_payout(&actor, submission_id, tx_hash, raw)
                    .await?;
                return Ok(Some(instruction));
            }

            if let Some(tx_hash) = slot.tx_hash.as_deref() {
                self.confirm_payout(&actor, submission_id, tx_hash).await?;
                return Ok(Some(instruction));
            }
        }

        let task = {
            let mut conn = self.db.acquire().await?;
            repo::find_by_stryde(&mut conn, row.stryde.id)
                .await?
                .ok_or_else(|| AppError::not_found("No such escrow task."))?
        };

        if !task.operator_may_pay {
            return Ok(Some(instruction));
        }

        let calldata = pay_slot_calldata(&instruction);
        let gas_price = self.gateway()?.gas_price().await?;
        let gas_limit = self
            .gateway()?
            .estimate_gas(signer.address(), &task.contract_address, &calldata)
            .await?;

        let chain_id = i64::try_from(self.config.chain_id)
            .map_err(|error| AppError::internal(anyhow::Error::from(error)))?;

        // A transaction-scoped advisory lock serializes nonce allocation across
        // every worker using this operator account. The counter and slot payload
        // commit together before the signed transaction is broadcast.
        let (raw, tx_hash, already_paid) = {
            let mut tx = self.db.begin().await?;
            repo::lock_operator_nonce(&mut tx, chain_id, signer.address()).await?;

            let slot = repo::find_slot_for_submission(&mut tx, submission_id)
                .await?
                .ok_or_else(|| {
                    AppError::conflict(
                        codes::ESCROW_STATE_CONFLICT,
                        "The payout slot disappeared before the transaction could be saved.",
                    )
                })?;

            if slot.state == "paid" {
                tx.commit().await?;
                (None, None, true)
            } else if slot.signed_transaction.is_some() && slot.tx_hash.is_some() {
                tx.commit().await?;
                (slot.signed_transaction, slot.tx_hash, false)
            } else if let Some(tx_hash) = slot.tx_hash {
                tx.commit().await?;
                (None, Some(tx_hash), false)
            } else {
                let pending_nonce = self.gateway()?.nonce(signer.address()).await?;
                let pending_nonce = i64::try_from(pending_nonce)
                    .map_err(|error| AppError::internal(anyhow::Error::from(error)))?;
                let nonce = repo::reserve_operator_nonce(
                    &mut tx,
                    chain_id,
                    signer.address(),
                    pending_nonce,
                )
                .await?;
                let nonce = u64::try_from(nonce)
                    .map_err(|error| AppError::internal(anyhow::Error::from(error)))?;

                let raw = signer.sign(&UnsignedTransaction {
                    nonce,
                    gas_price: &gas_price,
                    gas_limit: gas_limit + gas_limit / 5,
                    to: &task.contract_address,
                    data: &calldata,
                    chain_id: self.config.chain_id,
                })?;
                let tx_hash = signed_transaction_hash(&raw)?;

                if !repo::set_slot_signed_transaction(&mut tx, slot.id, &tx_hash, &raw).await? {
                    return Err(AppError::conflict(
                        codes::ESCROW_STATE_CONFLICT,
                        "A different payout transaction is already recorded for this slot.",
                    ));
                }

                tx.commit().await?;
                (Some(raw), Some(tx_hash), false)
            }
        };

        if already_paid {
            return Ok(Some(instruction));
        }

        let tx_hash = tx_hash.ok_or_else(|| {
            AppError::internal(anyhow::anyhow!(
                "a payout slot is missing its transaction hash"
            ))
        })?;

        if let Some(raw) = raw {
            self.broadcast_and_confirm_payout(&actor, submission_id, &tx_hash, &raw)
                .await?;
        } else {
            self.confirm_payout(&actor, submission_id, &tx_hash).await?;
        }

        Ok(Some(instruction))
    }

    async fn broadcast_and_confirm_payout(
        &self,
        actor: &Actor,
        submission_id: Uuid,
        tx_hash: &str,
        raw: &str,
    ) -> AppResult<()> {
        match self.gateway()?.send_raw_transaction(raw).await {
            Ok(broadcast_hash) => ensure_transaction_hash_matches(tx_hash, &broadcast_hash)?,
            Err(broadcast_error) => {
                if self
                    .confirm_payout(actor, submission_id, tx_hash)
                    .await
                    .is_ok()
                {
                    return Ok(());
                }

                return Err(broadcast_error);
            }
        }

        tracing::info!(%submission_id, %tx_hash, "automatic payout sent");

        // The receipt may not exist yet; returning the transient error is what
        // makes the queue retry instead of losing the payout.
        self.confirm_payout(actor, submission_id, tx_hash).await?;

        Ok(())
    }

    /// The approval and slot allocation, inside a caller's transaction.
    async fn approve_within(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
        submission_id: Uuid,
    ) -> AppResult<PayoutInstruction> {
        let submission = submissions_repo::find(conn, submission_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such submission."))?;

        let task = repo::lock_by_stryde(conn, row.stryde.id)
            .await?
            .ok_or_else(|| {
                AppError::unprocessable(
                    codes::ESCROW_STATE_CONFLICT,
                    "This Stryde has no escrow task.",
                )
            })?;

        if task.state != EscrowState::Funded && task.state != EscrowState::Settled {
            return Err(AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "The reward is not locked, so there is nothing to pay from.",
            ));
        }

        // A repeated approval of the same submission returns the same instruction
        // rather than allocating a second place.
        if let Some(mut slot) = repo::find_slot_for_submission(conn, submission_id).await? {
            if slot.state == "reserved"
                && slot
                    .contributor_address
                    .eq_ignore_ascii_case(&task.funder_address)
            {
                if slot.tx_hash.is_some() || slot.signed_transaction.is_some() {
                    return Err(AppError::conflict(
                        codes::ESCROW_STATE_CONFLICT,
                        "A payout transaction is already prepared for the funding wallet and cannot be safely redirected. Contact support.",
                    ));
                }

                let wallet = wallets_repo::payout_wallet_avoiding(
                    conn,
                    submission.contributor_user_id,
                    &task.funder_address,
                )
                .await?
                .ok_or_else(payout_wallet_must_differ)?;

                if !repo::update_reserved_slot_recipient(conn, slot.id, &wallet.address).await? {
                    return Err(AppError::conflict(
                        codes::ESCROW_STATE_CONFLICT,
                        "The payout slot changed while it was being prepared. Try again.",
                    ));
                }

                slot.contributor_address = wallet.address;
            }

            return Ok(instruction_for(&task, &slot));
        }

        if !submission.status.awaits_decision() {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "That submission has already been decided.",
            ));
        }

        let filled = repo::count_slots(conn, task.id).await? as i32;

        if task.state == EscrowState::Settled || filled >= task.slots {
            return Err(AppError::conflict(
                codes::CONFLICT,
                "Every place on this Stryde has been filled.",
            ));
        }

        let evidence = submissions_repo::evidence_for(conn, &[submission.id]).await?;
        let evidence_hash = domain::evidence_hash(
            row.stryde.id,
            submission.id,
            &domain::evidence_digest(&evidence),
        );

        let wallet = wallets_repo::payout_wallet_avoiding(
            conn,
            submission.contributor_user_id,
            &task.funder_address,
        )
        .await?
        .ok_or_else(payout_wallet_must_differ)?;

        let slot_index = repo::next_free_slot(conn, task.id)
            .await?
            .ok_or_else(|| AppError::conflict(codes::CONFLICT, "Every place has been filled."))?;

        let slot = repo::insert_slot(
            conn,
            ids::new_id(),
            task.id,
            slot_index,
            submission.contributor_user_id,
            &wallet.address,
            submission.id,
            &evidence_hash,
        )
        .await
        .map_err(|error| repo::slot_conflict(&error))?;

        submissions_repo::approve_with_slot(conn, submission.id, slot_index)
            .await?
            .ok_or_else(|| {
                AppError::conflict(codes::CONFLICT, "That submission has already been decided.")
            })?;

        let reviewer = actor.acting_user().unwrap_or(task.funder_user_id);

        submissions_repo::insert_review(
            conn,
            ids::new_id(),
            submission.id,
            row.stryde.id,
            submissions_repo::Reviewer::User(reviewer),
            crate::domain::ReviewDecision::Approved,
            None,
        )
        .await?;

        activity(
            conn,
            row.stryde.id,
            ActivityKind::Approved,
            actor,
            format!("Accepted a submission for place {}", slot_index + 1),
            serde_json::json!({
                "submission_id": submission.id,
                "slot_index": slot_index,
                "evidence_hash": evidence_hash,
            }),
        )
        .await?;

        append_event(
            conn,
            EventType::ReviewCompleted,
            submission.id,
            actor,
            serde_json::json!({
                "stryde_id": row.stryde.id,
                "submission_id": submission.id,
                "decision": "approved",
                "slot_index": slot_index,
            }),
        )
        .await?;

        Ok(instruction_for(&task, &slot))
    }

    /// Confirm a payout transaction.
    pub async fn confirm_payout(
        &self,
        actor: &Actor,
        submission_id: Uuid,
        tx_hash: &str,
    ) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let (stryde_id, slot, task) = {
            let mut tx = self.db.begin().await?;

            let slot = repo::find_slot_for_submission(&mut tx, submission_id)
                .await?
                .ok_or_else(|| {
                    AppError::unprocessable(
                        codes::ESCROW_STATE_CONFLICT,
                        "That submission has not been approved for payment yet.",
                    )
                })?;

            let stryde_id = slot_submission_stryde(&mut tx, submission_id).await?;

            let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
                .await?
                .ok_or_else(|| AppError::not_found("No such Stryde."))?;

            let task = repo::lock_by_stryde(&mut tx, stryde.stryde.id)
                .await?
                .ok_or_else(|| AppError::not_found("No such escrow task."))?;

            self.require_org_admin_or_operator(&mut tx, actor, &stryde)
                .await?;

            if slot.state == "paid" {
                tx.rollback().await?;
                return self.view(actor, stryde.stryde.id).await;
            }

            tx.commit().await?;
            (stryde_id, slot, task)
        };

        let event = gateway
            .verify_event(tx_hash, EscrowTransactionKind::Payout, &task.task_key)
            .await?;

        assert_event(&event, &task, EscrowTransactionKind::Payout)?;

        if event.slot_index != Some(slot.slot_index as u32) {
            return Err(mismatch("That transaction paid a different place."));
        }

        if event.evidence_hash.as_deref() != Some(slot.evidence_hash.as_str()) {
            return Err(mismatch(
                "That transaction paid for different evidence than the approved submission.",
            ));
        }

        assert_address(
            event.actor_address.as_deref(),
            &slot.contributor_address,
            "payout",
        )?;

        assert_amount(event.amount.as_deref(), &task.amount_per_slot)?;

        let sender = event.from_address.as_deref().unwrap_or_default();

        if !sender.eq_ignore_ascii_case(&task.funder_address)
            && !sender.eq_ignore_ascii_case(self.operator_address().as_deref().unwrap_or(""))
        {
            return Err(mismatch("That payout was sent by an unexpected wallet."));
        }

        let chain = gateway.get_task(&task.task_key).await?;

        if chain.paid_slots <= slot.slot_index as u32 {
            return Err(mismatch("The contract does not report that place as paid."));
        }

        let mut tx = self.db.begin().await?;
        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;
        let current_task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such escrow task."))?;
        self.require_org_admin_or_operator(&mut tx, actor, &stryde)
            .await?;

        let current_slot = repo::find_slot_for_submission(&mut tx, submission_id)
            .await?
            .ok_or_else(|| {
                AppError::unprocessable(
                    codes::ESCROW_STATE_CONFLICT,
                    "That submission has not been approved for payment yet.",
                )
            })?;

        if current_slot.state == "paid" {
            tx.rollback().await?;
            return self.view(actor, stryde_id).await;
        }

        if current_task.id != task.id
            || current_task.task_key != task.task_key
            || current_slot.id != slot.id
            || current_slot.slot_index != slot.slot_index
            || current_slot.evidence_hash != slot.evidence_hash
            || current_slot.contributor_address != slot.contributor_address
        {
            return Err(AppError::conflict(
                codes::ESCROW_STATE_CONFLICT,
                "The payout details changed while the transaction was being checked. Try again.",
            ));
        }

        record_transaction(&mut tx, &task, &event).await?;
        repo::mark_slot_paid(&mut tx, task.id, slot.slot_index, tx_hash).await?;
        let updated = repo::increment_paid_slots(&mut tx, task.id).await?;

        // Tell the contributor their place was paid. This runs inside the same
        // transaction, so the email is only scheduled if the payout is recorded.
        self.notify_contributor_paid(
            &mut tx,
            &stryde,
            &money(&task.amount_per_slot, task.token_decimals),
            slot.contributor_user_id,
        )
        .await?;

        activity(
            &mut tx,
            stryde.stryde.id,
            ActivityKind::EscrowPaid,
            actor,
            format!(
                "Paid {} for place {}",
                money(&task.amount_per_slot, task.token_decimals),
                slot.slot_index + 1
            ),
            serde_json::json!({
                "task_key": task.task_key,
                "slot_index": slot.slot_index,
                "contributor_address": slot.contributor_address,
                "tx_hash": event.tx_hash,
            }),
        )
        .await?;

        event_out(
            &mut tx,
            EventType::EscrowSettled,
            stryde.stryde.id,
            actor,
            &task,
            &event,
        )
        .await?;

        // Every place paid is the only thing that completes a Stryde.
        if updated.paid_slots >= updated.slots {
            crate::modules::strydes::service::StrydeService::new(
                self.db.clone(),
                self.clock.clone(),
            )
            .with_web_url(&self.web_url)
            .complete_within(&mut tx, actor, stryde.stryde.id)
            .await?;

            // The Stryde just completed: the funder learns the places are paid.
            self.notify_funder_completed(&mut tx, &stryde, task.funder_user_id)
                .await?;
        }

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    /// Confirm that the organization reclaimed every unpaid place.
    pub async fn confirm_refund(
        &self,
        actor: &Actor,
        stryde_id: Uuid,
        tx_hash: &str,
    ) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let (stryde, task) = {
            let mut tx = self.db.begin().await?;
            let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
                .await?
                .ok_or_else(|| AppError::not_found("No such Stryde."))?;
            self.require_org_admin(&mut tx, actor, &stryde).await?;
            let task = repo::lock_by_stryde(&mut tx, stryde_id)
                .await?
                .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;

            if let Some(existing) =
                repo::find_transaction(&mut tx, task.id, EscrowTransactionKind::Refund).await?
            {
                tx.rollback().await?;
                return idempotent_or_conflict(existing, tx_hash, self, actor, stryde_id).await;
            }

            if repo::count_slots(&mut tx, task.id).await? > 0 {
                return Err(AppError::unprocessable(
                    codes::ESCROW_STATE_CONFLICT,
                    "A place has already been paid on this Stryde, so it cannot be refunded.",
                ));
            }

            if strydes_repo::has_pending_submission(&mut tx, stryde_id).await? {
                return Err(AppError::unprocessable(
                    codes::INVALID_TRANSITION,
                    "A submission is waiting for a decision. Decide it before cancelling.",
                ));
            }

            tx.commit().await?;
            (stryde, task)
        };

        let event = gateway
            .verify_event(tx_hash, EscrowTransactionKind::Refund, &task.task_key)
            .await?;

        assert_event(&event, &task, EscrowTransactionKind::Refund)?;
        assert_address(
            event.actor_address.as_deref(),
            &task.funder_address,
            "refund",
        )?;
        assert_address(
            event.from_address.as_deref(),
            &task.funder_address,
            "refund",
        )?;

        let chain = gateway.get_task(&task.task_key).await?;

        if chain.state != EscrowState::Refunded {
            return Err(mismatch(
                "The contract has not refunded this task, whatever the receipt says.",
            ));
        }

        let mut tx = self.db.begin().await?;
        let current_stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;
        self.require_org_admin(&mut tx, actor, &current_stryde)
            .await?;
        let current_task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;

        if let Some(existing) =
            repo::find_transaction(&mut tx, current_task.id, EscrowTransactionKind::Refund).await?
        {
            tx.rollback().await?;
            return idempotent_or_conflict(existing, tx_hash, self, actor, stryde_id).await;
        }

        if current_task.id != task.id
            || current_task.task_key != task.task_key
            || current_task.funder_address != task.funder_address
            || current_task.amount_per_slot != task.amount_per_slot
            || current_task.slots != task.slots
            || current_stryde.stryde.status != stryde.stryde.status
        {
            return Err(AppError::conflict(
                codes::ESCROW_STATE_CONFLICT,
                "The escrow terms changed while the transaction was being checked. Try again.",
            ));
        }

        if repo::count_slots(&mut tx, current_task.id).await? > 0 {
            return Err(AppError::unprocessable(
                codes::ESCROW_STATE_CONFLICT,
                "A place has already been paid on this Stryde, so it cannot be refunded.",
            ));
        }

        if strydes_repo::has_pending_submission(&mut tx, stryde_id).await? {
            return Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "A submission is waiting for a decision. Decide it before cancelling.",
            ));
        }

        record_transaction(&mut tx, &current_task, &event).await?;

        repo::observe(
            &mut tx,
            current_task.id,
            &Observation {
                state: Some(EscrowState::Refunded),
                last_synced_block: Some(event.block_number as i64),
                ..Observation::default()
            },
        )
        .await?;

        crate::modules::strydes::service::StrydeService::new(self.db.clone(), self.clock.clone())
            .with_web_url(&self.web_url)
            .apply_trigger_within(
                &mut tx,
                actor,
                stryde_id,
                Trigger::Cancel,
                None,
                Some("Reward refunded.".to_string()),
            )
            .await?;

        activity(
            &mut tx,
            stryde_id,
            ActivityKind::EscrowRefunded,
            actor,
            format!(
                "Refunded {}",
                money(
                    &(task
                        .amount_per_slot
                        .parse::<alloy_primitives::U256>()
                        .map(|a| a * alloy_primitives::U256::from(
                            (task.slots - task.paid_slots) as u64
                        ))
                        .unwrap_or_default()
                        .to_string()),
                    task.token_decimals
                )
            ),
            serde_json::json!({
                "task_key": task.task_key,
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
    pub async fn reconcile(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<EscrowResponse> {
        let gateway = self.gateway()?.clone();

        let task = {
            let mut tx = self.db.begin().await?;
            let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
                .await?
                .ok_or_else(|| AppError::not_found("No such Stryde."))?;
            self.require_visible(&mut tx, actor, &stryde).await?;
            let task = repo::lock_by_stryde(&mut tx, stryde_id)
                .await?
                .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;
            tx.commit().await?;
            task
        };

        let events = gateway
            .task_events(&task.task_key, task.funded_block.unwrap_or(0).max(0) as u64)
            .await?;
        let chain = gateway.get_task(&task.task_key).await?;

        let mut tx = self.db.begin().await?;
        let stryde = strydes_repo::lock_for_update(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;
        self.require_visible(&mut tx, actor, &stryde).await?;
        let current_task = repo::lock_by_stryde(&mut tx, stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("This Stryde has no escrow task."))?;

        if current_task.id != task.id || current_task.task_key != task.task_key {
            return Err(AppError::conflict(
                codes::ESCROW_STATE_CONFLICT,
                "The escrow task changed while it was being checked. Try again.",
            ));
        }

        for event in &events {
            // Keyed by hash only: a task has one funding and one refund but any
            // number of payouts, so "this kind already exists" would skip them.
            if repo::find_transaction_by_hash(&mut tx, current_task.chain_id, &event.tx_hash)
                .await?
                .is_none()
            {
                record_transaction(&mut tx, &current_task, event).await?;
            }

            // A payout log repairs the place it paid, even when the confirmation
            // response was lost.
            if event.kind == EscrowTransactionKind::Payout
                && let Some(index) = event.slot_index
                && let Some(slot) = repo::find_slot(&mut tx, current_task.id, index as i32).await?
                && slot.state == "reserved"
            {
                repo::mark_slot_paid(&mut tx, current_task.id, slot.slot_index, &event.tx_hash)
                    .await?;
            }
        }

        let paid = repo::list_slots(&mut tx, current_task.id)
            .await?
            .iter()
            .filter(|slot| slot.state == "paid")
            .count() as i32;

        let state = match chain.state {
            EscrowState::Refunded => EscrowState::Refunded,
            EscrowState::Settled => EscrowState::Settled,
            _ => EscrowState::Funded,
        };

        repo::observe(
            &mut tx,
            current_task.id,
            &Observation {
                state: Some(state),
                funder_address: Some(chain.funder.clone()),
                funded_at: timestamp(chain.funded_at),
                last_synced_block: events
                    .iter()
                    .map(|event| event.block_number)
                    .max()
                    .map(|b| b as i64),
                ..Observation::default()
            },
        )
        .await?;

        if paid >= chain.slots as i32 && chain.slots > 0 {
            crate::modules::strydes::service::StrydeService::new(
                self.db.clone(),
                self.clock.clone(),
            )
            .with_web_url(&self.web_url)
            .complete_within(&mut tx, actor, stryde_id)
            .await?;

            // The reconcile discovered the final payment: the funder learns the
            // places are paid, if they have a verified email.
            self.notify_funder_completed(&mut tx, &stryde, current_task.funder_user_id)
                .await?;
        }

        tx.commit().await?;

        self.view(actor, stryde_id).await
    }

    async fn sync_state_only(&self, actor: &Actor, stryde_id: Uuid) -> AppResult<()> {
        let gateway = self.gateway()?.clone();

        let task = {
            let mut conn = self.db.acquire().await?;
            repo::find_by_stryde(&mut conn, stryde_id).await?
        };

        let Some(task) = task else {
            return Ok(());
        };

        let chain = gateway.get_task(&task.task_key).await?;

        let mut tx = self.db.begin().await?;
        let Some(current) = repo::lock_by_stryde(&mut tx, stryde_id).await? else {
            tx.rollback().await?;
            return Ok(());
        };

        if current.id != task.id || current.task_key != task.task_key {
            tx.rollback().await?;
            return Ok(());
        }

        let state = match chain.state {
            EscrowState::Refunded => EscrowState::Refunded,
            EscrowState::Settled => EscrowState::Settled,
            _ => EscrowState::Funded,
        };

        repo::observe(
            &mut tx,
            task.id,
            &Observation {
                state: Some(state),
                funder_address: Some(chain.funder.clone()),
                funded_at: timestamp(chain.funded_at),
                ..Observation::default()
            },
        )
        .await?;

        let _ = actor;

        tx.commit().await?;
        Ok(())
    }

    fn operator_address(&self) -> Option<String> {
        self.config.operator_address.clone().or_else(|| {
            self.signer
                .as_ref()
                .map(|signer| signer.address().to_string())
        })
    }

    // ─── Authorization helpers ──────────────────────────────────────────────

    async fn require_visible(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
    ) -> AppResult<()> {
        // The scheduler reads through the same path when it settles its own
        // payout; it has no memberships to resolve and no visibility to hide.
        if matches!(actor, Actor::System) {
            return Ok(());
        }

        let is_contributor = match actor.acting_user() {
            Some(user_id) => strydes_repo::has_any_submission(conn, row.stryde.id, user_id).await?,
            None => false,
        };

        let context = organizations::authz_context(conn, actor, row.organization_id).await?;

        crate::authz::policy::authorize(
            actor,
            Action::StrydeRead,
            &resource_of(row, actor, is_contributor),
            &context,
        )
    }

    async fn require_org_admin(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
    ) -> AppResult<()> {
        let context = organizations::authz_context(conn, actor, row.organization_id).await?;

        crate::authz::policy::authorize(
            actor,
            Action::StrydeCreate,
            &resource_of(row, actor, false),
            &context,
        )
    }

    async fn require_org_admin_or_operator(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        row: &StrydeRow,
    ) -> AppResult<()> {
        match actor {
            Actor::System => Ok(()),
            _ => self.require_org_admin(conn, actor, row).await,
        }
    }

    async fn assemble(
        &self,
        conn: &mut Conn,
        actor: &Actor,
        stryde: &StrydeRow,
        task: Option<EscrowTask>,
    ) -> AppResult<EscrowResponse> {
        let context = organizations::authz_context(conn, actor, stryde.organization_id).await?;

        let is_contributor = match actor.acting_user() {
            Some(user_id) => {
                strydes_repo::has_any_submission(conn, stryde.stryde.id, user_id).await?
            }
            None => false,
        };

        let has_payout_wallet = match actor.acting_user() {
            Some(user_id) => wallets_repo::payout_wallet(conn, user_id).await?.is_some(),
            None => false,
        };

        let resource = resource_of(stryde, actor, is_contributor);
        let org_admin = matches!(actor, Actor::System)
            || crate::authz::policy::authorize(actor, Action::StrydeCreate, &resource, &context)
                .is_ok();

        let escrow = match task {
            Some(task) => {
                let transactions = repo::list_transactions(conn, task.id).await?;
                let slots = repo::list_slots(conn, task.id).await?;

                let actions = EscrowActions {
                    can_refund: self.enabled()
                        && org_admin
                        && task.state == EscrowState::Funded
                        && task.paid_slots == 0,
                    can_reconcile: self.enabled()
                        && task.state != EscrowState::Refunded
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
                    amount_per_slot: task.amount_per_slot.clone(),
                    amount_per_slot_display: money(&task.amount_per_slot, task.token_decimals),
                    total_display: total_money(&task),
                    slots: task.slots,
                    paid_slots: task.paid_slots,
                    slots_filled: slots.len() as i32,
                    operator_may_pay: task.operator_may_pay,
                    state: task.state,
                    funder_address: task.funder_address.clone(),
                    funded_at: task.funded_at,
                    last_synced_at: task.last_synced_at,
                    slots_paid: slots.iter().map(slot_view).collect(),
                    actions,
                    transactions: transactions
                        .iter()
                        .map(|entry| transaction_view(entry, &self.config))
                        .collect(),
                    explorer: EscrowExplorerView {
                        contract_url: Some(self.config.address_url(&task.contract_address)),
                        token_url: Some(self.config.address_url(&task.token_address)),
                        funder_url: Some(self.config.address_url(&task.funder_address)),
                    },
                })
            }
            None => None,
        };

        let ineligible_reason = eligibility(&self.config, stryde, self.config.chain_id).err();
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
                has_payout_wallet,
            },
        })
    }

    /// Enqueue the "you were paid" email to a contributor, inside the caller's
    /// transaction. The Stryde row is loaded here because the caller holds a
    /// lock on it anyway.
    async fn notify_contributor_paid(
        &self,
        conn: &mut Conn,
        stryde: &StrydeRow,
        amount: &str,
        contributor_user_id: Uuid,
    ) -> AppResult<()> {
        let Some((email, display_name)) =
            crate::modules::users::repo::verified_email_of(conn, contributor_user_id).await?
        else {
            return Ok(());
        };

        let message = crate::platform::email::templates::submission_paid(
            &email,
            &display_name,
            &stryde.stryde.title,
            &stryde.stryde.path,
            amount,
            &self.web_url,
        );

        crate::workers::enqueue_email(conn, &message)
            .await
            .map_err(AppError::from)?;

        Ok(())
    }

    /// Enqueue the "your Stryde is complete" email to the funder, inside the
    /// caller's transaction.
    async fn notify_funder_completed(
        &self,
        conn: &mut Conn,
        stryde: &StrydeRow,
        funder_user_id: Uuid,
    ) -> AppResult<()> {
        let Some((email, display_name)) =
            crate::modules::users::repo::verified_email_of(conn, funder_user_id).await?
        else {
            return Ok(());
        };

        let message = crate::platform::email::templates::stryde_completed(
            &email,
            &display_name,
            &stryde.stryde.title,
            &stryde.stryde.path,
            &self.web_url,
        );

        crate::workers::enqueue_email(conn, &message)
            .await
            .map_err(AppError::from)?;

        Ok(())
    }
}

/// A transaction to sign, as the client or the worker builds it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PayoutInstruction {
    pub stryde_id: Uuid,
    pub submission_id: Uuid,
    pub slot_index: i32,
    pub amount_display: String,
    pub contract_address: String,
    pub chain_id: i64,
    pub call: PayoutCall,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PayoutCall {
    pub function: String,
    pub task_key: String,
    pub slot_index: i32,
    pub contributor: String,
    pub evidence_hash: String,
}

fn instruction_for(task: &EscrowTask, slot: &EscrowSlot) -> PayoutInstruction {
    PayoutInstruction {
        stryde_id: task.stryde_id,
        submission_id: slot.submission_id,
        slot_index: slot.slot_index,
        amount_display: money(&task.amount_per_slot, task.token_decimals),
        contract_address: task.contract_address.clone(),
        chain_id: task.chain_id,
        call: PayoutCall {
            function: "paySlot".to_string(),
            task_key: task.task_key.clone(),
            slot_index: slot.slot_index,
            contributor: slot.contributor_address.clone(),
            evidence_hash: slot.evidence_hash.clone(),
        },
    }
}

fn pay_slot_calldata(instruction: &PayoutInstruction) -> String {
    let mut bytes = Vec::with_capacity(4 + 32 * 4);
    bytes.extend_from_slice(&domain::selector(domain::PAY_SLOT_SIGNATURE));
    bytes.extend_from_slice(&domain::word_bytes32(&instruction.call.task_key).unwrap_or_default());
    bytes.extend_from_slice(&domain::word_u32(instruction.call.slot_index as u32));
    bytes.extend_from_slice(
        &domain::word_address(&instruction.call.contributor).unwrap_or_default(),
    );
    bytes.extend_from_slice(
        &domain::word_bytes32(&instruction.call.evidence_hash).unwrap_or_default(),
    );

    format!("0x{}", hex::encode(bytes))
}

fn signed_transaction_hash(raw: &str) -> AppResult<String> {
    let bytes = hex::decode(raw.strip_prefix("0x").unwrap_or(raw))
        .map_err(|error| AppError::internal(anyhow::Error::from(error)))?;
    if bytes.is_empty() {
        return Err(AppError::internal(anyhow::anyhow!(
            "the signer produced an empty transaction"
        )));
    }

    let hash = alloy_primitives::utils::keccak256(bytes);
    Ok(format!("0x{}", hex::encode(hash)))
}

fn ensure_transaction_hash_matches(expected: &str, actual: &str) -> AppResult<()> {
    if expected.eq_ignore_ascii_case(actual) {
        Ok(())
    } else {
        Err(AppError::internal(anyhow::anyhow!(
            "the escrow RPC returned a transaction hash that does not match the signed transaction"
        )))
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
    pub confirmations: u64,
    /// The wallet that settles automatic Strydes, when one is configured.
    pub operator_address: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowResponse {
    pub config: EscrowConfigView,
    pub escrow: Option<EscrowView>,
    pub eligible: bool,
    pub ineligible_reason: Option<String>,
    pub viewer: EscrowViewer,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowViewer {
    pub is_organization_admin: bool,
    pub is_contributor: bool,
    pub has_payout_wallet: bool,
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
    pub amount_per_slot: String,
    pub amount_per_slot_display: String,
    pub total_display: String,
    pub slots: i32,
    pub paid_slots: i32,
    pub slots_filled: i32,
    pub operator_may_pay: bool,
    pub state: EscrowState,
    pub funder_address: String,
    pub funded_at: Option<DateTime<Utc>>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub slots_paid: Vec<SlotView>,
    pub actions: EscrowActions,
    pub transactions: Vec<EscrowTransactionView>,
    pub explorer: EscrowExplorerView,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscrowActions {
    pub can_refund: bool,
    pub can_reconcile: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SlotView {
    pub slot_index: i32,
    pub contributor_address: String,
    pub state: String,
    pub tx_hash: Option<String>,
    pub paid_at: Option<DateTime<Utc>>,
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
}

fn slot_view(slot: &EscrowSlot) -> SlotView {
    SlotView {
        slot_index: slot.slot_index,
        contributor_address: slot.contributor_address.clone(),
        state: slot.state.clone(),
        tx_hash: slot.tx_hash.clone(),
        paid_at: slot.paid_at,
    }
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

/// Whether a Stryde can be escrowed at all.
pub fn eligibility(config: &EscrowConfig, row: &StrydeRow, chain_id: u64) -> Result<(), String> {
    if !config.enabled() {
        return Err("Escrow is not configured on this deployment.".to_string());
    }

    if row.stryde.status.is_terminal() {
        return Err("This Stryde is already finished.".to_string());
    }

    if row.stryde.capacity < 1 || row.stryde.capacity > 32 {
        return Err("A Stryde funds between one and 32 places.".to_string());
    }

    if row.stryde.reward_chain_id != Some(chain_id as i64) {
        return Err(format!(
            "Escrow settles on chain {chain_id}. Choose that network for the reward."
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

fn payout_wallet_must_differ() -> AppError {
    AppError::unprocessable(
        codes::PAYOUT_WALLET_INVALID,
        "Your payout wallet must be different from the wallet that funded this Stryde. Link another wallet, then retry the payout.",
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

fn assert_address(actual: Option<&str>, expected: &str, step: &str) -> AppResult<()> {
    if actual.is_none_or(|address| !address.eq_ignore_ascii_case(expected)) {
        return Err(mismatch(&format!(
            "The {step} names a different wallet than StrydeSpot expected."
        )));
    }

    Ok(())
}

fn assert_amount(actual: Option<&str>, expected: &str) -> AppResult<()> {
    if actual != Some(expected) {
        return Err(mismatch(
            "The amount in that transaction does not match the reward.",
        ));
    }

    Ok(())
}

fn assert_chain_matches(chain: &OnChainTask, task: &EscrowTask) -> AppResult<()> {
    if !chain.funder.eq_ignore_ascii_case(&task.funder_address) {
        return Err(mismatch(
            "The contract records a different funder than StrydeSpot expected.",
        ));
    }

    if chain.amount_per_slot != task.amount_per_slot {
        return Err(mismatch(
            "The contract holds a different reward than the Stryde.",
        ));
    }

    if chain.slots != task.slots as u32 {
        return Err(mismatch(
            "The contract holds a different number of places than the Stryde.",
        ));
    }

    Ok(())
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

async fn slot_submission_stryde(conn: &mut Conn, submission_id: Uuid) -> AppResult<Uuid> {
    let submission = submissions_repo::find(conn, submission_id)
        .await?
        .ok_or_else(|| AppError::not_found("No such submission."))?;

    Ok(submission.stryde_id)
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
        match error
            .as_database_error()
            .and_then(|database| database.constraint())
        {
            Some("escrow_transactions_chain_tx_key") => AppError::conflict(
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
        "This escrow step already has a confirmed transaction.",
    ))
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
            activity::actor_ref(actor),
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
pub fn format_money(amount: &str, decimals: i16) -> String {
    let units = format_units(amount, decimals);

    match units.split_once('.') {
        Some((_, fraction)) if fraction.len() >= 2 => units,
        Some((whole, fraction)) => format!("{whole}.{fraction:0<2}"),
        None => units,
    }
}

fn money(amount: &str, decimals: i16) -> String {
    format!("${}", format_money(amount, decimals))
}

fn total_money(task: &EscrowTask) -> String {
    let total = task
        .amount_per_slot
        .parse::<alloy_primitives::U256>()
        .map(|amount| amount * alloy_primitives::U256::from(task.slots as u64))
        .unwrap_or_default();

    money(&total.to_string(), task.token_decimals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_render_with_six_decimals() {
        assert_eq!(format_units("500000000", 6), "500");
        assert_eq!(format_units("500500000", 6), "500.5");
        assert_eq!(format_units("1", 6), "0.000001");
        assert_eq!(format_units("123456789", 6), "123.456789");
    }

    #[test]
    fn money_keeps_the_cents_it_has() {
        assert_eq!(format_money("500000000", 6), "500");
        assert_eq!(format_money("125500000", 6), "125.50");
        assert_eq!(format_money("1500000", 6), "1.50");
    }

    #[test]
    fn the_chain_timestamp_becomes_none_at_zero() {
        assert!(timestamp(0).is_none());
        assert!(timestamp(1_700_000_000).is_some());
    }
}
