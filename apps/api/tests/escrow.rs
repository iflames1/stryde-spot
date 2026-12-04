//! End-to-end tests for the v2 flow: create-and-fund, submit, approve, pay.
//!
//! The chain gateway is faked and the database is real. What is under test is
//! the service's decision about a verified observation — authorization,
//! idempotency, slot allocation and completion — not an HTTP client.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use parking_lot::Mutex;
use sqlx::PgPool;
use stryde_api::authz::Actor;
use stryde_api::config::{ConnectionsConfig, EscrowConfig, GoogleConfig, OAuthClient};
use stryde_api::domain::{
    ApplicationMode, ConnectionProvider, EscrowState, EscrowTransactionKind, EvidenceKind,
    PlatformRole, RequirementMode, RequirementPolicy, ReviewMode, StrydeKind, StrydeStatus,
    VerificationProvider, Visibility,
};
use stryde_api::error::{AppError, AppResult};
use stryde_api::modules::auth::AuthService;
use stryde_api::modules::auth::google::GoogleService;
use stryde_api::modules::auth::repo as auth_repo;
use stryde_api::modules::auth::siwe::SiweService;
use stryde_api::modules::connections::repo as connections_repo;
use stryde_api::modules::connections::repo::NewConnection;
use stryde_api::modules::escrow::domain::{OnChainTask, VerifiedEscrowEvent, task_key};
use stryde_api::modules::escrow::gateway::EscrowGateway;
use stryde_api::modules::escrow::repo as escrow_repo;
use stryde_api::modules::escrow::service::EscrowService;
use stryde_api::modules::organizations::{
    ByRef, CreateOrganizationRequest, CreateProjectRequest, OrganizationService, ProjectRef,
};
use stryde_api::modules::strydes::service::{
    CreateStrydeRequest, GithubRepositoryChecker, RequirementInput, StrydeService,
};
use stryde_api::modules::submissions::PayoutStatus;
use stryde_api::modules::submissions::service::{EvidenceInput, SubmissionService, SubmitRequest};
use stryde_api::modules::users::domain::NewUser;
use stryde_api::modules::users::repo as users_repo;
use stryde_api::modules::wallets::repo as wallets_repo;
use stryde_api::platform::cache::Cache;
use stryde_api::platform::clock::SystemClock;
use stryde_api::platform::crypto::{Secret, hash_password, verify_password};
use stryde_api::platform::ids;
use uuid::Uuid;

const SECRET: &str = "integration-test-secret-that-is-long-enough-to-pass";
const TOKEN: &str = "0x456569838f1d43009a91eba4263147afd7233483";
const CONTRACT: &str = "0x00000000000000000000000000000000000000e5";
const AMOUNT: &str = "500000000";
const CHAIN: u64 = 44005;

struct PublicRepository;

#[async_trait]
impl GithubRepositoryChecker for PublicRepository {
    async fn ensure_public(&self, _repository: &str) -> AppResult<()> {
        Ok(())
    }
}

fn unique_suffix() -> String {
    stryde_api::modules::users::domain::random_suffix(8)
}

fn unique_address(tag: u8) -> String {
    let mut bytes = [0u8; 20];
    bytes[0] = tag;
    getrandom::fill(&mut bytes[1..]).expect("entropy");

    format!("0x{}", hex::encode(bytes))
}

fn unique_hash() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("entropy");

    format!("0x{}", hex::encode(bytes))
}

async fn pool() -> PgPool {
    let _ = dotenvy::dotenv();

    let url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL must be set to run the integration tests");

    PgPool::connect(&url)
        .await
        .expect("the database must be reachable")
}

async fn create_user(pool: &PgPool, prefix: &str) -> Uuid {
    let mut conn = pool.acquire().await.expect("a connection");
    let suffix = unique_suffix();
    let handle = format!("{prefix}-{suffix}");

    let user = users_repo::insert(
        &mut conn,
        ids::new_id(),
        &NewUser {
            handle: handle.clone(),
            display_name: format!("{prefix} {suffix}"),
            primary_email: Some(format!("{handle}@example.com")),
            email_verified_at: Some(chrono::Utc::now()),
        },
    )
    .await
    .expect("a user");

    auth_repo::insert_password_identity(
        &mut conn,
        ids::new_id(),
        user.id,
        &format!("{handle}@example.com"),
        &hash_password(SECRET).expect("a hash"),
        Some(chrono::Utc::now()),
    )
    .await
    .expect("an identity");

    user.id
}

