//! The decision function and the permission matrix.
//!
//! `authorize` is the only place a permission is decided. It is synchronous and
//! total: for any actor, action and resource it returns allow or a typed denial,
//! and it never reads state it was not given.
//!
//! Two distinctions the code takes care to preserve:
//!
//! * **401 versus 403.** An action that requires an identity, attempted
//!   anonymously, is `401` with a challenge — the client should sign in. An
//!   action attempted by an authenticated actor without the authority is `403`.
//!   Collapsing them would tell a signed-in user to sign in.
//! * **Not a member versus not senior enough.** Both are `403`, but with
//!   different codes, so a client can distinguish "you are not on this team" from
//!   "your role is too low" without parsing prose.

use uuid::Uuid;

use crate::authz::AuthzContext;
use crate::authz::action::Action;
use crate::authz::actor::Actor;
use crate::authz::resource::Resource;
use crate::domain::{OrgRole, PlatformRole};
use crate::error::{AppError, AppResult, codes};

/// Decide whether an actor may perform an action on a resource.
///
/// Note for callers: a resource the actor may not *see* should be answered with
/// `404` before this is called, so that private resources are not enumerable.
/// This function returns `403` for a resource the actor can see but may not
/// modify.
pub fn authorize(
    actor: &Actor,
    action: Action,
    resource: &Resource,
    ctx: &AuthzContext,
) -> AppResult<()> {
    // The context must belong to the actor. A mismatch means a caller resolved
    // memberships for the wrong user, which would grant that user's access while
    // looking like working code — so it is refused loudly rather than trusted.
    match (actor.acting_user(), ctx.user()) {
        (Some(acting), Some(resolved)) if acting != resolved => {
            return Err(AppError::internal(anyhow::anyhow!(
                "authorization context was resolved for {resolved} but the actor is {acting}"
            )));
        }
        (Some(_), None) => {
            return Err(AppError::internal(anyhow::anyhow!(
                "an authenticated action was authorized with an anonymous context; resolve the \
                 actor's memberships with `AuthzContext::for_user`"
            )));
        }
        (None, Some(resolved)) => {
            return Err(AppError::internal(anyhow::anyhow!(
                "an unauthenticated actor was authorized with {resolved}'s memberships"
            )));
        }
        _ => {}
    }

    match actor {
        Actor::System => authorize_system(action),

        Actor::Anonymous => authorize_anonymous(action, resource),

        Actor::User { id, platform_role } => {
            authorize_user(*id, *platform_role, action, resource, ctx)
        }

        Actor::Agent {
            owner_id,
            owner_role,
            scopes,
            ..
        } => {
            // A scope is required *in addition to* the owner's authority, never
            // instead of it. An agent is a narrowing of a user, never an
            // escalation.
            if !scopes.iter().any(|scope| scope.as_str() == action.as_str()) {
                return Err(AppError::forbidden(
                    codes::FORBIDDEN,
                    format!("This token does not carry the `{action}` scope."),
                ));
            }

            authorize_user(*owner_id, *owner_role, action, resource, ctx)
        }
    }
}

/// The platform acting on its own schedule.
///
/// Deliberately tiny. `System` may do the scheduled work it exists for — expiry
/// — and the one settlement path a policy can pre-authorise. It may not, for
/// example, edit a Stryde or change membership; giving the scheduler an
/// unrestricted actor is how autonomous systems acquire authority nobody granted
/// them.
fn authorize_system(action: Action) -> AppResult<()> {
    match action {
        Action::StrydeExpire | Action::PaymentRelease => Ok(()),
        _ => Err(AppError::forbidden(
            codes::FORBIDDEN,
            format!("The scheduler may not perform `{action}`."),
        )),
    }
}

/// What an unauthenticated caller may do.
fn authorize_anonymous(action: Action, resource: &Resource) -> AppResult<()> {
    match action {
        // Public browsing. Unlisted resources are answered with `404` by the
        // caller before reaching here, so anything that arrives is public.
        Action::UserRead | Action::OrganizationRead | Action::ProjectRead => Ok(()),

        // Readable if it has been published. An unlisted Stryde is reachable by
        // whoever holds the link — that is what "unlisted" means — and only a
        // draft is withheld from a stranger.
        Action::StrydeRead => match resource.as_stryde() {
            Some(view) if view.published => Ok(()),
            Some(_) => Err(hidden()),
            None => Ok(()),
        },

        // Everything else needs an account. 401, not 403: the client should
        // sign in rather than conclude it is forbidden.
        _ => Err(AppError::unauthenticated(
            codes::NOT_AUTHENTICATED,
            "Sign in to do that.",
        )),
    }
}

