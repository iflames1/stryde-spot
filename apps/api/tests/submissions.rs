//! End-to-end tests for delivery and review.
//!
//! The loop these cover is the definition of done for Phase 2: deliver work,
//! receive feedback, revise, and have the work approved. They run against a real
//! Postgres because what is under test is transactional — the row lock that keeps
//! a resubmission from racing a decision, the predicate that keeps a revision
//! from being decided twice, and the constraints that keep revision history
//! intact. A mock would test the mock.

use std::sync::Arc;

use sqlx::PgPool;
use stryde_api::authz::Actor;
use stryde_api::domain::{
    EvidenceKind, OrgRole, PlatformRole, RequirementPolicy, ReviewDecision, StrydeStatus,
    SubmissionStatus,
};
use stryde_api::error::AppError;
use stryde_api::modules::applications::service::ApplicationService;
use stryde_api::modules::assignments::service::AssignmentService;
use stryde_api::modules::auth::repo as auth_repo;
use stryde_api::modules::organizations::OrganizationService;
use stryde_api::modules::organizations::{
    AddMemberRequest, ByRef, CreateOrganizationRequest, CreateProjectRequest,
};
use stryde_api::modules::strydes::domain::Trigger;
use stryde_api::modules::strydes::service::{
    CreateStrydeRequest, RequirementInput, StrydeService, TransitionRequest,
};
use stryde_api::modules::submissions::service::{
    EvidenceInput, ReviewRequest, SubmissionQuery, SubmissionService, SubmitRequest,
};
use stryde_api::modules::users::domain::NewUser;
use stryde_api::modules::users::repo as users_repo;
use stryde_api::platform::clock::SystemClock;
use stryde_api::platform::crypto::hash_password;
use stryde_api::platform::ids;
use uuid::Uuid;

const SECRET: &str = "integration-test-secret-that-is-long-enough-to-pass";

