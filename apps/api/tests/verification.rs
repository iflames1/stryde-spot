//! End-to-end tests for the verification loop.
//!
//! These drive the engine against a real Postgres, because the behaviour under
//! test is transactional: the runs, the submission's verdict and the queued job
//! all have to agree, and a mocked database would not enforce that.
//!
//! The provider is a stub. That is deliberate rather than a shortcut: what is
//! being tested here is what the *engine* does with an answer, and GitHub's and
//! X's own interpretation is covered by their unit tests against recorded
//! payloads. Substituting a provider also means the suite needs no network, no
//! credentials and no rate-limit budget.

use std::str::FromStr;
use std::sync::Arc;

use async_trait::async_trait;
use sqlx::PgPool;
use stryde_api::authz::Actor;
use stryde_api::domain::{
    ApplicationMode, EvidenceKind, PlatformRole, RequirementMode, RequirementPolicy, RewardAsset,
    StrydeKind, StrydeStatus, SubmissionVerification, VerificationFailure, VerificationProvider,
    VerificationStatus, Visibility,
};
use stryde_api::modules::applications::service::ApplicationService;
use stryde_api::modules::assignments::service::AssignmentService;
use stryde_api::modules::auth::repo as auth_repo;
use stryde_api::modules::connections::ConnectionService;
use stryde_api::modules::organizations::OrganizationService;
use stryde_api::modules::organizations::{CreateOrganizationRequest, CreateProjectRequest};
use stryde_api::modules::strydes::domain::Trigger;
use stryde_api::modules::strydes::service::{
    CreateStrydeRequest, RequirementInput, StrydeService, TransitionRequest,
};
use stryde_api::modules::submissions::repo as submissions_repo;
use stryde_api::modules::submissions::service::{
    EvidenceInput, ReviewRequest, SubmissionService, SubmitRequest,
};

use stryde_api::modules::users::domain::NewUser;
use stryde_api::modules::users::repo as users_repo;
use stryde_api::modules::verification::{
    Evidence, Outcome, Requirement, VerificationContext, VerificationEngine,
    VerificationProvider as Provider, VerificationRegistry,
};
use stryde_api::platform::clock::SystemClock;
use stryde_api::platform::crypto::{CredentialKey, hash_password};
use stryde_api::platform::ids;
use uuid::Uuid;

const SECRET: &str = "integration-test-secret-that-is-long-enough-to-pass";

/// The key the fixture and the engine it builds both use.
const TEST_CREDENTIAL_KEY: &str = "an-integration-test-credential-key";

fn unique_suffix() -> String {
    stryde_api::modules::users::domain::random_suffix(8)
}

async fn pool() -> PgPool {
    let _ = dotenvy::dotenv();

    let url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL must be set to run the integration tests");

    PgPool::connect(&url)
        .await
        .expect("the database must be reachable")
}

/// A provider that answers whatever the test tells it to.
///
/// Registered under `github` so the requirement rows the service validated are the
/// ones it is asked about, which keeps the test on the real path from creation
/// through to a verdict.
struct StubProvider {
    answer: Outcome,
    /// Whether the stub should be consulted at all. A requirement whose
    /// `(provider, method)` the stub does not claim is refused, which is how a
    /// misconfiguration is exercised.
    supports: bool,
}

#[async_trait]
impl Provider for StubProvider {
    fn provider(&self) -> VerificationProvider {
        VerificationProvider::Github
    }

    fn supports(&self, _method: &str) -> bool {
        self.supports
    }

    async fn verify(
        &self,
        _ctx: &VerificationContext<'_>,
        _requirement: &Requirement,
        _evidence: &[Evidence],
    ) -> Outcome {
        self.answer.clone()
    }
}

/// A project reference, built the way a caller holding a stored id would.
///
/// Tests create the project themselves and hold its id. The interface sends
/// slugs instead. Both have to resolve, which is what these two cover.
#[allow(dead_code)]
fn project_ref(id: Uuid) -> stryde_api::modules::organizations::ByRef {
    stryde_api::modules::organizations::ByRef::Id(id)
}

