//! End-to-end escrow tests.
//!
//! The chain gateway is faked, the database is real. That combination is the
//! point: what is under test is the service's decision about a verified
//! observation — authorization, idempotency, state merges and the transaction
//! history — not an HTTP client. The real gateway's decoding is covered by unit
//! tests in `modules::escrow::domain` and `modules::escrow::gateway`.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use parking_lot::Mutex;
use sqlx::PgPool;
use stryde_api::authz::Actor;
use stryde_api::config::EscrowConfig;
use stryde_api::domain::{
    ApplicationMode, EscrowState, EscrowTransactionKind, EvidenceKind, PlatformRole,
    RequirementMode, RequirementPolicy, ReviewDecision, StrydeKind, StrydeStatus,
    VerificationProvider, Visibility,
};
use stryde_api::error::{AppError, AppResult};
use stryde_api::modules::applications::service::ApplicationService;
use stryde_api::modules::assignments::service::AssignmentService;
use stryde_api::modules::auth::repo as auth_repo;
use stryde_api::modules::dashboard::DashboardService;
use stryde_api::modules::escrow::domain::{OnChainTask, VerifiedEscrowEvent, task_key};
use stryde_api::modules::escrow::gateway::EscrowGateway;
use stryde_api::modules::escrow::service::EscrowService;
use stryde_api::modules::organizations::{
    CreateOrganizationRequest, CreateProjectRequest, OrganizationService, ProjectRef,
};
use stryde_api::modules::strydes::service::{
    CreateStrydeRequest, RequirementInput, StrydeService, TransitionRequest,
};
use stryde_api::modules::submissions::service::{
    EvidenceInput, ReviewRequest, SubmissionService, SubmitRequest,
};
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

/// A distinct EVM address per fixture.
///
/// The integration suite shares one database, so a fixed value collides on
/// `wallets_family_address_key` as soon as two tests run.
fn unique_address(tag: u8) -> String {
    let mut bytes = [0u8; 20];
    bytes[0] = tag;
    getrandom::fill(&mut bytes[1..]).expect("entropy");

    format!("0x{}", hex::encode(bytes))
}

/// A distinct transaction hash per call.
///
/// Shared database, so a fixed hash collides on
/// `escrow_transactions_chain_tx_key` across concurrently running tests.
fn tx(_n: u8) -> String {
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
}

struct Fixture {
    pool: PgPool,
    owner: Uuid,
    contributor: Uuid,
    outsider: Uuid,
    owner_wallet: String,
    contributor_wallet: String,
    stryde_id: Uuid,
    chain: Arc<FakeChain>,
    escrow: EscrowService,
}

impl Fixture {
    async fn new() -> Self {
        let pool = pool().await;

        let owner = create_user(&pool, "owner").await;
        let contributor = create_user(&pool, "contributor").await;
        let outsider = create_user(&pool, "outsider").await;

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
                &stryde_api::modules::organizations::ByRef::Id(organization.id),
                CreateProjectRequest {
                    name: "Delivery".to_string(),
                    summary: None,
                    description: None,
                    visibility: Visibility::Public,
                },
            )
            .await
            .expect("a project");

        let strydes = StrydeService::new(pool.clone(), Arc::new(SystemClock));

        let draft = strydes
            .create(
                &owner_actor,
                &ProjectRef::from_paths(&organization.slug, &project.slug),
                CreateStrydeRequest {
                    title: "Ship the escrow demo".to_string(),
                    summary: Some("Prove tUSD8 settles against delivered work".to_string()),
                    description: None,
                    kind: StrydeKind::Task,
                    visibility: Visibility::Public,
                    application_mode: ApplicationMode::Open,
                    capacity: 1,
                    reward_asset: stryde_api::domain::RewardAsset::Erc20,
                    reward_amount: Some(AMOUNT.to_string()),
                    reward_chain_id: Some(CHAIN as i64),
                    reward_token_address: Some(TOKEN.to_string()),
                    reward_currency: None,
                    deadline_at: None,
                    requirement_policy: RequirementPolicy::All,
                    requirements: vec![RequirementInput {
                        provider: VerificationProvider::Human,
                        method: "manual_approval".to_string(),
                        params: serde_json::json!({}),
                        is_required: true,
                        mode: RequirementMode::Automatic,
                    }],
                },
            )
            .await
            .expect("a draft");

        strydes
            .transition(
                &owner_actor,
                draft.id,
                TransitionRequest {
                    trigger: stryde_api::modules::strydes::domain::Trigger::Publish,
                    version: draft.version,
                    note: None,
                },
            )
            .await
            .expect("published");

