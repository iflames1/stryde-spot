# StrydeSpot

The place where ecosystem work moves through one verifiable pipeline:

**Discovered → Funded → Built → Verified → Completed → Paid**

StrydeSpot is built for the BOT Chain ecosystem. The core unit of work is a **Stryde** — a task, grant, challenge, milestone, or any other unit of ecosystem work with a reward and explicitly verifiable requirements. See [docs/product/stryde-definition.md](./docs/product/stryde-definition.md).

> **Status:** Phase 0 (architecture) · Phase 1 (foundation) · Phase 2 (Stryde Engine) complete · Phase 3 (evidence and integrations) complete

## Repository layout

```
stryde-spot/
├── apps/
│   ├── api/          Rust + Axum. Owns all domain state, authorization, events, jobs.
│   └── web/          Next.js. Presentation only. Consumes /api/v1.
├── docs/             Phase 0 deliverables — read this first
│   ├── product/      Product definition, Stryde, lifecycle, MVP boundary
│   ├── architecture/ Domain, data, auth, authz, verification, payments, events, API
│   └── adr/          Architecture decision records
└── .github/workflows CI (see "Verifying a change")
```

## Documentation

Start at [docs/README.md](./docs/README.md). It indexes the product documents, the architecture documents, and the decisions, and it lists the decisions still open.

## Stack

| Layer | Choice |
| :--- | :--- |
| API | Rust, Axum, Tokio, `sqlx`, `tracing`, `utoipa` |
| Web | Next.js (App Router), TypeScript, Tailwind, shadcn/ui, TanStack Query, Zustand |
| Database | PostgreSQL 18 |
| Cache / ephemeral | Redis 7 |
| Verification | Provider traits for GitHub, X and human review, with connected accounts per contributor |
| Wallet | SIWE (EIP-4361), BOT Chain 677 / 968 |
| Package manager | `bun` for the web app, `cargo` for the API |
| Hosting | Railway |

## Local development

Requires Docker, Rust (stable), Bun, and `sqlx-cli`.

```bash
# 1. Infrastructure (Postgres 18 + Redis 7)
docker compose up -d

# 2. Environment
cp .env.example .env

# 3. Confirm what the API understood, before starting anything
cd apps/api && cargo run -- check-config

# 4. Run the API (applies migrations at boot outside production)
cargo run -- serve

# 5. Run the outbox and job worker, in a second terminal
cargo run -- worker

# 6. Run the web app
cd apps/web
cp .env.example .env.local
bun install && bun dev
```

`check-config` prints the resolved configuration — listen address, CORS origins,
database pool size, email transport, and whether Google sign-in is configured —
without printing any secret. It is the fastest way to diagnose a deployment
problem.

If Postgres or Redis is already listening on 5432 or 6379, set `POSTGRES_PORT`
and `REDIS_PORT` in `.env` to free ports and point `DATABASE_URL` and `REDIS_URL`
at them; `docker compose` reads the same file. This is common enough locally that
the compose file makes the host ports configurable rather than fixing them.

Once running:

| URL | Purpose |
| :--- | :--- |
| `GET /health` | Liveness. Does not touch dependencies. |
| `GET /ready` | Readiness. Checks the database and cache. |
| `GET /api/v1/strydes` | Discovery. Public, filterable, cursor-paginated. |
| `POST /api/v1/strydes/{id}/submissions` | Deliver work, or deliver a revision. |
| `POST /api/v1/submissions/{id}/review` | Approve, reject, or request changes. |
| `GET /api/v1/verification/conditions` | Every condition a creator can configure. Public. |
| `GET /api/v1/me/connections` | Accounts connected for verification. No token in any response. |
| `GET /api/v1/chains` | Supported networks (BOT Chain 677 and 968). |
| `GET /api/v1/openapi.json` | The generated OpenAPI 3.1 document. |
| `GET /docs` | Interactive reference. Development only. |

## Verifying a change

```bash
# API
cd apps/api
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets    # unit + integration; integration needs DATABASE_URL and REDIS_URL
```

`cargo test` alone runs the unit tests, which need nothing but a compiler. The
integration suites — `http_contract`, `engine` and `submissions` — need the
database and the cache, so start the infrastructure first.

```bash
# Web
cd apps/web
bun run format:check && bun run lint && bun run typecheck && bun run build
```

The integration suite talks to a real Postgres and a real Redis, on the principle
that a mocked database tests the mock; locally it reads the same `.env` the server
does.

The web app has no unit tests yet, so `bun run build` stands in for them: it type
checks every route and prerenders the static ones, which is where a broken import
or an unguarded `useSearchParams` shows up.

**Verification is local.** GitHub Actions is disabled on this account, so the
workflows in `.github/workflows` do not run; a run started from here fails at
startup with `startup_failure` before any job begins. That makes the commands
above, not a green check, the evidence that a branch is sound — and it makes
running them a precondition of merging rather than a formality.

## Contributing

Work happens on a task branch off `dev` named `<category>/<description>` (`feat/`, `fix/`, `refactor/`, `test/`, `docs/`, `chore/`). Commits are atomic and imperative: `<category>: <description>`. Never commit to `dev` directly, and never commit code that has not passed the verification commands above.