#[tokio::test]
async fn a_verified_google_account_can_add_and_update_password_sign_in() {
    let pool = pool().await;
    let mut conn = pool.acquire().await.expect("a connection");
    let suffix = unique_suffix();
    let handle = format!("dual-sign-in-{suffix}");
    let email = format!("{handle}@example.com");
    let user = users_repo::insert(
        &mut conn,
        ids::new_id(),
        &NewUser {
            handle: handle.clone(),
            display_name: format!("Dual sign-in {suffix}"),
            primary_email: Some(email.clone()),
            email_verified_at: Some(chrono::Utc::now()),
        },
    )
    .await
    .expect("a verified Google account");
    let user_id = user.id;
    let google_identity = auth_repo::insert_google_identity(
        &mut conn,
        ids::new_id(),
        user_id,
        &format!("google-{}", unique_suffix()),
        Some(&email),
        user.email_verified_at,
        serde_json::json!({}),
    )
    .await
    .expect("Google sign-in can use the same verified email");

    let unverified_handle = format!("unverified-{suffix}");
    let unverified_user = users_repo::insert(
        &mut conn,
        ids::new_id(),
        &NewUser {
            handle: unverified_handle.clone(),
            display_name: format!("Unverified {suffix}"),
            primary_email: Some(format!("{unverified_handle}@example.com")),
            email_verified_at: None,
        },
    )
    .await
    .expect("an unverified account");

    let current_session_id = ids::new_id();
    let other_session_id = ids::new_id();
    let expires_at = chrono::Utc::now() + chrono::Duration::days(1);
    for session_id in [current_session_id, other_session_id] {
        auth_repo::insert_session(
            &mut conn,
            &auth_repo::NewSession {
                id: session_id,
                user_id,
                auth_identity_id: None,
                refresh_token_hash: format!("refresh-{}", unique_suffix()),
                family_id: session_id,
                rotated_from: None,
                user_agent: None,
                ip: None,
                expires_at,
            },
        )
        .await
        .expect("a session");
    }
    drop(conn);

    let clock: Arc<dyn stryde_api::platform::clock::Clock> = Arc::new(SystemClock);
    let cache = Cache::connect("redis://127.0.0.1:6379").expect("a cache URL");
    let siwe = SiweService::new(
        cache.clone(),
        clock.clone(),
        "localhost".to_string(),
        "http://localhost:3000".to_string(),
        "Sign in to StrydeSpot".to_string(),
        Duration::from_secs(300),
    );
    let google = GoogleService::new(GoogleConfig::default(), cache, clock.clone());
    let jwt_secret = Secret::new(SECRET.to_string());
    let auth = AuthService::new(
        pool.clone(),
        clock,
        &jwt_secret,
        Duration::from_secs(900),
        Duration::from_secs(3600),
        siwe,
        google,
        false,
        "http://localhost:3000".to_string(),
    );
    let password = "correct horse battery staple";

    let error = auth
        .set_password(unverified_user.id, ids::new_id(), None, password)
        .await
        .expect_err("an unverified email cannot add password sign-in");
    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);

    auth.set_password(user_id, current_session_id, None, password)
        .await
        .expect("a verified account can add password sign-in");

    let error = auth
        .set_password(user_id, current_session_id, None, "a different password")
        .await
        .expect_err("updating requires the current password");
    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);

    let error = auth
        .set_password(
            user_id,
            current_session_id,
            Some("an incorrect password"),
            "a different password",
        )
        .await
        .expect_err("the current password must be correct");
    assert_eq!(error.status(), axum::http::StatusCode::UNAUTHORIZED);

    let new_password = "a secure replacement phrase";
    auth.set_password(user_id, current_session_id, Some(password), new_password)
        .await
        .expect("the password can be updated");

    let error = auth
        .login(&email, password, None, None)
        .await
        .expect_err("the previous password no longer works");
    assert_eq!(error.status(), axum::http::StatusCode::UNAUTHORIZED);
    auth.login(&email, new_password, None, None)
        .await
        .expect("the new password can sign in");

    let mut conn = pool.acquire().await.expect("a connection");
    let password_identity = auth_repo::find_identity_by_user_and_provider(
        &mut conn,
        user_id,
        stryde_api::domain::IdentityProvider::Password,
    )
    .await
    .expect("a password identity lookup")
    .expect("password sign-in remains available");
    assert!(password_identity.email_verified_at.is_some());
    assert!(verify_password(
        new_password,
        password_identity
            .password_hash
            .as_deref()
            .expect("a password hash")
    ));

    let current_session = auth_repo::find_session(&mut conn, current_session_id)
        .await
        .expect("a current session lookup")
        .expect("the current session exists");
    let other_session = auth_repo::find_session(&mut conn, other_session_id)
        .await
        .expect("an other session lookup")
        .expect("the other session exists");
    assert!(current_session.revoked_at.is_none());
    assert!(other_session.revoked_at.is_some());
    drop(conn);

    auth.unlink_identity(user_id, google_identity.id)
        .await
        .expect("the Google method can be removed while password sign-in remains");

    let mut conn = pool.acquire().await.expect("a connection");
    let wallet = wallets_repo::insert(
        &mut conn,
        ids::new_id(),
        user_id,
        CHAIN,
        &unique_address(0x22),
        Some("sign-in wallet"),
        true,
    )
    .await
    .expect("a sign-in wallet");
    auth_repo::insert_wallet_identity(&mut conn, ids::new_id(), user_id, wallet.id)
        .await
        .expect("a wallet sign-in method");
    let password_identity = auth_repo::find_identity_by_user_and_provider(
        &mut conn,
        user_id,
        stryde_api::domain::IdentityProvider::Password,
    )
    .await
    .expect("a password identity lookup")
    .expect("password sign-in remains available");
    drop(conn);

    let wallet_service = stryde_api::modules::wallets::WalletService::new(pool.clone());
    let actor = Actor::user(user_id, PlatformRole::User);
    let (identity_removal, wallet_removal) = tokio::join!(
        auth.unlink_identity(user_id, password_identity.id),
        wallet_service.remove(&actor, wallet.id),
    );
    assert_eq!(
        usize::from(identity_removal.is_ok()) + usize::from(wallet_removal.is_ok()),
        1,
        "concurrent removals must leave one sign-in method"
    );
    let conflict = identity_removal
        .err()
        .or_else(|| wallet_removal.err())
        .expect("one removal must be refused");
    assert_eq!(conflict.status(), axum::http::StatusCode::CONFLICT);

    let mut conn = pool.acquire().await.expect("a connection");
    assert_eq!(
        auth_repo::count_identities(&mut conn, user_id)
            .await
            .expect("the remaining sign-in method count"),
        1
    );
}

async fn link_wallet(pool: &PgPool, user_id: Uuid) -> String {
    let mut conn = pool.acquire().await.expect("a connection");
    let address = unique_address(0x11);

    wallets_repo::insert(
        &mut conn,
        ids::new_id(),
        user_id,
        CHAIN,
        &address,
        Some("test wallet"),
        true,
    )
    .await
    .expect("a wallet");

    address
}

async fn actor_user(pool: &PgPool, user_id: Uuid) -> stryde_api::modules::users::domain::User {
    let mut conn = pool.acquire().await.expect("a connection");
    users_repo::find_by_id(&mut conn, user_id)
        .await
        .expect("a query")
        .expect("the user")
}

#[derive(Default)]
struct FakeChain {
    task: Mutex<Option<OnChainTask>>,
    events: Mutex<Vec<VerifiedEscrowEvent>>,
}

struct FakeGateway {
    chain: Arc<FakeChain>,
}