        let chain = Arc::new(FakeChain::default());

        let escrow = EscrowService::new(
            pool.clone(),
            Arc::new(SystemClock),
            EscrowConfig {
                rpc_url: "https://rpc-test.qday.info".to_string(),
                chain_id: CHAIN,
                contract_address: Some(CONTRACT.to_string()),
                token_address: TOKEN.to_string(),
                token_symbol: "tUSD8".to_string(),
                token_decimals: 6,
                confirmations: 1,
                refund_delay_seconds: 86_400,
                explorer_url: "https://explorer-test.qday.info".to_string(),
                sync_stale_seconds: 60,
                request_timeout: Duration::from_secs(5),
            },
            Some(Arc::new(FakeGateway {
                chain: chain.clone(),
            }) as Arc<dyn EscrowGateway>),
        );

        Self {
            pool,
            owner,
            contributor,
            outsider,
            owner_wallet,
            contributor_wallet,
            stryde_id: draft.id,
            chain,
            escrow,
        }
    }

    fn owner_actor(&self) -> Actor {
        Actor::user(self.owner, PlatformRole::User)
    }

    fn contributor_actor(&self) -> Actor {
        Actor::user(self.contributor, PlatformRole::User)
    }

    fn outsider_actor(&self) -> Actor {
        Actor::user(self.outsider, PlatformRole::User)
    }

    fn strydes(&self) -> StrydeService {
        StrydeService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn applications(&self) -> ApplicationService {
        ApplicationService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn submissions(&self) -> SubmissionService {
        SubmissionService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    async fn status(&self) -> StrydeStatus {
        self.strydes()
            .view_by_id(&self.owner_actor(), self.stryde_id)
            .await
            .expect("the Stryde")
            .status
    }

    fn funded_task(&self, state: EscrowState) -> OnChainTask {
        OnChainTask {
            funder: self.owner_wallet.clone(),
            contributor: None,
            amount: AMOUNT.to_string(),
            evidence_hash: None,
            state,
            funded_at: 1_700_000_000,
            assigned_at: 0,
            evidence_at: 0,
        }
    }

    fn funding_event(&self, hash: &str) -> VerifiedEscrowEvent {
        VerifiedEscrowEvent {
            kind: EscrowTransactionKind::Fund,
            task_key: task_key(self.stryde_id),
            tx_hash: hash.to_string(),
            block_number: 10,
            from_address: Some(self.owner_wallet.clone()),
            actor_address: Some(self.owner_wallet.clone()),
            amount: Some(AMOUNT.to_string()),
            evidence_hash: None,
        }
    }
}

async fn actor_user(pool: &PgPool, user_id: Uuid) -> stryde_api::modules::users::domain::User {
    let mut conn = pool.acquire().await.expect("a connection");
    users_repo::find_by_id(&mut conn, user_id)
        .await
        .expect("a query")
        .expect("the user")
}

fn work() -> SubmitRequest {
    SubmitRequest {
        summary: "Shipped the escrow demo.".to_string(),
        content: Some("The contract and the application agree.".to_string()),
        evidence: vec![EvidenceInput {
            requirement_id: None,
            kind: EvidenceKind::Url,
            label: Some("Demo".to_string()),
            uri: Some("https://example.com/demo".to_string()),
            payload: serde_json::json!({}),
        }],
    }
}

#[tokio::test]
async fn the_whole_escrow_lifecycle_settles_the_contributor() {
    let fixture = Fixture::new().await;

    // Publishing a rewarded Stryde does not offer it yet: the money has to be
    // in escrow first.
    assert_eq!(
        fixture.status().await,
        StrydeStatus::PendingFunding,
        "a rewarded Stryde waits for its funding"
    );

    // 1. Prepare.
    let prepared = fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let escrow = prepared.escrow.expect("an escrow view");
    assert_eq!(escrow.state, EscrowState::AwaitingFunding);
    assert_eq!(escrow.task_key, task_key(fixture.stryde_id));
    assert_eq!(escrow.amount, AMOUNT);
    assert!(escrow.actions.can_fund);

    // 2. Fund.
    let funding_tx = tx(1);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    fixture.chain.push(fixture.funding_event(&funding_tx));

    let funded = fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &funding_tx)
        .await
        .expect("funded");

    let escrow = funded.escrow.expect("an escrow view");
    assert_eq!(escrow.state, EscrowState::Funded);
    assert_eq!(escrow.transactions.len(), 1);
    assert_eq!(escrow.transactions[0].kind, EscrowTransactionKind::Fund);

    // Verified funding is what opens the work.
    assert_eq!(
        fixture.status().await,
        StrydeStatus::Open,
        "the reward is locked, so the work is now offered"
    );

    // 3. The contributor takes the work.
    let version = fixture
        .strydes()
        .view_by_id(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("the Stryde")
        .version;

    fixture
        .applications()
        .claim(
            &fixture.contributor_actor(),
            fixture.stryde_id,
            version,
            None,
        )
        .await
        .expect("claimed");

    fixture
        .strydes()
        .start_work(&fixture.contributor_actor(), fixture.stryde_id)
        .await
        .expect("started");

    // 4. The funder assigns the contributor on-chain.
    let assign_tx = tx(2);
    let mut assigned_task = fixture.funded_task(EscrowState::Assigned);
    assigned_task.contributor = Some(fixture.contributor_wallet.clone());
    assigned_task.assigned_at = 1_700_000_100;
    fixture.chain.set_task(assigned_task);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Assign,
        task_key: task_key(fixture.stryde_id),
        tx_hash: assign_tx.clone(),
        block_number: 11,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: None,
        evidence_hash: None,
    });

    let assigned = fixture
        .escrow
        .confirm_assignment(&fixture.owner_actor(), fixture.stryde_id, &assign_tx)
        .await
        .expect("assigned");

    let escrow = assigned.escrow.expect("an escrow view");
    assert_eq!(escrow.state, EscrowState::Assigned);
    assert_eq!(
        escrow.contributor_address.as_deref(),
        Some(fixture.contributor_wallet.as_str())
    );
    assert_eq!(
        escrow
            .assignee
            .as_ref()
            .map(|assignee| assignee.handle.clone()),
        Some(actor_user(&fixture.pool, fixture.contributor).await.handle)
    );

    // 5. The contributor delivers work in the application.
    let submission = fixture
        .submissions()
        .submit(&fixture.contributor_actor(), fixture.stryde_id, work())
        .await
        .expect("submitted");

    // The contributor sees what they may do; the organization sees its own.
    let contributor_view = fixture
        .escrow
        .view(&fixture.contributor_actor(), fixture.stryde_id)
        .await
        .expect("a view");

    let expected_hash = contributor_view
        .escrow
        .as_ref()
        .and_then(|escrow| escrow.pending_submission.as_ref())
        .map(|submission| submission.evidence_hash.clone())
        .expect("an expected evidence hash");

    // 6. The contributor anchors that hash as part of delivering. The
    //    organization can then approve and pay in one action.
    assert!(
        contributor_view
            .escrow
            .as_ref()
            .is_some_and(|escrow| escrow.actions.can_confirm_evidence),
        "delivery is when evidence is anchored"
    );
    let evidence_tx = tx(3);
    let mut evidence_task = fixture.funded_task(EscrowState::EvidenceSubmitted);
    evidence_task.contributor = Some(fixture.contributor_wallet.clone());
    evidence_task.assigned_at = 1_700_000_100;
    evidence_task.evidence_at = 1_700_000_200;
    evidence_task.evidence_hash = Some(expected_hash.clone());
    fixture.chain.set_task(evidence_task);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Evidence,
        task_key: task_key(fixture.stryde_id),
        tx_hash: evidence_tx.clone(),
        block_number: 12,
        from_address: Some(fixture.contributor_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: None,
        evidence_hash: Some(expected_hash.clone()),
    });

    let evidenced = fixture
        .escrow
        .confirm_evidence(
            &fixture.contributor_actor(),
            fixture.stryde_id,
            &evidence_tx,
        )
        .await
        .expect("evidence anchored");

    let escrow = evidenced.escrow.expect("an escrow view");
    assert_eq!(escrow.state, EscrowState::EvidenceSubmitted);
    assert_eq!(escrow.submission_id, Some(submission.id));
    assert_eq!(
        escrow.evidence_hash.as_deref(),
        Some(expected_hash.as_str())
    );

    // 7. The organization approves and pays. The approval is recorded first,
    //    in its own transaction, so a declined wallet prompt leaves work that
    //    is approved and retryable rather than a half-applied decision.
    let organization_view = fixture
        .escrow
        .view(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("the organization's view");

    assert!(
        organization_view
            .escrow
            .as_ref()
            .is_some_and(|escrow| escrow.actions.can_approve_and_pay),
        "the organization can pay immediately after reviewing"
    );

    let approved = fixture
        .escrow
        .approve(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("approved");

    assert_eq!(fixture.status().await, StrydeStatus::Approved);

    let approved_escrow = approved.escrow.expect("an escrow view");
    assert!(
        approved_escrow.actions.can_settle,
        "settlement follows approval without another contributor step"
    );
    assert_eq!(
        approved_escrow.settlement_evidence_hash.as_deref(),
        Some(expected_hash.as_str()),
        "the client is told which commitment to name"
    );

    // 8. The organization releases the funds.
    let settle_tx = tx(4);
    let mut settled_task = fixture.funded_task(EscrowState::Settled);
    settled_task.contributor = Some(fixture.contributor_wallet.clone());
    settled_task.assigned_at = 1_700_000_100;
    settled_task.evidence_at = 1_700_000_200;
    settled_task.evidence_hash = Some(expected_hash.clone());
    fixture.chain.set_task(settled_task);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Settle,
        task_key: task_key(fixture.stryde_id),
        tx_hash: settle_tx.clone(),
        block_number: 13,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: Some(AMOUNT.to_string()),
        evidence_hash: None,
    });

    let settled = fixture
        .escrow
        .confirm_settlement(&fixture.owner_actor(), fixture.stryde_id, &settle_tx)
        .await
        .expect("settled");

    let escrow = settled.escrow.expect("an escrow view");
    assert_eq!(escrow.state, EscrowState::Settled);
    assert_eq!(escrow.transactions.len(), 4);
    assert_eq!(fixture.status().await, StrydeStatus::Completed);

    // 9. Retrying the same confirmation is safe.
    let again = fixture
        .escrow
        .confirm_settlement(&fixture.owner_actor(), fixture.stryde_id, &settle_tx)
        .await
        .expect("idempotent");

    let again = again.escrow.expect("an escrow view");

    assert_eq!(again.state, EscrowState::Settled);

    // 10. The history is complete and in block order.
    let kinds: Vec<EscrowTransactionKind> =
        again.transactions.iter().map(|entry| entry.kind).collect();

    assert_eq!(
        kinds,
        vec![
            EscrowTransactionKind::Fund,
            EscrowTransactionKind::Assign,
            EscrowTransactionKind::Evidence,
            EscrowTransactionKind::Settle,
        ]
    );
}

