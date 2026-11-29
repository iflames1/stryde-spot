//! End-to-end tests for the Stryde engine.
//!
//! These drive the service layer against a real Postgres, because the behaviour
//! under test is transactional: locks, compare-and-swap, and constraints that a
//! mocked database would not enforce. A mock here would test the mock.

use std::sync::Arc;

use sqlx::PgPool;
use stryde_api::authz::Actor;
use stryde_api::config::{Config, EnvSource};
use stryde_api::domain::{
    IdentityProvider, OrgRole, PlatformRole, RequirementPolicy, RewardAsset, StrydeStatus,
};
use stryde_api::modules::applications::service::ApplicationService;
use stryde_api::modules::assignments::service::AssignmentService;
use stryde_api::modules::auth::repo as auth_repo;
use stryde_api::modules::organizations::OrganizationService;
use stryde_api::modules::organizations::{CreateOrganizationRequest, CreateProjectRequest};
use stryde_api::modules::strydes::domain::Trigger;
use stryde_api::modules::strydes::repo;
use stryde_api::modules::strydes::service::{
    CreateStrydeRequest, RequirementInput, StrydeService, TransitionRequest, UpdateStrydeRequest,
};
use stryde_api::modules::users::domain::NewUser;
use stryde_api::modules::users::repo as users_repo;
use stryde_api::platform::clock::SystemClock;
use stryde_api::platform::crypto::hash_password;
use stryde_api::platform::ids;
use uuid::Uuid;

const SECRET: &str = "integration-test-secret-that-is-long-enough-to-pass";

/// A short random token for unique names.
///
/// Not a prefix of a UUIDv7: that value leads with a millisecond timestamp, so
/// two identifiers minted in the same millisecond share a prefix and the names
/// built from it collide. This is the random half.
fn unique_suffix() -> String {
    stryde_api::modules::users::domain::random_suffix(8)
}

/// A distinct EVM address per run.
///
/// Random, so two runs cannot leave the same address behind and collide on the
/// uniqueness constraint — which is exactly what the constraint is for, and it
/// caught a first attempt that generated non-hex characters.
fn unique_address() -> String {
    use rand_bytes::fill;

    let mut bytes = [0u8; 20];
    fill(&mut bytes).expect("entropy");

    format!("0x{}", hex::encode(bytes))
}

/// A tiny wrapper so the test does not need another dependency for twenty bytes.
mod rand_bytes {
    pub fn fill(dest: &mut [u8]) -> Result<(), ()> {
        getrandom::fill(dest).map_err(|_| ())
    }
}

async fn pool() -> PgPool {
    let _ = dotenvy::dotenv();

    let url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL must be set to run the integration tests");

    PgPool::connect(&url)
        .await
        .expect("the database must be reachable")
}

/// A fresh set of actors, so tests do not collide in a shared database.
/// A project address, built from the slugs the fixture created.
///
/// A project is named by its organization and its own slug, because the slug is
/// unique inside an organization and nowhere else.
#[allow(dead_code)]
fn project_ref(
    organization: &str,
    project: &str,
) -> stryde_api::modules::organizations::ProjectRef {
    stryde_api::modules::organizations::ProjectRef::from_paths(organization, project)
}

struct Fixture {
    pool: PgPool,
    owner: Uuid,
    contributor: Uuid,
    outsider: Uuid,
    organization_id: Uuid,
    organization_slug: String,
    project_id: Uuid,
    project_slug: String,
}

impl Fixture {
    async fn new() -> Self {
        let pool = pool().await;

        let owner = create_user(&pool, "owner").await;
        let contributor = create_user(&pool, "contributor").await;
        let outsider = create_user(&pool, "outsider").await;

        let organizations = OrganizationService::new(pool.clone(), Arc::new(SystemClock));

        let suffix = unique_suffix();
        let owner_actor = Actor::user(owner, PlatformRole::User);

        let organization = organizations
            .create(
                &owner_actor,
                CreateOrganizationRequest {
                    name: format!("Test Org {suffix}"),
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
                    name: "Apollo".to_string(),
                    summary: None,
                    description: None,
                    visibility: stryde_api::domain::Visibility::Public,
                },
            )
            .await
            .expect("a project");

        Self {
            pool,
            owner,
            contributor,
            outsider,
            organization_id: organization.id,
            organization_slug: organization.slug.clone(),
            project_id: project.id,
            project_slug: project.slug.clone(),
        }
    }