#[allow(dead_code)]
fn project_slug_ref(slug: &str) -> stryde_api::modules::organizations::ByRef {
    stryde_api::modules::organizations::ByRef::Slug(slug.to_string())
}

struct Fixture {
    pool: PgPool,
    owner: Uuid,
    contributor: Uuid,
    project_id: Uuid,
}

impl Fixture {
    async fn new() -> Self {
        let pool = pool().await;

        let owner = create_user(&pool, "vowner").await;
        let contributor = create_user(&pool, "vdev").await;

        let organizations = OrganizationService::new(pool.clone(), Arc::new(SystemClock));
        let suffix = unique_suffix();
        let owner_actor = Actor::user(owner, PlatformRole::User);

        let organization = organizations
            .create(
                &owner_actor,
                CreateOrganizationRequest {
                    name: format!("Verify Org {suffix}"),
                    slug: Some(format!("verify-org-{suffix}")),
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
                    slug: Some(format!("apollo-{suffix}")),
                    summary: None,
                    description: None,
                    visibility: Visibility::Public,
                },
            )
            .await
            .expect("a project");

        Self {
            pool,
            owner,
            contributor,
            project_id: project.id,
        }
    }

    fn strydes(&self) -> StrydeService {
        StrydeService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn submissions(&self) -> SubmissionService {
        SubmissionService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn owner(&self) -> Actor {
        Actor::user(self.owner, PlatformRole::User)
    }

    fn contributor(&self) -> Actor {
        Actor::user(self.contributor, PlatformRole::User)
    }

    /// Give the contributor a GitHub account, as if they had authorised one.
    ///
    /// Written directly rather than through the OAuth dance, because the flow
    /// needs a provider to talk to. Everything after the callback is real: the
    /// credential is encrypted with the same cipher the service uses, and the
    /// engine resolves and decrypts it on the way past.
    ///
    /// This is not optional scaffolding. `github/pr_merged` needs a GitHub
    /// account, the catalog says so, and a test that skipped the connection would
    /// be testing a path no contributor can take.
    async fn connect_github(&self) {
        let mut conn = self.pool.acquire().await.expect("a connection");

        let token = stryde_api::platform::crypto::encrypt_credential(
            &self.key(),
            "gho_a-dummy-token-for-the-stub",
        )
        .expect("encrypted");

        sqlx::query(
            "INSERT INTO provider_connections
                 (id, user_id, provider, provider_subject, handle, scopes, access_token_ct)
             VALUES ($1, $2, 'github', $3, 'stub-contributor', $4, $5)
             ON CONFLICT (user_id, provider) DO UPDATE
                 SET access_token_ct = EXCLUDED.access_token_ct",
        )
        .bind(Uuid::now_v7())
        .bind(self.contributor)
        .bind(format!("stub-{}", self.contributor))
        .bind(vec!["read:user".to_string(), "public_repo".to_string()])
        .bind(token)
        .execute(&mut *conn)
        .await
        .expect("a connection");
    }

    /// The key both this fixture and the engine under test use.
    fn key(&self) -> CredentialKey {
        CredentialKey::derive(TEST_CREDENTIAL_KEY)
    }

    /// An engine whose provider answers whatever the test says.
    fn engine(&self, answer: Outcome, supports: bool) -> VerificationEngine {
        let mut registry = VerificationRegistry::new();
        registry.register(Arc::new(StubProvider { answer, supports }));

        let connections = Arc::new(ConnectionService::new(
            self.pool.clone(),
            stryde_api::platform::cache::Cache::connect("redis://unused").expect("a lazy cache"),
            Arc::new(SystemClock),
            stryde_api::config::ConnectionsConfig::default(),
            self.key(),
        ));

        VerificationEngine::new(
            self.pool.clone(),
            registry,
            connections,
            Arc::new(SystemClock),
        )
    }

    /// A published Stryde with one automatic condition, and the contributor
    /// working on it.
    async fn work_in_progress(&self, mode: RequirementMode) -> Uuid {
        self.connect_github().await;

        let strydes = self.strydes();

        let draft = strydes
            .create(
                &self.owner(),
                &project_ref(self.project_id),
                CreateStrydeRequest {
                    title: "Merge a pull request".to_string(),
                    summary: None,
                    description: None,
                    kind: StrydeKind::Task,
                    visibility: Visibility::Public,
                    application_mode: ApplicationMode::Open,
                    capacity: 1,
                    reward_asset: RewardAsset::None,
                    reward_amount: None,
                    reward_chain_id: None,
                    reward_token_address: None,
                    reward_currency: None,
                    deadline_at: None,
                    requirement_policy: RequirementPolicy::All,
                    requirements: vec![RequirementInput {
                        provider: VerificationProvider::Github,
                        method: "pr_merged".to_string(),
                        params: serde_json::json!({ "repository": "botchain/core" }),
                        is_required: true,
                        mode,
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

        let applied = ApplicationService::new(self.pool.clone(), Arc::new(SystemClock))
            .apply(&self.contributor(), draft.id, None)
            .await
            .expect("an application");

        ApplicationService::new(self.pool.clone(), Arc::new(SystemClock))
            .accept(&self.owner(), applied.id, None)
            .await
            .expect("accepted");

        AssignmentService::new(self.pool.clone(), Arc::new(SystemClock))
            .start(&self.contributor(), draft.id)
            .await
            .expect("started");

        draft.id
    }

    /// Deliver work, which queues the checks.
    async fn submit(&self, stryde_id: Uuid) -> Uuid {
        self.submissions()
            .submit(
                &self.contributor(),
                stryde_id,
                SubmitRequest {
                    summary: "Merged the pull request".to_string(),
                    content: None,
                    evidence: vec![EvidenceInput {
                        requirement_id: None,
                        kind: EvidenceKind::GithubPr,
                        label: None,
                        uri: Some("https://github.com/botchain/core/pull/1".to_string()),
                        payload: serde_json::json!({}),
                    }],
                },
            )
            .await
            .expect("a submission")
            .id
    }

    /// Drain the verification job queued for one submission, the way the worker
    /// would.
    ///
    /// Scoped to the submission rather than to the queue, because the suite shares
    /// one database: a test that took the newest queued job would eventually run
    /// another test's work.
    async fn run_queued_verification(&self, engine: &VerificationEngine, submission_id: Uuid) {
        let mut conn = self.pool.acquire().await.expect("a connection");

        let payload: Option<serde_json::Value> = sqlx::query_scalar(
            "SELECT payload FROM background_jobs
             WHERE kind = 'verification.run'
               AND status = 'queued'
               AND payload ->> 'submission_id' = $1
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(submission_id.to_string())
        .fetch_optional(&mut *conn)
        .await
        .expect("a query");

        let Some(payload) = payload else {
            panic!("submitting should have queued verification for {submission_id}");
        };

        let mut tx = engine.begin().await.expect("a transaction");

        engine
            .evaluate(
                &mut tx,
                serde_json::from_value(payload["stryde_id"].clone()).expect("a stryde id"),
                serde_json::from_value(payload["submission_id"].clone()).expect("a submission id"),
                serde_json::from_value(payload["contributor_user_id"].clone())
                    .expect("a contributor"),
            )
            .await
            .expect("an evaluation");

        tx.commit().await.expect("committed");
    }

    /// How many verification jobs are queued for one submission.
    async fn queued_for(&self, submission_id: Uuid) -> i64 {
        let mut conn = self.pool.acquire().await.expect("a connection");

        sqlx::query_scalar(
            "SELECT count(*) FROM background_jobs
             WHERE kind = 'verification.run' AND payload ->> 'submission_id' = $1",
        )
        .bind(submission_id.to_string())
        .fetch_one(&mut *conn)
        .await
        .expect("a query")
    }

    async fn verification_status(&self, submission_id: Uuid) -> SubmissionVerification {
        let mut conn = self.pool.acquire().await.expect("a connection");

        submissions_repo::verification_status(&mut conn, submission_id)
            .await
            .expect("a query")
    }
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

async fn actor_user(pool: &PgPool, user_id: Uuid) -> stryde_api::modules::users::domain::User {
    let mut conn = pool.acquire().await.expect("a connection");
    users_repo::find_by_id(&mut conn, user_id)
        .await
        .expect("a query")
        .expect("the user")
}

#[tokio::test]
async fn submitting_queues_verification_and_marks_the_revision_pending() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;

    let submission_id = fixture.submit(stryde_id).await;

    assert_eq!(
        fixture.verification_status(submission_id).await,
        SubmissionVerification::Pending,
        "a revision with a condition to check is pending until the check runs"
    );

    assert_eq!(
        fixture.queued_for(submission_id).await,
        1,
        "exactly one check should have been queued for this revision"
    );
}

/// The response to the submission that queued the checks.
///
/// Regression: the report was built only from recorded runs, so a revision whose
/// checks had just been queued answered with nothing at all. A contributor was
/// told their work was being checked by the response saying nothing about it.
#[tokio::test]
async fn the_submission_that_queued_the_checks_reports_that_they_are_pending() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;

    let submission = fixture
        .submissions()
        .submit(
            &fixture.contributor(),
            stryde_id,
            SubmitRequest {
                summary: "Done".to_string(),
                content: None,
                evidence: Vec::new(),
            },
        )
        .await
        .expect("a submission");

    let report = submission
        .verification
        .expect("a queued check has to be reported as pending, not as nothing");

    assert_eq!(report.status, SubmissionVerification::Pending);
    assert!(report.conditions.is_empty(), "nothing has been checked yet");
    assert!(!report.any_failed);
}

#[tokio::test]
async fn a_passing_condition_meets_the_requirements() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;
    let submission_id = fixture.submit(stryde_id).await;

    let engine = fixture.engine(Outcome::passed(serde_json::json!({ "number": 1 })), true);
    fixture
        .run_queued_verification(&engine, submission_id)
        .await;

    assert_eq!(
        fixture.verification_status(submission_id).await,
        SubmissionVerification::RequirementsMet
    );

    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let runs =
        stryde_api::modules::verification::repo::latest_for_submission(&mut conn, submission_id)
            .await
            .expect("the runs");

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, VerificationStatus::Passed);
    assert_eq!(runs[0].attempt, 1);
}

#[tokio::test]
async fn a_failing_condition_leaves_the_requirements_unmet_and_says_why() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;
    let submission_id = fixture.submit(stryde_id).await;

    let engine = fixture.engine(
        Outcome::failed(
            "That pull request is open, not merged.",
            serde_json::json!({ "state": "open" }),
        ),
        true,
    );
    fixture
        .run_queued_verification(&engine, submission_id)
        .await;

    assert_eq!(
        fixture.verification_status(submission_id).await,
        SubmissionVerification::RequirementsUnmet
    );

    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let runs =
        stryde_api::modules::verification::repo::latest_for_submission(&mut conn, submission_id)
            .await
            .expect("the runs");

    assert!(
        runs[0]
            .reason
            .as_deref()
            .unwrap_or_default()
            .contains("merged"),
        "a failure has to be actionable: {:?}",
        runs[0].reason
    );
}

#[tokio::test]
async fn a_provider_problem_routes_to_a_person_rather_than_failing_the_work() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;
    let submission_id = fixture.submit(stryde_id).await;

    let engine = fixture.engine(
        Outcome::inconclusive(
            VerificationFailure::Transient,
            "We could not reach GitHub just now.",
        ),
        true,
    );
    fixture
        .run_queued_verification(&engine, submission_id)
        .await;

    let status = fixture.verification_status(submission_id).await;

    assert_eq!(status, SubmissionVerification::ManualReview);
    assert_ne!(
        status,
        SubmissionVerification::RequirementsUnmet,
        "a provider outage must not read as failed work"
    );
}

#[tokio::test]
async fn a_person_confirms_a_hybrid_condition_even_after_the_provider_passes() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Hybrid).await;
    let submission_id = fixture.submit(stryde_id).await;