impl FakeChain {
    fn set_task(&self, task: OnChainTask) {
        *self.task.lock() = Some(task);
    }

    fn push(&self, event: VerifiedEscrowEvent) {
        self.events.lock().push(event);
    }
}

#[async_trait]
impl EscrowGateway for FakeGateway {
    fn chain_id(&self) -> u64 {
        CHAIN
    }

    fn confirmations(&self) -> u64 {
        1
    }

    async fn get_task(&self, _task_key: &str) -> AppResult<OnChainTask> {
        self.chain
            .task
            .lock()
            .clone()
            .ok_or_else(|| AppError::not_found("No such escrow task on-chain."))
    }

    async fn verify_event(
        &self,
        tx_hash: &str,
        kind: EscrowTransactionKind,
        task_key: &str,
    ) -> AppResult<VerifiedEscrowEvent> {
        self.chain
            .events
            .lock()
            .iter()
            .find(|event| {
                event.tx_hash.eq_ignore_ascii_case(tx_hash)
                    && event.kind == kind
                    && event.task_key.eq_ignore_ascii_case(task_key)
            })
            .cloned()
            .ok_or_else(|| {
                AppError::unprocessable(
                    "escrow_transaction_invalid",
                    "fake gateway has no such event",
                )
            })
    }

    async fn task_events(
        &self,
        _task_key: &str,
        _from_block: u64,
    ) -> AppResult<Vec<VerifiedEscrowEvent>> {
        Ok(self.chain.events.lock().clone())
    }

    async fn nonce(&self, _address: &str) -> AppResult<u64> {
        Err(AppError::unavailable(
            "escrow_unavailable",
            "no chain in tests",
        ))
    }

    async fn gas_price(&self) -> AppResult<String> {
        Err(AppError::unavailable(
            "escrow_unavailable",
            "no chain in tests",
        ))
    }

    async fn estimate_gas(&self, _from: &str, _to: &str, _data: &str) -> AppResult<u64> {
        Err(AppError::unavailable(
            "escrow_unavailable",
            "no chain in tests",
        ))
    }

    async fn send_raw_transaction(&self, _raw: &str) -> AppResult<String> {
        Err(AppError::unavailable(
            "escrow_unavailable",
            "no chain in tests",
        ))
    }
}

struct Fixture {
    pool: PgPool,
    owner: Uuid,
    contributor: Uuid,
    owner_wallet: String,
    contributor_wallet: String,
    organization_slug: String,
    project_slug: String,
    chain: Arc<FakeChain>,
    escrow: EscrowService,
    connections: ConnectionsConfig,
}

impl Fixture {
    async fn new(capacity: i32, review_mode: ReviewMode) -> Self {
        let pool = pool().await;

        let owner = create_user(&pool, "owner").await;
        let contributor = create_user(&pool, "contributor").await;

        let owner_wallet = link_wallet(&pool, owner).await;
        let contributor_wallet = link_wallet(&pool, contributor).await;

        let organizations = OrganizationService::new(pool.clone(), Arc::new(SystemClock));
        let owner_actor = Actor::user(owner, PlatformRole::User);

        let suffix = unique_suffix();

        let organization = organizations
            .create(
                &owner_actor,
                CreateOrganizationRequest {
                    name: format!("Escrow Org {suffix}"),
                    description: None,
                },
                &actor_user(&pool, owner).await,
            )
            .await
            .expect("an organization");

        let project = organizations
            .create_project(
                &owner_actor,
                &ByRef::Id(organization.id),
                CreateProjectRequest {
                    name: "Delivery".to_string(),
                    summary: None,
                    description: None,
                    visibility: Visibility::Public,
                },
            )
            .await
            .expect("a project");

        let chain = Arc::new(FakeChain::default());
        let config = EscrowConfig {
            rpc_url: "https://rpc-test.qday.info".to_string(),
            chain_id: CHAIN,
            contract_address: Some(CONTRACT.to_string()),
            token_address: TOKEN.to_string(),
            token_symbol: "tUSD8".to_string(),
            token_decimals: 6,
            confirmations: 1,
            explorer_url: "https://explorer-test.qday.info".to_string(),
            sync_stale_seconds: 60,
            request_timeout: Duration::from_secs(5),
            operator_private_key: None,
            operator_address: None,
            autopay_enabled: false,
        };

        let escrow = EscrowService::new(
            pool.clone(),
            Arc::new(SystemClock),
            config,
            Some(Arc::new(FakeGateway {
                chain: chain.clone(),
            }) as Arc<dyn EscrowGateway>),
            "http://localhost:3000".to_string(),
        );

        let mut fixture = Self {
            pool,
            owner,
            contributor,
            owner_wallet,
            contributor_wallet,
            organization_slug: organization.slug.clone(),
            project_slug: project.slug.clone(),
            chain,
            escrow,
            connections: ConnectionsConfig::default(),
        };

        let _ = review_mode;
        let _ = capacity;

        fixture.prepare_defaults(capacity, review_mode).await;
        fixture
    }

    async fn prepare_defaults(&mut self, capacity: i32, review_mode: ReviewMode) {
        let _ = (capacity, review_mode);
    }

    fn owner_actor(&self) -> Actor {
        Actor::user(self.owner, PlatformRole::User)
    }

    fn contributor_actor(&self) -> Actor {
        Actor::user(self.contributor, PlatformRole::User)
    }

    fn strydes(&self) -> StrydeService {
        StrydeService::new(self.pool.clone(), Arc::new(SystemClock))
            .with_web_url("http://localhost:3000")
            .with_github_repository_checker(Arc::new(PublicRepository))
    }

    fn submissions(&self) -> SubmissionService {
        SubmissionService::new(
            self.pool.clone(),
            Arc::new(SystemClock),
            self.connections.clone(),
            "http://localhost:3000".to_string(),
        )
    }