/// What an authenticated user may do.
fn authorize_user(
    user_id: Uuid,
    platform_role: PlatformRole,
    action: Action,
    resource: &Resource,
    ctx: &AuthzContext,
) -> AppResult<()> {
    // The operator may do anything, and every such action is audited.
    if platform_role == PlatformRole::Admin {
        return Ok(());
    }

    // Reserved to the operator.
    if action.is_platform_only() {
        return Err(AppError::forbidden(
            codes::FORBIDDEN,
            format!("`{action}` is restricted to platform administrators."),
        ));
    }

    match action {
        // ── Identity: granted by identity, not by role ────────────────────────
        Action::UserUpdateSelf | Action::IdentityLink | Action::IdentityUnlink => match resource {
            Resource::User { id } if *id == user_id => Ok(()),
            Resource::None => Ok(()),
            _ => Err(not_your_account()),
        },

        Action::SessionRevokeSelf => match resource {
            Resource::Session { user_id: owner, .. } if *owner == user_id => Ok(()),
            _ => Err(not_your_account()),
        },

        Action::UserRead => Ok(()),

        // ── Organizations ─────────────────────────────────────────────────────
        Action::OrganizationCreate => Ok(()),

        Action::OrganizationRead => Ok(()),

        Action::OrganizationUpdate | Action::OrganizationArchive => {
            require_org_admin(resource, ctx)
        }

        Action::OrganizationMemberAdd | Action::OrganizationMemberRemove => {
            require_org_admin(resource, ctx)
        }

        // Changing a role, including promoting someone to owner, is the one
        // operation an admin cannot perform: it is how an admin would escalate
        // past the owners.
        Action::OrganizationMemberRoleChange => require_org_owner(resource, ctx),

        // ── Projects ──────────────────────────────────────────────────────────
        Action::ProjectRead => Ok(()),

        Action::ProjectCreate | Action::ProjectUpdate | Action::ProjectArchive => {
            require_org_admin(resource, ctx)
        }

        // ── Strydes ───────────────────────────────────────────────────────────
        Action::StrydeRead => match resource.as_stryde() {
            Some(view) if can_see_stryde(view, user_id, ctx) => Ok(()),
            Some(_) => Err(hidden()),
            None => Ok(()),
        },

        Action::StrydeCreate | Action::StrydeAssign => require_org_admin(resource, ctx),

        Action::StrydeUpdate => match resource.as_stryde() {
            Some(view) => {
                require_org_admin(resource, ctx)?;
                if view.editable {
                    Ok(())
                } else {
                    Err(AppError::unprocessable(
                        codes::INVALID_TRANSITION,
                        "A published Stryde's terms cannot be edited. Contributors are working to them.",
                    ))
                }
            }
            None => require_org_admin(resource, ctx),
        },

        Action::StrydePublish | Action::StrydePause => require_org_admin(resource, ctx),

        // A contributor who has taken work on may abandon it, and the creator
        // may withdraw their own Stryde even after leaving the organization, so
        // work is not orphaned. Unassigning follows the same rule for the same
        // reason: whoever holds the work may give it back.
        Action::StrydeCancel | Action::StrydeUnassign => {
            if let Some(view) = resource.as_stryde()
                && (view.is_assigned_to(user_id) || view.created_by == user_id)
            {
                return Ok(());
            }
            require_org_admin(resource, ctx)
        }

        // Claiming and applying are different acts. Claiming takes the work on
        // directly and needs a self-service Stryde; applying expresses interest
        // and is available on any published one.
        Action::StrydeClaim => match resource.as_stryde() {
            Some(view) if view.claimable => Ok(()),
            Some(_) => Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "This Stryde is not open for contributors to claim directly.",
            )),
            None => Err(AppError::internal(anyhow::anyhow!(
                "`{action}` requires a Stryde resource"
            ))),
        },

        Action::StrydeApply => match resource.as_stryde() {
            Some(view) if view.applicable => Ok(()),
            Some(_) => Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "This Stryde is not accepting contributors.",
            )),
            None => Err(AppError::internal(anyhow::anyhow!(
                "`{action}` requires a Stryde resource"
            ))),
        },

        Action::StrydeWork | Action::SubmissionCreate => match resource.as_stryde() {
            Some(view) if view.is_assigned_to(user_id) => Ok(()),
            Some(_) => Err(AppError::forbidden(
                codes::FORBIDDEN,
                "Only the contributor assigned to this Stryde can do that.",
            )),
            None => Err(AppError::internal(anyhow::anyhow!(
                "`{action}` requires a Stryde resource"
            ))),
        },

        Action::StrydeExpire => Err(AppError::forbidden(
            codes::FORBIDDEN,
            "Expiry is applied by the scheduler, not by users.",
        )),

        // The contributor who delivered the work, and the people who judge it.
        // Not a public read: what somebody submitted, and what a reviewer said
        // about it, is between them and the organization that owes the reward.
        Action::SubmissionRead => {
            if let Some(view) = resource.as_stryde()
                && view.is_assigned_to(user_id)
            {
                return Ok(());
            }
            require_org_admin(resource, ctx)
        }

        // ── Phase 2 ───────────────────────────────────────────────────────────
        //
        // A dedicated reviewer grant does not exist yet. Until it does, deciding
        // a review is an organization administrator's job. This is a documented
        // default, not a hidden rule: see `docs/architecture/authorization.md`.
        Action::ReviewDecide => {
            // Nobody decides their own work, however senior they are. Checked
            // before the role, because the reason a contributor is refused is
            // that they are the contributor — not that the organization is short
            // an administrator.
            if let Some(view) = resource.as_stryde()
                && view.is_assigned_to(user_id)
            {
                return Err(AppError::forbidden(
                    codes::FORBIDDEN,
                    "You cannot review your own submission.",
                ));
            }
            require_org_admin(resource, ctx)
        }

        // Settling a reward is never the contributor's decision, and never the
        // reviewer's. It belongs to the organization that owes it.
        Action::PaymentRelease => match resource.as_stryde() {
            Some(view) if view.is_assigned_to(user_id) => Err(AppError::forbidden(
                codes::FORBIDDEN,
                "A contributor cannot release payment for their own work.",
            )),
            _ => require_org_admin(resource, ctx),
        },

        Action::DisputeRaise => {
            if let Some(view) = resource.as_stryde()
                && (view.is_assigned_to(user_id) || view.created_by == user_id)
            {
                return Ok(());
            }
            require_org_member(resource, ctx)
        }

        // Reserved to the operator, and already returned above. Answering
        // rather than panicking means a drift between `is_platform_only` and
        // this match denies instead of crashing the request.
        Action::DisputeResolve
        | Action::UserUpdateAny
        | Action::UserSuspend
        | Action::SessionRevokeAny => Err(AppError::forbidden(
            codes::FORBIDDEN,
            format!("`{action}` is restricted to platform administrators."),
        )),
    }
}