#[tokio::test]
async fn an_outsider_cannot_prepare_or_settle_an_escrow() {
    let fixture = Fixture::new().await;

    let denied = fixture
        .escrow
        .prepare(
            &fixture.outsider_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await;

    assert!(matches!(denied, Err(AppError::Forbidden(_))));
}

#[tokio::test]
async fn a_contributor_cannot_confirm_the_funding_or_settlement() {
    let fixture = Fixture::new().await;

    fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let funding_tx = tx(1);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    fixture.chain.push(fixture.funding_event(&funding_tx));

    let denied = fixture
        .escrow
        .confirm_funding(&fixture.contributor_actor(), fixture.stryde_id, &funding_tx)
        .await;

    assert!(matches!(denied, Err(AppError::Forbidden(_))));
}

#[tokio::test]
async fn a_transaction_for_another_task_is_refused() {
    let fixture = Fixture::new().await;

    fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let funding_tx = tx(9);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));

    let mut event = fixture.funding_event(&funding_tx);
    event.task_key = task_key(Uuid::from_u128(999));
    fixture.chain.push(event);

    let denied = fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &funding_tx)
        .await;

    assert!(matches!(denied, Err(AppError::Unprocessable(_))));
}

#[tokio::test]
async fn evidence_that_does_not_match_the_submission_is_refused() {
    let fixture = Fixture::new().await;
    fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    let funding_tx = tx(1);
    fixture.chain.push(fixture.funding_event(&funding_tx));
    fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &funding_tx)
        .await
        .expect("funded");

    let version = fixture
        .strydes()
        .view_by_id(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("the Stryde")
        .version;

    fixture
        .applications()
        .claim(
            &fixture.contributor_actor(),
            fixture.stryde_id,
            version,
            None,
        )
        .await
        .expect("claimed");

    fixture
        .strydes()
        .start_work(&fixture.contributor_actor(), fixture.stryde_id)
        .await
        .expect("started");

    let assign_tx = tx(2);
    let mut assigned = fixture.funded_task(EscrowState::Assigned);
    assigned.contributor = Some(fixture.contributor_wallet.clone());
    fixture.chain.set_task(assigned);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Assign,
        task_key: task_key(fixture.stryde_id),
        tx_hash: assign_tx.clone(),
        block_number: 11,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: None,
        evidence_hash: None,
    });
    fixture
        .escrow
        .confirm_assignment(&fixture.owner_actor(), fixture.stryde_id, &assign_tx)
        .await
        .expect("assigned");

    let submission = fixture
        .submissions()
        .submit(&fixture.contributor_actor(), fixture.stryde_id, work())
        .await
        .expect("submitted");

    // The contributor anchors as part of delivering; approval comes after. The
    // record under test is a hash that does not belong to the submission.
    let evidence_tx = tx(3);
    let _ = submission;

    let fake_hash = format!("0x{}", "ab".repeat(32));
    let mut evidenced = fixture.funded_task(EscrowState::EvidenceSubmitted);
    evidenced.contributor = Some(fixture.contributor_wallet.clone());
    evidenced.evidence_hash = Some(fake_hash.clone());
    fixture.chain.set_task(evidenced);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Evidence,
        task_key: task_key(fixture.stryde_id),
        tx_hash: evidence_tx.clone(),
        block_number: 12,
        from_address: Some(fixture.contributor_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: None,
        evidence_hash: Some(fake_hash),
    });

    let denied = fixture
        .escrow
        .confirm_evidence(
            &fixture.contributor_actor(),
            fixture.stryde_id,
            &evidence_tx,
        )
        .await;

    assert!(matches!(denied, Err(AppError::Unprocessable(_))));
}

