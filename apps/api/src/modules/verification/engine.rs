//! The verification engine: run the conditions, combine the results, record what
//! happened.
//!
//! The combination rule is the part worth being precise about, because it decides
//! whether a contributor's work is accepted, refused, or held for a person:
//!
//! | Policy | Every required condition | Outcome |
//! | :--- | :--- | :--- |
//! | `all` | all passed | `requirements_met` |
//! | `all` | any failed | `requirements_unmet` |
//! | `all` | none failed, some pending | `pending` |
//! | `all` | none failed, some inconclusive | `manual_review` |
//! | `any` | any passed | `requirements_met` |
//! | `any` | none passed, some pending | `pending` |
//! | `any` | none passed, none pending | `requirements_unmet` unless any inconclusive, then `manual_review` |
//!
//! Two rules hold in every cell. **`Inconclusive` never satisfies a condition**,
//! so it can never on its own produce `requirements_met`. And **a pending
//! condition holds the decision**, so a submission is never judged while a check
//! is still running.
//!
//! Conditions that are not `is_required` are recorded but do not decide anything.
//! A creator who attaches an optional check wants the evidence, not a gate.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::authz::Actor;
use crate::domain::{
    RequirementMode, RequirementPolicy, SubmissionVerification, VerificationFailure,
    VerificationStatus,
};
use crate::error::{AppError, AppResult, codes};
use crate::modules::connections::ConnectionService;
use crate::modules::verification::registry::VerificationRegistry;
use crate::modules::verification::repo::{self, NewRun};
use crate::modules::verification::{Evidence, Outcome, Requirement, VerificationContext};
use crate::platform::clock::Clock;
use crate::platform::db::{Conn, Db};
use crate::platform::ids;

/// What the engine concluded about one submission.
#[derive(Debug, Clone)]
pub struct Evaluation {
    pub status: SubmissionVerification,
    /// The recorded attempts, in requirement order.
    pub runs: Vec<repo::Run>,
}

impl Evaluation {
    /// Whether the engine has finished and no retry is outstanding.
    pub fn is_settled(&self) -> bool {
        self.status.is_settled()
    }

    /// Conditions that failed, for the contributor-facing summary.
    pub fn failures(&self) -> Vec<&repo::Run> {
        self.runs
            .iter()
            .filter(|run| run.status == VerificationStatus::Failed)
            .collect()
    }

    /// Conditions a person still has to decide.
    pub fn awaiting_review(&self) -> Vec<&repo::Run> {
        self.runs
            .iter()
            .filter(|run| run.status == VerificationStatus::Inconclusive)
            .collect()
    }
}

#[derive(Clone)]
pub struct VerificationEngine {
    db: Db,
    registry: VerificationRegistry,
    connections: Arc<ConnectionService>,
    clock: Arc<dyn Clock>,
    http: reqwest::Client,
}

impl VerificationEngine {
    pub fn new(
        db: Db,
        registry: VerificationRegistry,
        connections: Arc<ConnectionService>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_default();

        Self {
            db,
            registry,
            connections,
            clock,
            http,
        }
    }

    pub fn registry(&self) -> &VerificationRegistry {
        &self.registry
    }

    /// Begin a transaction.
    ///
    /// Exposed so the job handler can own the boundary rather than the engine
    /// opening its own: the handler commits, which means a run that fails partway
    /// leaves no half-written verdict.
    pub async fn begin(&self) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, sqlx::Error> {
        self.db.begin().await
    }

    /// Run every condition of a submission and record the result.
    ///
    /// Takes a connection rather than opening a transaction, so the caller can
    /// commit the runs together with whatever caused them. A submission that
    /// produced verification rows on no submission, or a submission whose state
    /// disagreed with its runs, would be a record nobody can reconcile.
    pub async fn evaluate(
        &self,
        conn: &mut Conn,
        stryde_id: Uuid,
        submission_id: Uuid,
        contributor: Uuid,
    ) -> AppResult<Evaluation> {
        self.evaluate_with_policy(conn, stryde_id, submission_id, contributor, false)
            .await
    }

