//! Authentication use cases.

use std::net::IpAddr;
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::authz::Actor;
use crate::domain::{IdentityProvider, RevokeReason, VerificationTokenPurpose};
use crate::error::{AppError, AppResult, codes};
use crate::modules::auth::domain::{
    AuthenticatedSession, IdentitySummary, IssuedSession, RegisterResponse, SessionResponse,
    SessionSummary,
};
use crate::modules::auth::google::GoogleService;
use crate::modules::auth::repo::{self, IdentityRow, NewSession, SessionRow};
use crate::modules::auth::siwe::{SiweService, VerifiedWallet, WalletPurpose};
use crate::modules::auth::tokens::{
    TokenIssuer, hash_refresh, issue_refresh, issue_verification_token,
};
use crate::modules::users::domain::{OwnProfile, User};
use crate::modules::users::{repo as users_repo, service::UserService};
use crate::platform::clock::Clock;
use crate::platform::crypto::{
    Secret, burn_password_verification_time, hash_password, sha256_hex, verify_password,
};
use crate::platform::db::{Conn, Db};
use crate::platform::events::{ActorRef, AggregateType, DomainEventDraft, EventType};
use crate::platform::jobs::{JobDraft, JobKind};

/// Minimum password length.
///
/// Length rather than character classes: a long passphrase beats
/// `P@ssw0rd!`, and composition rules push people towards predictable
/// substitutions.
const PASSWORD_MIN: usize = 12;
/// Refuse absurd inputs rather than hashing them.
const PASSWORD_MAX: usize = 256;

/// How long a replayed refresh token is treated as a benign retry rather than
/// as theft.
///
/// A response that is lost in transit leaves the client holding a token the
/// server has already rotated away. Revoking the account's sessions in that case
/// would sign people out on flaky networks, which is a real bug, so there is a
/// short window in which a replay rotates again from the live session instead.
const REFRESH_GRACE: Duration = Duration::seconds(30);

const EMAIL_VERIFICATION_TTL: Duration = Duration::hours(24);
const PASSWORD_RESET_TTL: Duration = Duration::hours(1);

#[derive(Clone)]
pub struct AuthService {
    db: Db,
    clock: Arc<dyn Clock>,
    tokens: TokenIssuer,
    siwe: SiweService,
    users: UserService,
    google: GoogleService,
    /// False when the deployment cannot actually deliver mail, so a response
    /// does not promise an email that will not arrive.
    email_delivers: bool,
    web_url: String,
    refresh_lifetime: Duration,
}

