//! The Stryde lifecycle.
//!
//! One transition table is the single authority on what can happen to a Stryde.
//! Every status change in the system goes through [`transition`], which is a pure
//! function of the current state and the trigger, plus the few facts a guard
//! needs.
//!
//! The reason this is a table rather than conditionals scattered across
//! handlers: "what can happen to a Stryde in state X?" has to be answerable by
//! reading one place. When it is the union of every `if status == …` in the
//! codebase, nobody can answer it, and illegal transitions become reachable by
//! inventing a new endpoint.
//!
//! The table also maps each trigger to the permission it requires, which is how
//! the lifecycle and the authorization layer are kept from drifting apart.

use uuid::Uuid;

use crate::authz::Action;
use crate::domain::{ApplicationMode, StrydeStatus};
use crate::error::{AppError, codes};

/// Something that moves a Stryde.
///
/// Serialised on the wire because it is what a client sends to request a
/// transition, and described in the OpenAPI document so a client can offer the
/// actions that exist rather than guess and be refused.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Publish a draft, fixing its terms.
    Publish,
    /// Withdraw the work entirely.
    Cancel,
    /// An administrator puts a specific contributor on the work.
    Assign,
    /// A contributor takes open work on themselves.
    Claim,
    /// A contributor gives back work they took on, or an administrator takes it
    /// back.
    Unassign,
    /// Stop accepting new contributors without cancelling the work.
    Pause,
    /// Accept contributors again after a pause.
    Resume,
    /// The contributor begins work.
    Start,
    /// The contributor hands work in for evaluation.
    Submit,
    /// Evaluation begins. Automatic: chained onto a submission, so a client
    /// cannot move a Stryde into a state no evidence exists for.
    BeginValidation,
    /// The work is not yet acceptable, but may be revised.
    RequestChanges,
    /// The work is accepted.
    Approve,
    /// The work is not accepted and is not expected to become acceptable.
    Reject,
    /// Revised work is handed in again after a change request.
    Resubmit,
    /// A rejected Stryde is offered to contributors again.
    Relist,
    /// The deadline passed.
    Expire,
    /// A party contests the outcome.
    RaiseDispute,
    /// A dispute is resolved in the contributor's favour.
    ResolveForContributor,
    /// A dispute is resolved against the contributor.
    ResolveAgainst,
    /// Dispute resolution reopens the work for contributors.
    Reopen,
    /// Settlement of the reward is initiated.
    ReleasePayment,
    /// The reward is held by escrow, so the work can be offered to contributors.
    /// Automatic: only a verified funding transaction may open a rewarded Stryde.
    ConfirmFunding,
    /// The work is finished. Automatic: a consequence of approval when nothing
    /// is owed, or of settlement confirming.
    Complete,
    /// Settlement did not succeed. Automatic.
    FailSettlement,
}

