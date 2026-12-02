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
use stryde_api::config::EscrowConfig;
use stryde_api::domain::{
    EscrowState, EscrowTransactionKind, EvidenceKind, PlatformRole, RequirementMode,
    RequirementPolicy, ReviewMode, StrydeKind, StrydeStatus, VerificationProvider, Visibility,
};
use stryde_api::error::{AppError, AppResult};
use stryde_api::modules::auth::repo as auth_repo;
use stryde_api::modules::escrow::domain::{OnChainTask, VerifiedEscrowEvent, task_key};
use stryde_api::modules::escrow::gateway::EscrowGateway;
use stryde_api::modules::escrow::service::EscrowService;
use stryde_api::modules::organizations::{
    ByRef, CreateOrganizationRequest, CreateProjectRequest, OrganizationService, ProjectRef,
};
use stryde_api::modules::strydes::service::{CreateStrydeRequest, RequirementInput, StrydeService};
use stryde_api::modules::submissions::service::{EvidenceInput, SubmissionService, SubmitRequest};
use stryde_api::modules::users::domain::NewUser;
use stryde_api::modules::users::repo as users_repo;
use stryde_api::modules::wallets::repo as wallets_repo;
use stryde_api::platform::clock::SystemClock;
use stryde_api::platform::crypto::hash_password;
use stryde_api::platform::ids;
use uuid::Uuid;

const SECRET: &str = "integration-test-secret-that-is-long-enough-to-pass";
const TOKEN: &str = "0x456569838f1d43009a91eba4263147afd7233483";
const CONTRACT: &str = "0x00000000000000000000000000000000000000e5";
const AMOUNT: &str = "500000000";
const CHAIN: u64 = 44005;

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
    )
    .await
    .expect("an identity");

    user.id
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
    }

    fn submissions(&self) -> SubmissionService {
        SubmissionService::new(self.pool.clone(), Arc::new(SystemClock))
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
async fn a_rejected_submission_can_be_replaced_with_a_new_revision() {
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

    let second = fixture
        .submissions()
        .submit(
            &fixture.contributor_actor(),
            stryde_id,
            work(requirement_id),
        )
        .await
        .expect("a new revision");

    assert_eq!(second.revision, 2);
    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Open);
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