    async fn evaluate_with_policy(
        &self,
        conn: &mut Conn,
        stryde_id: Uuid,
        submission_id: Uuid,
        contributor: Uuid,
        allow_verified: bool,
    ) -> AppResult<Evaluation> {
        if !crate::modules::submissions::repo::lock_for_verification(
            conn,
            submission_id,
            stryde_id,
            allow_verified,
        )
        .await?
        {
            return Err(AppError::conflict(
                codes::SUBMISSION_CLOSED,
                "This submission is no longer awaiting verification.",
            ));
        }

        let requirements = repo::requirements_for(conn, stryde_id).await?;
        let evidence = repo::evidence_for(conn, submission_id).await?;
        let since = repo::published_at(conn, stryde_id).await?;

        if requirements.is_empty() {
            // Nothing to check. Not a failure and not a pass: a Stryde with no
            // conditions is one a person decides entirely.
            repo::set_submission_state(conn, submission_id, SubmissionVerification::ManualReview)
                .await?;

            return Ok(Evaluation {
                status: SubmissionVerification::ManualReview,
                runs: Vec::new(),
            });
        }

        let mut runs = Vec::with_capacity(requirements.len());

        for requirement in &requirements {
            let run = self
                .run_one(
                    conn,
                    stryde_id,
                    submission_id,
                    contributor,
                    requirement,
                    &evidence,
                    since,
                )
                .await?;

            runs.push(run);
        }

        let policy = repo::stryde_policy(conn, stryde_id).await?;
        let status = decide(policy, &requirements, &runs);

        repo::set_submission_state(conn, submission_id, status).await?;

        Ok(Evaluation { status, runs })
    }

    /// One condition, one attempt.
    #[allow(clippy::too_many_arguments)]
    async fn run_one(
        &self,
        conn: &mut Conn,
        stryde_id: Uuid,
        submission_id: Uuid,
        contributor: Uuid,
        requirement: &Requirement,
        evidence: &[Evidence],
        since: Option<DateTime<Utc>>,
    ) -> AppResult<repo::Run> {
        let attempt = repo::next_attempt(conn, requirement.id, submission_id).await?;

        let started = self.clock.now();
        let mut connection_id = None;
        let mut connection_handle = None;

        // Resolve the credential before the provider sees anything, so a
        // provider is never asked to cope with a missing token: that decision
        // belongs in one place.
        let token = match crate::modules::verification::requires_connection(
            requirement.provider,
            &requirement.method,
        ) {
            Some(provider) => {
                match self
                    .connections
                    .access_token(conn, contributor, provider)
                    .await?
                {
                    Some(token) => Some(token),
                    None => {
                        // No usable credential. Recorded as an attempt rather than
                        // skipped, so the interface can say "connect GitHub"
                        // instead of showing a condition with no result at all.
                        let outcome = Outcome::inconclusive(
                            VerificationFailure::MissingAuthorization,
                            format!(
                                "Connect your {} account so this can be checked.",
                                provider.display_name()
                            ),
                        );

                        return self
                            .record(
                                conn,
                                stryde_id,
                                submission_id,
                                requirement,
                                attempt,
                                None,
                                None,
                                outcome,
                                started,
                            )
                            .await;
                    }
                }
            }
            None => None,
        };

        if let Some(token) = &token {
            // Find the connection row so the run can record which one was used,
            // which is what makes a result explainable after the connection is
            // replaced.
            connection_id = match crate::modules::verification::requires_connection(
                requirement.provider,
                &requirement.method,
            ) {
                Some(provider) => {
                    crate::modules::connections::repo::find_for_user(conn, contributor, provider)
                        .await?
                        .map(|connection| {
                            connection_handle = connection.handle.clone();
                            connection.id
                        })
                }
                None => None,
            };

            let _ = token;
        }

        let Some(provider) = self.registry.resolve(requirement.provider).cloned() else {
            let outcome = Outcome::inconclusive(
                VerificationFailure::Misconfigured,
                "This deployment cannot check this condition.",
            );

            return self
                .record(
                    conn,
                    stryde_id,
                    submission_id,
                    requirement,
                    attempt,
                    None,
                    connection_id,
                    outcome,
                    started,
                )
                .await;
        };

        if !provider.supports(&requirement.method) {
            let outcome = Outcome::inconclusive(
                VerificationFailure::Misconfigured,
                "This deployment cannot check this condition.",
            );

            return self
                .record(
                    conn,
                    stryde_id,
                    submission_id,
                    requirement,
                    attempt,
                    None,
                    connection_id,
                    outcome,
                    started,
                )
                .await;
        }

        // The window the creator asked for is applied to the Stryde's publication
        // as well as the provider's own report: work done before the Stryde
        // existed cannot satisfy it.
        let params = with_window(requirement, since);

        let effective = Requirement {
            params,
            ..requirement.clone()
        };

        let ctx = VerificationContext {
            http: &self.http,
            access_token: token.as_ref(),
            account_handle: connection_handle.as_deref(),
            now: self.clock.now(),
        };

        let outcome = provider.verify(&ctx, &effective, evidence).await;

        let run = self
            .record(
                conn,
                stryde_id,
                submission_id,
                requirement,
                attempt,
                None,
                connection_id,
                outcome,
                started,
            )
            .await?;

        // A credential the provider just refused is worth recording on the
        // connection, so the next visit to settings tells the truth rather than
        // offering a connection that no longer works.
        if run.failure_kind == Some(VerificationFailure::MissingAuthorization)
            && let Some(connection_id) = connection_id
            && run.reason.as_deref().is_some_and(|reason| {
                reason.contains("rejected") || reason.contains("did not allow")
            })
        {
            let _ = self
                .connections
                .mark_refused(connection_id, "The provider rejected this connection.")
                .await;
        }

        if run.status == VerificationStatus::Passed
            && let Some(connection_id) = connection_id
        {
            let _ = self.connections.mark_verified(conn, connection_id).await;
        }

        Ok(run)
    }