impl Trigger {
    pub const ALL: &'static [Trigger] = &[
        Trigger::Publish,
        Trigger::Cancel,
        Trigger::Assign,
        Trigger::Claim,
        Trigger::Unassign,
        Trigger::Pause,
        Trigger::Resume,
        Trigger::Start,
        Trigger::Submit,
        Trigger::BeginValidation,
        Trigger::RequestChanges,
        Trigger::Approve,
        Trigger::Reject,
        Trigger::Resubmit,
        Trigger::Relist,
        Trigger::Expire,
        Trigger::RaiseDispute,
        Trigger::ResolveForContributor,
        Trigger::ResolveAgainst,
        Trigger::Reopen,
        Trigger::ReleasePayment,
        Trigger::ConfirmFunding,
        Trigger::Complete,
        Trigger::FailSettlement,
    ];

    /// The wire name a client sends.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Trigger::Publish => "publish",
            Trigger::Cancel => "cancel",
            Trigger::Assign => "assign",
            Trigger::Claim => "claim",
            Trigger::Unassign => "unassign",
            Trigger::Pause => "pause",
            Trigger::Resume => "resume",
            Trigger::Start => "start",
            Trigger::Submit => "submit",
            Trigger::BeginValidation => "begin_validation",
            Trigger::RequestChanges => "request_changes",
            Trigger::Approve => "approve",
            Trigger::Reject => "reject",
            Trigger::Resubmit => "resubmit",
            Trigger::Relist => "relist",
            Trigger::Expire => "expire",
            Trigger::RaiseDispute => "raise_dispute",
            Trigger::ResolveForContributor => "resolve_for_contributor",
            Trigger::ResolveAgainst => "resolve_against",
            Trigger::Reopen => "reopen",
            Trigger::ReleasePayment => "release_payment",
            Trigger::ConfirmFunding => "confirm_funding",
            Trigger::Complete => "complete",
            Trigger::FailSettlement => "fail_settlement",
        }
    }

    /// The permission required to pull this trigger.
    ///
    /// `None` means the trigger is automatic: it is performed by the service as
    /// a consequence of something else, and a client may not ask for it. This is
    /// the bridge that keeps the lifecycle and the authorization matrix from
    /// disagreeing — a new trigger without a permission fails the test below.
    pub const fn required_action(&self) -> Option<Action> {
        match self {
            Trigger::Publish | Trigger::Relist => Some(Action::StrydePublish),
            // Both directions of availability. One permission covers them
            // because both answer the same question — is this Stryde open for
            // contributors — and splitting them would let an owner pause work
            // they could not resume.
            Trigger::Pause | Trigger::Resume => Some(Action::StrydePause),
            Trigger::Cancel => Some(Action::StrydeCancel),
            Trigger::Assign => Some(Action::StrydeAssign),
            Trigger::Claim => Some(Action::StrydeClaim),
            Trigger::Unassign => Some(Action::StrydeUnassign),
            Trigger::Start => Some(Action::StrydeWork),
            Trigger::Submit | Trigger::Resubmit => Some(Action::SubmissionCreate),
            Trigger::RequestChanges | Trigger::Approve | Trigger::Reject => {
                Some(Action::ReviewDecide)
            }
            Trigger::Expire => Some(Action::StrydeExpire),
            Trigger::RaiseDispute => Some(Action::DisputeRaise),
            Trigger::ResolveForContributor | Trigger::ResolveAgainst | Trigger::Reopen => {
                Some(Action::DisputeResolve)
            }
            Trigger::ReleasePayment => Some(Action::PaymentRelease),

            // Consequences, not decisions.
            Trigger::BeginValidation
            | Trigger::ConfirmFunding
            | Trigger::Complete
            | Trigger::FailSettlement => None,
        }
    }

    /// Whether a client may ask for this trigger directly.
    pub const fn is_client_invocable(&self) -> bool {
        self.required_action().is_some()
    }

    /// The column that records first entering the resulting state, when there is
    /// one. Keeping the names here means the repository holds no string literals
    /// that could drift from the schema.
    pub const fn records_timestamp(&self) -> Option<&'static str> {
        match self {
            Trigger::Publish | Trigger::Relist => Some("published_at"),
            Trigger::Assign | Trigger::Claim => Some("assigned_at"),
            Trigger::Submit | Trigger::Resubmit => Some("submitted_at"),
            Trigger::Complete => Some("completed_at"),
            Trigger::Cancel | Trigger::ResolveAgainst => Some("cancelled_at"),
            _ => None,
        }
    }
}

impl std::fmt::Display for Trigger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The facts a guard needs, resolved by the caller from the row it just read.
#[derive(Debug, Clone, Copy)]
pub struct TransitionFacts {
    /// Whether the Stryde carries a reward. Decides whether approval goes
    /// through settlement or completes immediately.
    pub has_reward: bool,
    /// Whether that reward is paid through escrow, and so has to be funded
    /// before the work can be offered. A reward this deployment cannot escrow
    /// (another network, several places) keeps the old behaviour rather than
    /// becoming impossible to publish.
    pub escrow_required: bool,
    pub application_mode: ApplicationMode,
}

impl TransitionFacts {
    pub fn new(has_reward: bool, application_mode: ApplicationMode) -> Self {
        Self {
            has_reward,
            escrow_required: has_reward,
            application_mode,
        }
    }

    pub fn with_escrow_required(mut self, escrow_required: bool) -> Self {
        self.escrow_required = escrow_required;
        self
    }
}

/// Why a transition was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransitionError {
    #[error("a Stryde in `{from}` cannot {trigger}")]
    NotPermitted {
        from: StrydeStatus,
        trigger: Trigger,
    },

    #[error("a Stryde in `{from}` is finished and cannot {trigger}")]
    Terminal {
        from: StrydeStatus,
        trigger: Trigger,
    },

    #[error("`{trigger}` is not available from `{from}`: {reason}")]
    GuardFailed {
        from: StrydeStatus,
        trigger: Trigger,
        reason: String,
    },
}

