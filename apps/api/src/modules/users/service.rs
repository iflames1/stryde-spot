//! User use cases.

use std::sync::Arc;

use uuid::Uuid;

use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::users::domain::{
    NewUser, OwnProfile, ProfileUpdate, PublicProfile, User, handle_from_seed, normalize_email,
    random_suffix, validate_bio, validate_display_name, validate_handle,
};
use crate::modules::users::repo;
use crate::platform::clock::Clock;
use crate::platform::db::Db;
use crate::platform::events::{ActorRef, AggregateType, DomainEventDraft, EventType};

/// A dial that names the source of the request, so the event log can tell a
/// password signup from a wallet one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignupMethod {
    Password,
    Google,
    Wallet,
}

impl SignupMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            SignupMethod::Password => "password",
            SignupMethod::Google => "google",
            SignupMethod::Wallet => "wallet",
        }
    }
}

#[derive(Clone)]
pub struct UserService {
    db: Db,
    clock: Arc<dyn Clock>,
}

impl UserService {
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Create an account, generating a free handle.
    ///
    /// The caller supplies a display name and optionally a preferred handle. A
    /// handle is a public identifier, so a collision is resolved by making the
    /// new one unique rather than by failing: refusing a signup because somebody
    /// else took `alice` would be a poor first impression.
    pub async fn create(
        &self,
        conn: &mut crate::platform::db::Conn,
        display_name: &str,
        preferred_handle: Option<&str>,
        email: Option<&str>,
        email_verified: bool,
        method: SignupMethod,
    ) -> AppResult<User> {
        let display_name = validate_display_name(display_name)?;

        let email = match email {
            Some(raw) => Some(normalize_email(raw)?),
            None => None,
        };

        if let Some(email) = &email
            && repo::find_by_email(conn, email).await?.is_some()
        {
            return Err(AppError::conflict(
                codes::EMAIL_ALREADY_REGISTERED,
                "An account already uses that email address.",
            ));
        }

        let handle = self
            .resolve_handle(conn, preferred_handle, &display_name, email.as_deref())
            .await?;

        let id = crate::platform::ids::new_id();
        let verified_at = email_verified.then(|| self.clock.now());

        let user = repo::insert(
            conn,
            id,
            &NewUser {
                handle,
                display_name,
                primary_email: email,
                email_verified_at: verified_at,
            },
        )
        .await?;

        crate::platform::events::append(
            conn,
            DomainEventDraft::new(
                EventType::UserCreated,
                AggregateType::User,
                user.id,
                ActorRef::user(user.id),
                serde_json::json!({
                    "method": method.as_str(),
                    "handle": user.handle,
                    "has_email": user.primary_email.is_some(),
                }),
            ),
        )
        .await?;

        Ok(user)
    }

    /// Pick a handle that is free, trying the preference first.
    async fn resolve_handle(
        &self,
        conn: &mut crate::platform::db::Conn,
        preferred: Option<&str>,
        display_name: &str,
        email: Option<&str>,
    ) -> AppResult<String> {
        // An explicit preference is validated strictly: if the user chose a
        // handle, being silently given a different one is worse than being told
        // it is taken.
        if let Some(preferred) = preferred {
            let handle = validate_handle(preferred)?;

            if repo::handle_exists(conn, &handle).await? {
                return Err(AppError::conflict(
                    codes::HANDLE_TAKEN,
                    "That handle is already taken.",
                ));
            }

            return Ok(handle);
        }

        let seed = if display_name.trim().is_empty() {
            email.unwrap_or("user")
        } else {
            display_name
        };

        let base = handle_from_seed(seed);

        if !repo::handle_exists(conn, &base).await? {
            return Ok(base);
        }

        // A handful of attempts, each with fresh entropy. Enough that a
        // collision means bad luck rather than a stuck loop.
        for _ in 0..8 {
            let mut candidate = base.clone();
            candidate.truncate(26);
            candidate.push('-');
            candidate.push_str(&random_suffix(3));

            if !repo::handle_exists(conn, &candidate).await? {
                return Ok(candidate);
            }
        }

        Err(AppError::conflict(
            codes::HANDLE_TAKEN,
            "We could not allocate a handle just now. Try a different display name.",
        ))
    }

    pub async fn by_id(&self, conn: &mut crate::platform::db::Conn, id: Uuid) -> AppResult<User> {
        repo::find_by_id(conn, id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))
    }

    pub async fn by_handle(
        &self,
        conn: &mut crate::platform::db::Conn,
        handle: &str,
    ) -> AppResult<User> {
        let handle = validate_handle(handle)?;

        repo::find_by_handle(conn, &handle)
            .await?
            .ok_or_else(|| AppError::not_found("No account with that handle."))
    }

    pub async fn public_profile(&self, handle: &str) -> AppResult<PublicProfile> {
        let mut conn = self.db.acquire().await?;
        let user = self.by_handle(&mut conn, handle).await?;

        Ok(PublicProfile::from(&user))
    }

    pub async fn own_profile(&self, id: Uuid) -> AppResult<OwnProfile> {
        let mut conn = self.db.acquire().await?;
        let user = self.by_id(&mut conn, id).await?;

        Ok(OwnProfile::from(&user))
    }

    pub async fn update_profile(&self, id: Uuid, update: ProfileUpdate) -> AppResult<OwnProfile> {
        let update = ProfileUpdate {
            display_name: match update.display_name {
                Some(name) => Some(validate_display_name(&name)?),
                None => None,
            },
            bio: match update.bio {
                Some(Some(bio)) => Some(Some(validate_bio(&bio)?)),
                Some(None) => Some(None),
                None => None,
            },
            avatar_url: update.avatar_url,
        };

        let mut tx = self.db.begin().await?;

        let user = repo::apply_profile_update(&mut tx, id, &update)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::UserUpdated,
                AggregateType::User,
                user.id,
                ActorRef::user(user.id),
                serde_json::json!({ "handle": user.handle }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(OwnProfile::from(&user))
    }

    /// Suspend or reinstate an account. Platform administrators only.
    pub async fn set_status(
        &self,
        id: Uuid,
        status: crate::domain::UserStatus,
        actor: &crate::authz::Actor,
    ) -> AppResult<OwnProfile> {
        let mut tx = self.db.begin().await?;

        let user = repo::set_status(&mut tx, id, status)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        // Suspension must end the sessions, not just forbid new ones. A valid
        // access token issued before the suspension would otherwise keep working.
        if !status.is_active() {
            crate::modules::auth::repo::revoke_all_sessions(
                &mut tx,
                id,
                crate::domain::RevokeReason::Admin,
            )
            .await?;
        }

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::UserSuspended,
                AggregateType::User,
                user.id,
                activity::actor_ref(actor),
                serde_json::json!({ "status": status.as_str() }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(OwnProfile::from(&user))
    }

    /// Resolve a handle to an id, for callers that only need the reference.
    pub async fn id_for_handle(&self, handle: &str) -> AppResult<Uuid> {
        let mut conn = self.db.acquire().await?;
        Ok(self.by_handle(&mut conn, handle).await?.id)
    }
}