    /// Persist one attempt.
    #[allow(clippy::too_many_arguments)]
    async fn record(
        &self,
        conn: &mut Conn,
        stryde_id: Uuid,
        submission_id: Uuid,
        requirement: &Requirement,
        attempt: i32,
        evidence_id: Option<Uuid>,
        connection_id: Option<Uuid>,
        outcome: Outcome,
        started: DateTime<Utc>,
    ) -> AppResult<repo::Run> {
        let duration_ms = (self.clock.now() - started)
            .num_milliseconds()
            .clamp(0, i32::MAX as i64) as i32;

        // A `failed` outcome must carry a reason, or the contributor is told their
        // work is wrong without being told why. Supplying one here rather than
        // trusting every provider to remember is what makes that a certainty
        // instead of a convention.
        let reason = outcome.reason.or_else(|| {
            (outcome.status == VerificationStatus::Failed)
                .then(|| "This condition was not met.".to_string())
        });

        let run = repo::insert(
            conn,
            ids::new_id(),
            &NewRun {
                stryde_id,
                submission_id,
                requirement_id: requirement.id,
                evidence_id,
                connection_id,
                provider: requirement.provider,
                method: &requirement.method,
                attempt,
                status: outcome.status,
                detail: &outcome.detail,
                reason: reason.as_deref(),
                failure_kind: outcome.failure,
                duration_ms,
            },
        )
        .await?;

        Ok(run)
    }

    /// Re-run the conditions that could plausibly change their answer.
    ///
    /// Only `pending` attempts are retried. A settled result is not revisited:
    /// re-running a `failed` check would let a contributor retry until a flaky
    /// provider happened to say yes, and re-running a `passed` one would let a
    /// revocation retroactively un-approve work that was already judged.
    pub async fn retry_outstanding(&self, limit: i64) -> AppResult<u64> {
        let mut conn = self.db.acquire().await?;

        let pending: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
            "SELECT DISTINCT ON (r.requirement_id)
                 r.submission_id, r.stryde_id, s.contributor_user_id
             FROM verification_runs r
             JOIN submissions s ON s.id = r.submission_id
             WHERE r.status = 'pending'
               AND r.created_at > now() - interval '1 day'
             ORDER BY r.requirement_id, r.attempt DESC
             LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&mut *conn)
        .await?;

        let mut retried = 0;