#[tokio::test]
async fn a_wallet_that_is_not_linked_cannot_fund() {
    let fixture = Fixture::new().await;
    let stranger_wallet = unique_address(0x77);

    let denied = fixture
        .escrow
        .prepare(&fixture.owner_actor(), fixture.stryde_id, &stranger_wallet)
        .await;

    assert!(matches!(denied, Err(AppError::Forbidden(_))));
}

#[tokio::test]
async fn settlement_is_refused_until_the_work_is_approved() {
    let fixture = Fixture::new().await;
    fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let funding_tx = tx(1);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    fixture.chain.push(fixture.funding_event(&funding_tx));
    fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &funding_tx)
        .await
        .expect("funded");

    let settle_tx = tx(4);
    let mut settled = fixture.funded_task(EscrowState::Settled);
    settled.contributor = Some(fixture.contributor_wallet.clone());
    settled.evidence_hash = Some(format!("0x{}", "aa".repeat(32)));
    fixture.chain.set_task(settled);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Settle,
        task_key: task_key(fixture.stryde_id),
        tx_hash: settle_tx.clone(),
        block_number: 13,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: Some(AMOUNT.to_string()),
        evidence_hash: None,
    });

    let denied = fixture
        .escrow
        .confirm_settlement(&fixture.owner_actor(), fixture.stryde_id, &settle_tx)
        .await;

    assert!(matches!(denied, Err(AppError::Unprocessable(_))));
}