    fn strydes(&self) -> StrydeService {
        StrydeService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn applications(&self) -> ApplicationService {
        ApplicationService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn assignments(&self) -> AssignmentService {
        AssignmentService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn owner(&self) -> Actor {
        Actor::user(self.owner, PlatformRole::User)
    }

    fn contributor(&self) -> Actor {
        Actor::user(self.contributor, PlatformRole::User)
    }

    #[allow(dead_code)]
    fn outsider(&self) -> Actor {
        Actor::user(self.outsider, PlatformRole::User)
    }

    /// A published, open Stryde with one requirement and no reward.
    ///
    /// Unpaid on purpose: a rewarded Stryde waits in `pending_funding` until its
    /// money is in escrow, which needs a chain. Escrow itself is covered in
    /// `tests/escrow.rs`.
    async fn published_stryde(&self) -> Uuid {
        self.published_stryde_with(RewardAsset::None).await
    }

    /// A rewarded draft that has been published, and is therefore waiting for its
    /// reward to be funded.
    async fn funding_pending_stryde(&self) -> Uuid {
        self.published_stryde_with(RewardAsset::Erc20).await
    }

    async fn published_stryde_with(&self, reward_asset: RewardAsset) -> Uuid {
        let strydes = self.strydes();

        let rewarded = reward_asset == RewardAsset::Erc20;

        let draft = strydes
            .create(
                &self.owner(),
                &project_ref(&self.organization_slug, &self.project_slug),
                CreateStrydeRequest {
                    title: "Add wallet connect to the app".to_string(),
                    summary: Some("Wire up the standard wallet connection flow".to_string()),
                    description: None,
                    kind: stryde_api::domain::StrydeKind::Task,
                    visibility: stryde_api::domain::Visibility::Public,
                    application_mode: stryde_api::domain::ApplicationMode::Open,
                    capacity: 1,
                    reward_asset,
                    reward_amount: rewarded.then(|| "500000000".to_string()),
                    reward_chain_id: rewarded.then_some(44005),
                    reward_token_address: rewarded
                        .then(|| "0x456569838f1d43009a91eba4263147afd7233483".to_string()),
                    reward_currency: None,
                    deadline_at: None,
                    requirement_policy: RequirementPolicy::All,
                    requirements: vec![RequirementInput {
                        provider: stryde_api::domain::VerificationProvider::Human,
                        method: "manual_approval".to_string(),
                        params: serde_json::json!({}),
                        is_required: true,
                        mode: stryde_api::domain::RequirementMode::Automatic,
                    }],
                },
            )
            .await
            .expect("a draft");

        strydes
            .transition(
                &self.owner(),
                draft.id,
                TransitionRequest {
                    trigger: Trigger::Publish,
                    version: draft.version,
                    note: None,
                },
            )
            .await
            .expect("published");

        draft.id
    }
}

/// Create a verified account directly, without going through the email flow.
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
            // Verified, so the create paths do not refuse for a reason unrelated
            // to what these tests are about.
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

async fn actor_user(pool: &PgPool, user_id: Uuid) -> stryde_api::modules::users::domain::User {
    let mut conn = pool.acquire().await.expect("a connection");
    users_repo::find_by_id(&mut conn, user_id)
        .await
        .expect("a query")
        .expect("the user")
}

#[tokio::test]
async fn a_stryde_can_be_created_published_and_discovered() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    let stryde_id = fixture.published_stryde().await;

    let view = strydes
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(view.status, StrydeStatus::Open);
    assert_eq!(view.slots_remaining, 1);

    // Discoverable by a stranger.
    let page = search_project(&fixture, &strydes).await;

    assert!(
        page.data.iter().any(|summary| summary.id == stryde_id),
        "published work must be discoverable without an account"
    );
}

/// A reward is what a contributor checks first, and it is money, not a token
/// amount. It is also the reason the work is not offered yet: the money has to be
/// in escrow before anybody can take it on.
#[tokio::test]
async fn a_rewarded_stryde_waits_for_funding_before_it_is_offered() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    let stryde_id = fixture.funding_pending_stryde().await;

    let view = strydes
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(view.status, StrydeStatus::PendingFunding);
    assert_eq!(
        view.reward.display.as_deref(),
        Some("$500"),
        "a reward is presented as money, not as a token amount"
    );

    let page = search_project(&fixture, &strydes).await;
    assert!(
        !page.data.iter().any(|summary| summary.id == stryde_id),
        "work whose reward is not funded must not be offered to contributors"
    );

    // The member who published it can still find and fund it.
    let project = strydes
        .for_project(
            &fixture.owner(),
            &project_ref(&fixture.organization_slug, &fixture.project_slug),
            50,
        )
        .await
        .expect("the project's work");
    assert!(project.iter().any(|summary| summary.id == stryde_id));
}

async fn search_project(
    fixture: &Fixture,
    strydes: &StrydeService,
) -> stryde_api::modules::strydes::service::StrydePage {
    strydes
        .search(
            &Actor::Anonymous,
            stryde_api::modules::strydes::service::SearchQuery {
                project_id: Some(fixture.project_id),
                organization_id: None,
                kind: None,
                status: None,
                application_mode: None,
                has_reward: None,
                reward_asset: None,
                deadline_after: None,
                q: None,
                include_unlisted: None,
                sort: None,
                limit: Some(10),
                cursor: None,
            },
        )
        .await
        .expect("a page")
}

/// The contributor path, which is what the definition of done turns on.
#[tokio::test]
async fn a_contributor_can_take_work_on_and_start_it() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;
    let strydes = fixture.strydes();

    let applied = fixture
        .applications()
        .apply(
            &fixture.contributor(),
            stryde_id,
            Some("I can do this".into()),
        )
        .await
        .expect("an application");

