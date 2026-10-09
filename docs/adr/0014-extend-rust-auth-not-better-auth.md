# ADR 0014 - Extending the Rust authentication rather than adopting Better Auth

**Status:** Accepted
**Date:** 2026-10-09

## Context

Phase 3 adds connected accounts: a contributor authorises StrydeSpot to read their
GitHub or X activity so a requirement can be checked automatically. That is a new
kind of credential to hold, and it prompted the question of whether the
authentication layer should move to [Better Auth](https://better-auth.com) rather
than grow another hand-written OAuth client.

The constraint on the answer is in the brief: *do not introduce a second competing
authentication system, and do not migrate authentication solely to support Phase 3
integrations.* So the question is not "is Better Auth good" but "does moving to it
leave us with less to maintain than extending what we have".

What exists today, in `apps/api`:

| Capability | Where |
| :--- | :--- |
| Email and password, Argon2id | `modules/auth`, `platform/crypto` |
| Google sign-in, OAuth 2.0 with PKCE and state | `modules/auth/google.rs` |
| SIWE (EIP-4361) challenge and signature verification | `modules/auth/siwe.rs` |
| Sessions: JWT access plus rotating opaque refresh, with replay detection | `modules/auth/tokens.rs` |
| Email verification and password reset tokens | `modules/auth`, `verification_tokens` |
| Wallet linking, separate from identity | `modules/wallets`, ADR 0004 |
| Authorization: action-based, resource-scoped | `authz`, ADR 0010 |
| Scoped agent tokens | `authz/actor.rs` |

What Better Auth offers, verified against its documentation rather than assumed:

| Capability | Better Auth |
| :--- | :--- |
| Email and password, social OAuth, sessions | Yes, mature |
| Account linking, multiple accounts per user | Yes, `linkAccount` |
| Provider token storage with `expiresAt` | Yes, on the `account` record |
| Server-side token retrieval and refresh | Yes, `api.getAccessToken` / `api.refreshToken`, with explicit account selection |
| Additional scopes requested on demand | Yes |
| SIWE | Yes, a first-party plugin |
| Passkeys, 2FA, organizations, admin, impersonation | Yes, as plugins |

That is a genuinely strong list, and it is the reason this ADR exists rather than
being dismissed on principle.

## Decision

**Extend the existing Rust implementation. Do not adopt Better Auth.**

Connected accounts become a new module (`modules/connections`) that stores
provider authorisation for *verification*, deliberately separate from
`auth_identities`, which records how somebody signs *in*. The separation is not
merely tidy: it is what the brief asks for, and it is what keeps "this is who you
are" and "this is what you have allowed us to read" from being one table with one
lifetime.

## Why

**1. Better Auth is a TypeScript library, and the credentials belong to the API.**
Better Auth runs inside a Node/Next process, so adopting it puts the GitHub and X
tokens in `apps/web` and the verification engine in `apps/api`. The engine would
then have to ask the presentation tier for the credentials it needs, which inverts
the architecture ADR 0001 establishes and makes the browser-adjacent process the
custodian of the secrets the domain depends on. Two options remain, and both are
worse: bridge the two over an internal HTTP call on every verification, or move the
verification engine to TypeScript and give up the retry, backoff, and job runtime
built for exactly this.

**2. It would create the duplicate identities the brief forbids.**
Better Auth owns its own `user` and `account` tables. Adopting it means either
replacing `users` (and migrating sessions, identities, wallets, memberships,
Strydes, applications, assignments, submissions, reviews and activities that
reference it) or running two user tables with a mapping between them. The brief's
*maintain one canonical StrydeSpot user identity* is the direct instruction here,
and `auth_identities` already enforces one account per sign-in email across
providers, with a unique index on `(provider, provider_subject)`.

**3. The existing implementation already covers Phase 3's identity requirements.**
Phase 3 adds no new *authentication* method. It adds provider *authorisation for
verification*, which is a different lifetime, a different failure mode, and a
different audience. Better Auth files both under `account`; we want them apart.

**4. The migration cost is real and the payoff is zero new capability.**
Reimplementing the session model (rotation, replay detection, the 30-second
grace window, `RevokeReason`), the SIWE domain and chain validation, the
verification-token purposes, the rate-limit classes, the `Actor` extractor, and the
action-based policy in TypeScript is a large rewrite whose best case is parity.
None of it is needed to hold a GitHub token.

**5. The specific thing we lack is bounded and already patterned.**
Better Auth's advantage here is a maintained GitHub and X OAuth client. That is two
providers, both standard OAuth 2.0 with PKCE, and `modules/auth/google.rs` is
already a working example of the flow in this codebase, including state validation
and the nonce handling. Writing two more is a fraction of the cost of the migration
and can be deleted later if the calculus changes.

## Consequences

**Positive**

- One identity, one session model, one authorization model, unchanged.
- Provider credentials stay in the tier that needs them, encrypted at rest, and
  never reach the browser.
- No new runtime, no new database, no second user table.
- The `connections` module is a bounded addition that can be removed without
  touching authentication.

**Negative**

- We maintain two OAuth clients by hand, and provider quirks are ours to handle.
- We do not get passkeys, 2FA, or impersonation for free. We do not need them in
  this phase, but if we do, this ADR is the thing to revisit.

**Neutral**

- `modules/auth/google.rs` gains a sibling rather than being generalised. The two
  flows differ enough (Google is OIDC with an ID token; GitHub is plain OAuth 2.0
  with a profile call; X is OAuth 2.0 with PKCE and a rotating refresh token) that
  a shared abstraction would be mostly conditional. The shared pieces are already
  shared: `platform/crypto` for state and PKCE, `sessions`/`http` for the
  protected-route plumbing.

## When to revisit

- Passkeys, 2FA, or impersonation become a product requirement, not a hypothesis.
- The number of sign-in providers passes roughly five, where hand-written flows
  start costing more than a library would.
- The API moves off Rust, which would dissolve the constraint that decides this.
- Better Auth gains a language-agnostic server or a documented HTTP-level
  contract for its account and token model, which would remove reason 1 entirely.

## Related

- [0001](./0001-separate-rust-api-service.md) - the API owns domain state
- [0004](./0004-identity-separate-from-wallet.md) - identity is not a credential
- [0005](./0005-session-token-model.md) - the session model that would be rewritten
- [0006](./0006-siwe-wallet-authentication.md) - SIWE, which Better Auth also has
- [verification.md](../architecture/verification.md) - what the credentials are for