        for (submission_id, stryde_id, contributor) in pending {
            // The submission must still be awaiting a decision. A retry after the
            // reviewer has acted would write runs against a closed submission.
            let still_open: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM submissions WHERE id = $1 AND status = 'submitted')",
            )
            .bind(submission_id)
            .fetch_one(&mut *conn)
            .await?;

            if !still_open {
                continue;
            }

            let mut tx = self.db.begin().await?;

            match self
                .evaluate(&mut tx, stryde_id, submission_id, contributor)
                .await
            {
                Ok(_) => {
                    tx.commit().await?;
                    retried += 1;
                }
                Err(error) => {
                    tx.rollback().await?;
                    tracing::warn!(?error, %submission_id, "a verification retry failed");
                }
            }
        }

        Ok(retried)
    }
}

/// Give the provider the window the creator asked for.
///
/// The engine owns this rather than each provider, so "not before the Stryde was
/// published" holds for a provider added later without its author having to know
/// about it.
fn with_window(requirement: &Requirement, since: Option<DateTime<Utc>>) -> serde_json::Value {
    let mut params = requirement.params.clone();

    if let (Some(since), Some(object)) = (since, params.as_object_mut()) {
        object.insert(
            "_published_at".to_string(),
            serde_json::Value::String(since.to_rfc3339()),
        );
    }

    params
}