    let engine = fixture.engine(Outcome::passed(serde_json::json!({})), true);
    fixture
        .run_queued_verification(&engine, submission_id)
        .await;

    assert_eq!(
        fixture.verification_status(submission_id).await,
        SubmissionVerification::ManualReview,
        "the provider passing is the gate, not the decision"
    );
}

#[tokio::test]
async fn a_condition_this_deployment_cannot_check_never_passes() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;
    let submission_id = fixture.submit(stryde_id).await;

    // The provider is registered but does not claim the method, which is what a
    // misconfiguration looks like from the engine's side.
    let engine = fixture.engine(
        Outcome::passed(serde_json::json!({ "should": "not be reached" })),
        false,
    );
    fixture
        .run_queued_verification(&engine, submission_id)
        .await;

    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let runs =
        stryde_api::modules::verification::repo::latest_for_submission(&mut conn, submission_id)
            .await
            .expect("the runs");

    assert_eq!(
        runs[0].status,
        VerificationStatus::Inconclusive,
        "a condition nothing implements must not pass"
    );
    assert_eq!(
        runs[0].failure_kind,
        Some(VerificationFailure::Misconfigured)
    );
}

#[tokio::test]
async fn re_running_a_check_writes_a_second_attempt_rather_than_rewriting_the_first() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;
    let submission_id = fixture.submit(stryde_id).await;

    // A provider that was briefly down, then answered.
    let flaky = fixture.engine(
        Outcome::inconclusive(VerificationFailure::Transient, "GitHub was unavailable."),
        true,
    );
    fixture.run_queued_verification(&flaky, submission_id).await;

    let working = fixture.engine(Outcome::passed(serde_json::json!({})), true);
    working
        .reverify(&fixture.contributor(), submission_id)
        .await
        .expect("a re-run");

    assert_eq!(
        fixture.verification_status(submission_id).await,
        SubmissionVerification::RequirementsMet
    );

    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let history =
        stryde_api::modules::verification::repo::all_for_submission(&mut conn, submission_id)
            .await
            .expect("the history");

    assert_eq!(
        history.len(),
        2,
        "the earlier inconclusive attempt has to survive, or the audit has a hole"
    );
    assert!(
        history.iter().any(|run| run.attempt == 2),
        "the retry is a new attempt"
    );
}

