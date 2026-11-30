# Architecture

## Shape

```
apps/web (Next.js 16, App Router, React 19)
        │  REST /api/v1; cookie session + bearer token
apps/api (Rust, Axum 0.8, sqlx 0.9, PostgreSQL, Redis)
        │  JSON-RPC (read-only)
contracts/StrydeEscrow.sol (Foundry) on QDay Aevum Testnet (44005)
```

Three responsibilities, kept apart:

- **PostgreSQL** is authoritative for application data: accounts, membership,
  projects, Strydes, submissions, evidence, verification results.
- **The escrow contract** is authoritative for balances and settlement.
- **The API** is the only writer of application state. It verifies the chain
  before recording anything the chain can contradict.

The web app owns no rules. Every lifecycle transition, permission, capacity
limit and validation lives in the API; a question that the server can answer is
asked of the server. The one thing the browser owns is the wallet signature.

## Why a separate API

The rules have to hold for every client: the web app, an integration, an agent.
A server-rendered Next.js app that also wrote the rules would put them behind a
framework and duplicate them the first time anything else needed them. The
versioned HTTP API is the product surface; the web app is one client of it.

## API layering

Each module follows the same anatomy:

```
http.rs      routes, request/response types, OpenAPI annotations
service.rs   policy: authorization, validation, state transitions, orchestration
repo.rs      SQL only
```

Cross-cutting code lives outside the modules:

| Path | Holds |
| :--- | :--- |
| `authz/` | `Actor`, `Action`, `Resource`, the decision function |
| `http/` | router, middleware, extractors, `AppState`, bootstrap |
| `platform/` | database, cache, clock, crypto, ids, events, jobs, email |
| `workers/` | the outbox and job loops |

Modules: `auth`, `users`, `wallets`, `organizations`, `strydes`, `submissions`,
`verification`, `connections`, `escrow`, `activity`, `dashboard`.

A handler does not make a decision. It authenticates, calls one service method,
and renders the result. Authorization is a single function over
`(actor, action, resource)`, and `Resource` is built from the row that was read,
so a rule cannot be satisfied by a stale value the caller supplied.

## Request path

```
request
  → request id + hardening headers
  → rate limit (by class: auth, session, read, write)
  → authentication (bearer token, or refresh cookie)
  → authorization (action + resource)
  → service (validation, transition, transaction)
  → repo (SQL)
  → problem+json error, or the view
```

Errors are RFC 9457 problem documents: `type`, `title`, `status`, `code`,
`detail`, `instance`, `request_id`, plus `fields[]` for validation. The client
shows `detail` verbatim; the API writes messages for a person.

## Domain

| Concept | Meaning |
| :--- | :--- |
| **User** | An account. Owns identities (email/password, Google, wallet) and zero or more wallets. |
| **Wallet** | An EVM address the user proved control of. One address may be claimed once, by anyone. |
| **Organization** | The publishing entity. Has members with roles; owns projects. |
| **Project** | A grouping inside an organization. Every Stryde belongs to one. |
| **Stryde** | A unit of work: requirements, policy, reward, capacity, state. |
| **Requirement** | A provider + method + params that must be satisfied for the work to be complete. |
| **Application** | A contributor's expression of interest, with a status. |
| **Assignment** | The record that a contributor holds a Stryde. Grants work rights. |
| **Submission** | One revision of delivered work: summary, Markdown body, evidence. |
| **Evidence** | A link, hash or payload attached to a submission, optionally tied to a requirement. |
| **Verification run** | The result of evaluating one condition against one submission. |
| **Review** | The organization's decision on a revision. |
| **Place** | One paid contributor slot on a Stryde; the unit escrow settles. |
| **Escrow task** | The contract-side counterpart of a Stryde: a per-place amount and a slot count. |

Ownership is explicit: an organization owns projects, a project owns Strydes, and
a submission belongs to the contributor who delivered it. An actor never gains a
right by being able to *see* a row.

## Authorization

Every action goes through one decision function over
`(Actor, Action, Resource)`.

- An **actor** is anonymous, a user, an agent with scopes, or a platform admin.
- An **agent** can never exceed the user who created it; its scopes and its
  owner's rights are both required.
- **Membership is not ownership.** A member can browse open work; only an admin
  posts, funds or decides.
- **Submitting is open, deciding is not.** Any signed-in contributor may submit
  to an open Stryde; only an organization admin may approve or reject, and never
  their own submission.
- **Platform admin** is the only unrestricted actor, and every action it takes is
  audited.

The full matrix is enforced in tests; changing it is a product decision, not a
refactor.

## Data model

Migrations live in `apps/api/migrations/` and are applied by `sqlx` at boot and
by `cargo run -- migrate`. They are append-only: a schema change is a new file.

