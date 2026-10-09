//! What an actor is trying to do.
//!
//! Actions are named after capabilities rather than after roles, because a role
//! name does not answer the question a policy has to answer. "Is this user an
//! admin?" is unanswerable without knowing *of what*; "may this actor publish
//! this Stryde?" is decidable.

/// A capability.
///
/// The full set is declared now, including the Phase 2 actions, so that the
/// policy matrix is complete and delegating an action later — to a reviewer, to
/// an agent, to an autonomous policy — is a change to one table rather than a
/// change to the architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    // ── Identity ──────────────────────────────────────────────────────────────
    UserRead,
    UserUpdateSelf,
    UserUpdateAny,
    UserSuspend,
    SessionRevokeSelf,
    SessionRevokeAny,
    IdentityLink,
    IdentityUnlink,

    // ── Organizations ─────────────────────────────────────────────────────────
    OrganizationRead,
    OrganizationCreate,
    OrganizationUpdate,
    OrganizationArchive,
    OrganizationMemberAdd,
    OrganizationMemberRemove,
    OrganizationMemberRoleChange,

    // ── Projects ──────────────────────────────────────────────────────────────
    ProjectRead,
    ProjectCreate,
    ProjectUpdate,
    ProjectArchive,

    // ── Strydes ───────────────────────────────────────────────────────────────
    StrydeRead,
    StrydeCreate,
    StrydeUpdate,
    StrydePublish,
    /// Stop or resume accepting contributors.
    StrydePause,
    StrydeCancel,
    StrydeAssign,
    /// A contributor giving back work they took on, or an owner taking it back.
    StrydeUnassign,
    StrydeClaim,
    StrydeWork,
    /// Applied by the scheduler when a deadline passes.
    StrydeExpire,

    // ── Phase 2, declared so the matrix is complete ───────────────────────────
    StrydeApply,
    SubmissionCreate,
    /// Reading the work delivered against a Stryde.
    ///
    /// Not a browsable read and deliberately not in `is_read()`: submissions and
    /// the decisions on them are visible to the contributor who made them and to
    /// the people who judge them, and to nobody else.
    SubmissionRead,
    ReviewDecide,
    PaymentRelease,
    DisputeRaise,
    DisputeResolve,
}

impl Action {
    /// The wire name. Also the name of the scope an agent token needs, so a
    /// scope can never mean something subtly different from an action.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Action::UserRead => "user.read",
            Action::UserUpdateSelf => "user.update_self",
            Action::UserUpdateAny => "user.update_any",
            Action::UserSuspend => "user.suspend",
            Action::SessionRevokeSelf => "session.revoke_self",
            Action::SessionRevokeAny => "session.revoke_any",
            Action::IdentityLink => "identity.link",
            Action::IdentityUnlink => "identity.unlink",

            Action::OrganizationRead => "organization.read",
            Action::OrganizationCreate => "organization.create",
            Action::OrganizationUpdate => "organization.update",
            Action::OrganizationArchive => "organization.archive",
            Action::OrganizationMemberAdd => "organization.member.add",
            Action::OrganizationMemberRemove => "organization.member.remove",
            Action::OrganizationMemberRoleChange => "organization.member.role_change",

            Action::ProjectRead => "project.read",
            Action::ProjectCreate => "project.create",
            Action::ProjectUpdate => "project.update",
            Action::ProjectArchive => "project.archive",

            Action::StrydeRead => "stryde.read",
            Action::StrydeCreate => "stryde.create",
            Action::StrydeUpdate => "stryde.update",
            Action::StrydePublish => "stryde.publish",
            Action::StrydePause => "stryde.pause",
            Action::StrydeCancel => "stryde.cancel",
            Action::StrydeAssign => "stryde.assign",
            Action::StrydeUnassign => "stryde.unassign",
            Action::StrydeClaim => "stryde.claim",
            Action::StrydeWork => "stryde.work",
            Action::StrydeExpire => "stryde.expire",