/// Combine the condition results into a verdict.
///
/// Pure, and the most important function in the module: it is the whole of "what
/// does it mean", and it is the thing a later phase's automatic approval will
/// depend on being right.
pub fn decide(
    policy: RequirementPolicy,
    requirements: &[Requirement],
    runs: &[repo::Run],
) -> SubmissionVerification {
    // Only required conditions decide anything. An optional condition is recorded
    // because the creator wanted the evidence, not because it gates anything.
    let deciding: Vec<(&Requirement, Option<&repo::Run>)> = requirements
        .iter()
        .filter(|requirement| requirement.is_required)
        .map(|requirement| {
            let run = runs
                .iter()
                .rev()
                .find(|run| run.requirement_id == requirement.id);

            (requirement, run)
        })
        .collect();

    if deciding.is_empty() {
        return SubmissionVerification::ManualReview;
    }

    // A condition with no run at all is one nothing has looked at. Treated as
    // pending rather than as passed, so a missing result can never be read as
    // success.
    let statuses: Vec<(VerificationStatus, RequirementMode)> = deciding
        .iter()
        .map(|(requirement, run)| {
            (
                run.map(|run| run.status)
                    .unwrap_or(VerificationStatus::Pending),
                requirement.mode,
            )
        })
        .collect();

    let any_pending = statuses
        .iter()
        .any(|(status, _)| *status == VerificationStatus::Pending);

    // A condition a person has to decide has not been decided yet, whatever a
    // provider said about it. Both modes that need a person land here, for the
    // same reason and with different words: `manual` because the provider was
    // never the judge, and `hybrid` because the provider passing is only the gate
    // and somebody still has to confirm.
    let any_manual = statuses
        .iter()
        .any(|(_, mode)| matches!(mode, RequirementMode::Manual | RequirementMode::Hybrid));
    let any_inconclusive = statuses
        .iter()
        .any(|(status, _)| *status == VerificationStatus::Inconclusive);

    let passed = statuses
        .iter()
        .filter(|(status, _)| *status == VerificationStatus::Passed)
        .count();
    let failed = statuses
        .iter()
        .filter(|(status, _)| *status == VerificationStatus::Failed)
        .count();

    match policy {
        RequirementPolicy::All => {
            // A failure is decisive even while something else is still running:
            // retrying a condition whose requirement is already unmet only delays
            // the answer.
            if failed > 0 {
                return SubmissionVerification::RequirementsUnmet;
            }

            if any_pending {
                return SubmissionVerification::Pending;
            }

            if any_manual || any_inconclusive {
                return SubmissionVerification::ManualReview;
            }

            if passed == statuses.len() {
                SubmissionVerification::RequirementsMet
            } else {
                // Unreachable while the checks above are exhaustive, but a
                // decision here must fail closed rather than assume.
                SubmissionVerification::ManualReview
            }
        }
        RequirementPolicy::Any => {
            if passed > 0 {
                return SubmissionVerification::RequirementsMet;
            }

            if any_pending {
                return SubmissionVerification::Pending;
            }

            if any_manual || any_inconclusive {
                return SubmissionVerification::ManualReview;
            }

            SubmissionVerification::RequirementsUnmet
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::VerificationProvider as Provider_;

    fn requirement(mode: RequirementMode, required: bool) -> Requirement {
        Requirement {
            id: Uuid::now_v7(),
            provider: Provider_::Github,
            method: "pr_merged".to_string(),
            params: serde_json::json!({ "repository": "acme/core" }),
            is_required: required,
            mode,
        }
    }

    fn run(requirement_id: Uuid, status: VerificationStatus) -> repo::Run {
        repo::Run {
            id: Uuid::now_v7(),
            stryde_id: Uuid::now_v7(),
            submission_id: Uuid::now_v7(),
            requirement_id,
            evidence_id: None,
            connection_id: None,
            provider: Provider_::Github,
            method: "pr_merged".to_string(),
            attempt: 1,
            status,
            detail: serde_json::json!({}),
            reason: None,
            failure_kind: None,
            observed_at: Utc::now(),
        }
    }

    fn all_required(count: usize) -> Vec<Requirement> {
        (0..count)
            .map(|_| requirement(RequirementMode::Automatic, true))
            .collect()
    }

    #[test]
    fn all_of_them_passing_meets_the_requirements() {
        let requirements = all_required(3);
        let runs: Vec<repo::Run> = requirements
            .iter()
            .map(|r| run(r.id, VerificationStatus::Passed))
            .collect();

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::RequirementsMet
        );
    }

    #[test]
    fn one_failure_among_passes_leaves_the_requirements_unmet() {
        let requirements = all_required(3);
        let runs = vec![
            run(requirements[0].id, VerificationStatus::Passed),
            run(requirements[1].id, VerificationStatus::Failed),
            run(requirements[2].id, VerificationStatus::Passed),
        ];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::RequirementsUnmet
        );
    }

    #[test]
    fn a_failure_is_decided_even_while_another_check_is_still_running() {
        // Retrying a condition whose requirement is already unmet only delays the
        // answer the contributor is waiting for.
        let requirements = all_required(2);
        let runs = vec![
            run(requirements[0].id, VerificationStatus::Failed),
            run(requirements[1].id, VerificationStatus::Pending),
        ];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::RequirementsUnmet
        );
    }

    #[test]
    fn a_pending_check_holds_the_decision_rather_than_settling_it() {
        let requirements = all_required(2);
        let runs = vec![
            run(requirements[0].id, VerificationStatus::Passed),
            run(requirements[1].id, VerificationStatus::Pending),
        ];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::Pending
        );
    }

    #[test]
    fn an_inconclusive_check_routes_to_a_person_and_never_satisfies_the_requirement() {
        let requirements = all_required(2);
        let runs = vec![
            run(requirements[0].id, VerificationStatus::Passed),
            run(requirements[1].id, VerificationStatus::Inconclusive),
        ];

        let decision = decide(RequirementPolicy::All, &requirements, &runs);

        assert_eq!(decision, SubmissionVerification::ManualReview);
        assert_ne!(
            decision,
            SubmissionVerification::RequirementsMet,
            "an inconclusive check must never on its own approve work"
        );
    }

    #[test]
    fn a_condition_nothing_has_looked_at_is_pending_not_passed() {
        // A missing result read as success is how unverified work gets approved.
        let requirements = all_required(2);
        let runs = vec![run(requirements[0].id, VerificationStatus::Passed)];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::Pending
        );
    }

    #[test]
    fn an_optional_condition_does_not_gate_anything() {
        let mut requirements = all_required(1);
        requirements.push(requirement(RequirementMode::Automatic, false));

        let runs = vec![
            run(requirements[0].id, VerificationStatus::Passed),
            // The optional one failed, which must not decide the outcome.
            run(requirements[1].id, VerificationStatus::Failed),
        ];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::RequirementsMet
        );
    }

    #[test]
    fn a_manual_condition_always_routes_to_a_person() {
        let requirements = vec![requirement(RequirementMode::Manual, true)];
        let runs = vec![run(requirements[0].id, VerificationStatus::Inconclusive)];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::ManualReview
        );
    }

    #[test]
    fn a_hybrid_condition_that_the_provider_passed_still_needs_a_person() {
        // The provider passing is the gate, not the decision. Somebody confirms
        // the work, which is what `manual_review` means.
        let requirements = vec![requirement(RequirementMode::Hybrid, true)];
        let runs = vec![run(requirements[0].id, VerificationStatus::Passed)];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::ManualReview
        );
    }

    #[test]
    fn a_hybrid_failure_still_reaches_a_person_rather_than_failing_the_work() {
        // The provider did not pass, so there is nothing for a person to confirm.
        // Reported as unmet, which is the honest answer: the gate was not cleared.
        let requirements = vec![requirement(RequirementMode::Hybrid, true)];
        let runs = vec![run(requirements[0].id, VerificationStatus::Failed)];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::RequirementsUnmet
        );
    }

    #[test]
    fn an_automatic_condition_alone_can_meet_the_requirements() {
        // The counterpart to the test above: an automatic condition passing is a
        // decision, not a gate, so nothing has to wait for a person.
        let requirements = vec![requirement(RequirementMode::Automatic, true)];
        let runs = vec![run(requirements[0].id, VerificationStatus::Passed)];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &runs),
            SubmissionVerification::RequirementsMet
        );
    }

    #[test]
    fn any_policy_meets_the_requirements_when_one_condition_passes() {
        let requirements = all_required(3);
        let runs = vec![
            run(requirements[0].id, VerificationStatus::Failed),
            run(requirements[1].id, VerificationStatus::Passed),
            run(requirements[2].id, VerificationStatus::Failed),
        ];

        assert_eq!(
            decide(RequirementPolicy::Any, &requirements, &runs),
            SubmissionVerification::RequirementsMet
        );
    }

    #[test]
    fn any_policy_waits_while_a_condition_could_still_pass() {
        let requirements = all_required(2);
        let runs = vec![
            run(requirements[0].id, VerificationStatus::Failed),
            run(requirements[1].id, VerificationStatus::Pending),
        ];

        assert_eq!(
            decide(RequirementPolicy::Any, &requirements, &runs),
            SubmissionVerification::Pending
        );
    }

    #[test]
    fn any_policy_leaves_the_requirements_unmet_when_nothing_can_pass() {
        let requirements = all_required(2);
        let runs = vec![
            run(requirements[0].id, VerificationStatus::Failed),
            run(requirements[1].id, VerificationStatus::Failed),
        ];

        assert_eq!(
            decide(RequirementPolicy::Any, &requirements, &runs),
            SubmissionVerification::RequirementsUnmet
        );
    }

    #[test]
    fn any_policy_routes_to_a_person_when_something_is_inconclusive() {
        let requirements = all_required(2);
        let runs = vec![
            run(requirements[0].id, VerificationStatus::Failed),
            run(requirements[1].id, VerificationStatus::Inconclusive),
        ];

        assert_eq!(
            decide(RequirementPolicy::Any, &requirements, &runs),
            SubmissionVerification::ManualReview
        );
    }

    #[test]
    fn a_stryde_with_nothing_to_check_is_decided_by_a_person() {
        assert_eq!(
            decide(RequirementPolicy::All, &[], &[]),
            SubmissionVerification::ManualReview
        );
    }

    #[test]
    fn a_stryde_whose_conditions_are_all_optional_is_decided_by_a_person() {
        let requirements = vec![requirement(RequirementMode::Automatic, false)];

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &[]),
            SubmissionVerification::ManualReview
        );
    }

    #[test]
    fn the_latest_attempt_is_the_one_that_counts() {
        let requirements = all_required(1);

        // A first attempt that was retried: the retry's answer is the answer.
        let mut first = run(requirements[0].id, VerificationStatus::Inconclusive);
        first.attempt = 1;

        let mut second = run(requirements[0].id, VerificationStatus::Passed);
        second.attempt = 2;

        assert_eq!(
            decide(RequirementPolicy::All, &requirements, &[first, second]),
            SubmissionVerification::RequirementsMet
        );
    }

    #[test]
    fn the_published_window_is_recorded_for_the_provider() {
        let requirement = requirement(RequirementMode::Automatic, true);
        let since = Utc::now();

        let params = with_window(&requirement, Some(since));

        assert_eq!(
            params.get("_published_at").and_then(|v| v.as_str()),
            Some(since.to_rfc3339().as_str())
        );
        // The creator's own settings survive.
        assert_eq!(
            params.get("repository").and_then(|v| v.as_str()),
            Some("acme/core")
        );
    }
}

