# API Architecture

## Principles

1. **One API, many clients.** The web app, external agents, and partner projects consume the same versioned HTTP API. Nothing exists only for the web app.
2. **The API is designed for its eventual consumers**, even where they do not exist yet. That means stable identifiers, cursor pagination, explicit state, and machine-readable errors — things that are cheap now and expensive to retrofit.
3. **Describe, then implement.** The OpenAPI document is generated from the code by `utoipa`, so the description cannot drift from the implementation.

## Surface

```
/api/v1
├── /auth
│   ├── POST   /register
│   ├── POST   /login
│   ├── POST   /refresh
│   ├── POST   /logout
│   ├── POST   /password/forgot
│   ├── POST   /password/reset
│   ├── POST   /verify-email
│   ├── POST   /verify-email/resend
│   ├── GET    /google/start
│   ├── GET    /google/callback
│   ├── POST   /wallet/challenge
│   └── POST   /wallet/verify
├── /me
│   ├── GET    /                     # current user + identities + wallets
│   ├── GET    /connections          # accounts connected for verification
│   ├── POST   /connections/{provider}/start
│   ├── GET    /connections/{provider}/callback
│   ├── DELETE /connections/{provider}
│   ├── PATCH  /
│   ├── GET    /sessions
│   ├── DELETE /sessions/{id}
│   ├── DELETE /sessions             # sign out everywhere
│   ├── GET    /identities
│   ├── DELETE /identities/{id}
│   ├── POST   /identities/password
│   ├── GET    /identities/google/start
│   ├── GET    /wallets
│   ├── POST   /wallets/link/challenge
│   ├── POST   /wallets/link/verify
│   ├── POST   /wallets/{id}/primary
│   └── DELETE /wallets/{id}
├── /users
│   ├── GET    /{handle}
│   └── GET    /{handle}/strydes
├── /organizations
│   ├── GET    /                     # list
│   ├── POST   /
│   ├── GET    /{id_or_slug}
│   ├── PATCH  /{id_or_slug}
│   ├── DELETE /{id_or_slug}
│   ├── GET    /{id_or_slug}/members
│   ├── POST   /{id_or_slug}/members
│   ├── PATCH  /{id_or_slug}/members/{user_id}
│   └── DELETE /{id_or_slug}/members/{user_id}
├── /projects
│   ├── GET    /                     # list, filterable
│   ├── POST   /
│   ├── GET    /{id_or_slug}
│   ├── PATCH  /{id_or_slug}
│   ├── DELETE /{id_or_slug}
│   └── GET    /{id_or_slug}/strydes
├── /strydes
│   ├── GET    /                     # list, filterable, cursor-paginated
│   ├── POST   /
│   ├── GET    /{id}
│   ├── PATCH  /{id}
│   ├── DELETE /{id}                 # draft only
│   ├── GET    /{id}/requirements
│   ├── POST   /{id}/transitions     # the only way status changes
│   ├── GET    /{id}/submissions     # every revision, participants only
│   ├── POST   /{id}/submissions     # deliver work, or deliver a revision
│   └── GET    /{id}/history         # status + audit trail
├── /submissions
│   ├── POST   /{id}/review          # approve, reject, or request changes
│   └── POST   /{id}/verify          # run the checks again
├── /verification
│   └── GET    /conditions           # every condition a creator can configure
├── /chains                          # public chain metadata (677 / 968)
├── /openapi.json
└── /health, /ready
```

`/strydes/{id}/transitions` is intentionally a single endpoint rather than many verb-like routes (`/publish`, `/cancel`, `/assign`). One transition endpoint means the state machine has one door, so a transition that the table does not permit cannot be reached by inventing a new route.

```json
POST /api/v1/strydes/{id}/transitions
{ "trigger": "publish", "version": 3, "note": "Ready for contributors" }
```

`version` is required, making every transition an optimistic compare-and-swap. Two concurrent transitions cannot both succeed.

### Delivery and review

Delivering work and deciding it are not transitions the client asks for. They are
two use cases that each write their own row and then move the Stryde, in one
transaction, so the record and the status cannot disagree about what happened.

