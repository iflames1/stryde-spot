//! Wallets: the addresses an account owns.
//!
//! A wallet is a thing a user owns, not a way they sign in — that is the
//! `wallet` entry in `auth_identities`, which points here. Keeping the two apart
//! is what lets an account add a payout address without acquiring a new way to
//! sign in, and what lets a wallet sign-in not create a second identity for an
//! address that is already owned.

pub mod repo;

use std::sync::Arc;

use uuid::Uuid;

use crate::authz::Actor;
use crate::error::{AppError, AppResult, codes};
use crate::modules::wallets::repo::WalletView;
use crate::platform::crypto::{address_to_string, normalize_address};
use crate::platform::db::Db;
use crate::platform::events::{ActorRef, AggregateType, DomainEventDraft, EventType};

#[derive(Clone)]
pub struct WalletService {
    db: Db,
}

impl WalletService {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    pub async fn list(&self, actor: &Actor) -> AppResult<Vec<WalletView>> {
        let user_id = require_user(actor)?;
        let mut conn = self.db.acquire().await?;

        let wallets = repo::list_for_user(&mut conn, user_id).await?;

        Ok(wallets.iter().map(WalletView::from).collect())
    }

    /// Validate an address the caller intends to use.
    pub fn parse_address(raw: &str) -> AppResult<String> {
        Ok(address_to_string(normalize_address(raw)?))
    }

    /// Make one wallet the account's primary.
    pub async fn set_primary(&self, actor: &Actor, wallet_id: Uuid) -> AppResult<WalletView> {
        let user_id = require_user(actor)?;

        let mut tx = self.db.begin().await?;

        if !repo::set_primary(&mut tx, user_id, wallet_id).await? {
            tx.rollback().await?;
            return Err(AppError::not_found("No such wallet on your account."));
        }

        let wallet = repo::find_by_id(&mut tx, wallet_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such wallet on your account."))?;

        tx.commit().await?;

        Ok(WalletView::from(&wallet))
    }

    pub async fn update_label(
        &self,
        actor: &Actor,
        wallet_id: Uuid,
        label: Option<&str>,
    ) -> AppResult<WalletView> {
        let user_id = require_user(actor)?;

        if let Some(label) = label
            && label.chars().count() > 60
        {
            return Err(AppError::field(
                "label",
                "A label may be at most 60 characters.",
            ));
        }

        let mut tx = self.db.begin().await?;

        let wallet = repo::update_label(&mut tx, user_id, wallet_id, label)
            .await?
            .ok_or_else(|| AppError::not_found("No such wallet on your account."))?;

        tx.commit().await?;

        Ok(WalletView::from(&wallet))
    }

    /// Remove a wallet.
    ///
    /// Refused when it is the account's only way to sign in: removing it would
    /// leave an account nobody can reach.
    pub async fn remove(&self, actor: &Actor, wallet_id: Uuid) -> AppResult<()> {
        let user_id = require_user(actor)?;

        let mut tx = self.db.begin().await?;

        if !crate::modules::auth::repo::lock_user(&mut tx, user_id).await? {
            return Err(AppError::not_found("That account no longer exists."));
        }

        if crate::modules::auth::repo::find_identity_by_wallet(&mut tx, wallet_id)
            .await?
            .is_some()
            && crate::modules::auth::repo::count_identities(&mut tx, user_id).await? <= 1
        {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::LAST_AUTH_METHOD,
                "That wallet is your only way to sign in. Add another before removing it.",
            ));
        }

        let was_primary = repo::find_by_id(&mut tx, wallet_id)
            .await?
            .filter(|wallet| wallet.user_id == user_id)
            .map(|wallet| wallet.is_primary)
            .unwrap_or(false);

        if !repo::delete(&mut tx, user_id, wallet_id).await? {
            tx.rollback().await?;
            return Err(AppError::not_found("No such wallet on your account."));
        }

        // Removing the primary leaves the account without one, which would make
        // the payout destination ambiguous. Promote the oldest remaining.
        if was_primary {
            let remaining = repo::list_for_user(&mut tx, user_id).await?;
            if let Some(next) = remaining.first() {
                repo::set_primary(&mut tx, user_id, next.id).await?;
            }
        }

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::WalletUnlinked,
                AggregateType::Wallet,
                wallet_id,
                ActorRef::user(user_id),
                serde_json::json!({}),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(())
    }
}

fn require_user(actor: &Actor) -> AppResult<Uuid> {
    actor.acting_user().ok_or_else(|| {
        AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to manage your wallets.")
    })
}

/// A shared handle so the HTTP layer does not construct the service twice.
pub type SharedWalletService = Arc<WalletService>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::PlatformRole;

    fn a_user() -> Actor {
        Actor::user(Uuid::now_v7(), PlatformRole::User)
    }

    #[test]
    fn anonymous_and_system_actors_have_no_wallets() {
        assert!(require_user(&Actor::Anonymous).is_err());
        assert!(require_user(&Actor::System).is_err());
        assert!(require_user(&a_user()).is_ok());
    }

    #[test]
    fn an_agent_acts_for_its_owner() {
        let owner = Uuid::now_v7();
        let actor = Actor::agent(Uuid::now_v7(), owner, PlatformRole::User, Vec::new());

        assert_eq!(require_user(&actor).expect("owner"), owner);
    }

    #[test]
    fn addresses_are_normalised_before_being_stored() {
        assert_eq!(
            WalletService::parse_address("0xABC0000000000000000000000000000000000001")
                .expect("valid"),
            "0xabc0000000000000000000000000000000000001"
        );
    }

    #[test]
    fn a_malformed_address_is_a_field_error() {
        let error = WalletService::parse_address("0xnope").expect_err("must fail");

        assert_eq!(error.code(), codes::VALIDATION_FAILED);
    }
}