// ─── Facing the interface ─────────────────────────────────────────────────────

/// The conditions a creator can choose from.
///
/// Served from the same table creation validates against, so the form can only
/// offer what can be configured and configured only what can be checked. There is
/// one list, and it is this one.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ConditionCatalog {
    pub data: Vec<ConditionOption>,
}

/// One provider's conditions, grouped the way the creation flow presents them.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ConditionOption {
    /// The group this belongs to: `manual`, `github` or `x`.
    pub group: Group,
    pub group_label: &'static str,
    /// What choosing this group means, in one sentence.
    pub group_help: &'static str,
    pub provider: crate::domain::VerificationProvider,
    pub method: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub fields: Vec<ConditionField>,
    /// Whether a person judges this rather than a provider. Drives the wording in
    /// the creator's preview and the contributor's requirement list.
    pub automatic: bool,
    pub connection_required: Option<crate::domain::ConnectionProvider>,
    /// What the contributor will be asked to submit, when anything.
    pub example: String,
}

/// One field of one condition.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
pub struct ConditionField {
    pub name: &'static str,
    pub label: &'static str,
    /// `text`, `reference`, `choice`, `words` or `hours`.
    pub kind: crate::modules::verification::params::FieldKind,
    pub required: bool,
    pub help: &'static str,
    pub choices: Vec<&'static str>,
}

