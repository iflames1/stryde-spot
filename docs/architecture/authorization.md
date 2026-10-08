# Authorization

## Principle

Authorization is **action-based and resource-scoped**, evaluated in the API service, against current database state. It is never a check the web app performs, and never a role string the client sends.

Three rules follow from that:

1. A handler cannot forget authorization, because authorization lives in the service that the handler calls.
2. Roles are derived from relationships (ownership, membership), not stored as claims on a token.
3. Agents are actors with scopes, not users with a flag.

## Actor

```rust
pub enum Actor {
    Anonymous,
    User { id: UserId, platform_role: PlatformRole },
    Agent { id: AgentId, owner: UserId, scopes: Vec<Scope> },
    System,
}
```

The `Actor` is produced by authentication middleware and passed to every service call. Services do not read the token directly.

## Actions

Permissions are named after what they allow, in the form `<resource>.<verb>`.

```rust
pub enum Action {
    // identity
    UserRead, UserUpdateSelf, UserUpdateAny, UserSuspend,
    SessionRevokeSelf, SessionRevokeAny,
    IdentityLink, IdentityUnlink,

    // organizations
    OrganizationRead, OrganizationCreate, OrganizationUpdate, OrganizationArchive,
    OrganizationMemberAdd, OrganizationMemberRemove, OrganizationMemberRoleChange,

    // projects
    ProjectRead, ProjectCreate, ProjectUpdate, ProjectArchive,

    // strydes
    StrydeRead, StrydeCreate, StrydeUpdate, StrydePublish, StrydeCancel,
    StrydeAssign, StrydeClaim, StrydeWork,

    // phase 2 — defined now so the matrix is complete
    StrydeApply, SubmissionCreate, ReviewDecide, PaymentRelease,
    DisputeRaise, DisputeResolve,
}
```

`StrydeClaim` and `StrydeAssign` are distinct: claiming is a contributor acting on themselves; assigning is an owner acting on someone else.

## Resource references

An action is always evaluated against a resource, so the policy can walk ownership.

```rust
pub enum Resource {
    User(UserId),
    Organization(OrganizationId),
    Project(ProjectId, OrganizationId),
    Stryde(StrydeId, ProjectId, OrganizationId, Box<StrydeOwnership>),
    Session(SessionId, UserId),
    None, // global actions such as OrganizationCreate
}
```

`StrydeOwnership` carries `created_by` and, once assigned, `assignee_user_id` — so `StrydeWork` can be granted to the assignee without a second query inside the policy.

## Decision function

```rust
pub fn authorize(
    actor: &Actor,
    action: Action,
    resource: &Resource,
    ctx: &AuthzContext, // membership lookup, clock, feature flags
) -> Result<(), AuthzError>;
```

`AuthzContext` resolves Organization membership from a request-scoped cache: one lookup per request per organization, not one per check.

`AuthzError` maps to `403 Forbidden` with a stable `code` (for example `not_organization_member`). It never leaks whether the resource exists — a `403` for a private resource the caller cannot see is returned as `404` instead, so private resources are not enumerable.

## Permission matrix

Legend: **O** owner, **A** admin, **M** member, **S** self, **C** assigned contributor, **—** denied, **★** platform admin.

| Action | Anonymous | Authenticated User | Org O | Org A | Org M | Assigned C | Agent | Platform Admin |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `UserRead` (public profile) | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ |
| `UserUpdateSelf` | — | S | S | S | S | S | — | — |
| `UserUpdateAny` / `UserSuspend` | — | — | — | — | — | — | — | ★ |
| `OrganizationRead` (public) | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ |
| `OrganizationCreate` | — | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ |
| `OrganizationUpdate` / `Archive` | — | — | ✔ | ✔ | — | — | scoped | ★ |
| `OrganizationMemberAdd` / `Remove` | — | — | ✔ | ✔ | — | — | scoped | ★ |
| `OrganizationMemberRoleChange` | — | — | ✔ | — | — | — | — | ★ |
| `ProjectRead` (public) | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ |
| `ProjectCreate` | — | ✔ (own org) | ✔ | ✔ | — | — | scoped | ✔ |
| `ProjectUpdate` / `Archive` | — | — | ✔ | ✔ | — | — | scoped | ★ |
| `StrydeRead` (public) | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ |
| `StrydeCreate` | — | — | ✔ | ✔ | — | — | scoped | ✔ |
| `StrydeUpdate` (draft only) | — | — | ✔ | ✔ | — | — | scoped | ★ |
| `StrydePublish` | — | — | ✔ | ✔ | — | — | scoped | ★ |
| `StrydeCancel` | — | — | ✔ | ✔ | — | ✔ (own) | scoped | ★ |
| `StrydeAssign` | — | — | ✔ | ✔ | — | — | scoped | ★ |
| `StrydeClaim` | — | ✔ (open + mode allows) | ✔ | ✔ | ✔ | — | scoped | ✔ |
| `StrydeWork` (start / submit) | — | — | — | — | — | ✔ | scoped | — |

Rules embedded in this matrix:

- **Membership is not ownership.** An `Organization Member` can browse and can claim open work, but cannot create or publish.
- **Self-service only where it is genuinely self.** `StrydeClaim` requires an open Stryde whose `application_mode` permits self-claim.
- **Assigned work is personal.** `StrydeWork` is granted by the `assignments` row, not by the Organization.
- **Agents are scoped, never implied.** An agent's `scopes` must contain the action, and the agent is additionally constrained by its owner's rights — an agent can never exceed the user who created it.
- **Platform admin is the only unrestricted actor**, and every one of its actions is audited.

## Enforcement points

| Layer | Responsibility |
| :--- | :--- |
| Middleware | Produce the `Actor`. Reject unauthenticated requests to protected routes. |
| Service | Call `authorize` before any state change. This is the single enforcement point. |
| Repository | Enforce nothing about actors; enforce data invariants only. |
| Database | Enforce uniqueness, referential integrity, and enum validity — never permissions. |
| Web app | Hide what a user cannot do. This is UX only and is never trusted. |

Where a Stryde is fetched then mutated, the service loads it *inside* the transaction and re-derives the resource reference from the freshly-read row, so a concurrent reassignment cannot be raced past the permission check.

## Phase 2 hooks

`PaymentRelease` and `ReviewDecide` are already in the matrix because they are the two actions most likely to be granted to an Agent. Their policy shape is decided now:

- `PaymentRelease` requires an `approved` Submission and is never granted to the contributor. It is granted to the Project owner, or to `System` when a policy has pre-authorized automatic settlement.
- `ReviewDecide` is granted to a configured Reviewer (User or Agent) for that Project. An AI reviewer receives exactly this action and nothing else — authority comes from the action, never from the actor's nature.

## Related documents

- [authentication.md](./authentication.md) — how the `Actor` is established
- [system-architecture.md](./system-architecture.md) — where authorization runs
- [lifecycle.md](../product/lifecycle.md) — how permitted actions map to transitions