    /// Make this deployment able to connect GitHub.
    ///
    /// The prerequisite gate is skipped when a provider is not configured,
    /// because nothing a contributor could do would satisfy it. Tests about the
    /// gate have to configure it the way a deployment would.
    fn with_github_oauth(mut self) -> Self {
        self.connections = ConnectionsConfig {
            github: OAuthClient {
                client_id: Some("test-client".to_string()),
                client_secret: Some("test-secret".to_string()),
                redirect_uri: Some("http://localhost:8080/callback".to_string()),
            },
            x: OAuthClient::default(),
        };
        self
    }

    async fn create_stryde(&self, capacity: i32, _review_mode: ReviewMode) -> Uuid {
        self.create_stryde_with_requirement(capacity, manual_requirement())
            .await
    }

    async fn create_stryde_with_requirement(
        &self,
        capacity: i32,
        requirement: RequirementInput,
    ) -> Uuid {
        self.create_stryde_with_application_mode(capacity, requirement, ApplicationMode::Open)
            .await
    }

    async fn create_stryde_with_application_mode(
        &self,
        capacity: i32,
        requirement: RequirementInput,
        application_mode: ApplicationMode,
    ) -> Uuid {
        let strydes = self.strydes();

        let draft = strydes
            .create(
                &self.owner_actor(),
                &ProjectRef::from_paths(&self.organization_slug, &self.project_slug),
                CreateStrydeRequest {
                    title: "Ship the escrow demo".to_string(),
                    summary: Some("Prove the reward settles against delivered work".to_string()),
                    description: None,
                    kind: StrydeKind::Task,
                    application_mode,
                    visibility: Visibility::Public,
                    capacity,
                    reward_amount: AMOUNT.to_string(),
                    reward_chain_id: Some(CHAIN as i64),
                    reward_token_address: Some(TOKEN.to_string()),
                    funder_address: self.owner_wallet.clone(),
                    deadline_at: None,
                    requirement_policy: RequirementPolicy::All,
                    requirements: vec![requirement],
                },
            )
            .await
            .expect("a draft");

        self.escrow
            .prepare(&self.owner_actor(), draft.id, &self.owner_wallet)
            .await
            .expect("a prepared escrow");

        draft.id
    }

    fn funded_task(&self, slots: u32, paid_slots: u32, operator_may_pay: bool) -> OnChainTask {
        OnChainTask {
            funder: self.owner_wallet.clone(),
            amount_per_slot: AMOUNT.to_string(),
            slots,
            paid_slots,
            operator_may_pay,
            state: if paid_slots >= slots && slots > 0 {
                EscrowState::Settled
            } else {
                EscrowState::Funded
            },
            funded_at: 1_700_000_000,
        }
    }

    fn funding_event(&self, stryde_id: Uuid, hash: &str) -> VerifiedEscrowEvent {
        VerifiedEscrowEvent {
            kind: EscrowTransactionKind::Fund,
            task_key: task_key(stryde_id),
            tx_hash: hash.to_string(),
            block_number: 10,
            from_address: Some(self.owner_wallet.clone()),
            actor_address: Some(self.owner_wallet.clone()),
            amount: Some(AMOUNT.to_string()),
            slot_index: None,
            evidence_hash: None,
        }
    }

    async fn fund(&self, stryde_id: Uuid, slots: u32) {
        let hash = unique_hash();

        let review_mode = self
            .strydes()
            .view_by_id(&self.owner_actor(), stryde_id)
            .await
            .expect("the Stryde")
            .review_mode;

        self.chain
            .set_task(self.funded_task(slots, 0, review_mode == ReviewMode::Automatic));
        self.chain.push(self.funding_event(stryde_id, &hash));

        self.escrow
            .confirm_funding(&self.owner_actor(), stryde_id, &hash)
            .await
            .expect("funding confirms");
    }

    async fn status(&self, stryde_id: Uuid) -> StrydeStatus {
        self.strydes()
            .view_by_id(&self.owner_actor(), stryde_id)
            .await
            .expect("the Stryde")
            .status
    }

    async fn requirement_id(&self, stryde_id: Uuid) -> Uuid {
        self.strydes()
            .requirements(stryde_id)
            .await
            .expect("requirements")
            .first()
            .expect("a requirement")
            .id
    }
}

fn manual_requirement() -> RequirementInput {
    RequirementInput {
        provider: VerificationProvider::Human,
        method: "manual_approval".to_string(),
        params: serde_json::json!({}),
        is_required: true,
        mode: RequirementMode::Manual,
    }
}

fn merged_pull_request_requirement() -> RequirementInput {
    RequirementInput {
        provider: VerificationProvider::Github,
        method: "pr_merged".to_string(),
        params: serde_json::json!({ "repository": "acme/core" }),
        is_required: true,
        mode: RequirementMode::Automatic,
    }
}

fn work(requirement_id: Uuid) -> SubmitRequest {
    SubmitRequest {
        summary: "Shipped the demo.".to_string(),
        content: Some("The contract and the application agree.".to_string()),
        evidence: vec![EvidenceInput {
            requirement_id: Some(requirement_id),
            kind: EvidenceKind::Url,
            label: Some("Demo".to_string()),
            uri: Some("https://example.com/demo".to_string()),
            payload: serde_json::json!({}),
        }],
    }
}

#[tokio::test]
async fn a_funded_stryde_is_opened_and_paid_once_its_only_place_fills() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;

    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Draft);

    fixture.fund(stryde_id, 1).await;
    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Open);

    let requirement_id = fixture.requirement_id(stryde_id).await;

    let submission = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("a submission");

    let instruction = fixture
        .escrow
        .approve(&fixture.owner_actor(), submission.id)
        .await
        .expect("an approved place");

    assert_eq!(instruction.slot_index, 0);
    assert_eq!(instruction.call.contributor, fixture.contributor_wallet);

    let payout = unique_hash();
    fixture.chain.set_task(fixture.funded_task(1, 1, false));
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Payout,
        task_key: task_key(stryde_id),
        tx_hash: payout.clone(),
        block_number: 12,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: Some(AMOUNT.to_string()),
        slot_index: Some(0),
        evidence_hash: Some(instruction.call.evidence_hash.clone()),
    });

    fixture
        .escrow
        .confirm_payout(&fixture.owner_actor(), submission.id, &payout)
        .await
        .expect("a confirmed payout");

    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Completed);
}

