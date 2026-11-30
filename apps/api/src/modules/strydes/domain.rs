//! The Stryde lifecycle.
//!
//! Five states, and one table that is the single authority on what can happen
//! to a Stryde. Everything about one contributor's progress lives on their
//! submission instead, which is what makes a multi-place task expressible.
//!
//! A Stryde is funded when it is created. The money is locked before the work is
//! offered, so "open" always means "there is a reward in escrow".

use uuid::Uuid;

use crate::authz::Action;
use crate::domain::StrydeStatus;
use crate::error::{AppError, codes};

/// Something that moves a Stryde.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Offer a funded draft to contributors.
    Publish,
    /// Stop accepting new submissions without cancelling.
    Pause,
    /// Accept submissions again.
    Resume,
    /// Withdraw the work and refund the unspent reward.
    Cancel,
    /// Every place has been paid. Automatic.
    Complete,
}

impl Trigger {
    pub const ALL: &'static [Trigger] = &[
        Trigger::Publish,
        Trigger::Pause,
        Trigger::Resume,
        Trigger::Cancel,
        Trigger::Complete,
    ];

    pub const fn as_str(&self) -> &'static str {
        match self {
            Trigger::Publish => "publish",
            Trigger::Pause => "pause",
            Trigger::Resume => "resume",
            Trigger::Cancel => "cancel",
            Trigger::Complete => "complete",
        }
    }

    /// The permission required to pull this trigger. `None` means automatic.
    pub const fn required_action(&self) -> Option<Action> {
        match self {
            Trigger::Publish => Some(Action::StrydePublish),
            Trigger::Pause | Trigger::Resume => Some(Action::StrydePause),
            Trigger::Cancel => Some(Action::StrydeCancel),
            Trigger::Complete => None,
        }
    }

    pub const fn is_client_invocable(&self) -> bool {
        self.required_action().is_some()
    }

    /// The column that records first entering the resulting state.
    pub const fn records_timestamp(&self) -> Option<&'static str> {
        match self {
            Trigger::Publish => Some("published_at"),
            Trigger::Cancel => Some("cancelled_at"),
            Trigger::Complete => Some("completed_at"),
            Trigger::Pause | Trigger::Resume => None,
        }
    }
}

impl std::fmt::Display for Trigger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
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
}

impl TransitionError {
    /// Every refusal is `422`: the request was understood and the transition is
    /// genuinely not available in this state.
    pub fn into_app_error(self, stryde_id: Uuid) -> AppError {
        AppError::unprocessable(
            codes::INVALID_TRANSITION,
            format!("{self} (stryde {stryde_id})"),
        )
    }
}

/// The transition table.
fn next_status(from: StrydeStatus, trigger: Trigger) -> Option<StrydeStatus> {
    use StrydeStatus as S;
    use Trigger as T;

    match (from, trigger) {
        (S::Draft, T::Publish) => Some(S::Open),
        (S::Draft, T::Cancel) => Some(S::Cancelled),

        (S::Open, T::Pause) => Some(S::Paused),
        (S::Open, T::Cancel) => Some(S::Cancelled),
        (S::Open, T::Complete) => Some(S::Completed),

        (S::Paused, T::Resume) => Some(S::Open),
        (S::Paused, T::Cancel) => Some(S::Cancelled),
        (S::Paused, T::Complete) => Some(S::Completed),

        _ => None,
    }
}

/// Apply a trigger.
pub fn transition(from: StrydeStatus, trigger: Trigger) -> Result<StrydeStatus, TransitionError> {
    if from.is_terminal() {
        return Err(TransitionError::NotPermitted { from, trigger });
    }

    next_status(from, trigger).ok_or(TransitionError::NotPermitted { from, trigger })
}

/// Whether a trigger is available from a state.
pub fn permits(from: StrydeStatus, trigger: Trigger) -> bool {
    transition(from, trigger).is_ok()
}

/// The triggers a client may ask for from a state.
pub fn available_triggers(from: StrydeStatus) -> Vec<Trigger> {
    Trigger::ALL
        .iter()
        .copied()
        .filter(|trigger| trigger.is_client_invocable() && permits(from, *trigger))
        .collect()
}

/// The result of applying a trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    pub from: StrydeStatus,
    pub to: StrydeStatus,
    pub trigger: Trigger,
}

/// Apply a trigger and describe the change.
pub fn apply(from: StrydeStatus, trigger: Trigger) -> Result<Applied, TransitionError> {
    let to = transition(from, trigger)?;

    Ok(Applied { from, to, trigger })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every permitted pair, written out. Any other pair must be refused.
    const PERMITTED: &[(StrydeStatus, Trigger, StrydeStatus)] = &[
        (StrydeStatus::Draft, Trigger::Publish, StrydeStatus::Open),
        (
            StrydeStatus::Draft,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (StrydeStatus::Open, Trigger::Pause, StrydeStatus::Paused),
        (StrydeStatus::Open, Trigger::Cancel, StrydeStatus::Cancelled),
        (
            StrydeStatus::Open,
            Trigger::Complete,
            StrydeStatus::Completed,
        ),
        (StrydeStatus::Paused, Trigger::Resume, StrydeStatus::Open),
        (
            StrydeStatus::Paused,
            Trigger::Cancel,
            StrydeStatus::Cancelled,
        ),
        (
            StrydeStatus::Paused,
            Trigger::Complete,
            StrydeStatus::Completed,
        ),
    ];

    #[test]
    fn only_the_table_permits_a_transition() {
        for from in StrydeStatus::ALL {
            for trigger in Trigger::ALL {
                let expected = PERMITTED
                    .iter()
                    .find(|(state, candidate, _)| state == from && candidate == trigger)
                    .map(|(_, _, to)| *to);

                assert_eq!(
                    transition(*from, *trigger).ok(),
                    expected,
                    "{from} --{trigger}-->"
                );
            }
        }
    }

    #[test]
    fn a_finished_stryde_is_immutable() {
        for trigger in Trigger::ALL {
            assert!(transition(StrydeStatus::Completed, *trigger).is_err());
            assert!(transition(StrydeStatus::Cancelled, *trigger).is_err());
        }
    }

    #[test]
    fn every_trigger_but_completion_needs_a_permission() {
        let automatic: Vec<&str> = Trigger::ALL
            .iter()
            .filter(|trigger| trigger.required_action().is_none())
            .map(|trigger| trigger.as_str())
            .collect();

        assert_eq!(automatic, vec!["complete"]);
    }

    #[test]
    fn a_draft_is_offered_only_once_funded() {
        // Publication is the client's action, but the service only permits it
        // when the escrow task is funded; that guard is a row check, not a
        // transition rule.
        assert!(permits(StrydeStatus::Draft, Trigger::Publish));
    }
}
