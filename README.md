# StrydeSpot

The place where ecosystem work moves through one verifiable pipeline:

**Discovered → Funded → Built → Verified → Completed → Paid**

StrydeSpot is built for the BOT Chain ecosystem. The core unit of work is a **Stryde** — a task, grant, challenge, milestone, or any other unit of ecosystem work with a reward and explicitly verifiable requirements. See [docs/product/stryde-definition.md](./docs/product/stryde-definition.md).

> **Status:** Phase 0 complete (architecture) · Phase 1 in progress (foundation)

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
└── .github/workflows CI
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
| Wallet | SIWE (EIP-4361), BOT Chain 677 / 968 |
| Package manager | `bun` for the web app, `cargo` for the API |
| Hosting | Railway |

## Local development

Requires Docker, Rust (stable), Bun, and `sqlx-cli`.

```bash
# 1. Infrastructure
docker compose up -d

# 2. Environment
cp .env.example .env

# 3. Migrate
cd apps/api && sqlx migrate run

# 4. Run the API
cargo run            # http server on :8080
cargo run -- worker  # outbox + job worker

# 5. Run the web app
cd apps/web && bun install && bun dev
```

The API exposes its OpenAPI document at `/api/v1/openapi.json` and, outside production, an interactive reference at `/docs`.

## Verifying a change

```bash
# API
cd apps/api && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test

# Web
cd apps/web && bun run format:check && bun run lint && bun run typecheck && bun test
```

Both suites run in CI and must be green before a branch is mergeable.

## Contributing

Work happens on a task branch off `dev` named `<category>/<description>` (`feat/`, `fix/`, `refactor/`, `test/`, `docs/`, `chore/`). Commits are atomic and imperative: `<category>: <description>`. Never commit to `dev` directly, and never commit code that has not passed the verification commands above.