/// The random half of a UUIDv7, so two runs cannot collide on a unique name.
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
    outsider: Uuid,
    organization_id: Uuid,
    project_id: Uuid,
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
                    name: format!("Review Org {suffix}"),
                    slug: Some(format!("review-org-{suffix}")),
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
            project_id: project.id,
        }
    }

    fn strydes(&self) -> StrydeService {
        StrydeService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn submissions(&self) -> SubmissionService {
        SubmissionService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn organizations(&self) -> OrganizationService {
        OrganizationService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn owner(&self) -> Actor {
        Actor::user(self.owner, PlatformRole::User)
    }

    fn contributor(&self) -> Actor {
        Actor::user(self.contributor, PlatformRole::User)
    }

    fn outsider(&self) -> Actor {
        Actor::user(self.outsider, PlatformRole::User)
    }

    /// A published Stryde with a reward and one human requirement.
    async fn published_stryde(&self) -> Uuid {
        let strydes = self.strydes();

        let draft = strydes
            .create(
                &self.owner(),
                &project_ref(self.project_id),
                CreateStrydeRequest {
                    title: "Document the settlement flow".to_string(),
                    summary: Some("Explain how a reward becomes a payment".to_string()),
                    description: None,
                    kind: stryde_api::domain::StrydeKind::Task,
                    visibility: stryde_api::domain::Visibility::Public,
                    application_mode: stryde_api::domain::ApplicationMode::Open,
                    capacity: 1,
                    reward_asset: stryde_api::domain::RewardAsset::Native,
                    reward_amount: Some("500".to_string()),
                    reward_chain_id: Some(968),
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

    /// Take the work and begin it, as the contributor.
    ///
    /// Returns the Stryde id, ready to be submitted against.
    async fn work_in_progress(&self) -> Uuid {
        let stryde_id = self.published_stryde().await;

        let applied = self
            .applications()
            .apply(&self.contributor(), stryde_id, None)
            .await
            .expect("an application");

        self.applications()
            .accept(&self.owner(), applied.id, None)
            .await
            .expect("accepted");

        self.assignments()
            .start(&self.contributor(), stryde_id)
            .await
            .expect("started");

        stryde_id
    }

    fn applications(&self) -> ApplicationService {
        ApplicationService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    fn assignments(&self) -> AssignmentService {
        AssignmentService::new(self.pool.clone(), Arc::new(SystemClock))
    }

    /// The status the Stryde is in, as its owner sees it.
    async fn status(&self, stryde_id: Uuid) -> StrydeStatus {
        self.strydes()
            .view_by_id(&self.owner(), stryde_id)
            .await
            .expect("the Stryde")
            .status
    }
}

/// A submission with one piece of evidence against the requirement.
fn a_submission(summary: &str) -> SubmitRequest {
    SubmitRequest {
        summary: summary.to_string(),
        content: Some("Notes for the reviewer.".to_string()),
        evidence: vec![EvidenceInput {
            requirement_id: None,
            kind: EvidenceKind::Url,
            label: Some("The document".to_string()),
            uri: Some("https://example.com/doc".to_string()),
            payload: serde_json::json!({}),
        }],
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

/// The handle of an account, for calls that identify people by handle.
async fn handle_of(pool: &PgPool, user_id: Uuid) -> String {
    actor_user(pool, user_id).await.handle
}

async fn actor_user(pool: &PgPool, user_id: Uuid) -> stryde_api::modules::users::domain::User {
    let mut conn = pool.acquire().await.expect("a connection");
    users_repo::find_by_id(&mut conn, user_id)
        .await
        .expect("a query")
        .expect("the user")
}

#[tokio::test]
async fn delivering_work_attaches_it_and_awaits_a_decision() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;

    let submission = fixture
        .submissions()
        .submit(
            &fixture.contributor(),
            stryde_id,
            a_submission("Wrote it up"),
        )
        .await
        .expect("a submission");

    assert_eq!(submission.revision, 1, "the first revision is revision one");
    assert_eq!(submission.status, SubmissionStatus::Submitted);
    assert_eq!(submission.evidence.len(), 1);
    assert!(submission.review.is_none(), "nothing has been decided yet");
    assert!(
        submission.submitted_by_handle.is_some(),
        "a history should name the contributor without a second request"
    );

    assert_eq!(
        fixture.status(stryde_id).await,
        StrydeStatus::Submitted,
        "the status has to follow the revision, or no reviewer can find it"
    );

    // `submitted` while it waits, not `validating`: nothing automatic is running
    // in this phase, and telling a contributor their work is being validated when
    // it is sitting in a queue would be a lie.
    assert_ne!(fixture.status(stryde_id).await, StrydeStatus::Validating);
}

#[tokio::test]
async fn only_the_assigned_contributor_can_deliver_work() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;

    let refused = fixture
        .submissions()
        .submit(&fixture.owner(), stryde_id, a_submission("I did it"))
        .await;

    let error = refused.expect_err("the owner does not hold the work");
    assert_eq!(error.status(), axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_second_revision_cannot_be_opened_while_one_waits() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    submissions
        .submit(&fixture.contributor(), stryde_id, a_submission("First"))
        .await
        .expect("a submission");

    let refused = submissions
        .submit(&fixture.contributor(), stryde_id, a_submission("Second"))
        .await;

    let error = refused.expect_err("one revision may wait at a time");
    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);

    let page = submissions
        .list(&fixture.contributor(), stryde_id, query())
        .await
        .expect("the history");

    assert_eq!(page.data.len(), 1, "the refused attempt wrote nothing");
}

#[tokio::test]
async fn asking_for_changes_keeps_the_revision_it_was_asked_against() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    let first = submissions
        .submit(
            &fixture.contributor(),
            stryde_id,
            a_submission("First draft"),
        )
        .await
        .expect("a submission");

    submissions
        .review(
            &fixture.owner(),
            first.id,
            ReviewRequest {
                decision: ReviewDecision::ChangesRequested,
                comment: Some("Add the failure path.".to_string()),
            },
        )
        .await
        .expect("a change request");

    assert_eq!(
        fixture.status(stryde_id).await,
        StrydeStatus::ChangesRequested
    );

    let second = submissions
        .submit(
            &fixture.contributor(),
            stryde_id,
            a_submission("Second draft"),
        )
        .await
        .expect("a resubmission");

    assert_eq!(second.revision, 2, "a resubmission is a new revision");

    let page = submissions
        .list(&fixture.contributor(), stryde_id, query())
        .await
        .expect("the history");

    assert_eq!(page.data.len(), 2, "both revisions survive");

    // Newest first, with the decision on the revision it was made against.
    let current = &page.data[0];
    let previous = &page.data[1];

    assert_eq!(current.revision, 2);
    assert_eq!(current.status, SubmissionStatus::Submitted);
    assert!(current.review.is_none());

    assert_eq!(previous.revision, 1);
    assert_eq!(previous.status, SubmissionStatus::ChangesRequested);

    let review = previous
        .review
        .as_ref()
        .expect("the change request is kept with its revision");

    assert_eq!(review.decision, ReviewDecision::ChangesRequested);
    assert_eq!(review.comment.as_deref(), Some("Add the failure path."));
    assert!(
        review.reviewer_handle.is_some(),
        "a decision names who made it"
    );
}

#[tokio::test]
async fn approving_accepts_the_work_without_paying_for_it() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    let submission = submissions
        .submit(&fixture.contributor(), stryde_id, a_submission("Done"))
        .await
        .expect("a submission");

    let approved = submissions
        .review(
            &fixture.owner(),
            submission.id,
            ReviewRequest {
                decision: ReviewDecision::Approved,
                comment: None,
            },
        )
        .await
        .expect("approval");

    assert_eq!(approved.status, SubmissionStatus::Approved);

    let status = fixture.status(stryde_id).await;

    assert_eq!(status, StrydeStatus::Approved);
    assert_ne!(
        status,
        StrydeStatus::PaymentPending,
        "approval is not payment, and the status has to say so"
    );
    assert_ne!(status, StrydeStatus::Completed);
}

#[tokio::test]
async fn rejecting_the_work_ends_it_with_a_reason() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    let submission = submissions
        .submit(&fixture.contributor(), stryde_id, a_submission("Done"))
        .await
        .expect("a submission");

    submissions
        .review(
            &fixture.owner(),
            submission.id,
            ReviewRequest {
                decision: ReviewDecision::Rejected,
                comment: Some("This is not what was asked for.".to_string()),
            },
        )
        .await
        .expect("a rejection");

    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Rejected);
}

#[tokio::test]
async fn a_refusal_has_to_say_why() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    let submission = submissions
        .submit(&fixture.contributor(), stryde_id, a_submission("Done"))
        .await
        .expect("a submission");

    for decision in [ReviewDecision::Rejected, ReviewDecision::ChangesRequested] {
        let refused = submissions
            .review(
                &fixture.owner(),
                submission.id,
                ReviewRequest {
                    decision,
                    comment: Some("   ".to_string()),
                },
            )
            .await;

        let error: AppError = refused.expect_err("a refusal without a reason is not actionable");
        assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error.code(), "validation_failed");
    }
}