```json
POST /api/v1/strydes/{id}/submissions
{
  "summary": "Wrote the settlement doc",
  "content": "Covers the failure path too.",
  "evidence": [
    { "kind": "url", "label": "Draft", "uri": "https://example.com/draft" }
  ]
}
```

The same call serves a first submission and a resubmission. Which one it is
follows from the Stryde's status, so a client cannot ask for the wrong one. At
most one revision may be awaiting a decision at a time; a second is `409`, because
two open revisions would both be "the current one" and a reviewer could approve the
one the contributor replaced.

```json
POST /api/v1/submissions/{id}/review
{ "decision": "changes_requested", "comment": "Add the retry path." }
```

`rejected` and `changes_requested` require a comment: a refusal without a reason
is not actionable feedback. `approved` means the work is accepted, which is not the
same as paid — settling the reward is a later phase, and the Stryde stops at
`approved` until it exists.

Submissions are **not** a public read. They are visible to the contributor who
delivered the work and to the people who judge it — `submission.read` — and the
history is refused rather than emptied for anyone else, because an empty list
would suggest there is nothing when the truth is that it is not theirs to see. The
reviewer's words are participants-only in the activity timeline as well, so
feedback is recorded without being published.

### Connected accounts

`/me/connections` is not `/me/identities`. An identity is a way of signing in; a
connection is a permission to read. They are separate routes, separate tables and
separate lifetimes, because revoking a GitHub read must not remove a way of logging
in.

```json
GET /api/v1/me/connections
{
  "data": [
    {
      "provider": "github",
      "handle": "octocat",
      "scopes": ["read:user", "public_repo"],
      "status": "active",
      "refreshable": false,
      "access_summary": "Repositories, issues and pull requests you can already see."
    }
  ],
  "available": [{ "provider": "x", "display_name": "X", "access_summary": "..." }]
}
```

**No response contains a token, and no response has a field that could hold one.**
The scopes are included because the interface has to be able to say what was
granted, and a scope name is not a secret.

`POST /me/connections/{provider}/start` returns where to send the browser rather
than redirecting, so a client can open a popup. `?scopes=repo` requests permissions
beyond the provider's defaults, which is how a Stryde that needs to read a private
repository asks for exactly that.

The callback is unauthenticated, because it arrives as a browser redirect from the
provider and carries no bearer token. The `state` is the credential: 256 bits of
CSPRNG output, single-use, short-lived, and bound to the account that began the
flow. It is consumed before anything else happens, so a replayed callback cannot be
exchanged twice.

### Verification

`GET /verification/conditions` is public and is the *same table* Stryde creation
validates against. That is what keeps a creator's form from offering a condition
nothing can check, and it is why the field list and the validation cannot drift.

```json
{
  "data": [
    {
      "group": "github",
      "provider": "github",
      "method": "pr_merged",
      "label": "A pull request is merged",
      "fields": [{ "name": "repository", "label": "Repository", "kind": "reference", "required": true }],
      "automatic": true,
      "connection_required": "github",
      "example": "A link to the pull request."
    }
  ]
}
```

A submission carries its verification report, so the interface renders the result
beside the revision it belongs to rather than merging a second request into state
it already had:

```json
{
  "id": "...",
  "revision": 2,
  "verification": {
    "status": "manual_review",
    "any_failed": false,
    "awaiting_review": 1,
    "conditions": [
      { "method": "pr_merged", "status": "inconclusive", "attempt": 2,
        "reason": "We cannot see botchain/core. If it is private, reconnect GitHub and allow access to private repositories.",
        "retryable": false }
    ]
  }
}
```

`POST /submissions/{id}/verify` runs the checks again. It is refused with `409`
once a revision has been decided: a later answer cannot be allowed to contradict a
recorded decision.

## Conventions