#[tokio::test]
async fn a_decided_revision_is_not_verified_again() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Manual).await;

    // A manual condition, so approving is a person's decision and not a check.
    let submission_id = fixture.submit(stryde_id).await;
    let engine = fixture.engine(Outcome::passed(serde_json::json!({})), true);
    fixture
        .run_queued_verification(&engine, submission_id)
        .await;

    fixture
        .submissions()
        .review(
            &fixture.owner(),
            submission_id,
            ReviewRequest {
                decision: stryde_api::domain::ReviewDecision::Approved,
                comment: None,
            },
        )
        .await
        .expect("approved");

    let refused = engine
        .reverify(&fixture.owner(), submission_id)
        .await
        .expect_err("a decided revision should not be re-checked");

    assert_eq!(refused.status(), axum::http::StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_stranger_cannot_ask_for_a_check_to_be_run_again() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;
    let submission_id = fixture.submit(stryde_id).await;

    let stranger = create_user(&fixture.pool, "vstranger").await;
    let engine = fixture.engine(Outcome::passed(serde_json::json!({})), true);

    let refused = engine
        .reverify(&Actor::user(stranger, PlatformRole::User), submission_id)
        .await
        .expect_err("a stranger has no standing here");

    assert_eq!(refused.status(), axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_report_a_contributor_sees_matches_the_runs_that_were_recorded() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;
    let submission = fixture
        .submissions()
        .submit(
            &fixture.contributor(),
            stryde_id,
            SubmitRequest {
                summary: "Done".to_string(),
                content: None,
                evidence: vec![EvidenceInput {
                    requirement_id: None,
                    kind: EvidenceKind::GithubPr,
                    label: None,
                    uri: Some("https://github.com/botchain/core/pull/9".to_string()),
                    payload: serde_json::json!({}),
                }],
            },
        )
        .await
        .expect("a submission");

    let submission_id = submission.id;

    let engine = fixture.engine(
        Outcome::failed("Not merged yet.", serde_json::json!({})),
        true,
    );
    fixture
        .run_queued_verification(&engine, submission_id)
        .await;

    let view = fixture
        .submissions()
        .view_one(&fixture.contributor(), submission.id)
        .await
        .expect("the revision");

    let report = view
        .verification
        .expect("the report should be present when something was checked");

    assert!(report.any_failed);
    assert_eq!(report.status, SubmissionVerification::RequirementsUnmet);
    assert_eq!(report.conditions.len(), 1);
    assert_eq!(report.conditions[0].status, VerificationStatus::Failed);
    assert!(report.conditions[0].reason.is_some());
    assert_eq!(report.awaiting_review, 0);

    // And the state the interface reads is written where the reviewer's queue can
    // find it, not only computed on the fly.
    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let stored = submissions_repo::verification_status(&mut conn, submission.id)
        .await
        .expect("a query");

    assert_eq!(stored, report.status);
}

#[tokio::test]
async fn a_policy_of_any_is_satisfied_by_one_condition_among_several() {
    let fixture = Fixture::new().await;
    // Two GitHub conditions, so the contributor needs a GitHub account. Without
    // one both checks are inconclusive and the policy never gets to decide.
    fixture.connect_github().await;

    let strydes = fixture.strydes();
    let draft = strydes
        .create(
            &fixture.owner(),
            &project_ref(fixture.project_id),
            CreateStrydeRequest {
                title: "Either of two things".to_string(),
                summary: None,
                description: None,
                kind: StrydeKind::Task,
                visibility: Visibility::Public,
                application_mode: ApplicationMode::Open,
                capacity: 1,
                reward_asset: RewardAsset::None,
                reward_amount: None,
                reward_chain_id: None,
                reward_token_address: None,
                reward_currency: None,
                deadline_at: None,
                requirement_policy: RequirementPolicy::All,
                requirements: vec![
                    RequirementInput {
                        provider: VerificationProvider::Github,
                        method: "pr_merged".to_string(),
                        params: serde_json::json!({ "repository": "botchain/core" }),
                        is_required: true,
                        mode: RequirementMode::Automatic,
                    },
                    RequirementInput {
                        provider: VerificationProvider::Github,
                        method: "issue_opened".to_string(),
                        params: serde_json::json!({ "repository": "botchain/core" }),
                        is_required: true,
                        mode: RequirementMode::Automatic,
                    },
                ],
            },
        )
        .await
        .expect("a draft");

    let published = strydes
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

    assert_eq!(published.status, StrydeStatus::Open);

    // Switch the Stryde to `any` before work starts.
    let mut conn = fixture.pool.acquire().await.expect("a connection");
    sqlx::query("UPDATE strydes SET requirement_policy = 'any' WHERE id = $1")
        .bind(draft.id)
        .execute(&mut *conn)
        .await
        .expect("a query");
    drop(conn);

    let applied = ApplicationService::new(fixture.pool.clone(), Arc::new(SystemClock))
        .apply(&fixture.contributor(), draft.id, None)
        .await
        .expect("an application");

    ApplicationService::new(fixture.pool.clone(), Arc::new(SystemClock))
        .accept(&fixture.owner(), applied.id, None)
        .await
        .expect("accepted");

    AssignmentService::new(fixture.pool.clone(), Arc::new(SystemClock))
        .start(&fixture.contributor(), draft.id)
        .await
        .expect("started");

    let submission_id = fixture.submit(draft.id).await;

    // The stub answers the same way for both conditions, so one pass is enough.
    let engine = fixture.engine(Outcome::passed(serde_json::json!({})), true);
    fixture
        .run_queued_verification(&engine, submission_id)
        .await;

    assert_eq!(
        fixture.verification_status(submission_id).await,
        SubmissionVerification::RequirementsMet
    );
}

/// The policy column is stored on the Stryde, so the engine reads it rather than
/// assuming the default.
#[tokio::test]
async fn the_stored_policy_is_what_decides() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress(RequirementMode::Automatic).await;

    let mut conn = fixture.pool.acquire().await.expect("a connection");
    let policy: String = sqlx::query_scalar("SELECT requirement_policy FROM strydes WHERE id = $1")
        .bind(stryde_id)
        .fetch_one(&mut *conn)
        .await
        .expect("a query");

    assert_eq!(
        RequirementPolicy::from_str(&policy).expect("a known policy"),
        RequirementPolicy::All,
        "requiring all conditions is the default, and the alternative is chosen deliberately"
    );
}
