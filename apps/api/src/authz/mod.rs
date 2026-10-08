//! Authorization.
//!
//! A pure function of `(actor, action, resource, context)`. Roles are never
//! stored on a token; they are derived from the relationships in the context,
//! which the caller resolves from the database for the request at hand.
//!
//! The single enforcement point is the domain service, called by every handler.
//! Because the check does not live in the handler, a new endpoint cannot forget
//! it. The web application hides what a user cannot do, but that is presentation
//! and is never trusted.

pub mod action;
pub mod actor;
pub mod policy;
pub mod resource;

pub use action::Action;
pub use actor::{Actor, Scope};
pub use resource::{Resource, StrydeView};

use std::collections::HashMap;

use uuid::Uuid;

use crate::domain::OrgRole;

/// Relationships resolved for the request.
///
/// Deliberately a small map rather than a database handle: the policy stays a
/// pure function, which is what makes it exhaustively testable. The caller reads
/// the memberships relevant to the request — usually one — and hands them over.
///
/// The context also records *whose* memberships these are, and `authorize`
/// refuses to run when that disagrees with the actor. Without that check, a
/// handler that resolved memberships for the wrong user would silently grant
/// that user's access — the mistake would look like working code.
#[derive(Debug, Clone, Default)]
pub struct AuthzContext {
    for_user: Option<Uuid>,
    memberships: HashMap<Uuid, OrgRole>,
}

impl AuthzContext {
    /// A context for nobody: used for unauthenticated requests and for the
    /// scheduler, neither of which has memberships.
    pub fn anonymous() -> Self {
        Self::default()
    }

    /// A context for one user, who may turn out to belong to nothing.
    pub fn for_user(user_id: Uuid) -> Self {
        Self {
            for_user: Some(user_id),
            memberships: HashMap::new(),
        }
    }

    /// The user whose memberships were resolved, if any.
    pub fn user(&self) -> Option<Uuid> {
        self.for_user
    }

    /// Record the actor's role in one organization.
    #[must_use]
    pub fn with_membership(mut self, organization_id: Uuid, role: OrgRole) -> Self {
        self.memberships.insert(organization_id, role);
        self
    }

    pub fn with_memberships(
        mut self,
        memberships: impl IntoIterator<Item = (Uuid, OrgRole)>,
    ) -> Self {
        self.memberships.extend(memberships);
        self
    }

    /// The actor's role in an organization, if they belong to it.
    ///
    /// `None` means "not a member", which is different from "a member with too
    /// little authority" — the policy reports those differently so a client can
    /// tell "you are not on this team" from "your role is too low".
    pub fn role_in(&self, organization_id: Uuid) -> Option<OrgRole> {
        self.memberships.get(&organization_id).copied()
    }

    pub fn is_member_of(&self, organization_id: Uuid) -> bool {
        self.memberships.contains_key(&organization_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_context_grants_no_membership() {
        let ctx = AuthzContext::anonymous();
        let org = Uuid::now_v7();

        assert_eq!(ctx.user(), None);
        assert_eq!(ctx.role_in(org), None);
        assert!(!ctx.is_member_of(org));
    }

    #[test]
    fn a_user_context_remembers_whose_it_is() {
        let user = Uuid::now_v7();
        let ctx = AuthzContext::for_user(user);

        assert_eq!(ctx.user(), Some(user));
        assert!(
            !ctx.is_member_of(Uuid::now_v7()),
            "belonging to nothing is a valid state"
        );
    }

    #[test]
    fn memberships_are_recorded_per_organization() {
        let alpha = Uuid::now_v7();
        let beta = Uuid::now_v7();

        let ctx = AuthzContext::for_user(Uuid::now_v7())
            .with_membership(alpha, OrgRole::Owner)
            .with_membership(beta, OrgRole::Member);

        assert_eq!(ctx.role_in(alpha), Some(OrgRole::Owner));
        assert_eq!(ctx.role_in(beta), Some(OrgRole::Member));
        assert!(!ctx.is_member_of(Uuid::now_v7()));
    }
}
