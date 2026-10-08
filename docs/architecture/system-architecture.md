# System Architecture

## Shape

StrydeSpot is a modular monolith with a separately deployed web client and API service. It is deliberately **not** microservices: there is one database, one deployment per service, and module boundaries enforced in code rather than by network hops.

```mermaid
graph TB
    subgraph Clients
        W[Next.js Web App]
        AG[External Agents]
        PT[Partner Projects]
    end
    subgraph API["api — Rust / Axum"]
        H[HTTP Layer]
        SVC[Domain Services]
        DOM[Domain Rules & State Machines]
        REPO[Repositories]
        WRK[Background Workers]
    end
    PG[(PostgreSQL)]
    RD[(Redis)]
    EXT[External Providers<br/>GitHub · X · BOT Chain · Email]
    W -->|/api/v1| H
    AG -->|/api/v1| H
    PT -->|/api/v1| H
    H --> SVC --> DOM
    SVC --> REPO --> PG
    SVC --> RD
    WRK --> PG
    WRK --> RD
    WRK --> EXT
    SVC --> EXT
```

## Services

| Service | Path | Runtime | Responsibility |
| :--- | :--- | :--- | :--- |
| `web` | [apps/web](../../apps/web) | Next.js (App Router), bun | Presentation only. Renders state from the API. Holds no domain rules. |
| `api` | [apps/api](../../apps/api) | Rust, Axum, Tokio | All domain state, authorization, persistence, events, jobs. |

The `api` service runs two entry modes from one binary: the HTTP server, and the worker that drains the outbox and background job queue. Running them as separate processes in production is a deployment concern, not a code concern.

## Why a separate backend

The stack rules permit a Next.js-only backend for light CRUD workloads and require a real service for heavy ones. StrydeSpot is heavy in ways that are already known and are not speculative:

- A verification engine that calls external providers concurrently with retries, rate limiting, and timeouts.
- Payment settlement with idempotency keys, polling, chain confirmation, and reconciliation workers.
- A job/outbox runtime with backoff, leases, and dead-letter handling.
- Long-lived agent credentials, scoped tokens, and audit-grade attribution.

Putting those in serverless route handlers would mean rebuilding a job runtime and an authorization boundary in the least suitable place. The domain is one process with clear module seams so that if a module ever warrants extraction (most plausibly verification or payments), it moves behind its existing interface.

## Layer

```
apps/api/src
├── main.rs            # binary entry: serve, worker, migrate, check-config
├── lib.rs             # crate root and module tree
├── config.rs          # typed configuration, fail-fast validation
├── domain.rs          # shared kernel of closed value sets (see ADR 0013)
├── error.rs           # error taxonomy + HTTP mapping
├── telemetry.rs       # tracing subscriber setup
├── authz/             # action-based, resource-scoped policy
│   ├── actor.rs
│   ├── action.rs
│   ├── resource.rs
│   └── policy.rs
├── http/              # transport: router, middleware, extractors, OpenAPI
│   ├── router.rs
│   ├── state.rs
│   ├── chains.rs
│   └── middleware/    # request-id, security headers, rate limit
├── modules/           # bounded contexts — the only place business rules live
│   └── strydes/
├── workers/           # job handlers; the queue itself is in `platform`
└── platform/          # cross-cutting infrastructure, no business rules
    ├── db.rs          # sqlx pool, transactions, migrations
    ├── cache.rs       # Redis: nonces, rate limits, ephemeral state
    ├── crypto.rs      # passwords, tokens, wallet signature recovery
    ├── email.rs       # EmailSender trait + implementations
    ├── events.rs      # domain event envelope, outbox, dispatcher
    ├── jobs.rs        # job queue, worker loop, backoff, leases
    ├── clock.rs       # injectable clock
    ├── ids.rs         # UUIDv7 generation
    └── request.rs     # per-request context and middleware
```

### Module anatomy

Every module has the same internal shape, so a reader can navigate any of them without a map:

| File | Contains | May depend on |
| :--- | :--- | :--- |
| `domain.rs` | Entities, value objects, state machines, invariants, typed errors | `platform` primitives only |
| `repo.rs` | SQL and row mapping. `sqlx` lives here and nowhere else. | `domain` |
| `service.rs` | Use cases. Opens transactions. Emits events. Enforces authorization. | `domain`, `repo`, `platform`, other modules' `service`/`contract` |
| `contract.rs` | What other modules are allowed to call — the module's public API | `domain` |
| `http.rs` | Request/response DTOs, validation, handler functions | `service`, `contract` |
| `mod.rs` | Wiring: routes, state, exports | all of the above |

**Dependency rules, enforced by review and by `clippy` where possible:**