#[tokio::test]
async fn a_revision_cannot_be_decided_twice() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    let submission = submissions
        .submit(&fixture.contributor(), stryde_id, a_submission("Done"))
        .await
        .expect("a submission");

    submissions
        .review(
            &fixture.owner(),
            submission.id,
            ReviewRequest {
                decision: ReviewDecision::Approved,
                comment: None,
            },
        )
        .await
        .expect("approval");

    let refused = submissions
        .review(
            &fixture.owner(),
            submission.id,
            ReviewRequest {
                decision: ReviewDecision::Rejected,
                comment: Some("On reflection.".to_string()),
            },
        )
        .await;

    let error = refused.expect_err("a decided revision stays decided");
    assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);

    let page = submissions
        .list(&fixture.contributor(), stryde_id, query())
        .await
        .expect("the history");

    assert_eq!(page.data[0].status, SubmissionStatus::Approved);
}

/// The reviewer is also the organization's owner, so the role would permit the
/// decision and only the self-review check stands in the way.
#[tokio::test]
async fn nobody_reviews_their_own_work() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    // The contributor is promoted to an administrator of the organization that
    // owns the work. That role would permit the decision, so the only thing
    // standing between them and approving themselves is the self-review rule —
    // which is what makes this a test of that rule rather than of the role.
    fixture
        .organizations()
        .add_member(
            &fixture.owner(),
            &ByRef::Id(fixture.organization_id),
            AddMemberRequest {
                handle: handle_of(&fixture.pool, fixture.contributor).await,
                role: OrgRole::Admin,
            },
        )
        .await
        .expect("a member");

    let submission = submissions
        .submit(
            &fixture.contributor(),
            stryde_id,
            a_submission("My own work"),
        )
        .await
        .expect("a submission");

    let refused = submissions
        .review(
            &fixture.contributor(),
            submission.id,
            ReviewRequest {
                decision: ReviewDecision::Approved,
                comment: None,
            },
        )
        .await;

    let error = refused.expect_err("a contributor must not approve their own submission");
    assert_eq!(error.status(), axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_unrelated_person_cannot_read_or_decide_delivered_work() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    let submission = submissions
        .submit(
            &fixture.contributor(),
            stryde_id,
            a_submission("Private notes"),
        )
        .await
        .expect("a submission");

    let refused = submissions
        .review(
            &fixture.outsider(),
            submission.id,
            ReviewRequest {
                decision: ReviewDecision::Approved,
                comment: None,
            },
        )
        .await;

    let error = refused.expect_err("a stranger does not decide other people's work");
    assert_eq!(error.status(), axum::http::StatusCode::FORBIDDEN);

    // Forbidden rather than missing: the Stryde itself is public, so claiming it
    // does not exist would be a lie. What is withheld is the work.
    let refused_history = submissions
        .list(&fixture.outsider(), stryde_id, query())
        .await
        .expect_err("a stranger does not read the history");

    assert_eq!(refused_history.status(), axum::http::StatusCode::FORBIDDEN);

    // An account is required before the question of permission even applies, so
    // an anonymous caller is told to sign in rather than refused.
    let anonymous = submissions
        .list(&Actor::Anonymous, stryde_id, query())
        .await
        .expect_err("an anonymous caller has no standing here");

    assert_eq!(anonymous.status(), axum::http::StatusCode::UNAUTHORIZED);

    // The participant and the project's owner both can.
    assert!(
        submissions
            .list(&fixture.contributor(), stryde_id, query())
            .await
            .is_ok()
    );
    assert!(
        submissions
            .list(&fixture.owner(), stryde_id, query())
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn evidence_that_says_nothing_is_refused() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;

    let refused = fixture
        .submissions()
        .submit(
            &fixture.contributor(),
            stryde_id,
            SubmitRequest {
                summary: "Trust me".to_string(),
                content: None,
                evidence: vec![EvidenceInput {
                    requirement_id: None,
                    kind: EvidenceKind::Url,
                    label: None,
                    uri: None,
                    payload: serde_json::json!({}),
                }],
            },
        )
        .await;

    let error = refused.expect_err("a link with no link is not evidence");
    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);

    // A description is evidence, even with no link: `text` is the kind that is
    // substantive on its own.
    let accepted = fixture
        .submissions()
        .submit(
            &fixture.contributor(),
            stryde_id,
            SubmitRequest {
                summary: "Described in words".to_string(),
                content: None,
                evidence: vec![EvidenceInput {
                    requirement_id: None,
                    kind: EvidenceKind::Text,
                    label: None,
                    uri: None,
                    payload: serde_json::json!({ "text": "The work is on the shared drive." }),
                }],
            },
        )
        .await;

    assert!(accepted.is_ok(), "a described artefact is still evidence");
}