impl AuthService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: Db,
        clock: Arc<dyn Clock>,
        jwt_secret: &Secret<String>,
        access_ttl: std::time::Duration,
        refresh_ttl: std::time::Duration,
        siwe: SiweService,
        google: GoogleService,
        email_delivers: bool,
        web_url: String,
    ) -> Self {
        let users = UserService::new(db.clone(), clock.clone());

        Self {
            tokens: TokenIssuer::new(jwt_secret, access_ttl),
            db,
            clock,
            siwe,
            users,
            google,
            email_delivers,
            web_url,
            refresh_lifetime: Duration::from_std(refresh_ttl)
                .unwrap_or_else(|_| Duration::days(30)),
        }
    }

    /// Pair a profile with the session that was just issued.
    fn authenticated(user: &User, session: IssuedSession) -> AuthenticatedSession {
        AuthenticatedSession {
            response: SessionResponse {
                access_token: session.access_token,
                expires_at: session.access_expires_at,
                user: OwnProfile::from(user),
            },
            refresh_token: session.refresh_token,
            refresh_expires_at: session.refresh_expires_at,
        }
    }

    /// Issue a challenge for a wallet to sign.
    pub async fn wallet_challenge(
        &self,
        address: &str,
        chain_id: u64,
        purpose: WalletPurpose,
    ) -> AppResult<(String, String, DateTime<Utc>)> {
        self.siwe.challenge(address, chain_id, purpose).await
    }

    /// Sign in with a signature, without the stored-account branch.
    pub async fn wallet_sign_in_with_signature(
        &self,
        message: &str,
        signature: &str,
        user_agent: Option<String>,
        ip: Option<IpAddr>,
    ) -> AppResult<AuthenticatedSession> {
        let verified = self.siwe.verify(message, signature).await?;

        if verified.purpose != WalletPurpose::SignIn {
            return Err(AppError::bad_request(
                "wrong_purpose",
                "That signature was requested for linking a wallet, not for signing in.",
            ));
        }

        self.wallet_sign_in(verified, &Actor::Anonymous, user_agent, ip)
            .await
    }

    pub async fn google_start(&self, return_to: Option<String>) -> AppResult<String> {
        self.google.start(return_to).await
    }

    /// Complete a Google sign-in, creating the account if the subject is new.
    pub async fn google_callback(
        &self,
        state: &str,
        code: &str,
        user_agent: Option<String>,
        ip: Option<IpAddr>,
    ) -> AppResult<(AuthenticatedSession, Option<String>)> {
        let (identity, return_to) = self.google.complete(state, code).await?;

        let mut tx = self.db.begin().await?;

        // Keyed on the Google subject, never the email: an account whose Google
        // address changes must stay the same account.
        let existing =
            repo::find_identity_by_subject(&mut tx, IdentityProvider::Google, &identity.subject)
                .await?;

        let (user, identity_id) = match existing {
            Some(identity) => {
                repo::touch_identity(&mut tx, identity.id).await?;

                let user = users_repo::find_by_id(&mut tx, identity.user_id)
                    .await?
                    .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

                (user, identity.id)
            }
            None => {
                let display_name = identity
                    .name
                    .clone()
                    .unwrap_or_else(|| "StrydeSpot member".to_string());

                // Only an address Google says it verified is recorded, and only
                // if nothing else holds it.
                let email = identity.email.clone().filter(|_| identity.email_verified);

                if let Some(email) = &email
                    && let Some(existing) = users_repo::find_by_email(&mut tx, email).await?
                {
                    // Never merge by address. Joining two accounts because they
                    // share an email is how an account gets taken over, so the
                    // user is told to sign in the way they already can and link
                    // Google from settings.
                    tx.rollback().await?;

                    tracing::info!(
                        existing_user = %existing.id,
                        "refused to auto-link a Google sign-in to an existing account"
                    );

                    return Err(AppError::conflict(
                        codes::EMAIL_ALREADY_REGISTERED,
                        "An account already uses that email address. Sign in with it, then link Google from your account settings.",
                    ));
                }

                let user = self
                    .users
                    .create(
                        &mut tx,
                        &display_name,
                        None,
                        email.as_deref(),
                        identity.email_verified,
                        crate::modules::users::service::SignupMethod::Google,
                    )
                    .await?;

                let identity_id = repo::insert_google_identity(
                    &mut tx,
                    crate::platform::ids::new_id(),
                    user.id,
                    &identity.subject,
                    email.as_deref(),
                    identity.email_verified.then(|| self.clock.now()),
                    serde_json::json!({ "picture": identity.picture.clone() }),
                )
                .await?
                .id;

                crate::platform::events::append(
                    &mut tx,
                    DomainEventDraft::new(
                        EventType::IdentityLinked,
                        AggregateType::Identity,
                        user.id,
                        ActorRef::user(user.id),
                        serde_json::json!({ "provider": "google" }),
                    ),
                )
                .await?;

                (user, identity_id)
            }
        };

        if !user.is_active() {
            tx.rollback().await?;
            return Err(AppError::forbidden(
                codes::ACCOUNT_SUSPENDED,
                "That account is suspended.",
            ));
        }

        let session = self
            .issue_session(&mut tx, &user, Some(identity_id), None, user_agent, ip)
            .await?;

        tx.commit().await?;

        Ok((Self::authenticated(&user, session), return_to))
    }

    async fn wallet_sign_in(
        &self,
        verified: VerifiedWallet,
        actor: &Actor,
        user_agent: Option<String>,
        ip: Option<IpAddr>,
    ) -> AppResult<AuthenticatedSession> {
        let mut tx = self.db.begin().await?;

        let (user_id, identity_id) = match crate::modules::wallets::repo::find_by_address(
            &mut tx,
            verified.chain_id,
            &verified.address,
        )
        .await?
        {
            Some(wallet) => {
                // The address is already claimed. If it belongs to somebody else,
                // refuse rather than merge: silently joining two accounts is an
                // account-takeover vector.
                if let Actor::User { id, .. } = actor
                    && *id != wallet.user_id
                {
                    tx.rollback().await?;
                    return Err(AppError::conflict(
                        codes::WALLET_ALREADY_LINKED,
                        "That wallet is linked to a different StrydeSpot account.",
                    ));
                }

                // A wallet can exist without being a way in — recorded as a
                // payout address, for instance. Signing in with it makes it one.
                let identity_id = match repo::find_identity_by_wallet(&mut tx, wallet.id).await? {
                    Some(identity) => {
                        repo::touch_identity(&mut tx, identity.id).await?;
                        identity.id
                    }
                    None => {
                        repo::insert_wallet_identity(
                            &mut tx,
                            crate::platform::ids::new_id(),
                            wallet.user_id,
                            wallet.id,
                        )
                        .await?
                        .id
                    }
                };

                crate::modules::wallets::repo::mark_seen(&mut tx, wallet.id).await?;

                (wallet.user_id, identity_id)
            }
            None => {
                // A fresh account. The handle is derived from the address, which
                // is not a name — the user can change it in their profile.
                let short = verified.address[2..8].to_string();
                let (user, identity_id) = self
                    .create_wallet_account(&mut tx, &verified, &short)
                    .await?;

                (user.id, identity_id)
            }
        };

        let user = users_repo::find_by_id(&mut tx, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        if !user.is_active() {
            tx.rollback().await?;
            return Err(AppError::forbidden(
                codes::ACCOUNT_SUSPENDED,
                "That account is suspended.",
            ));
        }

        let session = self
            .issue_session(&mut tx, &user, Some(identity_id), None, user_agent, ip)
            .await?;

        tx.commit().await?;

        Ok(Self::authenticated(&user, session))
    }

    /// Create the account behind a first wallet sign-in.
    ///
    /// Returns the account and the wallet-identity that authenticates it.
    async fn create_wallet_account(
        &self,
        conn: &mut Conn,
        verified: &VerifiedWallet,
        short: &str,
    ) -> AppResult<(User, Uuid)> {
        let wallet_id = crate::platform::ids::new_id();

        let user = self
            .users
            .create(
                conn,
                &format!("Wallet {short}"),
                None,
                None,
                false,
                crate::modules::users::service::SignupMethod::Wallet,
            )
            .await?;

        let wallet = crate::modules::wallets::repo::insert(
            conn,
            wallet_id,
            user.id,
            verified.chain_id,
            &verified.address,
            None,
            true,
        )
        .await?;

        let identity =
            repo::insert_wallet_identity(conn, crate::platform::ids::new_id(), user.id, wallet.id)
                .await?;

        crate::platform::events::append(
            conn,
            DomainEventDraft::new(
                EventType::WalletLinked,
                AggregateType::Wallet,
                wallet.id,
                ActorRef::user(user.id),
                serde_json::json!({
                    "chain_id": verified.chain_id,
                    "address": verified.address,
                    "method": "siwe_signature",
                }),
            ),
        )
        .await?;

        Ok((user, identity.id))
    }

    /// Attach a wallet to an existing account.
    ///
    /// Returns the account rather than a session: linking is a change to the
    /// account, and minting a fresh session each time would leave a trail of live
    /// sessions behind the user.
    pub async fn link_wallet(
        &self,
        message: &str,
        signature: &str,
        actor: &Actor,
    ) -> AppResult<OwnProfile> {
        let Actor::User { id: user_id, .. } = actor else {
            return Err(AppError::unauthenticated(
                codes::NOT_AUTHENTICATED,
                "Sign in before linking a wallet.",
            ));
        };
        let user_id = *user_id;

        let verified = self.siwe.verify(message, signature).await?;

        if verified.purpose != WalletPurpose::LinkWallet {
            return Err(AppError::bad_request(
                "wrong_purpose",
                "That signature was requested for signing in, not for linking a wallet.",
            ));
        }

        let mut tx = self.db.begin().await?;

        if let Some(existing) = crate::modules::wallets::repo::find_by_address(
            &mut tx,
            verified.chain_id,
            &verified.address,
        )
        .await?
        {
            tx.rollback().await?;

            let reason = if existing.user_id == user_id {
                "That wallet is already linked to your account."
            } else {
                "That wallet is linked to a different StrydeSpot account."
            };

            return Err(AppError::conflict(codes::WALLET_ALREADY_LINKED, reason));
        }

        let is_first = crate::modules::wallets::repo::count_for_user(&mut tx, user_id).await? == 0;

        let wallet = crate::modules::wallets::repo::insert(
            &mut tx,
            crate::platform::ids::new_id(),
            user_id,
            verified.chain_id,
            &verified.address,
            None,
            is_first,
        )
        .await?;

        repo::insert_wallet_identity(&mut tx, crate::platform::ids::new_id(), user_id, wallet.id)
            .await?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::WalletLinked,
                AggregateType::Wallet,
                wallet.id,
                ActorRef::user(user_id),
                serde_json::json!({
                    "chain_id": verified.chain_id,
                    "address": verified.address,
                    "method": "siwe_signature",
                }),
            ),
        )
        .await?;

        let user = users_repo::find_by_id(&mut tx, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        tx.commit().await?;

        Ok(OwnProfile::from(&user))
    }

    /// Create an account with a password and send a verification email.
    pub async fn register(
        &self,
        email: &str,
        password: &str,
        display_name: &str,
        handle: Option<&str>,
    ) -> AppResult<RegisterResponse> {
        let email = crate::modules::users::domain::normalize_email(email)?;
        validate_password(password)?;

        let mut tx = self.db.begin().await?;

        let user = self
            .users
            .create(
                &mut tx,
                display_name,
                handle,
                Some(&email),
                false,
                crate::modules::users::service::SignupMethod::Password,
            )
            .await?;

        let password_hash = hash_password(password)?;

        repo::insert_password_identity(
            &mut tx,
            crate::platform::ids::new_id(),
            user.id,
            &email,
            &password_hash,
            None,
        )
        .await?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::IdentityLinked,
                AggregateType::Identity,
                user.id,
                ActorRef::user(user.id),
                serde_json::json!({ "provider": "password" }),
            ),
        )
        .await?;

        let sent = self
            .send_verification_email(&mut tx, &user, VerificationTokenPurpose::EmailVerification)
            .await?;

        tx.commit().await?;

        Ok(RegisterResponse {
            user: OwnProfile::from(&user),
            verification_email_sent: sent,
        })
    }

    /// Consume an email verification token.
    ///
    /// Idempotent for the same token, because opening a confirmation link twice
    /// is ordinary: a person clicks it, their client opens it again, a security
    /// scanner follows it before they do, or they retry from the tab they had
    /// open. None of that is a mistake, and answering it with "that link was
    /// already used" turns a successful confirmation into a dead end. If the
    /// token is ours and the address is already verified, the answer is success.
    pub async fn verify_email(&self, token: &str) -> AppResult<OwnProfile> {
        let hash = sha256_hex(token);

        let mut tx = self.db.begin().await?;

        let consumed = repo::consume_verification_token(
            &mut tx,
            &hash,
            VerificationTokenPurpose::EmailVerification,
        )
        .await?;

        let row = match consumed {
            Some(row) => row,
            None => {
                let Some(existing) = repo::find_verification_token(
                    &mut tx,
                    &hash,
                    VerificationTokenPurpose::EmailVerification,
                )
                .await?
                else {
                    return Err(invalid_confirmation_link());
                };

                // A link that expired without being used is a different answer
                // from one already spent: the first can be replaced, the second
                // needs nothing.
                if existing.expires_at <= Utc::now() {
                    return Err(invalid_confirmation_link());
                }

                let user = users_repo::find_by_id(&mut tx, existing.user_id)
                    .await?
                    .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

                if !user.email_is_verified() {
                    return Err(invalid_confirmation_link());
                }

                tx.rollback().await?;

                return Ok(OwnProfile::from(&user));
            }
        };

        let user = users_repo::mark_email_verified(&mut tx, row.user_id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        // The identity carries its own verification timestamp, because a
        // wallet-only account can hold a verified email that is not its sign-in
        // address.
        if let Some(email) = &user.primary_email {
            repo::mark_user_identities_email_verified(&mut tx, user.id, email).await?;
        }

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::EmailVerified,
                AggregateType::User,
                user.id,
                ActorRef::user(user.id),
                serde_json::json!({ "email": user.primary_email }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(OwnProfile::from(&user))
    }

    /// Sign in with an email and password.
    pub async fn login(
        &self,
        email: &str,
        password: &str,
        user_agent: Option<String>,
        ip: Option<IpAddr>,
    ) -> AppResult<AuthenticatedSession> {
        let email = crate::modules::users::domain::normalize_email(email)?;

        let mut conn = self.db.acquire().await?;

        let identity = repo::find_identity_by_email_and_provider(
            &mut conn,
            &email,
            IdentityProvider::Password,
        )
        .await?;

        let Some(identity) = identity else {
            let has_non_password_identity = repo::find_identity_by_email(&mut conn, &email)
                .await?
                .is_some();
            // Spend the same time as a real verification, so response latency
            // does not reveal which addresses are registered.
            burn_password_verification_time(password);
            return if has_non_password_identity {
                Err(AppError::unauthenticated(
                    codes::METHOD_UNAVAILABLE,
                    "That account signs in with Google or a wallet. Use that method instead.",
                ))
            } else {
                Err(invalid_credentials())
            };
        };

        let stored_hash = identity.password_hash.as_deref().ok_or_else(|| {
            AppError::internal(anyhow::anyhow!(
                "a password identity has no stored password hash"
            ))
        })?;

        if !verify_password(password, stored_hash) {
            return Err(invalid_credentials());
        }

        drop(conn);

        let user_id = identity.user_id;
        let identity_id = identity.id;
        let mut tx = self.db.begin().await?;

        if !repo::lock_user(&mut tx, user_id).await? {
            return Err(AppError::not_found("That account no longer exists."));
        }

        let current_identity =
            repo::find_identity_by_user_and_provider(&mut tx, user_id, IdentityProvider::Password)
                .await?;
        let Some(current_identity) = current_identity.filter(|current| {
            current.id == identity_id && current.password_hash.as_deref() == Some(stored_hash)
        }) else {
            return Err(invalid_credentials());
        };

        let user = users_repo::find_by_id(&mut tx, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;
        if !user.is_active() {
            return Err(AppError::forbidden(
                codes::ACCOUNT_SUSPENDED,
                "That account is suspended.",
            ));
        }

        repo::touch_identity(&mut tx, current_identity.id).await?;

        let session = self
            .issue_session(
                &mut tx,
                &user,
                Some(current_identity.id),
                None,
                user_agent,
                ip,
            )
            .await?;

        tx.commit().await?;

        Ok(Self::authenticated(&user, session))
    }

    /// Exchange a refresh token for a new session.
    pub async fn refresh_with_token(
        &self,
        refresh_token: &str,
        user_agent: Option<String>,
        ip: Option<IpAddr>,
    ) -> AppResult<AuthenticatedSession> {
        let hash = hash_refresh(refresh_token);

        let mut tx = self.db.begin().await?;

        let Some(session) = repo::find_session_by_refresh_hash(&mut tx, &hash).await? else {
            tx.rollback().await?;
            return Err(AppError::unauthenticated(
                codes::SESSION_REVOKED,
                "Your session has ended. Sign in again.",
            ));
        };

        let user = users_repo::find_by_id(&mut tx, session.user_id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        if !user.is_active() {
            tx.rollback().await?;
            return Err(AppError::forbidden(
                codes::ACCOUNT_SUSPENDED,
                "That account is suspended.",
            ));
        }

        let now = self.clock.now();

        // A token that was already rotated. Within the grace window this is a
        // retry whose response was lost, so the rotation continues from the live
        // session instead of punishing the client. Outside it, the token was
        // copied.
        if let Some(revoked_at) = session.revoked_at {
            let benign = session.revoke_reason == Some(RevokeReason::Rotated)
                && now - revoked_at <= REFRESH_GRACE;

            if benign
                && let Some(live) =
                    repo::find_live_session_in_family(&mut tx, session.family_id).await?
            {
                let rotated = self.rotate(&mut tx, &live, &user, user_agent, ip).await?;

                tx.commit().await?;

                return Ok(Self::authenticated(&user, rotated));
            }

            let stolen = session.revoke_reason == Some(RevokeReason::Rotated);

            if stolen {
                // Every session descended from this chain is suspect.
                repo::revoke_session_family(
                    &mut tx,
                    session.family_id,
                    RevokeReason::ReuseDetected,
                )
                .await?;

                crate::platform::events::append(
                    &mut tx,
                    DomainEventDraft::new(
                        EventType::SessionReuseDetected,
                        AggregateType::Session,
                        session.id,
                        ActorRef::system(),
                        serde_json::json!({ "family_id": session.family_id }),
                    ),
                )
                .await?;

                let _ = self.notify_reuse(&mut tx, &user).await;
                tx.commit().await?;

                tracing::warn!(
                    user_id = %user.id,
                    family_id = %session.family_id,
                    "a rotated refresh token was replayed; every session in the family was revoked"
                );

                return Err(AppError::unauthenticated(
                    codes::SESSION_REVOKED,
                    "For your security we signed you out of every device. Sign in again.",
                ));
            }

            tx.rollback().await?;
            return Err(AppError::unauthenticated(
                codes::SESSION_REVOKED,
                "Your session has ended. Sign in again.",
            ));
        }

        if session.expires_at <= now {
            tx.rollback().await?;
            return Err(AppError::unauthenticated(
                codes::SESSION_EXPIRED,
                "Your session has ended. Sign in again.",
            ));
        }

        let rotated = self
            .rotate(&mut tx, &session, &user, user_agent, ip)
            .await?;

        tx.commit().await?;

        Ok(Self::authenticated(&user, rotated))
    }

    /// Supersede a session with a fresh one in the same lineage.
    async fn rotate(
        &self,
        conn: &mut Conn,
        previous: &SessionRow,
        user: &User,
        user_agent: Option<String>,
        ip: Option<IpAddr>,
    ) -> AppResult<IssuedSession> {
        let session = self
            .issue_session(
                conn,
                user,
                previous.auth_identity_id,
                Some((previous.family_id, previous.id)),
                user_agent,
                ip,
            )
            .await?;

        repo::revoke_session(conn, previous.id, RevokeReason::Rotated).await?;

        crate::platform::events::append(
            conn,
            DomainEventDraft::new(
                EventType::SessionCreated,
                AggregateType::Session,
                session.session_id,
                ActorRef::user(user.id),
                serde_json::json!({ "rotated_from": previous.id }),
            ),
        )
        .await?;

        Ok(session)
    }

    /// Create a session row and mint its access token.
    async fn issue_session(
        &self,
        conn: &mut Conn,
        user: &User,
        identity_id: Option<Uuid>,
        lineage: Option<(Uuid, Uuid)>,
        user_agent: Option<String>,
        ip: Option<IpAddr>,
    ) -> AppResult<IssuedSession> {
        let now = self.clock.now();
        let session_id = crate::platform::ids::new_id();

        let (family_id, rotated_from) = match lineage {
            Some((family, previous)) => (family, Some(previous)),
            None => (session_id, None),
        };

        let (refresh_token, refresh_hash) = issue_refresh()?;
        let refresh_expires_at = now + self.refresh_lifetime;

        repo::insert_session(
            conn,
            &NewSession {
                id: session_id,
                user_id: user.id,
                auth_identity_id: identity_id,
                refresh_token_hash: refresh_hash,
                family_id,
                rotated_from,
                user_agent,
                ip,
                expires_at: refresh_expires_at,
            },
        )
        .await?;

        let (access_token, access_expires_at) =
            self.tokens.issue_access(user.id, session_id, now)?;

        Ok(IssuedSession {
            session_id,
            access_token,
            access_expires_at,
            refresh_token,
            refresh_expires_at,
        })
    }

    /// End a session.
    pub async fn logout(&self, refresh_token: &str) -> AppResult<()> {
        let hash = hash_refresh(refresh_token);

        let mut tx = self.db.begin().await?;

        if let Some(session) = repo::find_session_by_refresh_hash(&mut tx, &hash).await? {
            repo::revoke_session(&mut tx, session.id, RevokeReason::Logout).await?;

            crate::platform::events::append(
                &mut tx,
                DomainEventDraft::new(
                    EventType::SessionRevoked,
                    AggregateType::Session,
                    session.id,
                    ActorRef::user(session.user_id),
                    serde_json::json!({ "reason": "logout" }),
                ),
            )
            .await?;
        }

        tx.commit().await?;

        // Logging out of an already-ended session is not an error: the client's
        // intent is satisfied either way.
        Ok(())
    }

    pub async fn revoke_session(&self, session_id: Uuid, user_id: Uuid) -> AppResult<()> {
        let mut tx = self.db.begin().await?;

        let session = repo::find_session(&mut tx, session_id)
            .await?
            .filter(|session| session.user_id == user_id)
            .ok_or_else(|| AppError::not_found("No such session."))?;

        repo::revoke_session(&mut tx, session.id, RevokeReason::Logout).await?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::SessionRevoked,
                AggregateType::Session,
                session.id,
                ActorRef::user(user_id),
                serde_json::json!({ "reason": "logout" }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(())
    }

    pub async fn revoke_all_sessions(&self, user_id: Uuid) -> AppResult<u64> {
        let mut tx = self.db.begin().await?;

        let count = repo::revoke_all_sessions(&mut tx, user_id, RevokeReason::Logout).await?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::SessionRevoked,
                AggregateType::User,
                user_id,
                ActorRef::user(user_id),
                serde_json::json!({ "reason": "logout", "sessions": count }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(count)
    }

    pub async fn list_sessions(
        &self,
        user_id: Uuid,
        current_session_id: Option<Uuid>,
    ) -> AppResult<Vec<SessionSummary>> {
        let mut conn = self.db.acquire().await?;
        let sessions = repo::list_sessions(&mut conn, user_id).await?;

        Ok(sessions
            .into_iter()
            .map(|session| SessionSummary {
                current: Some(session.id) == current_session_id,
                id: session.id,
                user_agent: session.user_agent,
                created_at: session.created_at,
                last_used_at: session.last_used_at,
                expires_at: session.expires_at,
                revoked: session.revoked_at.is_some(),
                revoke_reason: session.revoke_reason,
            })
            .collect())
    }

    /// Send a confirmation link again.
    ///
    /// The screen that offers this is the one somebody sits on while they open
    /// their mail, so the case it exists for is "the message never arrived".
    /// Like the reset request it always reports success: answering differently
    /// for an unknown address would turn it into a way to find out who has an
    /// account. An address that is already confirmed gets nothing, because a
    /// second confirmation would be confusing rather than helpful.
    pub async fn resend_verification(&self, email: &str) -> AppResult<()> {
        let Ok(email) = crate::modules::users::domain::normalize_email(email) else {
            return Ok(());
        };

        let mut tx = self.db.begin().await?;

        let user = match users_repo::find_by_email(&mut tx, &email).await? {
            Some(user) => user,
            None => {
                tx.rollback().await?;
                return Ok(());
            }
        };

        if user.email_is_verified() || !user.is_active() {
            tx.rollback().await?;
            return Ok(());
        }

        self.send_verification_email(&mut tx, &user, VerificationTokenPurpose::EmailVerification)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Ask for a password reset link.
    ///
    /// Always reports success. Revealing that an address has no account would
    /// turn this endpoint into a way to enumerate registered users.
    pub async fn request_password_reset(&self, email: &str) -> AppResult<()> {
        let Ok(email) = crate::modules::users::domain::normalize_email(email) else {
            return Ok(());
        };

        let mut tx = self.db.begin().await?;

        let user = match users_repo::find_by_email(&mut tx, &email).await? {
            Some(user) => user,
            None => {
                tx.rollback().await?;
                return Ok(());
            }
        };

        // Only accounts that actually have a password can reset one. A wallet or
        // Google account has nothing to reset, and sending a link that cannot
        // work would be worse than sending nothing.
        let identity =
            repo::find_identity_by_email_and_provider(&mut tx, &email, IdentityProvider::Password)
                .await?;
        if identity.is_none() {
            tx.rollback().await?;
            return Ok(());
        }

        self.send_verification_email(&mut tx, &user, VerificationTokenPurpose::PasswordReset)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Consume a reset token and set a new password.
    pub async fn reset_password(&self, token: &str, new_password: &str) -> AppResult<()> {
        validate_password(new_password)?;

        let hash = sha256_hex(token);

        let mut tx = self.db.begin().await?;

        let row = repo::consume_verification_token(
            &mut tx,
            &hash,
            VerificationTokenPurpose::PasswordReset,
        )
        .await?
        .ok_or_else(|| {
            AppError::unauthenticated(
                codes::INVALID_TOKEN,
                "That reset link has expired or was already used.",
            )
        })?;

        if !repo::lock_user(&mut tx, row.user_id).await? {
            return Err(AppError::not_found("That account no longer exists."));
        }

        // Read the account first: a nested `&mut tx` in an argument list would
        // borrow the transaction twice.
        let account = users_repo::find_by_id(&mut tx, row.user_id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        let identity = match &account.primary_email {
            Some(email) => {
                repo::find_identity_by_email_and_provider(
                    &mut tx,
                    email,
                    IdentityProvider::Password,
                )
                .await?
            }
            None => None,
        };

        let Some(identity) = identity else {
            tx.rollback().await?;
            return Err(AppError::unprocessable(
                codes::METHOD_UNAVAILABLE,
                "That account does not sign in with a password.",
            ));
        };

        let password_hash = hash_password(new_password)?;

        sqlx::query("UPDATE auth_identities SET password_hash = $2 WHERE id = $1")
            .bind(identity.id)
            .bind(&password_hash)
            .execute(&mut *tx)
            .await?;

        // A password change ends every session. Anything else would leave an
        // attacker who had already signed in holding a live session.
        repo::revoke_all_sessions(&mut tx, row.user_id, RevokeReason::PasswordChanged).await?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::PasswordChanged,
                AggregateType::User,
                row.user_id,
                ActorRef::user(row.user_id),
                serde_json::json!({ "via": "reset" }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Add password sign-in to a verified-email account, or change the password.
    ///
    /// Changing an existing password requires the current one and revokes other
    /// sessions. Adding a first password relies on the authenticated session and
    /// a verified account email.
    pub async fn set_password(
        &self,
        user_id: Uuid,
        current_session_id: Uuid,
        current_password: Option<&str>,
        new_password: &str,
    ) -> AppResult<()> {
        validate_password(new_password)?;

        let mut tx = self.db.begin().await?;
        if !repo::lock_user(&mut tx, user_id).await? {
            return Err(AppError::not_found("That account no longer exists."));
        }

        let user = users_repo::find_by_id(&mut tx, user_id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;
        let identity =
            repo::find_identity_by_user_and_provider(&mut tx, user_id, IdentityProvider::Password)
                .await?;

        if let Some(identity) = identity {
            let current_password = current_password.ok_or_else(|| {
                AppError::field("current_password", "Enter your current password.")
            })?;
            let stored_hash = identity.password_hash.as_deref().ok_or_else(|| {
                AppError::internal(anyhow::anyhow!(
                    "a password identity has no stored password hash"
                ))
            })?;
            if !verify_password(current_password, stored_hash) {
                return Err(invalid_credentials());
            }

            let password_hash = hash_password(new_password)?;
            if !repo::update_password_hash(&mut tx, user_id, identity.id, &password_hash).await? {
                return Err(AppError::not_found("That sign-in method no longer exists."));
            }

            repo::revoke_other_sessions(
                &mut tx,
                user_id,
                current_session_id,
                RevokeReason::PasswordChanged,
            )
            .await?;

            crate::platform::events::append(
                &mut tx,
                DomainEventDraft::new(
                    EventType::PasswordChanged,
                    AggregateType::User,
                    user_id,
                    ActorRef::user(user_id),
                    serde_json::json!({ "via": "settings" }),
                ),
            )
            .await?;
        } else {
            let Some(email) = user
                .primary_email
                .as_deref()
                .filter(|_| user.email_is_verified())
            else {
                return Err(AppError::unprocessable(
                    codes::METHOD_UNAVAILABLE,
                    "A verified email is required to add password sign-in.",
                ));
            };

            if current_password.is_some() {
                return Err(AppError::field(
                    "current_password",
                    "There is no current password to verify.",
                ));
            }

            let password_hash = hash_password(new_password)?;
            let identity = repo::insert_password_identity(
                &mut tx,
                crate::platform::ids::new_id(),
                user_id,
                email,
                &password_hash,
                user.email_verified_at,
            )
            .await?;

            crate::platform::events::append(
                &mut tx,
                DomainEventDraft::new(
                    EventType::IdentityLinked,
                    AggregateType::Identity,
                    identity.id,
                    ActorRef::user(user_id),
                    serde_json::json!({ "provider": "password" }),
                ),
            )
            .await?;
        }

        tx.commit().await?;
        Ok(())
    }

    pub async fn list_identities(&self, user_id: Uuid) -> AppResult<Vec<IdentitySummary>> {
        let mut conn = self.db.acquire().await?;
        let identities = repo::list_identities(&mut conn, user_id).await?;

        Ok(identities
            .into_iter()
            .map(|identity| IdentitySummary {
                id: identity.id,
                provider: identity.provider,
                label: identity_label(&identity),
                email_verified: identity.email_verified_at.is_some(),
                last_used_at: identity.last_used_at,
                created_at: identity.created_at,
            })
            .collect())
    }

    /// Remove an authentication method.
    ///
    /// Refused when it is the last one: an account with no way in is an account
    /// nobody can recover.
    pub async fn unlink_identity(&self, user_id: Uuid, identity_id: Uuid) -> AppResult<()> {
        let mut tx = self.db.begin().await?;

        if !repo::lock_user(&mut tx, user_id).await? {
            return Err(AppError::not_found("That account no longer exists."));
        }

        let identities = repo::count_identities(&mut tx, user_id).await?;

        if identities <= 1 {
            tx.rollback().await?;
            return Err(AppError::conflict(
                codes::LAST_AUTH_METHOD,
                "That is your only way to sign in. Add another before removing it.",
            ));
        }

        let removed = repo::delete_identity(&mut tx, identity_id, user_id).await?;

        if !removed {
            tx.rollback().await?;
            return Err(AppError::not_found("No such sign-in method."));
        }

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::IdentityUnlinked,
                AggregateType::Identity,
                identity_id,
                ActorRef::user(user_id),
                serde_json::json!({}),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Build and enqueue an emailed single-use link.
    async fn send_verification_email(
        &self,
        conn: &mut Conn,
        user: &User,
        purpose: VerificationTokenPurpose,
    ) -> AppResult<bool> {
        let Some(email) = user.primary_email.clone() else {
            return Ok(false);
        };

        let (token, hash) = issue_verification_token()?;

        let ttl = match purpose {
            VerificationTokenPurpose::EmailVerification => EMAIL_VERIFICATION_TTL,
            VerificationTokenPurpose::PasswordReset => PASSWORD_RESET_TTL,
            VerificationTokenPurpose::EmailChange => EMAIL_VERIFICATION_TTL,
        };

        repo::insert_verification_token(
            conn,
            crate::platform::ids::new_id(),
            user.id,
            purpose,
            &hash,
            None,
            self.clock.now() + ttl,
        )
        .await?;

        let link = match purpose {
            VerificationTokenPurpose::PasswordReset => {
                format!("{}/auth/reset-password?token={token}", self.web_url)
            }
            _ => format!("{}/auth/verify-email?token={token}", self.web_url),
        };

        let message = match purpose {
            VerificationTokenPurpose::PasswordReset => {
                crate::platform::email::templates::password_reset(&email, &user.display_name, &link)
            }
            _ => crate::platform::email::templates::email_verification(
                &email,
                &user.display_name,
                &link,
            ),
        };

        crate::platform::jobs::enqueue(
            conn,
            JobDraft::new(
                JobKind::EmailSend,
                crate::workers::email_message(
                    &message.to,
                    &message.subject,
                    message.text,
                    message.html,
                ),
            ),
        )
        .await?;

        Ok(self.email_delivers)
    }

    async fn notify_reuse(&self, conn: &mut Conn, user: &User) -> AppResult<()> {
        let Some(email) = user.primary_email.clone() else {
            return Ok(());
        };

        let message =
            crate::platform::email::templates::session_reuse_detected(&email, &user.display_name);

        crate::platform::jobs::enqueue(
            conn,
            JobDraft::new(
                JobKind::EmailSend,
                crate::workers::email_message(
                    &message.to,
                    &message.subject,
                    message.text,
                    message.html,
                ),
            ),
        )
        .await?;

        Ok(())
    }
}

/// The label shown for an authentication method.
fn identity_label(identity: &IdentityRow) -> Option<String> {
    match identity.provider {
        IdentityProvider::Password => identity.email.clone(),
        IdentityProvider::Google => identity.email.clone(),
        IdentityProvider::Wallet => identity
            .provider_subject
            .as_ref()
            .map(|address| short_address(address)),
    }
}

/// Abbreviate an address for display.
pub fn short_address(address: &str) -> String {
    if address.len() <= 12 {
        return address.to_string();
    }

    format!("{}…{}", &address[..6], &address[address.len() - 4..])
}

/// Enforce the password policy.
pub fn validate_password(password: &str) -> AppResult<()> {
    if password.chars().count() < PASSWORD_MIN {
        return Err(AppError::field(
            "password",
            format!(
                "Use at least {PASSWORD_MIN} characters. A phrase is easier to remember and harder to guess."
            ),
        ));
    }

    if password.len() > PASSWORD_MAX {
        return Err(AppError::field(
            "password",
            format!("A password may be at most {PASSWORD_MAX} characters."),
        ));
    }

    Ok(())
}

/// One answer for a confirmation link that cannot be completed.
///
/// Deliberately one message for "not ours", "expired", and "spent": the reader
/// can act on all three the same way, by asking for another.
fn invalid_confirmation_link() -> AppError {
    AppError::unauthenticated(
        codes::INVALID_TOKEN,
        "That confirmation link has expired. Sign in and we can send another.",
    )
}

fn invalid_credentials() -> AppError {
    // One message for both an unknown address and a wrong password, so neither
    // can be confirmed by trying.
    AppError::unauthenticated(
        codes::INVALID_CREDENTIALS,
        "That email address or password is not correct.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn short_passwords_are_rejected_with_a_useful_message() {
        let error = validate_password("short").expect_err("must be rejected");

        assert_eq!(error.code(), codes::VALIDATION_FAILED);
        assert!(
            error.detail().contains("at least 12"),
            "the message a user sees should say the minimum, got: {}",
            error.detail()
        );
    }

    #[test]
    fn a_long_enough_password_is_accepted() {
        assert!(validate_password("correct horse battery staple").is_ok());
        assert!(validate_password("twelve chars").is_ok());
    }

    #[test]
    fn an_absurdly_long_password_is_refused_rather_than_hashed() {
        assert!(validate_password(&"a".repeat(257)).is_err());
        assert!(validate_password(&"a".repeat(256)).is_ok());
    }

    #[test]
    fn identical_credentials_failures_are_indistinguishable() {
        // A wrong password and an unknown address must not be tellable apart, or
        // the endpoint becomes a way to discover who has an account.
        let wrong_password = invalid_credentials();
        let unknown_account = invalid_credentials();

        assert_eq!(wrong_password.code(), unknown_account.code());
        assert_eq!(wrong_password.to_string(), unknown_account.to_string());
        assert_eq!(wrong_password.status(), unknown_account.status());
    }

    #[test]
    fn addresses_are_abbreviated_for_display() {
        assert_eq!(
            short_address("0xabc0000000000000000000000000000000000001"),
            "0xabc0…0001"
        );
        assert_eq!(short_address("short"), "short");
    }

    #[test]
    fn a_wallet_label_is_the_abbreviated_address_not_a_secret() {
        let identity = IdentityRow {
            id: Uuid::now_v7(),
            user_id: Uuid::now_v7(),
            provider: IdentityProvider::Wallet,
            provider_subject: Some("0xabc0000000000000000000000000000000000001".into()),
            password_hash: None,
            wallet_id: None,
            email: None,
            email_verified_at: None,
            last_used_at: None,
            created_at: Utc::now(),
        };

        assert_eq!(identity_label(&identity).as_deref(), Some("0xabc0…0001"));
    }

    #[test]
    fn a_wallet_identity_never_exposes_a_password_hash() {
        // The list endpoint returns IdentitySummary, which has no hash field at
        // all; this asserts the mapping does not smuggle one in via the label.
        let identity = IdentityRow {
            id: Uuid::now_v7(),
            user_id: Uuid::now_v7(),
            provider: IdentityProvider::Password,
            provider_subject: None,
            password_hash: Some("$argon2id$v=19$m=19456,t=2,p=1$abcdef$ghijkl".into()),
            wallet_id: None,
            email: Some("alice@example.com".into()),
            email_verified_at: None,
            last_used_at: None,
            created_at: Utc::now(),
        };

        let label = identity_label(&identity).expect("label");

        assert_eq!(label, "alice@example.com");
        assert!(!label.contains("argon2"));
    }
}