#[tokio::test]
async fn a_second_place_is_paid_independently_and_completes_the_stryde_at_the_last() {
    let fixture = Fixture::new(2, ReviewMode::Automatic).await;
    let stryde_id = fixture.create_stryde(2, ReviewMode::Automatic).await;
    fixture.fund(stryde_id, 2).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;

    // A second contributor, so two places can be filled.
    let other = create_user(&fixture.pool, "other").await;
    link_wallet(&fixture.pool, other).await;
    let other_actor = Actor::user(other, PlatformRole::User);

    let first = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("first submission");

    let second = fixture
        .submissions()
        .submit(&other_actor, stryde_id, work(requirement_id))
        .await
        .expect("second submission");

    let one = fixture
        .escrow
        .approve(&fixture.owner_actor(), first.id)
        .await
        .expect("first place");
    let two = fixture
        .escrow
        .approve(&fixture.owner_actor(), second.id)
        .await
        .expect("second place");

    assert_ne!(one.slot_index, two.slot_index);

    for (index, instruction, submission_id) in [(0, &one, first.id), (1, &two, second.id)] {
        let payout = unique_hash();
        fixture
            .chain
            .set_task(fixture.funded_task(2, index + 1, false));
        fixture.chain.push(VerifiedEscrowEvent {
            kind: EscrowTransactionKind::Payout,
            task_key: task_key(stryde_id),
            tx_hash: payout.clone(),
            block_number: 12 + index as u64,
            from_address: Some(fixture.owner_wallet.clone()),
            actor_address: Some(instruction.call.contributor.clone()),
            amount: Some(AMOUNT.to_string()),
            slot_index: Some(index),
            evidence_hash: Some(instruction.call.evidence_hash.clone()),
        });

        fixture
            .escrow
            .confirm_payout(&fixture.owner_actor(), submission_id, &payout)
            .await
            .expect("a confirmed payout");
    }

    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Completed);
}

#[tokio::test]
async fn a_contributor_without_a_wallet_cannot_submit() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;

    let stranger = create_user(&fixture.pool, "stranger").await;
    let stranger_actor = Actor::user(stranger, PlatformRole::User);

    let error = fixture
        .submissions()
        .submit(&stranger_actor, stryde_id, work(requirement_id))
        .await
        .expect_err("no wallet, no submission");

    assert_eq!(error.status(), axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_manual_submission_needs_no_evidence() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;

    let submission = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            SubmitRequest {
                summary: "Shipped the demo.".to_string(),
                content: Some("The contract and the application agree.".to_string()),
                evidence: Vec::new(),
            },
        )
        .await
        .expect("a person reviews the submission itself");

    assert!(submission.evidence.is_empty());
}

#[tokio::test]
async fn a_link_checked_submission_without_evidence_is_refused() {
    let fixture = Fixture::new(1, ReviewMode::Automatic).await;
    let stryde_id = fixture
        .create_stryde_with_requirement(1, merged_pull_request_requirement())
        .await;
    fixture.fund(stryde_id, 1).await;

    let error = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            SubmitRequest {
                summary: "Trust me.".to_string(),
                content: None,
                evidence: Vec::new(),
            },
        )
        .await
        .expect_err("a pull request link is required");

    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn approval_required_strydes_need_an_approved_participation_request() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture
        .create_stryde_with_application_mode(
            1,
            manual_requirement(),
            ApplicationMode::ApprovalRequired,
        )
        .await;
    fixture.fund(stryde_id, 1).await;

    let error = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            SubmitRequest {
                summary: "I would like to participate.".to_string(),
                content: None,
                evidence: Vec::new(),
            },
        )
        .await
        .expect_err("submission must wait for approval");
    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);

    fixture
        .submissions()
        .request_participation(
            &fixture.contributor_actor(),
            stryde_id,
            Some("I have relevant experience.".to_string()),
        )
        .await
        .expect("a participation request");

    let requests = fixture
        .submissions()
        .list_participation_requests(&fixture.owner_actor(), stryde_id)
        .await
        .expect("organization can review requests");
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].status, "pending");

    fixture
        .submissions()
        .decide_participation(&fixture.owner_actor(), requests[0].id, false, None)
        .await
        .expect("organization rejects participation");

    fixture
        .submissions()
        .decide_participation(&fixture.owner_actor(), requests[0].id, true, None)
        .await
        .expect("organization can approve a previously rejected request");

    assert_eq!(
        fixture
            .submissions()
            .participation_status(&fixture.contributor_actor(), stryde_id)
            .await
            .expect("participation status"),
        Some("approved".to_string())
    );

    fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            SubmitRequest {
                summary: "I completed the work.".to_string(),
                content: None,
                evidence: Vec::new(),
            },
        )
        .await
        .expect("approved contributor can submit");
}