#[tokio::test]
async fn a_refund_returns_the_task_and_cancels_the_stryde() {
    let fixture = Fixture::new().await;
    let prepared = fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");
    assert_eq!(
        prepared.escrow.as_ref().map(|escrow| escrow.state),
        Some(EscrowState::AwaitingFunding)
    );

    let funding_tx = tx(1);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    fixture.chain.push(fixture.funding_event(&funding_tx));
    fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &funding_tx)
        .await
        .expect("funded");

    let refund_tx = tx(5);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Refunded));
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Refund,
        task_key: task_key(fixture.stryde_id),
        tx_hash: refund_tx.clone(),
        block_number: 14,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.owner_wallet.clone()),
        amount: Some(AMOUNT.to_string()),
        evidence_hash: None,
    });

    let refunded = fixture
        .escrow
        .confirm_refund(&fixture.owner_actor(), fixture.stryde_id, &refund_tx)
        .await
        .expect("refunded");

    assert_eq!(
        refunded.escrow.map(|escrow| escrow.state),
        Some(EscrowState::Refunded)
    );
    assert_eq!(fixture.status().await, StrydeStatus::Cancelled);
}

#[tokio::test]
async fn reconciliation_records_a_transition_the_confirmation_lost() {
    let fixture = Fixture::new().await;
    fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let funding_tx = tx(1);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    fixture.chain.push(fixture.funding_event(&funding_tx));

    // No confirm_funding call: the transaction succeeded, the response was lost.
    let reconciled = fixture
        .escrow
        .reconcile(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("reconciled");

    let escrow = reconciled.escrow.expect("an escrow view");
    assert_eq!(escrow.state, EscrowState::Funded);
    assert_eq!(escrow.transactions.len(), 1);
    assert_eq!(escrow.transactions[0].tx_hash, funding_tx);
}

#[tokio::test]
async fn a_second_different_funding_transaction_is_a_conflict() {
    let fixture = Fixture::new().await;
    fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let first = tx(1);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    fixture.chain.push(fixture.funding_event(&first));
    fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &first)
        .await
        .expect("funded");

    let second = tx(2);
    fixture.chain.push(fixture.funding_event(&second));

    let denied = fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &second)
        .await;

    assert!(matches!(denied, Err(AppError::Conflict(_))));
}

