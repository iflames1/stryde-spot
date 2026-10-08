# MVP Boundary and Capability Map

This document is the contract for what Phase 0 + Phase 1 deliver. It exists to stop two failure modes: building speculative systems, and quietly shipping something that cannot be extended.

## Phase 1 boundary

### In scope

| Capability | Delivered as |
| :--- | :--- |
| Email + password accounts | Argon2id credentials, email verification, sign-in |
| Google sign-in | OIDC authorization-code flow with state and nonce validation |
| Wallet sign-in | SIWE-style challenge/response, signature verified server-side |
| Wallet linking | Add, verify, list, set primary, and remove wallets on any account |
| Identity/Wallet separation | An account with no wallet is fully functional |
| Sessions | JWT access token + rotating opaque refresh token, per-device revocation |
| Users | Profile, handle, avatar, status |
| Organizations | Creation, membership, roles |
| Projects | Creation, ownership, public listing |
| Strydes | Creation, requirements, publish, lifecycle transitions with guards |
| Authorization | Action-based policy engine, enforced server-side |
| Database | Migrations with real constraints, indexes, and enum checks |
| Events | Typed domain events via transactional outbox, worker runtime, audit trail |
| API | Versioned `/api/v1` REST, OpenAPI description generated from code |
| Web | Public browsing, auth flows, dashboard, capability-based wallet prompts |
| Infrastructure | Local docker-compose, CI, structured logs, error taxonomy, rate limiting |
| Observability | Trace-correlated structured logs, health and readiness endpoints |
| Tests | Unit tests for domain rules, integration tests for auth, authz, and core API |

### Explicitly deferred

Deferred means *no implementation* — but where a seam is named below, the seam exists in Phase 1.

| Capability | Phase | Seam that exists now |
| :--- | :--- | :--- |
| Applications and Assignments | 2 | `assign`/`claim` transitions and permission actions defined |
| Submissions, Evidence, Reviews | 2 | Lifecycle states and `submissions`-facing permissions defined |
| Verification providers (GitHub, X, BOT Chain, URL, API, File) | 2 | `VerificationProvider` trait and provider registry |
| AI reviewer | 3 | Provider trait; AI is a provider with no special authority |
| Payment providers and settlement | 2–3 | `PaymentProvider` trait, intent/attempt/transaction separation |
| Reputation scoring and leaderboards | 3 | Reputation events table documented; no scoring logic |
| Agent identities and agent API | 2–3 | `Actor` enum includes agents; API designed to be agent-consumable |
| GitHub / X integration | 2 | `integrations` boundary and encrypted credential storage documented |
| Notifications | 2 | Domain events already carry everything a notifier needs |
| Webhooks and public event streams | 2 | Outbox is the single event source |
| Dispute resolution | 3 | `disputed` state and transitions defined |
| Native mobile client | — | API-first architecture |

## Capability map

```mermaid
graph LR
    subgraph Phase1["Phase 1 — Foundation"]
        A[Identity & Sessions]
        B[Users / Orgs / Projects]
        C[Stryde + Lifecycle]
        D[Authorization]
        E[Events & Audit]
    end
    subgraph Phase2["Phase 2 — Stryde Engine"]
        F[Applications & Assignments]
        G[Submissions & Evidence]
        H[Verification Engine]
        I[Payments]
        J[Agents & API Keys]
    end
    subgraph Phase3["Phase 3 — Autonomy"]
        K[AI Review]
        L[Reputation]
        M[Autonomous Workflows]
        N[Public Event Streams]
    end
    A --> F
    C --> F
    D --> F
    C --> G
    G --> H
    H --> I
    E --> H
    E --> I
    H --> K
    I --> L
    J --> M
    E --> N
```

## MVP definition

The MVP is the smallest product that completes one real loop end-to-end: **a Project Owner publishes a Stryde, a contributor is assigned, submits work, the work is verified, and the contributor is paid.**

Phase 0 + Phase 1 deliver everything in that loop *except* the middle: applications, submissions, verification, and payment. The foundation is deliberately built so those four are added as modules against existing seams rather than as a restructuring.

## Success criterion

At the end of Phase 1:

> A user can create an account through email/password, Google, or wallet authentication; link additional authentication or wallet methods later; browse the platform without a wallet; and the backend has the correct domain boundaries and infrastructure to begin building the Stryde engine.

Concretely, this is verifiable by:

1. Registering with email, verifying, signing in, and immediately browsing public Strydes.
2. Registering with Google and browsing — with no wallet ever requested.
3. Registering with a wallet signature, then adding and verifying an email.
4. Linking a second wallet to an email account and setting it primary.
5. Creating an Organization, a Project, and a Stryde, then publishing it.
6. Attempting an illegal transition (`draft → completed`) through the API and receiving a typed rejection.
7. Attempting to edit another Organization's Project and receiving a `403`, with the check performed in the API, not the web app.