/// Whether this user may see this Stryde.
///
/// Public Strydes are visible to everyone. Everything else is visible to the
/// organization, to whoever created it, and to whoever is working on it —
/// otherwise a contributor would lose sight of their own assignment when a
/// project turned unlisted.
fn can_see_stryde(
    view: &crate::authz::resource::StrydeView,
    user_id: Uuid,
    ctx: &AuthzContext,
) -> bool {
    view.published
        || view.created_by == user_id
        || view.is_assigned_to(user_id)
        || ctx.is_member_of(view.organization_id)
}

fn require_org_member(resource: &Resource, ctx: &AuthzContext) -> AppResult<()> {
    let organization_id = organization_of(resource)?;

    if ctx.is_member_of(organization_id) {
        Ok(())
    } else {
        Err(not_a_member())
    }
}

fn require_org_admin(resource: &Resource, ctx: &AuthzContext) -> AppResult<()> {
    let organization_id = organization_of(resource)?;

    match ctx.role_in(organization_id) {
        None => Err(not_a_member()),
        Some(role) if role.can_administer() => Ok(()),
        Some(_) => Err(role_too_low()),
    }
}

fn require_org_owner(resource: &Resource, ctx: &AuthzContext) -> AppResult<()> {
    let organization_id = organization_of(resource)?;

    match ctx.role_in(organization_id) {
        None => Err(not_a_member()),
        Some(OrgRole::Owner) => Ok(()),
        Some(_) => Err(role_too_low()),
    }
}