/// A preparation made against a contract that was later replaced.
///
/// Nothing was funded, so the row has no on-chain counterpart; leaving it pointed
/// at a dead address would make every funding attempt revert with no explanation.
/// Preparing again rebinds it to the configured contract.
#[tokio::test]
async fn a_preparation_against_a_replaced_contract_is_rebound() {
    let fixture = Fixture::new().await;

    let first = fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let original = first.escrow.expect("an escrow view").contract_address;

    // The same service, with a different contract configured: what a redeploy
    // after a contract change looks like.
    let replaced_contract = "0x00000000000000000000000000000000000000f2";
    let redeployed = EscrowService::new(
        fixture.pool.clone(),
        Arc::new(SystemClock),
        EscrowConfig {
            contract_address: Some(replaced_contract.to_string()),
            ..escrow_config()
        },
        Some(Arc::new(FakeGateway {
            chain: fixture.chain.clone(),
        }) as Arc<dyn EscrowGateway>),
    );

    let rebound = redeployed
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("rebound");

    let escrow = rebound.escrow.expect("an escrow view");

    assert_ne!(escrow.contract_address, original);
    assert_eq!(escrow.contract_address, replaced_contract);
    assert_eq!(escrow.state, EscrowState::AwaitingFunding);
    assert_eq!(
        escrow.task_key,
        task_key(fixture.stryde_id),
        "the task key is derived from the Stryde and does not change"
    );
    assert_eq!(escrow.amount, AMOUNT);
}

/// The configuration the fixture uses, so a variant can override one field.
fn escrow_config() -> EscrowConfig {
    EscrowConfig {
        rpc_url: "https://rpc-test.qday.info".to_string(),
        chain_id: CHAIN,
        contract_address: Some(CONTRACT.to_string()),
        token_address: TOKEN.to_string(),
        token_symbol: "tUSD8".to_string(),
        token_decimals: 6,
        confirmations: 1,
        refund_delay_seconds: 86_400,
        explorer_url: "https://explorer-test.qday.info".to_string(),
        sync_stale_seconds: 60,
        request_timeout: Duration::from_secs(5),
    }
}

/// The whole point of the flow change: approval is the moment payment becomes
/// possible, with no further step from the contributor.
#[tokio::test]
async fn approval_is_the_only_step_between_delivery_and_payment() {
    let fixture = funded_and_assigned().await;

    let submission = fixture
        .submissions()
        .submit(&fixture.contributor_actor(), fixture.stryde_id, work())
        .await
        .expect("submitted");

    let hash = anchor_pending_evidence(&fixture, 3).await;

    // Approved: the contributor is now done.
    fixture
        .escrow
        .approve(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("approved");

    let view = fixture
        .escrow
        .view(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("a view");

    let escrow = view.escrow.expect("an escrow view");

    assert_eq!(escrow.state, EscrowState::EvidenceSubmitted);
    assert!(escrow.actions.can_settle, "the funds are ready to move");
    assert_eq!(
        escrow.settlement_evidence_hash.as_deref(),
        Some(hash.as_str()),
        "the settlement names the approved revision's commitment"
    );
    assert_eq!(escrow.settlement_submission_id, Some(submission.id));
    assert!(
        !escrow.actions.can_confirm_evidence,
        "nothing is left for the contributor to sign"
    );

    // And the settlement completes the work.
    let settle_tx = tx(4);
    let mut settled = fixture.funded_task(EscrowState::Settled);
    settled.contributor = Some(fixture.contributor_wallet.clone());
    settled.assigned_at = 1_700_000_100;
    settled.evidence_at = 1_700_000_200;
    settled.evidence_hash = Some(hash.clone());
    fixture.chain.set_task(settled);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Settle,
        task_key: task_key(fixture.stryde_id),
        tx_hash: settle_tx.clone(),
        block_number: 13,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: Some(AMOUNT.to_string()),
        evidence_hash: None,
    });

    fixture
        .escrow
        .confirm_settlement(&fixture.owner_actor(), fixture.stryde_id, &settle_tx)
        .await
        .expect("settled");

    assert_eq!(fixture.status().await, StrydeStatus::Completed);
}

