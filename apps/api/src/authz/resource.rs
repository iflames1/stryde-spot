//! What an action is being attempted against.
//!
//! The resource carries the ownership facts the policy needs, resolved by the
//! caller from the row it just read — inside the transaction, so a concurrent
//! reassignment cannot be raced past the check.
//!
//! The Stryde view holds derived flags (`editable`, `claimable`) rather than the
//! status enum, because those flags *are* the rules, and the transition table
//! that defines them lives in the Strydes module. Duplicating the status rules
//! here would mean two places could disagree about whether work is claimable.

use uuid::Uuid;

use crate::domain::Visibility;

/// A resource an action applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    /// An action with no specific target, such as creating an organization.
    None,

    /// A user account.
    User { id: Uuid },

    /// One signed-in session.
    Session { id: Uuid, user_id: Uuid },

    /// An organization.
    Organization { id: Uuid },

    /// A project, and the organization accountable for it.
    Project { id: Uuid, organization_id: Uuid },

    /// A Stryde, with the facts its policy needs.
    Stryde(Box<StrydeView>),
}

impl Resource {
    pub fn organization(id: Uuid) -> Self {
        Resource::Organization { id }
    }

    pub fn project(id: Uuid, organization_id: Uuid) -> Self {
        Resource::Project {
            id,
            organization_id,
        }
    }

    /// The organization accountable for this resource, when there is one.
    ///
    /// Every ownership decision walks to this, which is why it is one function
    /// rather than a match at each call site.
    pub fn organization_id(&self) -> Option<Uuid> {
        match self {
            Resource::Organization { id } => Some(*id),
            Resource::Project {
                organization_id, ..
            } => Some(*organization_id),
            Resource::Stryde(view) => Some(view.organization_id),
            Resource::None | Resource::User { .. } | Resource::Session { .. } => None,
        }
    }

    pub fn as_stryde(&self) -> Option<&StrydeView> {
        match self {
            Resource::Stryde(view) => Some(view),
            _ => None,
        }
    }
}

/// The Stryde facts the policy consults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrydeView {
    pub id: Uuid,
    pub project_id: Uuid,
    pub organization_id: Uuid,
    /// The user who created it. An owner keeps access to their own draft even
    /// after leaving the organization, so that work is not orphaned.
    pub created_by: Uuid,
    pub assignee_user_id: Option<Uuid>,
    pub visibility: Visibility,
    /// Whether the work has been published.
    ///
    /// Distinct from `visibility`, and the distinction is the point: visibility
    /// decides whether a Stryde appears in a *listing*, while publication decides
    /// whether it may be *read at all*. A draft is private; an unlisted Stryde is
    /// reachable by anyone holding the link, which is what "unlisted" means.
    pub published: bool,
    /// True while the definition may still be edited.
    pub editable: bool,
    /// True while a contributor may take the work on themselves. False in
    /// approval-required and invited modes, where intent has to be reviewed.
    pub claimable: bool,
    /// True while a contributor may express interest. Wider than `claimable`:
    /// every published Stryde accepts applications, only an open one accepts a
    /// claim.
    pub applicable: bool,
    /// True once a reward is owed. Gates `PaymentRelease`.
    pub reward_owed: bool,
}

impl StrydeView {
    /// Whether this appears in a public listing.
    pub fn is_listed(&self) -> bool {
        matches!(self.visibility, Visibility::Public)
    }

    pub fn is_assigned_to(&self, user_id: Uuid) -> bool {
        self.assignee_user_id == Some(user_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_stryde() -> StrydeView {
        StrydeView {
            id: Uuid::now_v7(),
            project_id: Uuid::now_v7(),
            organization_id: Uuid::now_v7(),
            created_by: Uuid::now_v7(),
            assignee_user_id: None,
            visibility: Visibility::Public,
            published: false,
            editable: true,
            claimable: false,
            applicable: false,
            reward_owed: false,
        }
    }

    #[test]
    fn every_owned_resource_resolves_to_its_organization() {
        let org = Uuid::now_v7();
        let stryde = StrydeView {
            organization_id: org,
            ..a_stryde()
        };

        assert_eq!(Resource::organization(org).organization_id(), Some(org));
        assert_eq!(
            Resource::project(Uuid::now_v7(), org).organization_id(),
            Some(org)
        );
        assert_eq!(
            Resource::Stryde(Box::new(stryde)).organization_id(),
            Some(org)
        );
    }

    #[test]
    fn resources_without_an_owner_report_none() {
        assert_eq!(Resource::None.organization_id(), None);
        assert_eq!(
            Resource::User { id: Uuid::now_v7() }.organization_id(),
            None
        );
        assert_eq!(
            Resource::Session {
                id: Uuid::now_v7(),
                user_id: Uuid::now_v7()
            }
            .organization_id(),
            None
        );
    }

    #[test]
    fn a_stryde_can_be_applicable_without_being_claimable() {
        let mut stryde = a_stryde();
        stryde.claimable = false;
        stryde.applicable = true;

        assert!(
            !stryde.claimable,
            "approval-required work is not self-claimable"
        );
        assert!(stryde.applicable, "but it still accepts applications");
    }

    #[test]
    fn an_assignment_is_recognised_by_user() {
        let assignee = Uuid::now_v7();
        let stryde = StrydeView {
            assignee_user_id: Some(assignee),
            ..a_stryde()
        };

        assert!(stryde.is_assigned_to(assignee));
        assert!(!stryde.is_assigned_to(Uuid::now_v7()));
    }

    #[test]
    fn listing_and_publication_are_different_questions() {
        let mut stryde = a_stryde();
        assert!(stryde.is_listed());

        stryde.visibility = Visibility::Unlisted;
        assert!(
            !stryde.is_listed(),
            "unlisted work does not appear in a listing"
        );

        // But an unlisted Stryde that is published is still readable by link.
        stryde.published = true;
        assert!(stryde.published);
    }
}