#[tokio::test]
async fn participation_requests_cannot_be_approved_after_a_stryde_is_paused() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture
        .create_stryde_with_application_mode(
            1,
            manual_requirement(),
            ApplicationMode::ApprovalRequired,
        )
        .await;
    fixture.fund(stryde_id, 1).await;
    fixture
        .submissions()
        .request_participation(&fixture.contributor_actor(), stryde_id, None)
        .await
        .expect("a participation request");
    let request = fixture
        .submissions()
        .list_participation_requests(&fixture.owner_actor(), stryde_id)
        .await
        .expect("organization can list requests")
        .into_iter()
        .next()
        .expect("the request exists");

    let view = fixture
        .strydes()
        .view_by_id(&fixture.owner_actor(), stryde_id)
        .await
        .expect("the Stryde");
    fixture
        .strydes()
        .transition(
            &fixture.owner_actor(),
            stryde_id,
            stryde_api::modules::strydes::service::TransitionRequest {
                trigger: stryde_api::modules::strydes::domain::Trigger::Pause,
                version: view.version,
                note: None,
            },
        )
        .await
        .expect("the Stryde can be paused");

    let error = fixture
        .submissions()
        .decide_participation(&fixture.owner_actor(), request.id, true, None)
        .await
        .expect_err("a paused Stryde cannot approve participation");
    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn participation_requests_cannot_be_approved_when_capacity_is_full() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture
        .create_stryde_with_application_mode(
            1,
            manual_requirement(),
            ApplicationMode::ApprovalRequired,
        )
        .await;
    fixture.fund(stryde_id, 1).await;
    fixture
        .submissions()
        .request_participation(&fixture.contributor_actor(), stryde_id, None)
        .await
        .expect("a participation request");

    let slot_holder = create_user(&fixture.pool, "slot-holder").await;
    link_wallet(&fixture.pool, slot_holder).await;
    let slot_holder_actor = Actor::user(slot_holder, PlatformRole::User);
    fixture
        .submissions()
        .request_participation(
            &slot_holder_actor,
            stryde_id,
            Some("place holder".to_string()),
        )
        .await
        .expect("the slot holder requests participation");
    let requests = fixture
        .submissions()
        .list_participation_requests(&fixture.owner_actor(), stryde_id)
        .await
        .expect("organization can list requests");
    let slot_holder_request = requests
        .iter()
        .find(|request| request.message.as_deref() == Some("place holder"))
        .expect("the slot holder request exists");
    fixture
        .submissions()
        .decide_participation(&fixture.owner_actor(), slot_holder_request.id, true, None)
        .await
        .expect("the slot holder request can be approved while a place remains");

    let requirement_id = fixture.requirement_id(stryde_id).await;
    let submission = fixture
        .submissions()
        .submit(&slot_holder_actor, stryde_id, work(requirement_id))
        .await
        .expect("another contributor can submit");
    fixture
        .escrow
        .approve(&fixture.owner_actor(), submission.id)
        .await
        .expect("the submission reserves the only place");

    let pending_request = fixture
        .submissions()
        .list_participation_requests(&fixture.owner_actor(), stryde_id)
        .await
        .expect("organization can list requests")
        .into_iter()
        .find(|request| request.status == "pending")
        .expect("the other contributor request remains pending");
    let error = fixture
        .submissions()
        .decide_participation(&fixture.owner_actor(), pending_request.id, true, None)
        .await
        .expect_err("a full Stryde cannot approve another participant");
    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
}

#[tokio::test]
async fn rejected_participation_requests_can_be_resubmitted() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture
        .create_stryde_with_application_mode(
            1,
            manual_requirement(),
            ApplicationMode::ApprovalRequired,
        )
        .await;
    fixture.fund(stryde_id, 1).await;

    let contributor = fixture.contributor_actor();
    fixture
        .submissions()
        .request_participation(&contributor, stryde_id, None)
        .await
        .expect("the first request");
    let first = fixture
        .submissions()
        .list_participation_requests(&fixture.owner_actor(), stryde_id)
        .await
        .expect("organization can list requests")
        .into_iter()
        .next()
        .expect("the first request exists");

    fixture
        .submissions()
        .decide_participation(&fixture.owner_actor(), first.id, false, None)
        .await
        .expect("organization rejects the first request");
    fixture
        .submissions()
        .request_participation(&contributor, stryde_id, None)
        .await
        .expect("the contributor can request again");

    let requests = fixture
        .submissions()
        .list_participation_requests(&fixture.owner_actor(), stryde_id)
        .await
        .expect("organization can list both requests");
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.status == "rejected")
            .count(),
        1
    );
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.status == "pending")
            .count(),
        1
    );

    let error = fixture
        .submissions()
        .decide_participation(&fixture.owner_actor(), first.id, true, None)
        .await
        .expect_err("the older rejected request cannot bypass the pending one");
    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
}

#[tokio::test]
async fn stryde_creators_cannot_submit_to_their_own_stryde() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;

    let error = fixture
        .submissions()
        .submit(
            &fixture.owner_actor(),
            stryde_id,
            SubmitRequest {
                summary: "I completed my own work.".to_string(),
                content: None,
                evidence: Vec::new(),
            },
        )
        .await
        .expect_err("the Stryde creator cannot submit work");

    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_pending_submission_blocks_cancelling_the_stryde() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;

    fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("a submission");

    let view = fixture
        .strydes()
        .view_by_id(&fixture.owner_actor(), stryde_id)
        .await
        .expect("the Stryde");

    let error = fixture
        .strydes()
        .begin_cancel(&fixture.owner_actor(), stryde_id, view.version)
        .await
        .expect_err("work awaits a decision");

    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn github_checks_require_a_connected_account_before_submitting() {
    let fixture = Fixture::new(1, ReviewMode::Automatic)
        .await
        .with_github_oauth();
    let stryde_id = fixture
        .create_stryde_with_requirement(1, merged_pull_request_requirement())
        .await;
    fixture.fund(stryde_id, 1).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;

    let error = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect_err("the check needs a GitHub account");

    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error.code(), "connection_required");
}

#[tokio::test]
async fn github_checks_require_the_scopes_they_use() {
    let fixture = Fixture::new(1, ReviewMode::Automatic)
        .await
        .with_github_oauth();
    let stryde_id = fixture
        .create_stryde_with_requirement(1, merged_pull_request_requirement())
        .await;
    fixture.fund(stryde_id, 1).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;
    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let scopes = vec!["read:user".to_string()];
    let provider_subject = format!("github-{}", fixture.contributor);
    let connection = NewConnection {
        user_id: fixture.contributor,
        provider: ConnectionProvider::Github,
        provider_subject: &provider_subject,
        handle: Some("contributor"),
        display_name: Some("Contributor"),
        avatar_url: None,
        scopes: &scopes,
        access_token_ct: "test-ciphertext",
        refresh_token_ct: None,
        token_expires_at: None,
    };

    connections_repo::upsert(&mut conn, ids::new_id(), &connection)
        .await
        .expect("an active GitHub connection");
    drop(conn);

    let error = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect_err("public repository access is required");

    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error.code(), "connection_required");
}