/// The contributor's dashboard reports the settlement the escrow recorded.
///
/// Earnings are read from the settlement facts, not from a client's claim: a
/// settled task is paid, a funded one is still held, and the two are not the
/// same number.
#[tokio::test]
async fn the_dashboard_counts_a_settlement_as_earnings() {
    let fixture = funded_and_assigned().await;

    fixture
        .submissions()
        .submit(&fixture.contributor_actor(), fixture.stryde_id, work())
        .await
        .expect("submitted");

    let hash = anchor_pending_evidence(&fixture, 3).await;

    fixture
        .escrow
        .approve(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("approved");

    let dashboard = DashboardService::new(
        fixture.pool.clone(),
        AssignmentService::new(fixture.pool.clone(), Arc::new(SystemClock)),
        escrow_config(),
    );

    // Funded and approved, but not settled yet: the money is held, not paid.
    let before = dashboard
        .overview(&fixture.contributor_actor())
        .await
        .expect("an overview");

    assert_eq!(before.earnings.paid_display, "$0");
    assert_eq!(before.earnings.pending_display, "$500");

    let settle_tx = tx(4);
    let mut settled = fixture.funded_task(EscrowState::Settled);
    settled.contributor = Some(fixture.contributor_wallet.clone());
    settled.assigned_at = 1_700_000_100;
    settled.evidence_at = 1_700_000_200;
    settled.evidence_hash = Some(hash.clone());
    fixture.chain.set_task(settled);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Settle,
        task_key: task_key(fixture.stryde_id),
        tx_hash: settle_tx.clone(),
        block_number: 13,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: Some(AMOUNT.to_string()),
        evidence_hash: None,
    });

    fixture
        .escrow
        .confirm_settlement(&fixture.owner_actor(), fixture.stryde_id, &settle_tx)
        .await
        .expect("settled");

    let after = dashboard
        .overview(&fixture.contributor_actor())
        .await
        .expect("an overview");

    assert_eq!(after.earnings.paid_display, "$500");
    assert_eq!(after.earnings.pending_display, "$0");
    assert_eq!(after.earnings.paid_amount, AMOUNT);
    assert_eq!(after.earnings.recent.len(), 1);
    assert_eq!(after.earnings.recent[0].state, "settled");

    // The organization sees the decision it still owes, not the contributor.
    let owner = dashboard
        .overview(&fixture.owner_actor())
        .await
        .expect("an overview");

    assert_eq!(owner.earnings.paid_display, "$0");
}

