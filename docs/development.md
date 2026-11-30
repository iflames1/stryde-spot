# Development

## Prerequisites

Docker (or a local PostgreSQL 18 and Redis 7), Rust stable (edition 2024), Bun,
and Foundry for the contracts.

## First run

```bash
# 1. Infrastructure
docker compose up -d

# 2. Configuration
cp .env.example .env
cp apps/web/.env.example apps/web/.env.local

# 3. Database (the API also migrates at boot)
cd apps/api && cargo run -- migrate

# 4. API
cd apps/api && cargo run              # http://localhost:8080

# 5. Worker (second terminal)
cd apps/api && cargo run -- worker

# 6. Web
cd apps/web && bun install && bun run dev   # http://localhost:3000
```

If PostgreSQL or Redis already listens on the default ports, set
`POSTGRES_PORT` / `REDIS_PORT` in `.env` and point `DATABASE_URL` / `REDIS_URL`
at the free ports.

### Check the configuration

```bash
cd apps/api
cargo run -- check-config
```

It reports the environment, the database and cache, whether escrow is configured,
and which email sender is in use.

## Demo data

The integration suites write into `DATABASE_URL`, which makes a development
database a poor place to judge the interface. `scripts/seed-demo.sh` replaces
that noise with two organizations, four projects and five funded-ready Strydes.

The Strydes are seeded as **drafts with a prepared escrow task**, because a
reward has to be locked before work is offered. Open one and fund it to demo the
real flow; a seeded Stryde that was not funded could not honestly appear on the
discovery board.

```bash
set -a; . ./.env; set +a
./scripts/seed-demo.sh reset     # backs up to /tmp, then truncates and seeds
./scripts/seed-demo.sh           # seed on top of what is there
```

It refuses to reset anything that is not local. The accounts are
`owner@strydespot.local` and `dev@strydespot.local`, password
`Str0ngPassw0rd!`.

Run the API with `RATE_LIMIT_ENABLED=false` while seeding repeatedly: the
sign-in class allows ten attempts per fifteen minutes, which is correct for a
deployment and inconvenient for a script. The script waits and retries before
giving up.

## Environment

| Variable | Used by | Notes |
| :--- | :--- | :--- |
| `ENVIRONMENT` | API | `development` enables `/docs` |
| `API_PORT`, `API_PUBLIC_URL` | API | Public URL is used in links and SIWE |
| `API_CORS_ORIGINS` | API | Must include the web origin exactly (localhost ≠ 127.0.0.1) |
| `DATABASE_URL` | API, tests | PostgreSQL |
| `REDIS_URL` | API | Cache, rate limits, job leases |
| `JWT_SECRET` | API | Signs access tokens |
| `EMAIL_PROVIDER`, `EMAIL_FROM` | API | `log` in development |
| `GOOGLE_CLIENT_ID` / `_SECRET` / `_REDIRECT_URI` | API | Optional |
| `RATE_LIMIT_ENABLED` | API | On in production; off is for seeding and load tests |
| `ESCROW_*` | API | See [escrow.md](./escrow.md) |
| `NEXT_PUBLIC_API_URL` | Web | Base URL of the API |
| `NEXT_PUBLIC_SITE_URL` | Web | Canonical origin for metadata |
| `NEXT_PUBLIC_WALLETCONNECT_PROJECT_ID` | Web | Optional; without it only injected wallets are offered |

## Tests

```bash
# API: unit + integration (needs DATABASE_URL and REDIS_URL)
cd apps/api && cargo test --all-targets

# Contracts
cd contracts && forge test

# Web
cd apps/web && bun run typecheck && bun run lint
```

Integration tests are named as sentences (`a_revision_cannot_be_decided_twice`)
because the name is the requirement. They run against a real database, so they
verify constraints, transactions and state merges rather than mocks.

## Formatting

```bash
cd apps/api && cargo fmt && cargo clippy --all-targets -- -D warnings
cd apps/web && bun run format && bun run format:check
cd contracts && forge fmt
```

Prettier is configured in `apps/web/.prettierrc` (4 spaces, no semicolons,
double quotes, Tailwind class sorting). There is one convention; do not add a
second.

## Troubleshooting

| Symptom | Cause |
| :--- | :--- |
| `401` on every page load | The refresh cookie is scoped to the API origin; check `API_CORS_ORIGINS` matches the browser origin exactly |
| `429 Too Many Requests` on sign-in | The auth class allows 10 per 15 minutes; wait, or run with `RATE_LIMIT_ENABLED=false` |
| `email_not_verified` on a write | Confirm the address, or set `email_verified_at` in development |
| Escrow panel missing | `ESCROW_CONTRACT_ADDRESS` is empty; `GET /api/v1/escrow/config` reports `enabled: false` |
| Scrambled rewards | An amount was entered in the smallest unit somewhere it should have been dollars, or the token decimals do not match `ESCROW_TOKEN_DECIMALS` |
| `next dev` warns about a `<script>` tag | A known development-only warning from the theme provider; it does not appear in a production build |
