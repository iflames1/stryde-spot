//! The decision function and the permission matrix.
//!
//! `authorize` is the only place a permission is decided. It is synchronous and
//! total: for any actor, action and resource it returns allow or a typed denial,
//! and it never reads state it was not given.
//!
//! Two distinctions the code takes care to preserve:
//!
//! * **401 versus 403.** An action that requires an identity, attempted
//!   anonymously, is `401` with a challenge. An authenticated actor without the
//!   authority gets `403`.
//! * **Not a member versus not senior enough.** Both are `403`, with different
//!   codes, so a client can distinguish the two without parsing prose.

use uuid::Uuid;

use crate::authz::AuthzContext;
use crate::authz::action::Action;
use crate::authz::actor::Actor;
use crate::authz::resource::{Resource, StrydeView};
use crate::domain::{OrgRole, PlatformRole};
use crate::error::{AppError, AppResult, codes};

/// Decide whether an actor may perform an action on a resource.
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
/// Deliberately tiny: the scheduler may only settle a reward it was asked to
/// settle, and nothing else.
fn authorize_system(action: Action) -> AppResult<()> {
    match action {
        Action::PaymentRelease => Ok(()),
        _ => Err(AppError::forbidden(
            codes::FORBIDDEN,
            format!("The scheduler may not perform `{action}`."),
        )),
    }
}

/// What an unauthenticated caller may do.
fn authorize_anonymous(action: Action, resource: &Resource) -> AppResult<()> {
    match action {
        Action::UserRead | Action::OrganizationRead | Action::ProjectRead => Ok(()),

        // Readable if it has been published. An unlisted Stryde is reachable by
        // whoever holds the link; only a draft is withheld from a stranger.
        Action::StrydeRead => match resource.as_stryde() {
            Some(view) if view.published => Ok(()),
            Some(_) => Err(hidden()),
            None => Ok(()),
        },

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
        Action::OrganizationCreate | Action::OrganizationRead => Ok(()),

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

        // ── Strydes: administration ───────────────────────────────────────────
        Action::StrydeCreate => require_org_admin(resource, ctx),

        Action::StrydePublish | Action::StrydePause => require_org_admin(resource, ctx),

        // The creator may withdraw their own Stryde even after leaving the
        // organization, so work is not orphaned; otherwise an administrator.
        Action::StrydeCancel => {
            if let Some(view) = resource.as_stryde()
                && view.created_by == user_id
            {
                return Ok(());
            }
            require_org_admin(resource, ctx)
        }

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

        Action::StrydeRead => match resource.as_stryde() {
            Some(view) if can_see_stryde(view, user_id, ctx) => Ok(()),
            Some(_) => Err(hidden()),
            None => Ok(()),
        },

        // ── Delivery ──────────────────────────────────────────────────────────
        // Anyone signed in may submit while the work is open. The service adds
        // the preconditions a policy cannot see: a linked payout wallet, evidence
        // for every required condition, and a free place.
        Action::SubmissionCreate => match resource.as_stryde() {
            Some(view) if view.accepts_submissions => Ok(()),
            Some(_) => Err(AppError::unprocessable(
                codes::INVALID_TRANSITION,
                "This Stryde is not accepting submissions right now.",
            )),
            None => Err(AppError::internal(anyhow::anyhow!(
                "`{action}` requires a Stryde resource"
            ))),
        },

        // Delivered work is readable by the contributor who delivered it and by
        // the people who judge it, and by nobody else.
        Action::SubmissionRead => {
            if let Some(view) = resource.as_stryde()
                && view.viewer_is_contributor
            {
                return Ok(());
            }
            require_org_admin(resource, ctx)
        }

        // Nobody decides their own work, however senior they are. Checked before
        // the role so the refusal names the real reason.
        Action::ReviewDecide | Action::PaymentRelease => {
            if let Some(view) = resource.as_stryde()
                && view.viewer_is_contributor
            {
                return Err(AppError::forbidden(
                    codes::FORBIDDEN,
                    "You cannot review or pay your own submission.",
                ));
            }
            require_org_admin(resource, ctx)
        }

        // Returned above by `is_platform_only`; answering here keeps the match
        // exhaustive if that list and this one ever drift.
        Action::UserUpdateAny | Action::UserSuspend | Action::SessionRevokeAny => {
            Err(AppError::forbidden(
                codes::FORBIDDEN,
                format!("`{action}` is restricted to platform administrators."),
            ))
        }
    }
}