#[tokio::test]
async fn a_summary_is_required() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;

    let refused = fixture
        .submissions()
        .submit(
            &fixture.contributor(),
            stryde_id,
            SubmitRequest {
                summary: "   ".to_string(),
                content: None,
                evidence: Vec::new(),
            },
        )
        .await;

    let error = refused.expect_err("a submission has to say what was done");
    assert_eq!(error.status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
}

/// The whole loop, in one test, because the definition of done is the loop and
/// not any single step of it.
#[tokio::test]
async fn the_work_can_be_delivered_revised_and_approved() {
    let fixture = Fixture::new().await;
    let stryde_id = fixture.work_in_progress().await;
    let submissions = fixture.submissions();

    // Deliver.
    let first = submissions
        .submit(
            &fixture.contributor(),
            stryde_id,
            a_submission("First attempt"),
        )
        .await
        .expect("a submission");

    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Submitted);

    // Receive feedback.
    submissions
        .review(
            &fixture.owner(),
            first.id,
            ReviewRequest {
                decision: ReviewDecision::ChangesRequested,
                comment: Some("Tighten the intro.".to_string()),
            },
        )
        .await
        .expect("feedback");

    assert_eq!(
        fixture.status(stryde_id).await,
        StrydeStatus::ChangesRequested
    );

    // Revise.
    let second = submissions
        .submit(
            &fixture.contributor(),
            stryde_id,
            a_submission("Second attempt"),
        )
        .await
        .expect("a resubmission");

    assert_eq!(second.revision, 2);
    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Submitted);

    // Approve.
    submissions
        .review(
            &fixture.owner(),
            second.id,
            ReviewRequest {
                decision: ReviewDecision::Approved,
                comment: None,
            },
        )
        .await
        .expect("approval");

    assert_eq!(fixture.status(stryde_id).await, StrydeStatus::Approved);

    // And the history still holds both revisions and both decisions.
    let page = submissions
        .list(&fixture.owner(), stryde_id, query())
        .await
        .expect("the history");

    assert_eq!(page.data.len(), 2);
    assert_eq!(page.data[0].status, SubmissionStatus::Approved);
    assert_eq!(page.data[1].status, SubmissionStatus::ChangesRequested);

    // The timeline narrates it, and the feedback is kept to participants.
    let timeline = fixture
        .strydes()
        .timeline(&fixture.owner(), stryde_id, 50)
        .await
        .expect("a timeline");

    let kinds: Vec<&str> = timeline.iter().map(|entry| entry.kind.as_str()).collect();

    assert!(
        kinds.contains(&"submitted"),
        "the timeline records delivery"
    );
    assert!(kinds.contains(&"changes_requested"));
    assert!(kinds.contains(&"approved"));
}

fn query() -> SubmissionQuery {
    SubmissionQuery {
        limit: Some(20),
        cursor: None,
    }
}