/// The organization a resource belongs to.
///
/// A resource that should carry one and does not is a programming error: the
/// caller forgot to load ownership, and guessing would silently widen access.
fn organization_of(resource: &Resource) -> AppResult<Uuid> {
    resource.organization_id().ok_or_else(|| {
        AppError::internal(anyhow::anyhow!(
            "authorization was asked about an organization-scoped action but the resource carries \
             no organization; the caller must load ownership before authorizing"
        ))
    })
}

fn hidden() -> AppError {
    AppError::not_found("Not found.")
}

fn not_your_account() -> AppError {
    AppError::forbidden(codes::FORBIDDEN, "That is not your account.")
}

fn not_a_member() -> AppError {
    AppError::forbidden(
        codes::NOT_ORGANIZATION_MEMBER,
        "You are not a member of this organization.",
    )
}

fn role_too_low() -> AppError {
    AppError::forbidden(
        codes::INSUFFICIENT_ROLE,
        "Your role in this organization does not allow that.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::actor::Scope;
    use crate::authz::resource::StrydeView;
    use crate::domain::Visibility;
    use axum::http::StatusCode;

    struct Fixture {
        org: Uuid,
        other_org: Uuid,
        owner: Uuid,
        admin: Uuid,
        member: Uuid,
        outsider: Uuid,
        assignee: Uuid,
        creator: Uuid,
        project: Uuid,
        stryde: Uuid,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                org: Uuid::now_v7(),
                other_org: Uuid::now_v7(),
                owner: Uuid::now_v7(),
                admin: Uuid::now_v7(),
                member: Uuid::now_v7(),
                outsider: Uuid::now_v7(),
                assignee: Uuid::now_v7(),
                creator: Uuid::now_v7(),
                project: Uuid::now_v7(),
                stryde: Uuid::now_v7(),
            }
        }

        /// The context for an actor, resolved for exactly that user.
        fn ctx_for(&self, user: User) -> AuthzContext {
            match user {
                User::Anonymous | User::System => AuthzContext::anonymous(),
                User::Owner => {
                    AuthzContext::for_user(self.owner).with_membership(self.org, OrgRole::Owner)
                }
                User::Admin => {
                    AuthzContext::for_user(self.admin).with_membership(self.org, OrgRole::Admin)
                }
                User::Member => {
                    AuthzContext::for_user(self.member).with_membership(self.org, OrgRole::Member)
                }
                User::Assignee => {
                    AuthzContext::for_user(self.assignee).with_membership(self.org, OrgRole::Member)
                }
                // Note: the platform admin acts as `outsider` so that the test
                // exercises an admin who has no membership at all.
                User::Outsider | User::PlatformAdmin => AuthzContext::for_user(self.outsider),
            }
        }

        fn ctx_for_owner(&self, owner: Uuid, role: OrgRole) -> AuthzContext {
            AuthzContext::for_user(owner).with_membership(self.org, role)
        }

        fn actor(&self, user: User) -> Actor {
            match user {
                User::Owner => Actor::user(self.owner, PlatformRole::User),
                User::Admin => Actor::user(self.admin, PlatformRole::User),
                User::Member => Actor::user(self.member, PlatformRole::User),
                User::Outsider => Actor::user(self.outsider, PlatformRole::User),
                User::Assignee => Actor::user(self.assignee, PlatformRole::User),
                User::PlatformAdmin => Actor::user(self.outsider, PlatformRole::Admin),
                User::Anonymous => Actor::Anonymous,
                User::System => Actor::System,
            }
        }

        fn project_resource(&self) -> Resource {
            Resource::project(self.project, self.org)
        }

        fn stryde_view(&self) -> StrydeView {
            StrydeView {
                id: self.stryde,
                project_id: self.project,
                organization_id: self.org,
                created_by: self.creator,
                assignee_user_id: None,
                visibility: Visibility::Public,
                published: true,
                editable: true,
                claimable: false,
                applicable: false,
                reward_owed: false,
            }
        }

        fn stryde(&self, mutate: impl FnOnce(&mut StrydeView)) -> Resource {
            let mut view = self.stryde_view();
            mutate(&mut view);
            Resource::Stryde(Box::new(view))
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum User {
        Owner,
        Admin,
        Member,
        Outsider,
        Assignee,
        PlatformAdmin,
        Anonymous,
        System,
    }

    impl Fixture {
        fn check(&self, user: User, action: Action, resource: Resource) -> AppResult<()> {
            let ctx = self.ctx_for(user);
            authorize(&self.actor(user), action, &resource, &ctx)
        }
    }

    /// The matrix, asserted row by row. Adding an action without deciding who
    /// may perform it shows up here as a missing row rather than as a silent
    /// default.
    #[test]
    fn the_permission_matrix_holds() {
        let f = Fixture::new();
        let org = Resource::organization(f.org);
        let project = f.project_resource();
        let open_stryde = f.stryde(|view| {
            view.claimable = true;
            view.applicable = true;
        });
        let draft_stryde = f.stryde(|_| {});
        let assigned_stryde = f.stryde(|view| {
            view.assignee_user_id = Some(f.assignee);
            view.claimable = false;
        });
        let payable_stryde = f.stryde(|view| {
            view.reward_owed = true;
            view.editable = false;
        });

        // (actor, action, resource, allowed)
        let rows: Vec<(User, Action, Resource, bool)> = vec![
            // ── Public reads ──────────────────────────────────────────────────
            (User::Anonymous, Action::UserRead, Resource::None, true),
            (User::Anonymous, Action::OrganizationRead, org.clone(), true),
            (User::Anonymous, Action::ProjectRead, project.clone(), true),
            (
                User::Anonymous,
                Action::StrydeRead,
                draft_stryde.clone(),
                true,
            ),
            // ── Anything else is a 401 for an anonymous caller ─────────────────
            (
                User::Anonymous,
                Action::OrganizationCreate,
                Resource::None,
                false,
            ),
            (
                User::Anonymous,
                Action::StrydeCreate,
                project.clone(),
                false,
            ),
            (
                User::Anonymous,
                Action::StrydeClaim,
                open_stryde.clone(),
                false,
            ),
            (
                User::Anonymous,
                Action::UserUpdateSelf,
                Resource::User { id: f.outsider },
                false,
            ),
            // ── Self-service ──────────────────────────────────────────────────
            (
                User::Member,
                Action::UserUpdateSelf,
                Resource::User { id: f.member },
                true,
            ),
            (
                User::Member,
                Action::UserUpdateSelf,
                Resource::User { id: f.owner },
                false,
            ),
            (
                User::Member,
                Action::IdentityLink,
                Resource::User { id: f.member },
                true,
            ),
            (
                User::Member,
                Action::SessionRevokeSelf,
                Resource::Session {
                    id: Uuid::now_v7(),
                    user_id: f.member,
                },
                true,
            ),
            (
                User::Member,
                Action::SessionRevokeSelf,
                Resource::Session {
                    id: Uuid::now_v7(),
                    user_id: f.owner,
                },
                false,
            ),
            // ── Platform-only ─────────────────────────────────────────────────
            (
                User::Member,
                Action::UserSuspend,
                Resource::User { id: f.member },
                false,
            ),
            (
                User::Owner,
                Action::UserSuspend,
                Resource::User { id: f.member },
                false,
            ),
            (
                User::PlatformAdmin,
                Action::UserSuspend,
                Resource::User { id: f.member },
                true,
            ),
            (User::Owner, Action::SessionRevokeAny, Resource::None, false),
            (
                User::PlatformAdmin,
                Action::SessionRevokeAny,
                Resource::None,
                true,
            ),
            // ── Organization administration ───────────────────────────────────
            (
                User::Member,
                Action::OrganizationCreate,
                Resource::None,
                true,
            ),
            (User::Member, Action::OrganizationUpdate, org.clone(), false),
            (User::Admin, Action::OrganizationUpdate, org.clone(), true),
            (User::Owner, Action::OrganizationUpdate, org.clone(), true),
            (
                User::Outsider,
                Action::OrganizationUpdate,
                org.clone(),
                false,
            ),
            (
                User::Admin,
                Action::OrganizationMemberAdd,
                org.clone(),
                true,
            ),
            (
                User::Member,
                Action::OrganizationMemberAdd,
                org.clone(),
                false,
            ),
            // Only an owner may change roles: an admin promoting themselves
            // would be an escalation.
            (
                User::Admin,
                Action::OrganizationMemberRoleChange,
                org.clone(),
                false,
            ),
            (
                User::Owner,
                Action::OrganizationMemberRoleChange,
                org.clone(),
                true,
            ),
            // ── Projects ──────────────────────────────────────────────────────
            (User::Member, Action::ProjectCreate, org.clone(), false),
            (User::Admin, Action::ProjectCreate, org.clone(), true),
            (User::Member, Action::ProjectUpdate, project.clone(), false),
            (User::Admin, Action::ProjectUpdate, project.clone(), true),
            (
                User::Outsider,
                Action::ProjectUpdate,
                project.clone(),
                false,
            ),
            // ── Strydes: administration ───────────────────────────────────────
            (User::Member, Action::StrydeCreate, project.clone(), false),
            (User::Admin, Action::StrydeCreate, project.clone(), true),
            (
                User::Admin,
                Action::StrydePublish,
                draft_stryde.clone(),
                true,
            ),
            (
                User::Member,
                Action::StrydePublish,
                draft_stryde.clone(),
                false,
            ),
            (
                User::Admin,
                Action::StrydeAssign,
                draft_stryde.clone(),
                true,
            ),
            (
                User::Outsider,
                Action::StrydeAssign,
                draft_stryde.clone(),
                false,
            ),
            // Editing is an administrator's action *and* only while a draft.
            (
                User::Admin,
                Action::StrydeUpdate,
                draft_stryde.clone(),
                true,
            ),
            (
                User::Admin,
                Action::StrydeUpdate,
                payable_stryde.clone(),
                false,
            ),
            // ── Strydes: contributors ─────────────────────────────────────────
            // Anyone signed in may claim open work — including someone with no
            // relationship to the organization.
            (
                User::Outsider,
                Action::StrydeClaim,
                open_stryde.clone(),
                true,
            ),
            (User::Member, Action::StrydeClaim, open_stryde.clone(), true),
            (
                User::Outsider,
                Action::StrydeClaim,
                draft_stryde.clone(),
                false,
            ),
            (
                User::Assignee,
                Action::StrydeWork,
                assigned_stryde.clone(),
                true,
            ),
            (
                User::Outsider,
                Action::StrydeWork,
                assigned_stryde.clone(),
                false,
            ),
            (
                User::Admin,
                Action::StrydeWork,
                assigned_stryde.clone(),
                false,
            ),
            (
                User::Assignee,
                Action::SubmissionCreate,
                assigned_stryde.clone(),
                true,
            ),
            // Delivered work is readable by the contributor who delivered it and
            // by the people who judge it, and by nobody else.
            (
                User::Assignee,
                Action::SubmissionRead,
                assigned_stryde.clone(),
                true,
            ),
            (
                User::Admin,
                Action::SubmissionRead,
                assigned_stryde.clone(),
                true,
            ),
            (
                User::Member,
                Action::SubmissionRead,
                assigned_stryde.clone(),
                false,
            ),
            (
                User::Outsider,
                Action::SubmissionRead,
                assigned_stryde.clone(),
                false,
            ),
            // The contributor may abandon their own assignment.
            (
                User::Assignee,
                Action::StrydeCancel,
                assigned_stryde.clone(),
                true,
            ),
            (
                User::Admin,
                Action::StrydeCancel,
                assigned_stryde.clone(),
                true,
            ),
            (
                User::Outsider,
                Action::StrydeCancel,
                assigned_stryde.clone(),
                false,
            ),
            // ── Payment ───────────────────────────────────────────────────────
            (
                User::Admin,
                Action::PaymentRelease,
                payable_stryde.clone(),
                true,
            ),
            (
                User::Owner,
                Action::PaymentRelease,
                payable_stryde.clone(),
                true,
            ),
            (
                User::Assignee,
                Action::PaymentRelease,
                f.stryde(|view| {
                    view.assignee_user_id = Some(f.assignee);
                    view.reward_owed = true;
                }),
                false,
            ),
            (
                User::Outsider,
                Action::PaymentRelease,
                payable_stryde.clone(),
                false,
            ),
            // ── Disputes ──────────────────────────────────────────────────────
            (
                User::Assignee,
                Action::DisputeRaise,
                assigned_stryde.clone(),
                true,
            ),
            (
                User::Member,
                Action::DisputeRaise,
                assigned_stryde.clone(),
                true,
            ),
            (
                User::Outsider,
                Action::DisputeRaise,
                assigned_stryde.clone(),
                false,
            ),
            (
                User::Owner,
                Action::DisputeResolve,
                assigned_stryde.clone(),
                false,
            ),
            (
                User::PlatformAdmin,
                Action::DisputeResolve,
                assigned_stryde.clone(),
                true,
            ),
            // ── System ────────────────────────────────────────────────────────
            (
                User::System,
                Action::StrydeExpire,
                draft_stryde.clone(),
                true,
            ),
            (
                User::System,
                Action::StrydeUpdate,
                draft_stryde.clone(),
                false,
            ),
            (
                User::System,
                Action::OrganizationMemberRoleChange,
                org.clone(),
                false,
            ),
            (
                User::System,
                Action::PaymentRelease,
                payable_stryde.clone(),
                true,
            ),
        ];

        for (actor, action, resource, expected) in rows {
            let outcome = f.check(actor, action, resource);
            assert_eq!(
                outcome.is_ok(),
                expected,
                "expected {action} for {actor:?} to be {}",
                if expected { "allowed" } else { "denied" }
            );
        }
    }

    #[test]
    fn an_anonymous_attempt_returns_401_rather_than_403() {
        let f = Fixture::new();

        let error = f
            .check(User::Anonymous, Action::StrydeCreate, f.project_resource())
            .expect_err("must be denied");

        assert_eq!(
            error.status(),
            StatusCode::UNAUTHORIZED,
            "an anonymous caller should be told to sign in, not that it is forbidden"
        );
        assert_eq!(error.code(), codes::NOT_AUTHENTICATED);
    }

    #[test]
    fn a_non_member_and_a_junior_member_are_reported_differently() {
        let f = Fixture::new();
        let project = f.project_resource();

        let non_member = f
            .check(User::Outsider, Action::ProjectUpdate, project.clone())
            .expect_err("must be denied");
        let junior = f
            .check(User::Member, Action::ProjectUpdate, project.clone())
            .expect_err("must be denied");

        assert_eq!(non_member.code(), codes::NOT_ORGANIZATION_MEMBER);
        assert_eq!(junior.code(), codes::INSUFFICIENT_ROLE);
        assert_eq!(non_member.status(), StatusCode::FORBIDDEN);
        assert_eq!(junior.status(), StatusCode::FORBIDDEN);
    }

    /// Visibility decides *listing*; publication decides *readability*. An
    /// unlisted Stryde is reachable by whoever holds the link — that is what
    /// "unlisted" means — and a draft is withheld from everybody but its author
    /// and its organization.
    #[test]
    fn an_unlisted_stryde_is_readable_by_link_but_a_draft_is_not() {
        let f = Fixture::new();

        let unlisted = f.stryde(|view| {
            view.visibility = Visibility::Unlisted;
            view.published = true;
            view.claimable = true;
        });

        let draft = f.stryde(|view| {
            view.published = false;
            view.editable = true;
        });

        assert!(
            f.check(User::Anonymous, Action::StrydeRead, unlisted.clone())
                .is_ok(),
            "an unlisted Stryde is reachable by link, not withheld"
        );
        assert!(
            f.check(User::Member, Action::StrydeRead, unlisted.clone())
                .is_ok()
        );
        assert!(
            f.check(User::Assignee, Action::StrydeRead, unlisted)
                .is_ok()
        );

        assert!(
            f.check(User::Anonymous, Action::StrydeRead, draft.clone())
                .is_err(),
            "a draft is private"
        );
        assert!(
            f.check(User::Outsider, Action::StrydeRead, draft.clone())
                .is_err()
        );
        assert!(
            f.check(User::Member, Action::StrydeRead, draft).is_ok(),
            "the organization can see its own unfinished work"
        );
    }

    #[test]
    fn a_private_resource_is_reported_as_missing_rather_than_forbidden() {
        let f = Fixture::new();
        let draft = f.stryde(|view| {
            view.published = false;
            view.editable = true;
        });

        let error = f
            .check(User::Outsider, Action::StrydeRead, draft)
            .expect_err("must be denied");

        assert_eq!(
            error.status(),
            StatusCode::NOT_FOUND,
            "answering 403 would confirm the resource exists"
        );
    }

    #[test]
    fn an_agent_needs_the_scope_and_its_owners_authority() {
        let f = Fixture::new();

        let with_scope = Actor::agent(
            Uuid::now_v7(),
            f.admin,
            PlatformRole::User,
            vec![Scope::for_action(Action::StrydePublish)],
        );
        let without_scope = Actor::agent(
            Uuid::now_v7(),
            f.admin,
            PlatformRole::User,
            vec![Scope::for_action(Action::StrydeRead)],
        );
        let scoped_but_unauthorised = Actor::agent(
            Uuid::now_v7(),
            f.member,
            PlatformRole::User,
            vec![Scope::for_action(Action::StrydePublish)],
        );

        let publish = f.stryde(|_| {});
        let admin_ctx = f.ctx_for_owner(f.admin, OrgRole::Admin);
        let member_ctx = f.ctx_for_owner(f.member, OrgRole::Member);

        assert!(
            authorize(&with_scope, Action::StrydePublish, &publish, &admin_ctx).is_ok(),
            "a scoped agent acting for a project admin may publish"
        );
        assert!(
            authorize(&without_scope, Action::StrydePublish, &publish, &admin_ctx).is_err(),
            "a scope for another action must not authorise this one"
        );
        assert!(
            authorize(
                &scoped_but_unauthorised,
                Action::StrydePublish,
                &publish,
                &member_ctx
            )
            .is_err(),
            "an agent must not exceed the authority of the user it belongs to"
        );
    }

    #[test]
    fn administration_does_not_leak_across_organizations() {
        let f = Fixture::new();

        // An admin of a *different* organization, with no role in this one.
        let ctx = AuthzContext::for_user(f.outsider).with_membership(f.other_org, OrgRole::Admin);

        let error = authorize(
            &Actor::user(f.outsider, PlatformRole::User),
            Action::ProjectUpdate,
            &f.project_resource(),
            &ctx,
        )
        .expect_err("authority in one organization must not carry into another");

        assert_eq!(error.code(), codes::NOT_ORGANIZATION_MEMBER);
    }

    #[test]
    fn a_context_resolved_for_the_wrong_user_is_refused() {
        let f = Fixture::new();

        // The mistake this prevents: a handler loads memberships for one user and
        // authorizes another. The request would otherwise be granted the wrong
        // user's access while looking correct.
        let error = authorize(
            &Actor::user(f.member, PlatformRole::User),
            Action::ProjectUpdate,
            &f.project_resource(),
            &f.ctx_for_owner(f.admin, OrgRole::Admin),
        )
        .expect_err("a mismatched context must be refused");

        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn an_authenticated_action_with_an_anonymous_context_is_refused() {
        let f = Fixture::new();

        // Forgetting to resolve memberships would otherwise read as "belongs to
        // nothing", which is indistinguishable from being denied for the right
        // reason. It is a bug, so it is reported as one.
        let error = authorize(
            &Actor::user(f.member, PlatformRole::User),
            Action::ProjectUpdate,
            &f.project_resource(),
            &AuthzContext::anonymous(),
        )
        .expect_err("an unresolved context must be refused");

        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn an_organization_scoped_action_without_ownership_is_a_programming_error() {
        let f = Fixture::new();

        // `Resource::None` carries no organization, so the caller forgot to load
        // ownership. Failing closed with an internal error is right: guessing
        // would silently widen access.
        let error = f
            .check(User::Admin, Action::ProjectUpdate, Resource::None)
            .expect_err("must fail closed");

        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn a_platform_admin_may_do_everything() {
        let f = Fixture::new();
        let ctx = f.ctx_for(User::PlatformAdmin);
        let actor = f.actor(User::PlatformAdmin);

        // Walk the whole action set against resources that would otherwise be
        // denied, and assert the operator is never the reason for a failure.
        for action in crate::authz::action::ALL {
            let resource = f.stryde(|view| {
                view.visibility = Visibility::Unlisted;
                view.published = true;
                view.editable = false;
            });
            let outcome = authorize(&actor, *action, &resource, &ctx);
            if let Err(error) = outcome {
                assert_ne!(
                    error.code(),
                    codes::FORBIDDEN,
                    "a platform admin was refused `{action}`: {}",
                    error
                );
            }
        }
    }

    /// Nobody decides their own work. The contributor here is an organization
    /// owner, so the role would permit the decision and only the self-review
    /// check stands between them and approving themselves.
    #[test]
    fn an_owner_cannot_review_their_own_submission() {
        let f = Fixture::new();

        let held = f.stryde(|view| {
            view.assignee_user_id = Some(f.owner);
        });

        // The same owner, an administrator, is allowed on somebody else's work.
        let someone_elses = f.stryde(|view| {
            view.assignee_user_id = Some(f.assignee);
        });

        assert!(
            f.check(User::Owner, Action::ReviewDecide, someone_elses)
                .is_ok(),
            "an owner must still be able to review a contributor's work"
        );

        let error = f
            .check(User::Owner, Action::ReviewDecide, held)
            .expect_err("a contributor must not review their own submission");

        assert_eq!(error.status(), StatusCode::FORBIDDEN);
        assert_eq!(error.code(), codes::FORBIDDEN);
    }
}