#[tokio::test]
async fn a_contributor_can_request_and_retry_an_automatic_payout() {
    let fixture = Fixture::new(1, ReviewMode::Automatic).await;
    let stryde_id = fixture
        .create_stryde_with_requirement(1, merged_pull_request_requirement())
        .await;
    fixture.fund(stryde_id, 1).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;
    let mut submission_work = work(requirement_id);
    submission_work.evidence[0].uri = Some("https://github.com/acme/core/pull/1".to_string());
    let submission = fixture
        .submissions()
        .submit(&fixture.contributor_actor(), stryde_id, submission_work)
        .await
        .expect("a submission");

    sqlx::query(
        "UPDATE submissions
         SET status = 'verified', verification_status = 'requirements_met'
         WHERE id = $1",
    )
    .bind(submission.id)
    .execute(&fixture.pool)
    .await
    .expect("passing automatic verification");

    let first = fixture
        .submissions()
        .request_payout(&fixture.contributor_actor(), submission.id)
        .await
        .expect("a payout request");
    assert_eq!(first.payout_status, Some(PayoutStatus::Requested));
    assert!(!first.actions.can_request_payout);

    let job_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM background_jobs
         WHERE idempotency_key = $1",
    )
    .bind(format!("escrow-payout:{}", submission.id))
    .fetch_one(&fixture.pool)
    .await
    .expect("the payout job");

    sqlx::query("UPDATE background_jobs SET status = 'succeeded', attempts = 3 WHERE id = $1")
        .bind(job_id)
        .execute(&fixture.pool)
        .await
        .expect("a completed payout job");

    let retry = fixture
        .submissions()
        .request_payout(&fixture.contributor_actor(), submission.id)
        .await
        .expect("a retry after a broken flow");
    assert_eq!(retry.payout_status, Some(PayoutStatus::Requested));

    let (retried_id, status, attempts): (Uuid, String, i32) = sqlx::query_as(
        "SELECT id, status, attempts FROM background_jobs WHERE idempotency_key = $1",
    )
    .bind(format!("escrow-payout:{}", submission.id))
    .fetch_one(&fixture.pool)
    .await
    .expect("the requeued payout job");

    assert_eq!(retried_id, job_id);
    assert_eq!(status, "queued");
    assert_eq!(attempts, 0);
}

#[tokio::test]
async fn payout_approval_requires_a_wallet_other_than_the_funder_wallet() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;
    let requirement_id = fixture.requirement_id(stryde_id).await;
    let submission = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("a submission");

    sqlx::query("UPDATE escrow_tasks SET funder_address = $2 WHERE stryde_id = $1")
        .bind(stryde_id)
        .bind(&fixture.contributor_wallet)
        .execute(&fixture.pool)
        .await
        .expect("simulating a contributor wallet that funded the Stryde");

    let error = fixture
        .escrow
        .approve(&fixture.owner_actor(), submission.id)
        .await
        .expect_err("the funding wallet cannot receive its own payout");
    assert_eq!(error.code(), "payout_wallet_invalid");

    let alternate_wallet = unique_address(0x22);
    let mut conn = fixture.pool.acquire().await.expect("a connection");
    wallets_repo::insert(
        &mut conn,
        ids::new_id(),
        fixture.contributor,
        CHAIN,
        &alternate_wallet,
        Some("alternate payout"),
        false,
    )
    .await
    .expect("an alternate payout wallet");
    drop(conn);

    let instruction = fixture
        .escrow
        .approve(&fixture.owner_actor(), submission.id)
        .await
        .expect("approval with the alternate payout wallet");
    assert_eq!(instruction.call.contributor, alternate_wallet);
}

#[tokio::test]
async fn an_unbroadcast_reserved_payout_is_redirected_away_from_the_funder_wallet() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;
    let requirement_id = fixture.requirement_id(stryde_id).await;
    let submission = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("a submission");

    fixture
        .escrow
        .approve(&fixture.owner_actor(), submission.id)
        .await
        .expect("the original payout slot");

    sqlx::query("UPDATE escrow_tasks SET funder_address = $2 WHERE stryde_id = $1")
        .bind(stryde_id)
        .bind(&fixture.contributor_wallet)
        .execute(&fixture.pool)
        .await
        .expect("simulating the payout destination matching the funder");

    let alternate_wallet = unique_address(0x23);
    let mut conn = fixture.pool.acquire().await.expect("a connection");
    wallets_repo::insert(
        &mut conn,
        ids::new_id(),
        fixture.contributor,
        CHAIN,
        &alternate_wallet,
        Some("alternate payout"),
        false,
    )
    .await
    .expect("an alternate payout wallet");
    drop(conn);

    let instruction = fixture
        .escrow
        .approve(&fixture.owner_actor(), submission.id)
        .await
        .expect("repairing the unbroadcast payout slot");
    assert_eq!(instruction.call.contributor, alternate_wallet);

    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let slot = escrow_repo::find_slot_for_submission(&mut conn, submission.id)
        .await
        .expect("the payout slot query")
        .expect("the reserved payout slot");
    assert_eq!(slot.contributor_address, alternate_wallet);
    assert_eq!(slot.state, "reserved");
    assert!(slot.tx_hash.is_none());
    assert!(slot.signed_transaction.is_none());
}

#[tokio::test]
async fn a_reserved_slot_can_store_a_pending_signed_transaction() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;
    let submission = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("a submission");

    fixture
        .escrow
        .approve(&fixture.owner_actor(), submission.id)
        .await
        .expect("an allocated payout slot");

    let hash = unique_hash();
    let signed_transaction = "0x02deadbeef";
    let mut conn = fixture.pool.acquire().await.expect("a database connection");
    let slot = escrow_repo::find_slot_for_submission(&mut conn, submission.id)
        .await
        .expect("the slot query")
        .expect("the payout slot");
    let original_recipient = slot.contributor_address.clone();

    assert!(
        escrow_repo::set_slot_signed_transaction(&mut conn, slot.id, &hash, signed_transaction)
            .await
            .expect("persisting a pending transaction")
    );
    assert!(
        !escrow_repo::update_reserved_slot_recipient(&mut conn, slot.id, &unique_address(0x24))
            .await
            .expect("a signed payout must not be redirected")
    );

    let updated = escrow_repo::find_slot_for_submission(&mut conn, submission.id)
        .await
        .expect("the slot query")
        .expect("the payout slot");
    assert_eq!(updated.state, "reserved");
    assert_eq!(updated.contributor_address, original_recipient);
    assert_eq!(updated.tx_hash.as_deref(), Some(hash.as_str()));
    assert_eq!(
        updated.signed_transaction.as_deref(),
        Some(signed_transaction)
    );
    assert!(updated.paid_at.is_none());
}