/// Whether this user may see this Stryde.
///
/// Public Strydes are visible to everyone. Everything else is visible to the
/// organization, to whoever created it, and to a contributor who has delivered
/// work here — otherwise somebody would lose sight of their own submission when
/// a project turned unlisted.
fn can_see_stryde(view: &StrydeView, user_id: Uuid, ctx: &AuthzContext) -> bool {
    view.published
        || view.created_by == user_id
        || view.viewer_is_contributor
        || ctx.is_member_of(view.organization_id)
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
    use crate::domain::Visibility;
    use axum::http::StatusCode;

    fn stryde(published: bool, accepts_submissions: bool) -> Resource {
        Resource::Stryde(Box::new(StrydeView {
            id: Uuid::now_v7(),
            project_id: Uuid::now_v7(),
            organization_id: Uuid::now_v7(),
            created_by: Uuid::now_v7(),
            visibility: Visibility::Public,
            published,
            editable: !published,
            accepts_submissions,
            viewer_is_contributor: false,
        }))
    }

    fn user() -> Actor {
        Actor::User {
            id: Uuid::now_v7(),
            platform_role: PlatformRole::User,
        }
    }

    fn admin_of(resource: &Resource) -> AuthzContext {
        AuthzContext::for_user(match resource {
            Resource::Stryde(view) => view.created_by,
            _ => Uuid::now_v7(),
        })
    }

    #[test]
    fn an_anonymous_caller_may_read_a_published_stryde() {
        let resource = stryde(true, true);
        assert!(
            authorize(
                &Actor::Anonymous,
                Action::StrydeRead,
                &resource,
                &AuthzContext::anonymous()
            )
            .is_ok()
        );
    }

    #[test]
    fn an_anonymous_caller_may_not_read_a_draft() {
        let error = authorize(
            &Actor::Anonymous,
            Action::StrydeRead,
            &stryde(false, false),
            &AuthzContext::anonymous(),
        )
        .expect_err("drafts are private");
        assert_eq!(error.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn an_anonymous_write_is_a_401_not_a_403() {
        let error = authorize(
            &Actor::Anonymous,
            Action::SubmissionCreate,
            &stryde(true, true),
            &AuthzContext::anonymous(),
        )
        .expect_err("sign in first");
        assert_eq!(error.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn a_signed_in_outsider_may_submit_to_open_work() {
        let actor = user();
        let ctx = AuthzContext::for_user(match &actor {
            Actor::User { id, .. } => *id,
            _ => unreachable!(),
        });

        assert!(authorize(&actor, Action::SubmissionCreate, &stryde(true, true), &ctx).is_ok());
    }

    #[test]
    fn a_paused_stryde_refuses_submissions() {
        let actor = user();
        let ctx = AuthzContext::for_user(match &actor {
            Actor::User { id, .. } => *id,
            _ => unreachable!(),
        });

        let error = authorize(&actor, Action::SubmissionCreate, &stryde(true, false), &ctx)
            .expect_err("paused work takes no submissions");
        assert_eq!(error.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn an_outsider_cannot_create_work_in_an_organization() {
        let org = Uuid::now_v7();
        let actor = user();
        let ctx = AuthzContext::for_user(match &actor {
            Actor::User { id, .. } => *id,
            _ => unreachable!(),
        });

        let error = authorize(
            &actor,
            Action::StrydeCreate,
            &Resource::Project {
                id: Uuid::now_v7(),
                organization_id: org,
            },
            &ctx,
        )
        .expect_err("not a member");
        assert_eq!(error.status(), StatusCode::FORBIDDEN);
        assert_eq!(error.code(), codes::NOT_ORGANIZATION_MEMBER);
    }

    #[test]
    fn a_member_is_not_senior_enough_to_create_work() {
        let org = Uuid::now_v7();
        let actor = user();
        let id = match &actor {
            Actor::User { id, .. } => *id,
            _ => unreachable!(),
        };
        let ctx = AuthzContext::for_user(id).with_membership(org, OrgRole::Member);

        let error = authorize(
            &actor,
            Action::StrydeCreate,
            &Resource::Project {
                id: Uuid::now_v7(),
                organization_id: org,
            },
            &ctx,
        )
        .expect_err("members cannot publish");
        assert_eq!(error.code(), codes::INSUFFICIENT_ROLE);
    }

    #[test]
    fn an_administrator_edits_only_a_draft() {
        let draft = stryde(false, false);
        let published = stryde(true, true);
        let actor = user();
        let id = match &actor {
            Actor::User { id, .. } => *id,
            _ => unreachable!(),
        };
        let (draft_org, published_org) = match (&draft, &published) {
            (Resource::Stryde(a), Resource::Stryde(b)) => (a.organization_id, b.organization_id),
            _ => unreachable!(),
        };
        let ctx = AuthzContext::for_user(id)
            .with_membership(draft_org, OrgRole::Admin)
            .with_membership(published_org, OrgRole::Admin);

        assert!(authorize(&actor, Action::StrydeUpdate, &draft, &ctx).is_ok());

        let error = authorize(&actor, Action::StrydeUpdate, &published, &ctx)
            .expect_err("published terms are fixed");
        assert_eq!(error.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn a_contributor_cannot_review_or_be_paid_their_own_work() {
        let actor = user();
        let id = match &actor {
            Actor::User { id, .. } => *id,
            _ => unreachable!(),
        };
        let mut view = stryde(true, true);
        if let Resource::Stryde(stryde) = &mut view {
            stryde.viewer_is_contributor = true;
        }
        let org = match &view {
            Resource::Stryde(view) => view.organization_id,
            _ => unreachable!(),
        };
        let ctx = AuthzContext::for_user(id).with_membership(org, OrgRole::Admin);

        for action in [Action::ReviewDecide, Action::PaymentRelease] {
            let error = authorize(&actor, action, &view, &ctx)
                .expect_err("own submission is never decidable");
            assert_eq!(error.status(), StatusCode::FORBIDDEN);
        }
    }

    #[test]
    fn an_administrator_may_review_work_they_did_not_deliver() {
        let actor = user();
        let id = match &actor {
            Actor::User { id, .. } => *id,
            _ => unreachable!(),
        };
        let view = stryde(true, true);
        let org = match &view {
            Resource::Stryde(view) => view.organization_id,
            _ => unreachable!(),
        };
        let ctx = AuthzContext::for_user(id).with_membership(org, OrgRole::Admin);

        assert!(authorize(&actor, Action::ReviewDecide, &view, &ctx).is_ok());
        assert!(authorize(&actor, Action::PaymentRelease, &view, &ctx).is_ok());
    }

    #[test]
    fn the_context_must_belong_to_the_actor() {
        let actor = user();
        let error = authorize(
            &actor,
            Action::StrydeRead,
            &stryde(true, true),
            &AuthzContext::anonymous(),
        )
        .expect_err("mismatched context");
        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let _ = admin_of(&Resource::None);
    }
}