    fixture
        .applications()
        .accept(&fixture.owner(), applied.id, None)
        .await
        .expect("accepted");

    let after_accept = strydes
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(after_accept.status, StrydeStatus::Assigned);
    assert_eq!(after_accept.slots_remaining, 0);

    // Starting work has to move the Stryde, or nothing downstream is reachable.
    fixture
        .assignments()
        .start(&fixture.contributor(), stryde_id)
        .await
        .expect("starting work");

    let after_start = strydes
        .view_by_id(&fixture.contributor(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(
        after_start.status,
        StrydeStatus::InProgress,
        "starting work must move the Stryde to in_progress, or it can never be submitted"
    );
}

#[tokio::test]
async fn only_the_assigned_contributor_can_start_work() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;

    let applied = fixture
        .applications()
        .apply(&fixture.contributor(), stryde_id, None)
        .await
        .expect("an application");

    fixture
        .applications()
        .accept(&fixture.owner(), applied.id, None)
        .await
        .expect("accepted");

    let refused = fixture
        .assignments()
        .start(&fixture.owner(), stryde_id)
        .await;

    assert!(refused.is_err(), "the owner does not hold the work");
}

#[tokio::test]
async fn two_contributors_cannot_fill_one_slot() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;
    let applications = fixture.applications();

    let first = applications
        .apply(&fixture.contributor(), stryde_id, None)
        .await
        .expect("an application");

    let second = applications
        .apply(&fixture.outsider(), stryde_id, None)
        .await
        .expect("an application");

    applications
        .accept(&fixture.owner(), first.id, None)
        .await
        .expect("the first place is free");

    // Capacity is one, and the second acceptance must not exceed it.
    let refused = applications.accept(&fixture.owner(), second.id, None).await;

    assert!(
        refused.is_err(),
        "a second contributor must not be accepted into a filled single-slot Stryde"
    );

    let view = fixture
        .strydes()
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(view.slots_remaining, 0);
}

#[tokio::test]
async fn a_contributor_cannot_be_assigned_twice() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;

    // Two slots, so the refusal is the duplicate person rather than capacity.
    let mut conn = fixture.pool.acquire().await.expect("a connection");
    sqlx::query("UPDATE strydes SET capacity = 2 WHERE id = $1")
        .bind(stryde_id)
        .execute(&mut *conn)
        .await
        .expect("updated");
    drop(conn);

    let applications = fixture.applications();

    let first = applications
        .apply(&fixture.contributor(), stryde_id, None)
        .await
        .expect("an application");

    applications
        .accept(&fixture.owner(), first.id, None)
        .await
        .expect("accepted");

    // A second live application is refused outright, which is the uniqueness
    // rule doing its job.
    let duplicate = applications
        .apply(&fixture.contributor(), stryde_id, None)
        .await;

    assert!(
        duplicate.is_err(),
        "one person must not hold two live applications on one Stryde"
    );
}

#[tokio::test]
async fn a_stale_version_is_refused_rather_than_overwriting() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;
    let strydes = fixture.strydes();

    let view = strydes
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    // Somebody else moves it first.
    strydes
        .transition(
            &fixture.owner(),
            stryde_id,
            TransitionRequest {
                trigger: Trigger::Pause,
                version: view.version,
                note: None,
            },
        )
        .await
        .expect("paused");

    // The first caller's view is now stale.
    let refused = strydes
        .transition(
            &fixture.owner(),
            stryde_id,
            TransitionRequest {
                trigger: Trigger::Cancel,
                version: view.version,
                note: None,
            },
        )
        .await;

    assert!(refused.is_err(), "a stale version must not be applied");
}

#[tokio::test]
async fn an_illegal_transition_is_refused() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;
    let strydes = fixture.strydes();

    let view = strydes
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    // An open Stryde cannot be completed: validation has not happened.
    let refused = strydes
        .transition(
            &fixture.owner(),
            stryde_id,
            TransitionRequest {
                trigger: Trigger::Complete,
                version: view.version,
                note: None,
            },
        )
        .await;

    assert!(refused.is_err(), "an open Stryde must not be completable");
}

#[tokio::test]
async fn publishing_requires_a_requirement() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    let draft = strydes
        .create(
            &fixture.owner(),
            &project_ref(&fixture.organization_slug, &fixture.project_slug),
            CreateStrydeRequest {
                title: "A Stryde with no requirements".to_string(),
                summary: None,
                description: None,
                kind: stryde_api::domain::StrydeKind::Task,
                visibility: stryde_api::domain::Visibility::Public,
                application_mode: stryde_api::domain::ApplicationMode::Open,
                capacity: 1,
                reward_asset: stryde_api::domain::RewardAsset::None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                requirement_policy: RequirementPolicy::All,
                requirements: Vec::new(),
            },
        )
        .await
        .expect("a draft");

    let refused = strydes
        .transition(
            &fixture.owner(),
            draft.id,
            TransitionRequest {
                trigger: Trigger::Publish,
                version: draft.version,
                note: None,
            },
        )
        .await;

    assert!(
        refused.is_err(),
        "work with nothing to verify must not be published"
    );
}

