//! Who is acting.
//!
//! The actor is produced once by authentication middleware and passed to every
//! service call. Services never read a token, and a client never supplies its
//! own roles — a claim the server cannot verify is not authority.

use uuid::Uuid;

use crate::domain::PlatformRole;

/// An authenticated or anonymous principal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    /// No credentials presented. Public reads only.
    Anonymous,

    User {
        id: Uuid,
        platform_role: PlatformRole,
    },

    /// A machine actor. Phase 1 does not issue agent tokens, but the variant
    /// exists — and is handled by the policy — so that adding agents is a
    /// feature, not an authority hole.
    Agent {
        id: Uuid,
        /// The user the agent belongs to. An agent never exceeds its owner.
        owner_id: Uuid,
        owner_role: PlatformRole,
        /// The actions this token was minted for. Required in addition to the
        /// owner's authority, never instead of it.
        scopes: Vec<Scope>,
    },

    /// The platform itself, for scheduled work.
    ///
    /// Exists so a deadline-driven expiry is attributable rather than anonymous.
    System,
}

impl Actor {
    pub fn user(id: Uuid, platform_role: PlatformRole) -> Self {
        Actor::User { id, platform_role }
    }

    pub fn agent(id: Uuid, owner_id: Uuid, owner_role: PlatformRole, scopes: Vec<Scope>) -> Self {
        Actor::Agent {
            id,
            owner_id,
            owner_role,
            scopes,
        }
    }

    pub fn id(&self) -> Option<Uuid> {
        match self {
            Actor::Anonymous | Actor::System => None,
            Actor::User { id, .. } => Some(*id),
            Actor::Agent { id, .. } => Some(*id),
        }
    }

    /// The user whose authority this actor carries, if any.
    pub fn acting_user(&self) -> Option<Uuid> {
        match self {
            Actor::User { id, .. } => Some(*id),
            Actor::Agent { owner_id, .. } => Some(*owner_id),
            Actor::Anonymous | Actor::System => None,
        }
    }

    pub fn is_anonymous(&self) -> bool {
        matches!(self, Actor::Anonymous)
    }

    pub fn is_platform_admin(&self) -> bool {
        match self {
            Actor::User { platform_role, .. } => *platform_role == PlatformRole::Admin,
            Actor::Agent { owner_role, .. } => *owner_role == PlatformRole::Admin,
            Actor::Anonymous | Actor::System => false,
        }
    }

    pub fn is_system(&self) -> bool {
        matches!(self, Actor::System)
    }

    /// A description for logs and audit records.
    pub fn descriptor(&self) -> String {
        match self {
            Actor::Anonymous => "anonymous".to_string(),
            Actor::User { id, .. } => format!("user:{id}"),
            Actor::Agent { id, .. } => format!("agent:{id}"),
            Actor::System => "system".to_string(),
        }
    }
}

/// A capability an agent token was minted for.
///
/// The value is the same string as the action it authorises, so a scope and an
/// action cannot drift apart.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Scope(String);

impl Scope {
    /// The scope that authorises an action. One action, one scope — a token
    /// cannot be granted a bundle whose contents are not visible at the call
    /// site.
    pub fn for_action(action: super::action::Action) -> Self {
        Self(action.as_str().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<super::action::Action> for Scope {
    fn from(action: super::action::Action) -> Self {
        Scope::for_action(action)
    }
}

impl std::fmt::Display for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::action::Action;

    #[test]
    fn an_agent_carries_its_owners_authority() {
        let owner = Uuid::now_v7();
        let actor = Actor::agent(Uuid::now_v7(), owner, PlatformRole::User, vec![]);

        assert_eq!(actor.acting_user(), Some(owner));
        assert!(!actor.is_platform_admin());
    }

    #[test]
    fn a_platform_admin_is_recognised_through_an_agent() {
        let actor = Actor::agent(Uuid::now_v7(), Uuid::now_v7(), PlatformRole::Admin, vec![]);

        assert!(actor.is_platform_admin());
    }

    #[test]
    fn anonymous_and_system_are_distinguishable_from_users() {
        assert!(Actor::Anonymous.is_anonymous());
        assert_eq!(Actor::Anonymous.id(), None);
        assert!(Actor::System.is_system());
        assert_eq!(Actor::System.acting_user(), None);
        assert!(!Actor::System.is_platform_admin(), "system is not an admin");
    }

    #[test]
    fn a_scope_is_named_after_the_action_it_grants() {
        let scope = Scope::for_action(Action::StrydePublish);

        assert_eq!(scope.as_str(), Action::StrydePublish.as_str());
        assert_eq!(scope.as_str(), "stryde.publish");
    }

    #[test]
    fn descriptors_identify_the_actor_for_audit() {
        let id = Uuid::now_v7();
        assert_eq!(Actor::Anonymous.descriptor(), "anonymous");
        assert_eq!(Actor::System.descriptor(), "system");
        assert_eq!(
            Actor::user(id, PlatformRole::User).descriptor(),
            format!("user:{id}")
        );
        assert_eq!(
            Actor::agent(id, Uuid::now_v7(), PlatformRole::User, vec![]).descriptor(),
            format!("agent:{id}")
        );
    }
}