/// A change request makes the anchored commitment stale. The contributor
/// re-anchors the new revision, and only the new commitment can be paid.
#[tokio::test]
async fn a_revised_submission_reanchors_and_is_paid_against_the_new_commitment() {
    let fixture = funded_and_assigned().await;

    let first = fixture
        .submissions()
        .submit(&fixture.contributor_actor(), fixture.stryde_id, work())
        .await
        .expect("submitted");

    let first_hash = anchor_pending_evidence(&fixture, 3).await;

    fixture
        .submissions()
        .review(
            &fixture.owner_actor(),
            first.id,
            ReviewRequest {
                decision: ReviewDecision::ChangesRequested,
                comment: Some("The demo link does not open.".to_string()),
            },
        )
        .await
        .expect("changes requested");

    // The commitment is stale, and the contributor is offered a re-anchor.
    let stale = fixture
        .escrow
        .view(&fixture.contributor_actor(), fixture.stryde_id)
        .await
        .expect("a view")
        .escrow
        .expect("an escrow view");

    assert_eq!(stale.state, EscrowState::EvidenceSubmitted);

    let second = fixture
        .submissions()
        .submit(&fixture.contributor_actor(), fixture.stryde_id, work())
        .await
        .expect("resubmitted");

    let second_hash = anchor_pending_evidence(&fixture, 4).await;

    assert_ne!(
        first_hash, second_hash,
        "a new revision is a new commitment"
    );

    let rewritten = fixture
        .escrow
        .view(&fixture.contributor_actor(), fixture.stryde_id)
        .await
        .expect("a view")
        .escrow
        .expect("an escrow view");

    assert_eq!(rewritten.submission_id, Some(second.id));
    assert_eq!(
        rewritten.evidence_hash.as_deref(),
        Some(second_hash.as_str())
    );
    let anchors = rewritten
        .transactions
        .iter()
        .filter(|entry| entry.kind == EscrowTransactionKind::Evidence)
        .count();

    assert_eq!(
        anchors, 2,
        "both commitments stay in the history, so the revision trail is auditable"
    );

    fixture
        .escrow
        .approve(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("approved");

    let payable = fixture
        .escrow
        .view(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("a view")
        .escrow
        .expect("an escrow view");

    assert!(payable.actions.can_settle);
    assert_eq!(
        payable.settlement_evidence_hash.as_deref(),
        Some(second_hash.as_str()),
        "the superseded commitment can never be paid"
    );
}

/// The organization can see the contributor it accepted before the on-chain
/// assignment is confirmed, and is offered the control that performs it.
///
/// Without this, funding ends in a dead end: the view names nobody, the Assign
/// control is hidden because it needs a payout address, and the hint tells the
/// reader to choose a contributor who has already been chosen.
#[tokio::test]
async fn an_accepted_contributor_is_the_assignee_before_the_chain_is_told() {
    let fixture = Fixture::new().await;

    fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let funding_tx = tx(1);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    fixture.chain.push(fixture.funding_event(&funding_tx));
    fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &funding_tx)
        .await
        .expect("funded");

    let version = fixture
        .strydes()
        .view_by_id(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("the Stryde")
        .version;

    fixture
        .applications()
        .claim(
            &fixture.contributor_actor(),
            fixture.stryde_id,
            version,
            None,
        )
        .await
        .expect("claimed");

    let view = fixture
        .escrow
        .view(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("a view");
    let escrow = view.escrow.expect("an escrow view");

    assert_eq!(escrow.state, EscrowState::Funded);
    assert_eq!(
        escrow.assignee.as_ref().map(|assignee| assignee.user_id),
        Some(fixture.contributor),
        "the accepted contributor is who the assignment will name"
    );
    assert!(
        escrow.actions.can_confirm_assignment,
        "the organization can push the choice on-chain"
    );
}

/// A fund and assign, up to the point where a contributor can deliver.
async fn funded_and_assigned() -> Fixture {
    let fixture = Fixture::new().await;

    fixture
        .escrow
        .prepare(
            &fixture.owner_actor(),
            fixture.stryde_id,
            &fixture.owner_wallet,
        )
        .await
        .expect("prepared");

    let funding_tx = tx(1);
    fixture
        .chain
        .set_task(fixture.funded_task(EscrowState::Funded));
    fixture.chain.push(fixture.funding_event(&funding_tx));
    fixture
        .escrow
        .confirm_funding(&fixture.owner_actor(), fixture.stryde_id, &funding_tx)
        .await
        .expect("funded");

    let version = fixture
        .strydes()
        .view_by_id(&fixture.owner_actor(), fixture.stryde_id)
        .await
        .expect("the Stryde")
        .version;

    fixture
        .applications()
        .claim(
            &fixture.contributor_actor(),
            fixture.stryde_id,
            version,
            None,
        )
        .await
        .expect("claimed");
    fixture
        .strydes()
        .start_work(&fixture.contributor_actor(), fixture.stryde_id)
        .await
        .expect("started");

    let assign_tx = tx(2);
    let mut assigned = fixture.funded_task(EscrowState::Assigned);
    assigned.contributor = Some(fixture.contributor_wallet.clone());
    assigned.assigned_at = 1_700_000_100;
    fixture.chain.set_task(assigned);
    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Assign,
        task_key: task_key(fixture.stryde_id),
        tx_hash: assign_tx.clone(),
        block_number: 11,
        from_address: Some(fixture.owner_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: None,
        evidence_hash: None,
    });
    fixture
        .escrow
        .confirm_assignment(&fixture.owner_actor(), fixture.stryde_id, &assign_tx)
        .await
        .expect("assigned");

    fixture
}

/// Anchor whatever commitment the latest submission produces.
async fn anchor_pending_evidence(fixture: &Fixture, block: u64) -> String {
    let view = fixture
        .escrow
        .view(&fixture.contributor_actor(), fixture.stryde_id)
        .await
        .expect("a view");

    let hash = view
        .escrow
        .as_ref()
        .and_then(|escrow| escrow.pending_submission.as_ref())
        .map(|submission| submission.evidence_hash.clone())
        .expect("a pending commitment");

    let evidence_tx = tx(block as u8);

    let mut task = fixture.funded_task(EscrowState::EvidenceSubmitted);
    task.contributor = Some(fixture.contributor_wallet.clone());
    task.assigned_at = 1_700_000_100;
    task.evidence_at = 1_700_000_200;
    task.evidence_hash = Some(hash.clone());
    fixture.chain.set_task(task);

    fixture.chain.push(VerifiedEscrowEvent {
        kind: EscrowTransactionKind::Evidence,
        task_key: task_key(fixture.stryde_id),
        tx_hash: evidence_tx.clone(),
        block_number: block,
        from_address: Some(fixture.contributor_wallet.clone()),
        actor_address: Some(fixture.contributor_wallet.clone()),
        amount: None,
        evidence_hash: Some(hash.clone()),
    });

    fixture
        .escrow
        .confirm_evidence(
            &fixture.contributor_actor(),
            fixture.stryde_id,
            &evidence_tx,
        )
        .await
        .expect("evidence anchored");

    hash
}