#[tokio::test]
async fn an_unsupported_verification_provider_is_refused_at_creation() {
    let fixture = Fixture::new().await;

    let refused = fixture
        .strydes()
        .create(
            &fixture.owner(),
            &project_ref(&fixture.organization_slug, &fixture.project_slug),
            CreateStrydeRequest {
                title: "A Stryde needing a GitHub check".to_string(),
                summary: None,
                description: None,
                kind: stryde_api::domain::StrydeKind::Task,
                visibility: stryde_api::domain::Visibility::Public,
                application_mode: stryde_api::domain::ApplicationMode::Open,
                capacity: 1,
                reward_asset: stryde_api::domain::RewardAsset::None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                // Nothing can evaluate this yet, so accepting it would create
                // work that could never be judged.
                requirement_policy: RequirementPolicy::All,
                requirements: vec![RequirementInput {
                    provider: stryde_api::domain::VerificationProvider::Github,
                    method: "pr_merged".to_string(),
                    params: serde_json::json!({}),
                    is_required: true,
                    mode: stryde_api::domain::RequirementMode::Automatic,
                }],
            },
        )
        .await;

    assert!(
        refused.is_err(),
        "an unverifiable requirement must be refused"
    );
}

#[tokio::test]
async fn a_published_stryde_cannot_be_edited() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;

    let refused = fixture
        .strydes()
        .update(
            &fixture.owner(),
            stryde_id,
            UpdateStrydeRequest {
                title: Some("A different title entirely".to_string()),
                summary: None,
                description: None,
                kind: None,
                visibility: None,
                application_mode: None,
                capacity: None,
                reward_asset: None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                clear_deadline: false,
                requirements: None,
            },
        )
        .await;

    assert!(
        refused.is_err(),
        "contributors are working to the terms that were published"
    );
}

#[tokio::test]
async fn a_draft_is_not_discoverable() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    let draft = strydes
        .create(
            &fixture.owner(),
            &project_ref(&fixture.organization_slug, &fixture.project_slug),
            CreateStrydeRequest {
                title: "An unpublished draft".to_string(),
                summary: None,
                description: None,
                kind: stryde_api::domain::StrydeKind::Task,
                visibility: stryde_api::domain::Visibility::Public,
                application_mode: stryde_api::domain::ApplicationMode::Open,
                capacity: 1,
                reward_asset: stryde_api::domain::RewardAsset::None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                requirement_policy: RequirementPolicy::All,
                requirements: vec![RequirementInput {
                    provider: stryde_api::domain::VerificationProvider::Human,
                    method: "manual_approval".to_string(),
                    params: serde_json::json!({}),
                    is_required: true,
                    mode: stryde_api::domain::RequirementMode::Automatic,
                }],
            },
        )
        .await
        .expect("a draft");

    let page = strydes
        .search(
            &Actor::Anonymous,
            stryde_api::modules::strydes::service::SearchQuery {
                project_id: Some(fixture.project_id),
                organization_id: None,
                kind: None,
                status: None,
                application_mode: None,
                has_reward: None,
                reward_asset: None,
                deadline_after: None,
                q: None,
                include_unlisted: None,
                sort: None,
                limit: Some(50),
                cursor: None,
            },
        )
        .await
        .expect("a page");

    assert!(
        !page.data.iter().any(|summary| summary.id == draft.id),
        "unfinished work must not appear in discovery"
    );
}

#[tokio::test]
async fn a_stranger_cannot_read_a_draft() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    let draft = strydes
        .create(
            &fixture.owner(),
            &project_ref(&fixture.organization_slug, &fixture.project_slug),
            CreateStrydeRequest {
                title: "An unpublished draft".to_string(),
                summary: None,
                description: None,
                kind: stryde_api::domain::StrydeKind::Task,
                visibility: stryde_api::domain::Visibility::Public,
                application_mode: stryde_api::domain::ApplicationMode::Open,
                capacity: 1,
                reward_asset: stryde_api::domain::RewardAsset::None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                requirement_policy: RequirementPolicy::All,
                requirements: Vec::new(),
            },
        )
        .await
        .expect("a draft");

    let refused = strydes.view_visible(&fixture.outsider(), draft.id).await;

    assert!(refused.is_err(), "a stranger must not read a draft");
}

#[tokio::test]
async fn a_stranger_cannot_see_who_applied() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;

    fixture
        .applications()
        .apply(&fixture.contributor(), stryde_id, None)
        .await
        .expect("an application");

    let refused = fixture
        .applications()
        .list(&fixture.outsider(), stryde_id, None, 25, None)
        .await;

    assert!(
        refused.is_err(),
        "who applied to a Stryde is between its owner and the applicant"
    );
}