            Action::StrydeApply => "stryde.apply",
            Action::SubmissionCreate => "submission.create",
            Action::SubmissionRead => "submission.read",
            Action::ReviewDecide => "review.decide",
            Action::PaymentRelease => "payment.release",
            Action::DisputeRaise => "dispute.raise",
            Action::DisputeResolve => "dispute.resolve",
        }
    }

    /// Whether the action concerns the actor's own account or work.
    ///
    /// Self-service actions are granted by identity comparison rather than by
    /// role, which is why they are marked: it keeps them from accidentally being
    /// granted administration.
    pub const fn is_self_service(&self) -> bool {
        matches!(
            self,
            Action::UserUpdateSelf
                | Action::SessionRevokeSelf
                | Action::IdentityLink
                | Action::IdentityUnlink
        )
    }

    /// Whether the action is satisfied by reading something public.
    pub const fn is_read(&self) -> bool {
        matches!(
            self,
            Action::UserRead | Action::OrganizationRead | Action::ProjectRead | Action::StrydeRead
        )
    }

    /// Whether the action is reserved to the platform operator.
    pub const fn is_platform_only(&self) -> bool {
        matches!(
            self,
            Action::UserUpdateAny
                | Action::UserSuspend
                | Action::SessionRevokeAny
                | Action::DisputeResolve
        )
    }
}

impl std::fmt::Display for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Every action.
///
/// Exposed so the policy's matrix test can walk the whole set: an action added
/// without a policy decision then shows up as a missing row rather than as a
/// silent default.
pub const ALL: &[Action] = &[
    Action::UserRead,
    Action::UserUpdateSelf,
    Action::UserUpdateAny,
    Action::UserSuspend,
    Action::SessionRevokeSelf,
    Action::SessionRevokeAny,
    Action::IdentityLink,
    Action::IdentityUnlink,
    Action::OrganizationRead,
    Action::OrganizationCreate,
    Action::OrganizationUpdate,
    Action::OrganizationArchive,
    Action::OrganizationMemberAdd,
    Action::OrganizationMemberRemove,
    Action::OrganizationMemberRoleChange,
    Action::ProjectRead,
    Action::ProjectCreate,
    Action::ProjectUpdate,
    Action::ProjectArchive,
    Action::StrydeRead,
    Action::StrydeCreate,
    Action::StrydeUpdate,
    Action::StrydePublish,
    Action::StrydePause,
    Action::StrydeCancel,
    Action::StrydeAssign,
    Action::StrydeUnassign,
    Action::StrydeClaim,
    Action::StrydeWork,
    Action::StrydeExpire,
    Action::StrydeApply,
    Action::SubmissionCreate,
    Action::SubmissionRead,
    Action::ReviewDecide,
    Action::PaymentRelease,
    Action::DisputeRaise,
    Action::DisputeResolve,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn action_names_satisfy_documented_shape() {
        for action in ALL {
            let name = action.as_str();
            let (resource, verb) = name.split_once('.').expect("resource.verb");

            assert!(
                resource.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{name}"
            );
            assert!(
                verb.chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.'),
                "{name}"
            );
        }
    }

    #[test]
    fn action_names_are_unique() {
        let names: HashSet<&str> = ALL.iter().map(|a| a.as_str()).collect();
        assert_eq!(names.len(), ALL.len(), "two actions share a name");
    }

    #[test]
    fn self_service_actions_are_exactly_the_identity_ones() {
        let self_service: Vec<&str> = ALL
            .iter()
            .filter(|a| a.is_self_service())
            .map(|a| a.as_str())
            .collect();

        assert_eq!(
            self_service,
            vec![
                "user.update_self",
                "session.revoke_self",
                "identity.link",
                "identity.unlink",
            ]
        );
    }

    #[test]
    fn reads_are_exactly_the_browsable_ones() {
        let reads: Vec<&str> = ALL
            .iter()
            .filter(|a| a.is_read())
            .map(|a| a.as_str())
            .collect();

        assert_eq!(
            reads,
            vec![
                "user.read",
                "organization.read",
                "project.read",
                "stryde.read",
            ]
        );
    }

    #[test]
    fn platform_only_actions_are_exactly_the_operator_ones() {
        let platform: Vec<&str> = ALL
            .iter()
            .filter(|a| a.is_platform_only())
            .map(|a| a.as_str())
            .collect();

        assert_eq!(
            platform,
            vec![
                "user.update_any",
                "user.suspend",
                "session.revoke_any",
                "dispute.resolve",
            ]
        );
    }

    #[test]
    fn no_self_service_action_is_also_platform_only() {
        for action in ALL {
            assert!(
                !(action.is_self_service() && action.is_platform_only()),
                "{} cannot be both self-service and platform-only",
                action.as_str()
            );
        }
    }
}