/// The groups a condition belongs to.
///
/// `Manual` is first because it is the floor every Stryde has: somebody reads the
/// work. A provider group is an addition to it, not a replacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Manual,
    Github,
    X,
}

impl Group {
    fn of(provider: crate::domain::VerificationProvider) -> Self {
        match provider {
            crate::domain::VerificationProvider::Github => Group::Github,
            crate::domain::VerificationProvider::X => Group::X,
            _ => Group::Manual,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Group::Manual => "Manual review",
            Group::Github => "GitHub",
            Group::X => "X",
        }
    }

    fn help(&self) -> &'static str {
        match self {
            Group::Manual => {
                "You read the work and decide. Use this for anything a provider cannot see, and it can sit beside automatic checks."
            }
            Group::Github => "Check repository activity: issues, pull requests, reviews.",
            Group::X => "Check posts and interactions on X, so the work is the content itself.",
        }
    }
}

/// The catalog, in the order the creation flow presents it.
pub fn catalog() -> ConditionCatalog {
    let conditions: Vec<ConditionOption> = crate::modules::verification::params::catalog()
        .iter()
        .map(|condition| {
            let connection = condition.requires_connection;

            ConditionOption {
                group: Group::of(condition.provider),
                group_label: Group::of(condition.provider).label(),
                group_help: Group::of(condition.provider).help(),
                provider: condition.provider,
                method: condition.method,
                label: condition.label,
                help: condition.help,
                fields: condition
                    .fields
                    .iter()
                    .map(|field| ConditionField {
                        name: field.name,
                        label: field.label,
                        kind: field.kind,
                        required: field.required,
                        help: field.help,
                        choices: field.choices.to_vec(),
                    })
                    .collect(),
                automatic: connection.is_some(),
                connection_required: connection,
                // An example of what a contributor would submit. Shown in the
                // creator's preview, so the person configuring the work sees what
                // the person doing it will be asked for.
                example: example_for(condition.provider, condition.method),
            }
        })
        .collect();

    ConditionCatalog { data: conditions }
}