| Concern | Convention |
| :--- | :--- |
| Versioning | Path prefix `/api/v1`. Breaking changes are a new prefix, never a silent change. |
| Content type | `application/json`, except file uploads |
| Identifiers | Opaque UUIDs in responses; public resources also accept slugs where stable |
| Casing | `snake_case` in JSON, matching the database and Rust field names exactly |
| Timestamps | RFC 3339 UTC strings |
| Amounts | Strings, never numbers — monetary precision must survive JSON |
| Errors | RFC 9457 `application/problem+json`, including unmatched paths and wrong methods |
| Request id | `x-request-id` on every response, echoed back when the caller supplies a well-formed one, and repeated inside error documents |
| Pagination | Cursor-based: `?limit=25&cursor=…` |
| Filtering | Explicit query parameters; unknown parameters are rejected, not ignored |
| Sorting | `?sort=published_at:desc`, whitelisted per endpoint |
| Idempotency | `Idempotency-Key` header supported on all non-idempotent mutations |

### Pagination envelope

```json
{
  "data": [ … ],
  "page": { "next_cursor": "eyJpZCI6Ii4uLiJ9", "has_more": true }
}
```

Cursors encode the sort key plus the id, so pagination is stable under insertion. Offset pagination is not used anywhere: it duplicates and skips rows when the underlying list changes, which is exactly what happens on a busy Stryde list.

### Errors

```json
{
  "type": "https://strydespot.io/errors/invalid_transition",
  "title": "Invalid transition",
  "status": 409,
  "code": "invalid_transition",
  "detail": "A Stryde in 'draft' cannot transition to 'completed'.",
  "instance": "/api/v1/strydes/0192…/transitions",
  "errors": [ { "field": "trigger", "message": "not permitted from 'draft'" } ]
}
```

Stable machine-readable `code` values are part of the contract; `detail` is for humans and may change. Internal errors never leak: unrecognised failures become a `500` with a `request_id` the user can quote.

## Authentication on the wire

| Client | Mechanism |
| :--- | :--- |
| Web app | `Authorization: Bearer <access JWT>`; refresh via `httpOnly` cookie on `/auth/refresh` |
| External agent | `Authorization: Bearer <agent token>` (Phase 2) |
| Anonymous | No header; public read endpoints only |

`WWW-Authenticate` is returned on `401` with the failure reason, so a client knows whether to refresh or to re-authenticate.

## Rate limiting

Applied per route class and per actor, backed by Redis:

| Class | Example | Limit |
| :--- | :--- | :--- |
| Auth-sensitive | `login`, `wallet/verify`, password reset | 10 / 15 min / IP, plus per-identity counters |
| Challenge | `wallet/challenge` | 30 / 15 min / IP |
| Reads | `GET /strydes` | 300 / min / IP, 1000 / min / user |
| Writes | `POST /strydes` | 60 / min / user |
| Uploads | file evidence (Phase 2) | 20 / min / user |

Exceeding a limit returns `429` with `Retry-After`.

## Designed for agents

The agent use case constrains Phase 1 decisions:

| Agent need | Phase 1 decision that enables it |
| :--- | :--- |
| Discover Strydes | Public list endpoint with structured filters, no wallet |
| Read requirements | Requirements exposed as structured JSON, not prose |
| Act on behalf of someone | Agents authenticate as tokens with scopes; `Actor::Agent` exists |
| Receive events | Outbox is the single stream a webhook or stream consumer will read |
| Idempotent submissions | `Idempotency-Key` supported on mutations from day one |
| Machine-readable failure | Typed error codes, not English strings |

Agents are **not** implemented in Phase 1. What Phase 1 does is refuse to make the choices that would block them — chiefly: no session-only auth, no prose-only requirements, and no offset pagination.

## Documentation

- `GET /api/v1/openapi.json` — OpenAPI 3.1, generated by `utoipa` from the handler types
- Interactive reference (development only) at `/docs`, disabled in production. The specification is embedded in the page rather than fetched, so the reference still works when the document endpoint is the thing being diagnosed.
- The web app's typed client is hand-written but checked against the OpenAPI document in CI, so a contract change that breaks the client fails the build

## Related documents

- [authentication.md](./authentication.md) — token model
- [authorization.md](./authorization.md) — what each endpoint requires
- [events.md](./events.md) — the event stream agents will eventually consume