impl TransitionError {
    /// The client-visible failure.
    ///
    /// Every refusal is `422` rather than `409`: the request was understood and
    /// the transition is genuinely not available in this state, which is a
    /// semantic rejection rather than a concurrency conflict.
    pub fn into_app_error(self, stryde_id: Uuid) -> AppError {
        AppError::unprocessable(
            codes::INVALID_TRANSITION,
            format!("{self} (stryde {stryde_id})"),
        )
    }
}

/// The transition table.
///
/// `Some(next)` for a permitted pair, `None` otherwise. Written out in full
/// rather than derived, because the statement of the rules is the point.
///
/// One row reads the facts: publishing. A Stryde whose reward has to be escrowed
/// waits in `pending_funding` and only a confirmed funding transaction opens it;
/// unpaid work, and a reward this deployment cannot escrow, opens immediately so
/// it is never stranded in a state with no way forward.
fn next_status(
    from: StrydeStatus,
    trigger: Trigger,
    facts: &TransitionFacts,
) -> Option<StrydeStatus> {
    use StrydeStatus as S;
    use Trigger as T;

    match (from, trigger) {
        // Draft
        (S::Draft, T::Publish) if facts.escrow_required => Some(S::PendingFunding),
        (S::Draft, T::Publish) => Some(S::Open),
        (S::Draft, T::Cancel) => Some(S::Cancelled),

        // Published, waiting for the reward to be locked in escrow. Nothing is
        // offered to contributors and nobody can take it on yet.
        (S::PendingFunding, T::ConfirmFunding) => Some(S::Open),
        (S::PendingFunding, T::Cancel) => Some(S::Cancelled),
        (S::PendingFunding, T::Expire) => Some(S::Expired),

        // Open
        (S::Open, T::Assign) | (S::Open, T::Claim) => Some(S::Assigned),
        (S::Open, T::Pause) => Some(S::Paused),
        (S::Open, T::Cancel) => Some(S::Cancelled),
        (S::Open, T::Expire) => Some(S::Expired),

        // Paused. Published, but closed to contributors until resumed.
        (S::Paused, T::Resume) => Some(S::Open),
        (S::Paused, T::Cancel) => Some(S::Cancelled),
        (S::Paused, T::Expire) => Some(S::Expired),

        // Assigned
        (S::Assigned, T::Start) => Some(S::InProgress),
        (S::Assigned, T::Unassign) => Some(S::Open),
        (S::Assigned, T::Cancel) => Some(S::Cancelled),
        (S::Assigned, T::Expire) => Some(S::Expired),

        // In progress
        (S::InProgress, T::Submit) => Some(S::Submitted),
        (S::InProgress, T::Cancel) => Some(S::Cancelled),
        (S::InProgress, T::RaiseDispute) => Some(S::Disputed),

        // Submitted, awaiting evaluation
        (S::Submitted, T::BeginValidation) => Some(S::Validating),

        // Validating
        (S::Validating, T::RequestChanges) => Some(S::ChangesRequested),
        (S::Validating, T::Approve) => Some(S::Approved),
        (S::Validating, T::Reject) => Some(S::Rejected),
        (S::Validating, T::RaiseDispute) => Some(S::Disputed),

        // Changes requested
        (S::ChangesRequested, T::Resubmit) => Some(S::Submitted),
        (S::ChangesRequested, T::Cancel) => Some(S::Cancelled),
        (S::ChangesRequested, T::Expire) => Some(S::Expired),

        // Approved. Where it goes next depends on whether anything is owed,
        // which is a guard rather than two rows, so that the reward rule lives in
        // one place.
        (S::Approved, T::ReleasePayment) => Some(S::PaymentPending),
        (S::Approved, T::Complete) => Some(S::Completed),

        // Settling
        (S::PaymentPending, T::Complete) => Some(S::Completed),
        (S::PaymentPending, T::FailSettlement) => Some(S::Disputed),
        (S::PaymentPending, T::RaiseDispute) => Some(S::Disputed),

        // Rejected
        (S::Rejected, T::Relist) => Some(S::Open),
        (S::Rejected, T::Cancel) => Some(S::Cancelled),

        // Disputed
        (S::Disputed, T::ResolveForContributor) => Some(S::Completed),
        (S::Disputed, T::ResolveAgainst) => Some(S::Cancelled),
        (S::Disputed, T::Reopen) => Some(S::Open),

        _ => None,
    }
}

