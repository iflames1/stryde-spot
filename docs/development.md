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

Production migrations are not applied automatically at API startup. Migration
0011 removes submission revision history and enforces one submission per
contributor per Stryde; the explicit `cargo run -- migrate` command refuses to
apply it to production unless `ALLOW_DESTRUCTIVE_SUBMISSION_MIGRATION=true` is
set for that command. Set this only after explicitly approving the deletion of
existing submission history.

### Check the configuration

```bash
cd apps/api
cargo run -- check-config
```

It reports the environment, the database and cache, whether escrow is configured,
and which email sender is in use.

## Connecting GitHub and X

A GitHub check cannot pass until the contributor has connected the account it
reads. The connection is created once and reused by every Stryde; it is a read
grant for verification, not a sign-in method.

### 1. Create a GitHub OAuth App

GitHub → **Settings** → **Developer settings** → **OAuth Apps** →
**New OAuth App**.

| Field | Local value |
| :--- | :--- |
| Application name | `StrydeSpot (local)` |
| Homepage URL | `http://localhost:3000` |
| Authorization callback URL | `http://localhost:8080/api/v1/me/connections/github/callback` |

Create it, copy the **Client ID**, then **Generate a new client secret** and copy
that too. The callback URL must match exactly, including the port: the API
rejects the code exchange when it does not.

Do not configure scopes on the OAuth App. The API requests `read:user` and
`public_repo` when a contributor connects GitHub. The current GitHub checks
support public repositories; private-repository checks are not available yet.

### 2. Add the values

```dotenv
GITHUB_CLIENT_ID=...
GITHUB_CLIENT_SECRET=...
GITHUB_REDIRECT_URI=http://localhost:8080/api/v1/me/connections/github/callback
```

All three are required together. A partial configuration makes the API refuse to
start with an error naming the missing variable.

### 3. Restart the API, not the web app

`GET /api/v1/me/connections` reports `available: [{ "provider": "github", ... }]`
once the client is configured. Contributors connect GitHub from the Stryde
requirements or submission form. Until OAuth is configured, a Stryde that needs
GitHub still publishes, but its check cannot be satisfied, so it routes to a
person instead of blocking contributors with a connection they have no way to
make.

### X (optional)

X → **Developer Portal** → your App → **User authentication settings** →
**OAuth 2.0**, app type **Web App**, confidential client, callback
`http://localhost:8080/api/v1/me/connections/x/callback`. Then set
`X_CLIENT_ID`, `X_CLIENT_SECRET` and `X_REDIRECT_URI`. X issues expiring tokens,
so the API also requests `offline.access` and refreshes them.

### Automatic checks need the worker

Submitting queues a `verification.run` job. A successful automatic check queues
an independent `escrow.payout` job, so a temporary escrow failure does not force
the check to run again:

```bash
cd apps/api && cargo run -- worker
```

Run it beside the API during development. Without it a submission stays on
**Checking** forever, which looks like a product bug and is not one. If an
automatic payout still needs recovery, the contributor can request a retry from
the submission details after the checks pass. The worker stores a signed payout
before broadcasting it and retries that same transaction, rather than signing a
second payment if an RPC or database step fails. A PostgreSQL-backed nonce
reservation coordinates payout signing across worker instances.

### Troubleshooting

| Symptom | Cause |
| :--- | :--- |
| Redirected back with `invalid_token` | The state expired (ten minutes) or the popup was opened from a different session |
| Redirected back with `conflict` | That GitHub account is already connected to another StrydeSpot account |
| `Connect GitHub` is missing from a submission | `GITHUB_*` is not set, so the provider is reported unavailable |
| A check says "Connect your GitHub account" after connecting | The connection may be expired or missing the required public-repository permission; reconnect from the prerequisites row |
| A GitHub check is inconclusive after a `403` | The response may be a provider policy or secondary-rate-limit response; reconnect only when GitHub explicitly rejects the credential, otherwise retry later |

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
| `EMAIL_PROVIDER`, `EMAIL_FROM`, `EMAIL_RESEND_API_KEY` | API | `log` in development; `resend` in production |
| `WEB_APP_URL` | API | Defaults to the first `API_CORS_ORIGINS`; used for links in emails |
| `GOOGLE_CLIENT_ID` / `_SECRET` / `_REDIRECT_URI` | API | Optional |
| `GITHUB_CLIENT_ID` / `_SECRET` / `_REDIRECT_URI` | API | Optional; see [Connecting GitHub and X](#connecting-github-and-x) |
| `X_CLIENT_ID` / `_SECRET` / `_REDIRECT_URI` | API | Optional; same section |
| `RATE_LIMIT_ENABLED` | API | On in production; off is for seeding and load tests |
| `ESCROW_*` | API | See [escrow.md](./escrow.md) |
| `NEXT_PUBLIC_API_URL` | Web | Base URL of the API |
| `NEXT_PUBLIC_SITE_URL` | Web | Canonical origin for metadata |
| `NEXT_PUBLIC_WALLETCONNECT_PROJECT_ID` | Web | Optional; without it only injected wallets are offered |

## Email

With `EMAIL_PROVIDER=log` every message is written to the API log instead of
delivered; the verification link is printed there, which is how a local account
gets confirmed. This is the right default for development and the configuration
layer refuses to start with it in production.

To send real mail, set `EMAIL_PROVIDER=resend`:

1. Create an account at https://resend.com and add the sending domain (for
   example `strydespot.hiflames.dev`). Resend shows DNS records (SPF, DKIM,
   DMARC) to add at your DNS provider; sending stays in testing until the domain
   shows as verified.
2. Create an API key with **Sending access** at https://resend.com/api-keys and
   set `EMAIL_RESEND_API_KEY`. A send-only key is enough and is the safe choice.
3. Set `EMAIL_FROM` to an address on the verified domain, e.g.
   `StrydeSpot <no-reply@strydespot.hiflames.dev>`.
4. Set `WEB_APP_URL` to the web origin so links in notification emails point at
   the app.

At boot, `serve` and `worker` call the sender's health check, so a bad key or an
unreachable provider stops the process instead of failing at the first signup.

Transactional notifications are enqueued inside the same database transaction as
the state change that announces them — a payout, a participation decision, or a
submission decision — so a retried job never sends a stale or duplicate message,
and a rolled-back change never sends mail.

## Tests

```bash
# API: unit + integration (needs DATABASE_URL and REDIS_URL)
cd apps/api && cargo test --all-targets

# Contracts
cd contracts && forge test

# Web
cd apps/web && bun run typecheck && bun run lint
```

Integration tests are named as sentences (`a_rejected_submission_is_final`)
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