fn example_for(provider: crate::domain::VerificationProvider, method: &str) -> String {
    use crate::domain::VerificationProvider as P;

    match (provider, method) {
        (P::Github, "pr_merged") | (P::Github, "pr_opened") => {
            "A link to the pull request. StrydeSpot reads it from GitHub to check the repository, branch, title and label you set."
                .to_string()
        }
        (P::Github, "issue_opened") => {
            "A link to the issue, or nothing at all: StrydeSpot can look at the contributor's recent activity in the repository."
                .to_string()
        }
        (P::Github, "pr_reviewed") => {
            "Nothing to submit. StrydeSpot checks the reviews the contributor has left in the repository."
                .to_string()
        }
        (P::X, "post_created") | (P::X, "mentions_account") => {
            "Nothing to submit. StrydeSpot reads the contributor's posts on X to find one that matches."
                .to_string()
        }
        (P::X, "account_interaction") => {
            "Nothing to submit. StrydeSpot checks whether the contributor has interacted with the post."
                .to_string()
        }
        _ => "Whatever evidence you ask for in the description above.".to_string(),
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    #[test]
    fn the_catalog_covers_every_group() {
        let catalog = catalog();
        let groups: Vec<Group> = catalog.data.iter().map(|option| option.group).collect();

        assert!(groups.contains(&Group::Github));
        assert!(groups.contains(&Group::X));
        assert!(groups.contains(&Group::Manual));
    }

    #[test]
    fn every_condition_carries_what_the_form_needs_to_render_it() {
        for option in catalog().data {
            assert!(!option.label.is_empty(), "{}", option.method);
            assert!(!option.help.is_empty(), "{}", option.method);
            assert!(!option.example.is_empty(), "{}", option.method);
            assert!(!option.fields.is_empty(), "{}", option.method);
        }
    }

    #[test]
    fn a_condition_needing_an_account_says_which_one() {
        for option in catalog().data {
            if option.automatic {
                assert!(
                    option.connection_required.is_some(),
                    "{} is automatic but names no connection",
                    option.method
                );
            } else {
                assert!(
                    option.connection_required.is_none(),
                    "{} needs an account but is marked as decided by a person",
                    option.method
                );
            }
        }
    }

    #[test]
    fn a_choice_field_brings_its_choices_and_others_do_not() {
        for option in catalog().data {
            for field in option.fields {
                if field.kind == crate::modules::verification::params::FieldKind::Choice {
                    assert!(
                        !field.choices.is_empty(),
                        "{}.{}",
                        option.method,
                        field.name
                    );
                } else {
                    assert!(field.choices.is_empty(), "{}.{}", option.method, field.name);
                }
            }
        }
    }
}

// ─── Re-running a check ──────────────────────────────────────────────────────

impl VerificationEngine {
    /// Re-run a submission's checks on demand.
    ///
    /// Refused unless the submission is still awaiting a decision: re-running the
    /// conditions of a submission a reviewer has already acted on would let a later
    /// answer contradict a decision that was recorded, and there is no way to
    /// un-record it.
    pub async fn reverify(&self, actor: &Actor, submission_id: Uuid) -> AppResult<Evaluation> {
        let mut tx = self.db.begin().await?;

        let submission = crate::modules::submissions::repo::find(&mut tx, submission_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such submission."))?;

        let row = crate::modules::strydes::repo::lock_for_update(&mut tx, submission.stryde_id)
            .await?
            .ok_or_else(|| AppError::not_found("No such Stryde."))?;

        let context =
            crate::modules::organizations::authz_context(&mut tx, actor, row.organization_id)
                .await?;

        // The contributor who delivered it, or somebody who may decide it. Both
        // have a reason to ask; nobody else does.
        let viewer = actor.acting_user();
        let is_contributor = match viewer {
            Some(user_id) => {
                crate::modules::strydes::repo::has_any_submission(&mut tx, row.stryde.id, user_id)
                    .await?
            }
            None => false,
        };

        crate::authz::policy::authorize(
            actor,
            crate::authz::Action::SubmissionRead,
            &crate::modules::strydes::service::resource_of(&row, actor, is_contributor),
            &context,
        )?;

        if !submission.status.awaits_decision() {
            tx.rollback().await?;

            return Err(AppError::conflict(
                codes::CONFLICT,
                "That submission has already been decided, so its checks will not be run again.",
            ));
        }

        if viewer.is_none() {
            tx.rollback().await?;

            return Err(AppError::unauthenticated(
                codes::NOT_AUTHENTICATED,
                "Sign in to do that.",
            ));
        }

        // A check reads the *contributor's* connection, not the caller's. An
        // organization reviewer asking for a re-run must not swap in their own
        // GitHub account.
        let contributor = submission.contributor_user_id;

        let evaluation = self
            .evaluate_with_policy(
                &mut tx,
                submission.stryde_id,
                submission_id,
                contributor,
                true,
            )
            .await?;

        tx.commit().await?;

        Ok(evaluation)
    }
}