/// Apply a trigger.
///
/// Returns the next state, or a typed refusal. Callers persist the result with a
/// compare-and-swap on the row's `version`, so two concurrent callers cannot
/// both win.
pub fn transition(
    from: StrydeStatus,
    trigger: Trigger,
    facts: &TransitionFacts,
) -> Result<StrydeStatus, TransitionError> {
    // A finished Stryde is immutable. Reported separately from "not permitted"
    // because the client-visible meaning is different: nothing whatsoever can
    // happen here, not just this one thing.
    if from.is_terminal() {
        return Err(TransitionError::Terminal { from, trigger });
    }

    let Some(to) = next_status(from, trigger, facts) else {
        return Err(TransitionError::NotPermitted { from, trigger });
    };

    check_guard(from, trigger, facts)?;

    Ok(to)
}

/// Preconditions that the table's shape cannot express.
fn check_guard(
    from: StrydeStatus,
    trigger: Trigger,
    facts: &TransitionFacts,
) -> Result<(), TransitionError> {
    let refuse = |reason: &str| -> Result<(), TransitionError> {
        Err(TransitionError::GuardFailed {
            from,
            trigger,
            reason: reason.to_string(),
        })
    };

    match trigger {
        // Payment is released only when a reward is actually owed. Approving
        // work with no reward completes directly, and settling nothing would
        // create a payment intent for zero.
        Trigger::ReleasePayment if !facts.has_reward => refuse("this Stryde carries no reward"),

        // Completion from `approved` is the no-reward path. With a reward, the
        // route is through settlement, so that "done" and "paid" cannot be
        // conflated.
        Trigger::Complete if from == StrydeStatus::Approved && facts.has_reward => {
            refuse("the reward must be settled before this Stryde is complete")
        }

        // Self-claim needs the owner to have left the work open. An
        // approval-required Stryde is assigned deliberately, not claimed.
        Trigger::Claim if facts.application_mode != ApplicationMode::Open => {
            refuse("contributors must be approved for this Stryde")
        }

        _ => Ok(()),
    }
}

/// Whether a trigger is available from a state, guards included.
pub fn permits(from: StrydeStatus, trigger: Trigger, facts: &TransitionFacts) -> bool {
    transition(from, trigger, facts).is_ok()
}

/// The triggers available from a state.
///
/// Exposed through the API so a client renders the actions that exist rather
/// than guessing and being refused. Automatic triggers are excluded: a client
/// cannot ask for them.
pub fn available_triggers(from: StrydeStatus, facts: &TransitionFacts) -> Vec<Trigger> {
    Trigger::ALL
        .iter()
        .copied()
        .filter(|trigger| trigger.is_client_invocable() && permits(from, *trigger, facts))
        .collect()
}

/// The result of applying a trigger, as the service needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    pub from: StrydeStatus,
    pub to: StrydeStatus,
    pub trigger: Trigger,
}