#[tokio::test]
async fn operator_nonce_reservations_advance_past_pending_transactions() {
    let fixture = Fixture::new(1, ReviewMode::Automatic).await;
    let operator_address = unique_address(0x44);
    let first_pool = fixture.pool.clone();
    let first_address = operator_address.clone();
    let first = tokio::spawn(async move {
        let mut tx = first_pool.begin().await.expect("a transaction");
        escrow_repo::lock_operator_nonce(&mut tx, CHAIN as i64, &first_address)
            .await
            .expect("the nonce lock");
        tokio::time::sleep(Duration::from_millis(25)).await;
        let nonce = escrow_repo::reserve_operator_nonce(&mut tx, CHAIN as i64, &first_address, 7)
            .await
            .expect("the first nonce");
        tx.commit().await.expect("the first reservation");
        nonce
    });

    let second_pool = fixture.pool.clone();
    let second_address = operator_address.clone();
    let second = tokio::spawn(async move {
        let mut tx = second_pool.begin().await.expect("a transaction");
        escrow_repo::lock_operator_nonce(&mut tx, CHAIN as i64, &second_address)
            .await
            .expect("the nonce lock");
        let nonce = escrow_repo::reserve_operator_nonce(&mut tx, CHAIN as i64, &second_address, 7)
            .await
            .expect("the next nonce");
        tx.commit().await.expect("the second reservation");
        nonce
    });

    let mut nonces = [
        first.await.expect("the first worker"),
        second.await.expect("the second worker"),
    ];
    nonces.sort_unstable();
    assert_eq!(nonces, [7, 8]);

    let mut tx = fixture.pool.begin().await.expect("a transaction");
    escrow_repo::lock_operator_nonce(&mut tx, CHAIN as i64, &operator_address)
        .await
        .expect("the nonce lock");
    assert_eq!(
        escrow_repo::reserve_operator_nonce(&mut tx, CHAIN as i64, &operator_address, 12)
            .await
            .expect("the chain's newer pending nonce"),
        12
    );
    tx.commit().await.expect("the third reservation");
}

#[tokio::test]
async fn a_rejected_submission_is_final() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;

    let first = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("a submission");

    fixture
        .submissions()
        .reject(
            &fixture.owner_actor(),
            first.id,
            Some("The link does not load.".to_string()),
        )
        .await
        .expect("a rejection");

    let error = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect_err("a contributor submits once");

    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
}

#[tokio::test]
async fn completing_a_stryde_closes_the_submissions_it_can_no_longer_decide() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;

    let requirement_id = fixture.requirement_id(stryde_id).await;

    let other = create_user(&fixture.pool, "other").await;
    link_wallet(&fixture.pool, other).await;
    let other_actor = Actor::user(other, PlatformRole::User);

    let accepted = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("first submission");

    let waiting = fixture
        .submissions()
        .submit(&other_actor, stryde_id, work(requirement_id))
        .await
        .expect("second submission");

    let instruction = fixture
        .escrow
        .approve(&fixture.owner_actor(), accepted.id)
        .await
        .expect("an approved place");

    let payout = unique_hash();
    fixture.chain.set_task(fixture.funded_task(1, 1, false));
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Payout,
        task_key: task_key(stryde_id),
        tx_hash: payout.clone(),
        block_number: 12,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: Some(AMOUNT.to_string()),
        slot_index: Some(0),
        evidence_hash: Some(instruction.call.evidence_hash.clone()),
    });

    fixture
        .escrow
        .confirm_payout(&fixture.owner_actor(), accepted.id, &payout)
        .await
        .expect("a confirmed payout");

    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Completed);

    let closed = fixture
        .submissions()
        .view_one(&fixture.owner_actor(), waiting.id)
        .await
        .expect("the closed submission");

    assert_eq!(
        closed.status,
        stryde_api::domain::SubmissionStatus::Rejected
    );

    let review = closed.review.expect("a closure review");
    assert_eq!(
        review.reviewer_kind,
        stryde_api::modules::submissions::ReviewerKind::StrydeBot
    );
    assert!(
        review
            .comment
            .as_deref()
            .is_some_and(|comment| comment.contains("This Stryde is complete")),
        "the contributor is told why"
    );
}

#[tokio::test]
async fn pause_stops_new_submissions_and_resume_restores_them() {
    let fixture = Fixture::new(1, ReviewMode::Manual).await;
    let stryde_id = fixture.create_stryde(1, ReviewMode::Manual).await;
    fixture.fund(stryde_id, 1).await;

    let view = fixture
        .strydes()
        .view_by_id(&fixture.owner_actor(), stryde_id)
        .await
        .expect("the Stryde");

    fixture
        .strydes()
        .transition(
            &fixture.owner_actor(),
            stryde_id,
            stryde_api::modules::strydes::service::TransitionRequest {
                trigger: stryde_api::modules::strydes::domain::Trigger::Pause,
                version: view.version,
                note: None,
            },
        )
        .await
        .expect("paused");

    let requirement_id = fixture.requirement_id(stryde_id).await;

    let error = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect_err("paused takes no submissions");
    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);

    let view = fixture
        .strydes()
        .view_by_id(&fixture.owner_actor(), stryde_id)
        .await
        .expect("the Stryde");

    fixture
        .strydes()
        .transition(
            &fixture.owner_actor(),
            stryde_id,
            stryde_api::modules::strydes::service::TransitionRequest {
                trigger: stryde_api::modules::strydes::domain::Trigger::Resume,
                version: view.version,
                note: None,
            },
        )
        .await
        .expect("resumed");

    fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("a submission after resume");
}