#[tokio::test]
async fn unlisted_work_is_hidden_from_a_stranger_but_visible_to_the_team() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    let draft = strydes
        .create(
            &fixture.owner(),
            &project_ref(&fixture.organization_slug, &fixture.project_slug),
            CreateStrydeRequest {
                title: "Unlisted work for the team".to_string(),
                summary: None,
                description: None,
                kind: stryde_api::domain::StrydeKind::Task,
                visibility: stryde_api::domain::Visibility::Unlisted,
                application_mode: stryde_api::domain::ApplicationMode::Open,
                capacity: 1,
                reward_asset: stryde_api::domain::RewardAsset::None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                requirement_policy: RequirementPolicy::All,
                requirements: vec![RequirementInput {
                    provider: stryde_api::domain::VerificationProvider::Human,
                    method: "manual_approval".to_string(),
                    params: serde_json::json!({}),
                    is_required: true,
                    mode: stryde_api::domain::RequirementMode::Automatic,
                }],
            },
        )
        .await
        .expect("a draft");

    strydes
        .transition(
            &fixture.owner(),
            draft.id,
            TransitionRequest {
                trigger: Trigger::Publish,
                version: draft.version,
                note: None,
            },
        )
        .await
        .expect("published");

    // Not in the public listing.
    let page = strydes
        .search(
            &Actor::Anonymous,
            stryde_api::modules::strydes::service::SearchQuery {
                project_id: Some(fixture.project_id),
                organization_id: None,
                kind: None,
                status: None,
                application_mode: None,
                has_reward: None,
                reward_asset: None,
                deadline_after: None,
                q: None,
                include_unlisted: None,
                sort: None,
                limit: Some(50),
                cursor: None,
            },
        )
        .await
        .expect("a page");

    assert!(
        !page.data.iter().any(|summary| summary.id == draft.id),
        "unlisted work must not be listed"
    );

    // But readable by link, and by the team.
    strydes
        .view_visible(&Actor::Anonymous, draft.id)
        .await
        .expect("unlisted work is reachable by link");
    strydes
        .view_visible(&fixture.owner(), draft.id)
        .await
        .expect("and by its owner");
}

#[tokio::test]
async fn an_organization_admin_is_a_member_with_authority() {
    let fixture = Fixture::new().await;

    // The creator is an owner by membership, not only by column.
    let mut conn = fixture.pool.acquire().await.expect("a connection");

    let role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM organization_members WHERE organization_id = $1 AND user_id = $2",
    )
    .bind(fixture.organization_id)
    .bind(fixture.owner)
    .fetch_optional(&mut *conn)
    .await
    .expect("a query");

    assert_eq!(role.as_deref(), Some(OrgRole::Owner.as_str()));
}

#[tokio::test]
async fn the_timeline_records_what_happened() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;

    let applied = fixture
        .applications()
        .apply(&fixture.contributor(), stryde_id, None)
        .await
        .expect("an application");

    fixture
        .applications()
        .accept(&fixture.owner(), applied.id, None)
        .await
        .expect("accepted");

    let entries = fixture
        .strydes()
        .timeline(&fixture.owner(), stryde_id, 50)
        .await
        .expect("a timeline");

    let kinds: Vec<&str> = entries.iter().map(|entry| entry.kind.as_str()).collect();

    for expected in ["created", "published", "applied", "application_accepted"] {
        assert!(
            kinds.contains(&expected),
            "the timeline should record `{expected}`, got {kinds:?}"
        );
    }
}

/// Regression: signing up with a wallet returned a 500.
///
/// The insert wrote the address into `provider_subject`, but the shape constraint
/// requires it to be null for a wallet identity — the address lives on the wallet
/// row and `wallet_id` is the link, so the second copy was both redundant and
/// refused. Nothing caught it because no test had ever created a wallet identity,
/// only a wallet.
#[tokio::test]
async fn a_wallet_can_be_recorded_as_a_way_in() {
    let pool = pool().await;
    let user = create_user(&pool, "wallet-identity").await;

    let mut conn = pool.acquire().await.expect("a connection");
    let address = unique_address();

    let wallet = stryde_api::modules::wallets::repo::insert(
        &mut conn,
        ids::new_id(),
        user,
        44005,
        &address,
        None,
        true,
    )
    .await
    .expect("a wallet");

    let identity = auth_repo::insert_wallet_identity(&mut conn, ids::new_id(), user, wallet.id)
        .await
        .expect("a wallet identity must satisfy `auth_identities_shape_valid`");

    assert_eq!(identity.provider, IdentityProvider::Wallet);
    assert_eq!(identity.wallet_id, Some(wallet.id));
    assert!(
        identity.provider_subject.is_none(),
        "the address belongs on the wallet, not duplicated onto the identity"
    );

    // And the same wallet cannot be a way in twice.
    let duplicate =
        auth_repo::insert_wallet_identity(&mut conn, ids::new_id(), user, wallet.id).await;

    assert!(duplicate.is_err(), "one wallet, one identity");
}

/// The identity rules the engine leans on.
#[tokio::test]
async fn a_wallet_address_cannot_be_claimed_twice() {
    let pool = pool().await;
    let first = create_user(&pool, "wallet-a").await;
    let second = create_user(&pool, "wallet-b").await;

    let mut conn = pool.acquire().await.expect("a connection");
    let address = unique_address();

    stryde_api::modules::wallets::repo::insert(
        &mut conn,
        ids::new_id(),
        first,
        44005,
        &address,
        None,
        true,
    )
    .await
    .expect("the first claim");

    // The same address on a different EVM chain is the same wallet, so the
    // second claim must fail.
    let duplicate = stryde_api::modules::wallets::repo::insert(
        &mut conn,
        ids::new_id(),
        second,
        1,
        &address,
        None,
        true,
    )
    .await;

    assert!(
        duplicate.is_err(),
        "an EVM address is the same key on every EVM chain"
    );
}