| Table | Holds |
| :--- | :--- |
| `users` | Account, handle, display name, primary email, status, platform role |
| `auth_identities` | Provider identity: password, Google subject, or wallet |
| `wallets` | Verified addresses; unique across the platform |
| `sessions` | Refresh-token families, rotation state, revocation |
| `verification_tokens` | Email verification and password reset |
| `organizations`, `organization_members` | The publishing entity and its roles |
| `projects` | Grouping inside an organization; slug unique per organization |
| `strydes` | Work: title, description, kind, state, capacity, reward, deadline |
| `stryde_requirements` | Provider, method, params, mode, position |
| `submissions` | Contributor, revision, summary, Markdown content, status, paid place |
| `submission_evidence` | Kind, uri, payload, content hash, requirement |
| `reviews` | Decision, comment, reviewer |
| `verification_runs` | Condition, result, reason, attempt |
| `escrow_tasks` | One task per Stryde: per-place amount, places, operator permission |
| `escrow_slots` | One row per allocated place: contributor, revision, evidence, tx |
| `escrow_transactions` | Confirmed funding, payout and refund transactions |
| `stryde_activities` | The timeline a reader sees |
| `domain_events` | Transactional outbox |
| `background_jobs` | Leased work for the worker |
| `audit_records` | Security-relevant actions |
| `provider_connections` | GitHub / X accounts connected for verification |

Policies that matter:

- **`CHECK` constraints over native enums.** A closed set is a constraint, so an
  invalid value cannot be written by any client, including `psql`.
- **UUIDv7 primary keys**, time-ordered, so an index stays healthy.
- **Integers for money.** `numeric(78,0)` in PostgreSQL, `uint256` on-chain,
  decimal strings over JSON. No float anywhere.
- **Row-level invariants mirror service validation.** A reward that is half
  described is refused by the database as well as by the API.
- **A version column on `strydes`** makes every transition a compare-and-swap.

## Time, money and money-like things

- A Stryde's reward is stored as an integer in the asset's smallest unit.
- The interface presents it as dollars. The settlement token and its decimals
  are internal to the payment rail.
- Deadlines and expiries are evaluated through a `Clock` trait so tests do not
  sleep.

## API surface

```
/api/v1
├── /auth             register, login, refresh, logout, password reset,
│                     verify-email, google start/callback,
│                     wallet challenge/verify
├── /me               profile, identities, wallets, sessions, connections,
│                     /me/dashboard
├── /users/{handle}   public profile and its Strydes
├── /organizations    CRUD, members, roles
│   └── /{org}/projects/{project}/strydes   create and list per project
├── /projects         list, read, update, and its Strydes
├── /strydes          search (public)
│   └── /{reference}  read (public), update or discard (draft only)
│       ├── /transitions   publish, pause, resume
│       ├── /cancel        cancel, and refund when funded
│       ├── /requirements
│       ├── /timeline
│       ├── /events        server-sent events, for a live page
│       ├── /submissions   list / deliver
│       └── /escrow…       prepare, funding, payout, refund, reconcile
├── /submissions/{id} /approve | /reject | /verify
├── /verification/conditions | preview
├── /chains           the settlement network
├── /escrow/config    whether escrow is configured
└── /openapi.json     generated document
```

Conventions:

- **Cursor pagination.** `?limit=&cursor=`, and every page carries
  `{ data, page: { next_cursor, has_more } }`.
- **One transition endpoint.** `POST /strydes/{id}/transitions` with
  `{ trigger, version, note? }`. A trigger the table does not permit is refused;
  a stale `version` is a conflict.
- **Addressed by path or slug.** A Stryde is reached by its short public path;
  an organization and project by slug. A create or write takes the id the read
  returned.
- **Mutations address the id** that the read returned, so a rename cannot
  redirect a write.

## Events and jobs

Domain events are written to `domain_events` in the same transaction as the
change, then relayed by a worker. Nothing publishes to a broker inline: a
failure to notify can never roll back a committed fact.

Event names are `snake_case`, past tense, `<aggregate>.<fact>` — for example
`stryde.published`, `submission.created`, `escrow.funded`. Workers lease rows
from `background_jobs`, so a crashed consumer retries rather than loses work.

See [verification.md](./verification.md) for how conditions are evaluated, and
[escrow.md](./escrow.md) for how payment is proved.

## Integrations

Two directions, two mechanisms:

- **Outbound** (GitHub, X, chain RPC) uses credentials belonging to a user or an
  organization through `provider_connections`. There is no platform-wide token
  that can read every connected account.
- **Inbound** is not used for authority. Providers are polled at verification
  time; a webhook would only be a hint to re-check.

Credentials are encrypted at rest with a key held in configuration. A provider
that is not configured is reported as unavailable, and a requirement that needs
it cannot be created.

## Web application

- Route groups: `(public)` for discovery and auth, `(workspace)` for signed-in
  organization and personal pages. Organization pages are public; the header
  simply drops the controls a visitor cannot use.
- Server state is fetched with TanStack Query. Global client stores (Zustand)
  hold only session, dialogs, discovery filters and the create-Stryde draft.
- UI primitives are shadcn-style components on Base UI, styled with Tailwind v4
  tokens from `app/globals.css`. Status wording lives in `lib/vocabulary.ts` and
  `lib/format.ts`, never inline in a component.
- Navigation is described once in `lib/navigation.ts` and shared by the header,
  the mobile bar and the account menu. The primary list is deliberately short:
  **Strydes** for everybody, plus **Dashboard** once signed in. Projects, Your
  Strydes and Organizations live in the account menu (the toggle), so the header
  stays readable instead of turning into a directory.
- The signed-in home is `/dashboard`, backed by one read model
  (`modules/dashboard`) that projects submissions, the review queue, escrow
  earnings and organization activity in a single consistent pass. `/me` keeps
  the full lists.