1. `http` → `service` → `domain` + `repo`. Never the reverse.
2. A module never imports another module's `repo` or `domain` internals. Cross-module calls go through `contract.rs`.
3. `platform` and `providers` know nothing about any module.
4. No SQL outside `repo.rs`. No `sqlx` types in `http` or `domain`.
5. Modules never call each other's services inside a transaction they did not open, except through an explicitly transactional contract method.

## Request path

```mermaid
sequenceDiagram
    participant C as Client
    participant M as Middleware
    participant H as Handler
    participant S as Service
    participant D as Domain
    participant P as Postgres
    participant O as Outbox
    C->>M: HTTP request
    M->>M: request id, tracing, security headers, rate limit
    M->>M: authenticate (JWT) → Actor
    M->>H: typed request
    H->>H: validate payload (zod-equivalent, server-side)
    H->>S: use case
    S->>S: authorize(actor, action, resource)
    S->>P: BEGIN
    S->>D: apply rules / transition state
    S->>P: write rows
    S->>O: append domain events (same tx)
    S->>P: COMMIT
    S-->>H: result
    H-->>C: 200 + resource
    O-->>O: worker dispatches events after commit
```

Two properties matter here: **authorization happens in the service, not the handler**, so it cannot be forgotten by a new endpoint; and **events are written in the same transaction as the state change**, so the audit trail cannot drift from the data.

## Web application architecture

```
apps/web
├── app/                     # App Router routes, kebab-case dirs
│   ├── (marketing)/
│   ├── (platform)/          # authenticated shell
│   ├── api/                 # BFF-only routes that must not leak tokens
│   ├── auth/
│   └── _components/
├── components/              # shared ui/ layout/ dialogs
├── stores/                  # zustand, state separated from actions
├── lib/
│   ├── api/                 # typed client for /api/v1, one module per resource
│   ├── auth/                # session hooks, token refresh
│   ├── wallet/              # wagmi config, chain metadata, connect prompts
│   └── seo.ts
```

Rules:

1. **No domain rules in the web app.** Type-checking a transition client-side is UX; the API is the gate.
2. **One typed API client.** Components never call `fetch` directly; they call `lib/api/*`, which is generated-shaped from the OpenAPI document.
3. **Server Components for reads, Route Handlers for writes.** Reads may be server-rendered with the user's token; mutations go through the typed client so behaviour matches external agents.
4. **Wallet is capability-based.** `useWalletPrompt()` opens a connect dialog with a reason string; nothing connects implicitly.
5. **Auth tokens.** Access token in memory; refresh token in an `httpOnly`, `Secure`, `SameSite=Lax` cookie scoped to the API's auth path. The web app never reads the refresh token.

## Data stores

| Store | Use | Notes |
| :--- | :--- | :--- |
| PostgreSQL | All durable domain state, outbox, jobs, audit | Single source of truth. Constraints and enums are enforced here. |
| Redis | SIWE nonces, rate-limit counters, short-lived caches, job signalling | Never authoritative. Losing it degrades performance, not correctness. |

SQLite is not used, and no in-process state is authoritative — both would break multi-instance deployment and the "backend owns truth" rule.

## Environments

| Environment | Database | Redis | Notes |
| :--- | :--- | :--- | :--- |
| Local | `docker compose` Postgres 18 | `docker compose` Redis 7 | Seeded via `cargo run --bin seed` |
| CI | Ephemeral Postgres + Redis services | Same | Real database, never mocks |
| Production | Railway Postgres | Railway Redis | `railway.toml` + Dockerfile build |

Configuration comes from environment variables, validated at boot into a typed struct. A missing or malformed value fails startup with a readable message rather than surfacing as a runtime 500.

## Cross-cutting concerns

| Concern | Approach |
| :--- | :--- |
| Logging | `tracing` structured events, JSON in production, human-readable locally, request id on every span |
| Errors | One error taxonomy in `error.rs`; internal variants never leak to clients; RFC 9457 problem responses |
| Secrets | Environment variables only. Never logged, never returned by an API, never stored in plaintext when a hash will do. |
| Rate limiting | Redis token buckets, applied per route class and per actor |
| Security headers | HSTS, `X-Content-Type-Options`, `Referrer-Policy`, restrictive CSP on the web app |
| Migrations | `sqlx::migrate!` at boot in dev; explicit release step in production |
| Time | `platform::clock` injection so deadline and expiry logic is deterministic under test |

## Related documents

- [domain-model.md](./domain-model.md) — entities and relationships
- [data-model.md](./data-model.md) — tables, constraints, indexes
- [api.md](./api.md) — the versioned HTTP contract
- [events.md](./events.md) — events, outbox, jobs