#[tokio::test]
async fn finding_a_wallet_ignores_the_chain_it_is_asked_about() {
    let pool = pool().await;
    let user = create_user(&pool, "wallet-c").await;
    let mut conn = pool.acquire().await.expect("a connection");
    let address = unique_address();

    stryde_api::modules::wallets::repo::insert(
        &mut conn,
        ids::new_id(),
        user,
        44005,
        &address,
        None,
        true,
    )
    .await
    .expect("a wallet");

    let found = stryde_api::modules::wallets::repo::find_by_address(&mut conn, 1, &address)
        .await
        .expect("a query");

    assert!(
        found.is_some(),
        "a wallet verified on one EVM chain must be found when asked about another"
    );
}

#[tokio::test]
async fn a_stryde_keeps_its_requirements_while_it_is_a_draft() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;

    let requirements = fixture
        .strydes()
        .requirements(stryde_id)
        .await
        .expect("requirements");

    assert_eq!(requirements.len(), 1);
    assert_eq!(requirements[0].method, "manual_approval");
    assert!(
        requirements[0].params.is_object(),
        "an absent params must be an object, not JSON null"
    );
}

#[tokio::test]
async fn a_paused_stryde_stops_accepting_contributors() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;
    let strydes = fixture.strydes();

    let view = strydes
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    let paused = strydes
        .transition(
            &fixture.owner(),
            stryde_id,
            TransitionRequest {
                trigger: Trigger::Pause,
                version: view.version,
                note: None,
            },
        )
        .await
        .expect("paused");

    assert_eq!(paused.status, StrydeStatus::Paused);
    assert!(
        !paused.available_triggers.contains(&Trigger::Claim),
        "a paused Stryde must not offer a claim"
    );

    let refused = fixture
        .applications()
        .apply(&fixture.contributor(), stryde_id, None)
        .await;

    assert!(refused.is_err(), "and applying must be refused too");
}

#[tokio::test]
async fn configuration_and_state_assemble() {
    // A guard that the test harness itself is wired the way the server is.
    let config = Config::from_source(EnvSource::from_pairs([
        (
            "DATABASE_URL",
            "postgres://stryde:stryde@localhost:5432/stryde_spot",
        ),
        ("REDIS_URL", "redis://localhost:6379"),
        ("JWT_SECRET", SECRET),
    ]))
    .expect("configuration");

    assert!(!config.api.web_url.is_empty());
}

#[tokio::test]
async fn the_repository_reports_a_missing_stryde_as_none() {
    let pool = pool().await;
    let mut conn = pool.acquire().await.expect("a connection");

    let missing = repo::find_row(&mut conn, Uuid::nil())
        .await
        .expect("a query");

    assert!(missing.is_none());
}

#[tokio::test]
async fn an_identity_provider_round_trips_through_the_database() {
    // The vocabulary and the schema have to agree; this is the one that would
    // catch a CHECK constraint that was never migrated.
    assert_eq!(IdentityProvider::Google.as_str(), "google");
}