/// Apply a trigger and describe the change.
pub fn apply(
    from: StrydeStatus,
    trigger: Trigger,
    facts: &TransitionFacts,
) -> Result<Applied, TransitionError> {
    let to = transition(from, trigger, facts)?;

    Ok(Applied { from, to, trigger })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn facts() -> TransitionFacts {
        TransitionFacts::new(true, ApplicationMode::Open)
    }

    fn no_reward() -> TransitionFacts {
        TransitionFacts::new(false, ApplicationMode::Open)
    }

    /// Every permitted pair, written out. Any other pair must be refused.
    ///
    /// `facts()` carries a reward that has to be escrowed, so publishing lands in
    /// `pending_funding`. The no-reward path is asserted separately.
    const PERMITTED: &[(StrydeStatus, Trigger, StrydeStatus)] = &[
        (
            StrydeStatus::Draft,
            Trigger::Publish,
            StrydeStatus::PendingFunding,
        ),
        (
            StrydeStatus::Draft,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (
            StrydeStatus::PendingFunding,
            Trigger::ConfirmFunding,
            StrydeStatus::Open,
        ),
        (
            StrydeStatus::PendingFunding,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (
            StrydeStatus::PendingFunding,
            Trigger::Expire,
            StrydeStatus::Expired,
        ),
        (StrydeStatus::Open, Trigger::Assign, StrydeStatus::Assigned),
        (StrydeStatus::Open, Trigger::Claim, StrydeStatus::Assigned),
        (StrydeStatus::Open, Trigger::Pause, StrydeStatus::Paused),
        (StrydeStatus::Open, Trigger::Cancel, StrydeStatus::Cancelled),
        (StrydeStatus::Open, Trigger::Expire, StrydeStatus::Expired),
        (StrydeStatus::Paused, Trigger::Resume, StrydeStatus::Open),
        (
            StrydeStatus::Paused,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (StrydeStatus::Paused, Trigger::Expire, StrydeStatus::Expired),
        (
            StrydeStatus::Assigned,
            Trigger::Start,
            StrydeStatus::InProgress,
        ),
        (
            StrydeStatus::Assigned,
            Trigger::Unassign,
            StrydeStatus::Open,
        ),
        (
            StrydeStatus::Assigned,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (
            StrydeStatus::Assigned,
            Trigger::Expire,
            StrydeStatus::Expired,
        ),
        (
            StrydeStatus::InProgress,
            Trigger::Submit,
            StrydeStatus::Submitted,
        ),
        (
            StrydeStatus::InProgress,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (
            StrydeStatus::InProgress,
            Trigger::RaiseDispute,
            StrydeStatus::Disputed,
        ),
        (
            StrydeStatus::Submitted,
            Trigger::BeginValidation,
            StrydeStatus::Validating,
        ),
        (
            StrydeStatus::Validating,
            Trigger::RequestChanges,
            StrydeStatus::ChangesRequested,
        ),
        (
            StrydeStatus::Validating,
            Trigger::Approve,
            StrydeStatus::Approved,
        ),
        (
            StrydeStatus::Validating,
            Trigger::Reject,
            StrydeStatus::Rejected,
        ),
        (
            StrydeStatus::Validating,
            Trigger::RaiseDispute,
            StrydeStatus::Disputed,
        ),
        (
            StrydeStatus::ChangesRequested,
            Trigger::Resubmit,
            StrydeStatus::Submitted,
        ),
        (
            StrydeStatus::ChangesRequested,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (
            StrydeStatus::ChangesRequested,
            Trigger::Expire,
            StrydeStatus::Expired,
        ),
        (
            StrydeStatus::Approved,
            Trigger::ReleasePayment,
            StrydeStatus::PaymentPending,
        ),
        (
            StrydeStatus::PaymentPending,
            Trigger::Complete,
            StrydeStatus::Completed,
        ),
        (
            StrydeStatus::PaymentPending,
            Trigger::FailSettlement,
            StrydeStatus::Disputed,
        ),
        (
            StrydeStatus::PaymentPending,
            Trigger::RaiseDispute,
            StrydeStatus::Disputed,
        ),
        (StrydeStatus::Rejected, Trigger::Relist, StrydeStatus::Open),
        (
            StrydeStatus::Rejected,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (
            StrydeStatus::Disputed,
            Trigger::ResolveForContributor,
            StrydeStatus::Completed,
        ),
        (
            StrydeStatus::Disputed,
            Trigger::ResolveAgainst,
            StrydeStatus::Cancelled,
        ),
        (StrydeStatus::Disputed, Trigger::Reopen, StrydeStatus::Open),
    ];

    #[test]
    fn every_permitted_pair_is_accepted() {
        for (from, trigger, to) in PERMITTED {
            let outcome = transition(*from, *trigger, &facts());
            assert_eq!(outcome, Ok(*to), "expected {from} --{trigger}--> {to}");
        }
    }

    /// Unpaid work, and a reward this deployment cannot escrow, opens on publish.
    /// Waiting for funding that can never arrive would be a dead end.
    #[test]
    fn publishing_without_escrow_opens_immediately() {
        assert_eq!(
            transition(StrydeStatus::Draft, Trigger::Publish, &no_reward()),
            Ok(StrydeStatus::Open)
        );

        let unescrowed = facts().with_escrow_required(false);
        assert_eq!(
            transition(StrydeStatus::Draft, Trigger::Publish, &unescrowed),
            Ok(StrydeStatus::Open)
        );
    }

    #[test]
    fn a_funded_reward_is_what_opens_the_work() {
        assert_eq!(
            transition(StrydeStatus::Draft, Trigger::Publish, &facts()),
            Ok(StrydeStatus::PendingFunding)
        );
        assert_eq!(
            transition(
                StrydeStatus::PendingFunding,
                Trigger::ConfirmFunding,
                &facts()
            ),
            Ok(StrydeStatus::Open)
        );

        // Nothing may take the work on before the money is locked.
        assert!(!permits(
            StrydeStatus::PendingFunding,
            Trigger::Claim,
            &facts()
        ));
        assert!(!permits(
            StrydeStatus::PendingFunding,
            Trigger::Assign,
            &facts()
        ));
    }

    #[test]
    fn every_other_pair_is_refused() {
        let permitted: HashSet<(StrydeStatus, Trigger)> = PERMITTED
            .iter()
            .map(|(from, trigger, _)| (*from, *trigger))
            .collect();

        // Guards make three of the permitted pairs conditional, so they are
        // checked against facts that satisfy them.
        let mut checked = 0;
        for from in StrydeStatus::ALL {
            // Skip terminals: they are asserted separately, and the pair set
            // deliberately contains none.
            if from.is_terminal() {
                continue;
            }

            for trigger in Trigger::ALL {
                if permitted.contains(&(*from, *trigger)) {
                    continue;
                }

                let outcome = transition(*from, *trigger, &facts());
                assert!(
                    matches!(
                        outcome,
                        Err(TransitionError::NotPermitted { .. }
                            | TransitionError::GuardFailed { .. })
                    ),
                    "{from} --{trigger}--> should have been refused, got {outcome:?}"
                );
                checked += 1;
            }
        }

        assert!(checked > 100, "the sweep should cover most of the matrix");
    }

    #[test]
    fn terminal_states_admit_nothing() {
        for terminal in StrydeStatus::ALL.iter().filter(|s| s.is_terminal()) {
            for trigger in Trigger::ALL {
                let outcome = transition(*terminal, *trigger, &facts());
                assert!(
                    matches!(outcome, Err(TransitionError::Terminal { .. })),
                    "{terminal} --{trigger}--> must be reported as terminal, got {outcome:?}"
                );
            }
        }
    }

    /// The failure the whole table exists to prevent.
    #[test]
    fn a_draft_cannot_be_completed_directly() {
        let error = transition(StrydeStatus::Draft, Trigger::Complete, &facts())
            .expect_err("must be refused");

        assert!(
            error.to_string().contains("cannot complete"),
            "got: {error}"
        );
        assert_eq!(
            error.clone().into_app_error(uuid::Uuid::now_v7()).status(),
            axum::http::StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            error.into_app_error(uuid::Uuid::now_v7()).code(),
            codes::INVALID_TRANSITION
        );
    }

    #[test]
    fn validation_cannot_be_skipped() {
        assert!(!permits(
            StrydeStatus::InProgress,
            Trigger::Approve,
            &facts()
        ));
        assert!(!permits(
            StrydeStatus::Submitted,
            Trigger::Approve,
            &facts()
        ));
        assert!(permits(
            StrydeStatus::Validating,
            Trigger::Approve,
            &facts()
        ));
    }

    #[test]
    fn a_reward_must_be_settled_before_completion() {
        // With a reward, `approved` completes only by way of settlement.
        assert!(!permits(
            StrydeStatus::Approved,
            Trigger::Complete,
            &facts()
        ));
        assert!(permits(
            StrydeStatus::Approved,
            Trigger::ReleasePayment,
            &facts()
        ));

        // Without one, there is nothing to settle and completion is direct.
        assert!(permits(
            StrydeStatus::Approved,
            Trigger::Complete,
            &no_reward()
        ));
        assert!(!permits(
            StrydeStatus::Approved,
            Trigger::ReleasePayment,
            &no_reward()
        ));
    }

    #[test]
    fn payment_cannot_be_released_without_a_reward() {
        let error = transition(
            StrydeStatus::Approved,
            Trigger::ReleasePayment,
            &no_reward(),
        )
        .expect_err("must be refused");

        assert!(error.to_string().contains("no reward"), "got: {error}");
    }

    #[test]
    fn settlement_that_fails_becomes_a_dispute_rather_than_silence() {
        // A payment that cannot be completed must not leave the Stryde looking
        // finished, and must not silently return to `approved` either.
        assert_eq!(
            transition(
                StrydeStatus::PaymentPending,
                Trigger::FailSettlement,
                &facts()
            ),
            Ok(StrydeStatus::Disputed)
        );
    }

    #[test]
    fn self_claim_requires_an_open_application_mode() {
        let approval_required = TransitionFacts::new(true, ApplicationMode::ApprovalRequired);
        let invited = TransitionFacts::new(true, ApplicationMode::Invited);

        assert!(permits(StrydeStatus::Open, Trigger::Claim, &facts()));
        assert!(!permits(
            StrydeStatus::Open,
            Trigger::Claim,
            &approval_required
        ));
        assert!(!permits(StrydeStatus::Open, Trigger::Claim, &invited));

        // An administrator may still assign directly: the mode governs
        // self-service, not the owner's discretion.
        assert!(permits(
            StrydeStatus::Open,
            Trigger::Assign,
            &approval_required
        ));
        assert!(permits(StrydeStatus::Open, Trigger::Assign, &invited));
    }

    #[test]
    fn change_requests_allow_revision_rather_than_ending_the_work() {
        assert_eq!(
            transition(StrydeStatus::Validating, Trigger::RequestChanges, &facts()),
            Ok(StrydeStatus::ChangesRequested)
        );
        assert_eq!(
            transition(StrydeStatus::ChangesRequested, Trigger::Resubmit, &facts()),
            Ok(StrydeStatus::Submitted)
        );
        assert!(
            !StrydeStatus::ChangesRequested.is_terminal(),
            "a change request is a request, not a rejection"
        );
    }

    #[test]
    fn a_rejected_stryde_can_be_offered_again() {
        assert_eq!(
            transition(StrydeStatus::Rejected, Trigger::Relist, &facts()),
            Ok(StrydeStatus::Open)
        );
    }

    #[test]
    fn every_automatic_trigger_lacks_a_permission() {
        let automatic: Vec<Trigger> = Trigger::ALL
            .iter()
            .copied()
            .filter(|t| t.required_action().is_none())
            .collect();

        assert_eq!(
            automatic,
            vec![
                Trigger::BeginValidation,
                Trigger::ConfirmFunding,
                Trigger::Complete,
                Trigger::FailSettlement,
            ],
            "a trigger with no permission must be one the service performs itself"
        );

        for trigger in automatic {
            assert!(!trigger.is_client_invocable());
        }
    }

    /// The lifecycle and the authorization matrix must agree. A trigger that
    /// clients can send needs a permission, or it would be reachable without one.
    #[test]
    fn every_client_invocable_trigger_names_a_real_permission() {
        for trigger in Trigger::ALL.iter().filter(|t| t.is_client_invocable()) {
            let action = trigger
                .required_action()
                .expect("invocable triggers have one");

            assert!(
                crate::authz::action::ALL.contains(&action),
                "{trigger} requires `{action}`, which is not a declared action"
            );
            assert!(
                action.as_str().starts_with("stryde.")
                    || action.as_str().starts_with("submission.")
                    || action.as_str().starts_with("review.")
                    || action.as_str().starts_with("payment.")
                    || action.as_str().starts_with("dispute."),
                "{trigger} maps to `{action}`, which is not a Stryde-related permission"
            );
        }
    }

    #[test]
    fn trigger_names_are_unique_and_parseable() {
        let names: HashSet<&str> = Trigger::ALL.iter().map(|t| t.as_str()).collect();
        assert_eq!(names.len(), Trigger::ALL.len());

        for trigger in Trigger::ALL {
            assert!(
                trigger
                    .as_str()
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_'),
                "{trigger} must be snake_case"
            );
            assert_eq!(trigger.to_string(), trigger.as_str());
        }
    }

    #[test]
    fn every_timestamp_column_named_exists_in_the_schema() {
        // The names are interpolated into SQL, so they are checked here rather
        // than trusted.
        const COLUMNS: &[&str] = &[
            "published_at",
            "assigned_at",
            "submitted_at",
            "completed_at",
            "cancelled_at",
        ];

        for trigger in Trigger::ALL {
            if let Some(column) = trigger.records_timestamp() {
                assert!(
                    COLUMNS.contains(&column),
                    "{trigger} would write to unknown column `{column}`"
                );
            }
        }
    }

    #[test]
    fn available_triggers_describe_a_draft() {
        let available = available_triggers(StrydeStatus::Draft, &facts());

        assert_eq!(available, vec![Trigger::Publish, Trigger::Cancel]);
    }

    #[test]
    fn a_paused_stryde_offers_resumption_and_nothing_else_to_a_contributor() {
        let available = available_triggers(StrydeStatus::Paused, &facts());

        assert!(available.contains(&Trigger::Resume));
        assert!(available.contains(&Trigger::Cancel));
        assert!(available.contains(&Trigger::Expire));
        assert!(
            !available.contains(&Trigger::Claim),
            "a paused Stryde is published but closed to new contributors"
        );
        assert!(
            !available.contains(&Trigger::Assign),
            "nor should an administrator be able to place someone on it"
        );
    }

    #[test]
    fn pausing_is_not_cancelling() {
        let facts = facts();

        assert_eq!(
            transition(StrydeStatus::Open, Trigger::Pause, &facts),
            Ok(StrydeStatus::Paused)
        );
        assert!(
            !StrydeStatus::Paused.is_terminal(),
            "a pause must be reversible, or it is just a cancellation"
        );
        assert_eq!(
            transition(StrydeStatus::Paused, Trigger::Resume, &facts),
            Ok(StrydeStatus::Open)
        );
    }

    /// One permission covers both directions, so an owner can never pause work
    /// they would not be allowed to resume.
    #[test]
    fn pausing_and_resuming_share_a_permission() {
        assert_eq!(
            Trigger::Pause.required_action(),
            Trigger::Resume.required_action()
        );
        assert_eq!(Trigger::Pause.required_action(), Some(Action::StrydePause));
    }

    #[test]
    fn available_triggers_describe_an_open_stryde() {
        let available = available_triggers(StrydeStatus::Open, &facts());

        assert!(available.contains(&Trigger::Claim));
        assert!(available.contains(&Trigger::Assign));
        assert!(available.contains(&Trigger::Pause));
        assert!(available.contains(&Trigger::Cancel));
        assert!(available.contains(&Trigger::Expire));
        assert!(
            !available.contains(&Trigger::Start),
            "nobody can start work that has not been assigned"
        );
    }

    #[test]
    fn available_triggers_for_a_finished_stryde_are_empty() {
        for terminal in StrydeStatus::ALL.iter().filter(|s| s.is_terminal()) {
            assert!(
                available_triggers(*terminal, &facts()).is_empty(),
                "{terminal} should offer nothing"
            );
        }
    }

    #[test]
    fn available_triggers_exclude_the_automatic_ones() {
        let available = available_triggers(StrydeStatus::Submitted, &facts());

        assert!(
            !available.contains(&Trigger::BeginValidation),
            "a client must not be told it can start validation itself"
        );
        assert!(available.is_empty(), "submitted offers the client nothing");
    }

    #[test]
    fn applying_a_trigger_describes_the_change_for_the_audit_trail() {
        let applied = apply(StrydeStatus::Draft, Trigger::Publish, &facts()).expect("permitted");

        assert_eq!(applied.from, StrydeStatus::Draft);
        assert_eq!(applied.to, StrydeStatus::PendingFunding);
        assert_eq!(applied.trigger, Trigger::Publish);
        assert_eq!(applied.trigger.records_timestamp(), Some("published_at"));
    }

    /// The happy path end to end, as a reminder of what the table means.
    #[test]
    fn the_full_happy_path_walks_from_draft_to_completed() {
        let mut status = StrydeStatus::Draft;
        let facts = facts();

        for trigger in [
            Trigger::Publish,
            Trigger::ConfirmFunding,
            Trigger::Claim,
            Trigger::Start,
            Trigger::Submit,
            Trigger::BeginValidation,
            Trigger::Approve,
            Trigger::ReleasePayment,
            Trigger::Complete,
        ] {
            status = transition(status, trigger, &facts)
                .unwrap_or_else(|error| panic!("{trigger} should be permitted: {error}"));
        }

        assert_eq!(status, StrydeStatus::Completed);
        assert!(status.is_terminal());
    }

    #[test]
    fn the_no_reward_path_skips_settlement() {
        let facts = no_reward();
        let mut status = StrydeStatus::Validating;

        for trigger in [Trigger::Approve, Trigger::Complete] {
            status = transition(status, trigger, &facts).expect("permitted");
        }

        assert_eq!(status, StrydeStatus::Completed);
    }

    #[test]
    fn the_dispute_path_can_end_in_either_outcome() {
        let facts = facts();

        assert_eq!(
            transition(
                StrydeStatus::Disputed,
                Trigger::ResolveForContributor,
                &facts
            ),
            Ok(StrydeStatus::Completed)
        );
        assert_eq!(
            transition(StrydeStatus::Disputed, Trigger::ResolveAgainst, &facts),
            Ok(StrydeStatus::Cancelled)
        );
        assert_eq!(
            transition(StrydeStatus::Disputed, Trigger::Reopen, &facts),
            Ok(StrydeStatus::Open)
        );
    }
}