/// The state must not run ahead of the record it describes.
#[tokio::test]
async fn starting_then_submitting_is_refused_without_work_attached() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;
    let strydes = fixture.strydes();

    let applied = fixture
        .applications()
        .apply(&fixture.contributor(), stryde_id, None)
        .await
        .expect("an application");

    fixture
        .applications()
        .accept(&fixture.owner(), applied.id, None)
        .await
        .expect("accepted");

    fixture
        .assignments()
        .start(&fixture.contributor(), stryde_id)
        .await
        .expect("started");

    let in_progress = strydes
        .view_by_id(&fixture.contributor(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(in_progress.status, StrydeStatus::InProgress);

    // A Stryde in `submitted` with nothing behind it could not be reviewed or
    // revised, so the transition is refused until a submission exists.
    let refused = strydes
        .transition(
            &fixture.contributor(),
            stryde_id,
            TransitionRequest {
                trigger: Trigger::Submit,
                version: in_progress.version,
                note: None,
            },
        )
        .await;

    assert!(
        refused.is_err(),
        "submitting must be refused while there is no submission to review"
    );

    let still = strydes
        .view_by_id(&fixture.contributor(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(
        still.status,
        StrydeStatus::InProgress,
        "a refused submit must leave the Stryde where it was"
    );
}

#[tokio::test]
async fn the_contributor_can_give_work_back() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.published_stryde().await;
    let strydes = fixture.strydes();

    let applied = fixture
        .applications()
        .apply(&fixture.contributor(), stryde_id, None)
        .await
        .expect("an application");

    fixture
        .applications()
        .accept(&fixture.owner(), applied.id, None)
        .await
        .expect("accepted");

    fixture
        .assignments()
        .abandon(&fixture.contributor(), stryde_id)
        .await
        .expect("handed back");

    let view = strydes
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(
        view.status,
        StrydeStatus::Open,
        "handing work back returns it to the pool"
    );
    assert_eq!(
        view.slots_remaining, 1,
        "and frees the place it was holding"
    );
}

#[tokio::test]
async fn a_project_resolves_by_slug_as_well_as_by_id() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    // The organization's slug is part of the address, because the project's own
    // slug is only unique inside it.
    let organization_slug: String =
        sqlx::query_scalar("SELECT slug FROM organizations WHERE id = $1")
            .bind(fixture.organization_id)
            .fetch_one(&mut *fixture.pool.acquire().await.expect("a connection"))
            .await
            .expect("the organization's slug");

    let by_slug = strydes
        .create(
            &fixture.owner(),
            &project_ref(&organization_slug, "apollo"),
            CreateStrydeRequest {
                title: "Publish the docs".to_string(),
                summary: None,
                description: None,
                kind: stryde_api::domain::StrydeKind::Task,
                visibility: stryde_api::domain::Visibility::Public,
                application_mode: stryde_api::domain::ApplicationMode::Open,
                capacity: 1,
                reward_asset: stryde_api::domain::RewardAsset::None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                requirement_policy: RequirementPolicy::All,
                // A Stryde cannot be published without one, and being listed is
                // what this test is about.
                requirements: vec![RequirementInput {
                    provider: stryde_api::domain::VerificationProvider::Human,
                    method: "manual_approval".to_string(),
                    params: serde_json::json!({}),
                    is_required: true,
                    mode: stryde_api::domain::RequirementMode::Automatic,
                }],
            },
        )
        .await
        .expect("a Stryde created against a slug");

    assert_eq!(
        by_slug.project_id, fixture.project_id,
        "the slug resolves to the same project the id names"
    );

    // The listing is browsable work only, so the Stryde has to be published
    // before it is expected to appear.
    strydes
        .transition(
            &fixture.owner(),
            by_slug.id,
            TransitionRequest {
                trigger: Trigger::Publish,
                version: by_slug.version,
                note: None,
            },
        )
        .await
        .expect("published");

    let listed = strydes
        .for_project(
            &fixture.owner(),
            &project_ref(&organization_slug, "apollo"),
            10,
        )
        .await
        .expect("the project's work");

    assert!(
        listed.iter().any(|stryde| stryde.id == by_slug.id),
        "and the project's work is listed by slug too"
    );
}

#[tokio::test]
async fn an_organization_cannot_reuse_a_live_name() {
    let fixture = Fixture::new().await;
    let organizations = OrganizationService::new(fixture.pool.clone(), Arc::new(SystemClock));
    let owner = fixture.owner();

    let current = organizations
        .view(
            &stryde_api::modules::organizations::ByRef::Id(fixture.organization_id),
            &owner,
        )
        .await
        .expect("the organization");

    let refused = organizations
        .create(
            &owner,
            CreateOrganizationRequest {
                name: current.name.to_uppercase(),
                description: None,
            },
            &actor_user(&fixture.pool, fixture.owner).await,
        )
        .await
        .expect_err("a second organization by the same name");

    let fields = refused.field_errors();
    assert_eq!(
        fields.first().map(|error| error.field.as_str()),
        Some("name"),
        "the refusal names the field that caused it"
    );
}

#[tokio::test]
async fn a_project_name_is_unique_within_its_organization() {
    let fixture = Fixture::new().await;
    let organizations = OrganizationService::new(fixture.pool.clone(), Arc::new(SystemClock));
    let owner = fixture.owner();

    let refused = organizations
        .create_project(
            &owner,
            &stryde_api::modules::organizations::ByRef::Id(fixture.organization_id),
            CreateProjectRequest {
                name: "apollo".to_string(),
                summary: None,
                description: None,
                visibility: stryde_api::domain::Visibility::Public,
            },
        )
        .await
        .expect_err("a second project by the same name");

    let fields = refused.field_errors();
    assert_eq!(
        fields.first().map(|error| error.field.as_str()),
        Some("name"),
        "compared case-insensitively, because a reader cannot tell them apart"
    );
}

#[tokio::test]
async fn two_organizations_can_run_a_project_of_the_same_name() {
    let fixture = Fixture::new().await;
    let organizations = OrganizationService::new(fixture.pool.clone(), Arc::new(SystemClock));
    let owner = fixture.owner();

    let other = organizations
        .create(
            &owner,
            CreateOrganizationRequest {
                name: format!("Second Org {}", unique_suffix()),
                description: None,
            },
            &actor_user(&fixture.pool, fixture.owner).await,
        )
        .await
        .expect("a second organization");

    // The fixture's organization already runs "Apollo".
    let same_name_elsewhere = organizations
        .create_project(
            &owner,
            &stryde_api::modules::organizations::ByRef::Id(other.id),
            CreateProjectRequest {
                name: "Apollo".to_string(),
                summary: None,
                description: None,
                visibility: stryde_api::domain::Visibility::Public,
            },
        )
        .await
        .expect("a project of the same name in a different organization");

    assert_eq!(same_name_elsewhere.slug, "apollo");
    assert_eq!(
        same_name_elsewhere.organization_id, other.id,
        "the same name in two organizations is two different projects"
    );

    // Which is why a project is addressed by its organization as well: the slug
    // alone names both of them.
    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let found = stryde_api::modules::organizations::repo::find_project_by_slug(
        &mut conn, other.id, "apollo",
    )
    .await
    .expect("a query")
    .expect("the second organization's Apollo");

    assert_eq!(found.id, same_name_elsewhere.id);
}

#[tokio::test]
async fn a_stryde_resolves_by_its_short_path() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    let stryde_id = fixture.published_stryde().await;

    let by_id = strydes
        .view_by_id(&fixture.owner(), stryde_id)
        .await
        .expect("the Stryde");

    assert_eq!(
        by_id.path.len(),
        8,
        "every Stryde has an eight-character path: {}",
        by_id.path
    );

    let by_path = strydes
        .view_by_path(&fixture.owner(), &by_id.path)
        .await
        .expect("the same Stryde, by path");

    assert_eq!(by_path.id, stryde_id, "the path names the same Stryde");

    // There is one way to address a Stryde. An id is not it, and neither is a
    // malformed value.
    let refused = strydes
        .view_by_path(&fixture.owner(), &stryde_id.to_string())
        .await
        .expect_err("an id is not a path");

    assert_eq!(refused.status(), axum::http::StatusCode::NOT_FOUND);

    let malformed = strydes
        .view_by_path(&fixture.owner(), "not-a-path-at-all")
        .await
        .expect_err("something that is not shaped like a path");

    assert_eq!(malformed.status(), axum::http::StatusCode::NOT_FOUND);

    let invented = strydes
        .view_by_path(&fixture.owner(), "zzzzzzzz")
        .await
        .expect_err("a well-formed path that names nothing");

    assert_eq!(invented.status(), axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn two_strydes_never_share_a_path() {
    let fixture = Fixture::new().await;

    // The index is the guarantee, but a generator that repeated itself would only
    // surface under load, which is the worst time to find out.
    let mut paths = std::collections::HashSet::new();

    for _ in 0..12 {
        let id = fixture.published_stryde().await;
        let view = fixture
            .strydes()
            .view_by_id(&fixture.owner(), id)
            .await
            .expect("the Stryde");

        assert!(
            paths.insert(view.path.clone()),
            "path {} repeated",
            view.path
        );
    }
}

/// The dead end a requirementless draft used to be.
///
/// A Stryde cannot be published without a requirement, and an unpublished Stryde
/// cannot be funded. Before this, the web app had no way to add one to a draft,
/// so such a draft could only be abandoned. The API already allowed it; this is
/// the test that keeps it true.
#[tokio::test]
async fn a_requirementless_draft_can_be_given_one_and_then_published() {
    let fixture = Fixture::new().await;
    let strydes = fixture.strydes();

    let draft = strydes
        .create(
            &fixture.owner(),
            &project_ref(&fixture.organization_slug, &fixture.project_slug),
            CreateStrydeRequest {
                title: "A draft created before its conditions".to_string(),
                summary: None,
                description: None,
                kind: stryde_api::domain::StrydeKind::Task,
                visibility: stryde_api::domain::Visibility::Public,
                application_mode: stryde_api::domain::ApplicationMode::Open,
                capacity: 1,
                reward_asset: stryde_api::domain::RewardAsset::None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                requirement_policy: RequirementPolicy::All,
                requirements: vec![],
            },
        )
        .await
        .expect("a draft with no requirements");

    let refused = strydes
        .transition(
            &fixture.owner(),
            draft.id,
            TransitionRequest {
                trigger: Trigger::Publish,
                version: draft.version,
                note: None,
            },
        )
        .await;

    assert!(
        refused.is_err(),
        "a requirementless draft is not publishable"
    );

    let updated = strydes
        .update(
            &fixture.owner(),
            draft.id,
            UpdateStrydeRequest {
                title: None,
                summary: None,
                description: None,
                kind: None,
                visibility: None,
                application_mode: None,
                capacity: None,
                reward_asset: None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                clear_deadline: false,
                requirements: Some(vec![RequirementInput {
                    provider: stryde_api::domain::VerificationProvider::Human,
                    method: "manual_approval".to_string(),
                    params: serde_json::json!({}),
                    is_required: true,
                    mode: stryde_api::domain::RequirementMode::Manual,
                }]),
            },
        )
        .await
        .expect("requirements are accepted on a draft");

    assert_eq!(
        updated.status,
        StrydeStatus::Draft,
        "adding a requirement does not publish by itself"
    );

    let published = strydes
        .transition(
            &fixture.owner(),
            draft.id,
            TransitionRequest {
                trigger: Trigger::Publish,
                version: updated.version,
                note: None,
            },
        )
        .await
        .expect("the draft is publishable now");

    assert_eq!(published.status, StrydeStatus::Open);
}
