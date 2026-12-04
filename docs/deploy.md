# Deploying StrydeSpot

How the pieces of StrydeSpot are hosted, what each environment variable means,
and the first-deploy runbook.

## Architecture

| Piece | Host | Notes |
| :--- | :--- | :--- |
| Web app (`apps/web`) | Vercel | Next.js 16. Static/prerendered; only `NEXT_PUBLIC_*` vars, no secrets |
| API (`apps/api`, binary mode `serve`) | Fly.io | `web` process group, `[http_service]` on 8080 |
| Worker (same binary, mode `worker`) | Fly.io | `worker` process group, same app, no public traffic |
| PostgreSQL | Neon | Durable source of truth. Use a pooled connection string |
| Redis | Upstash | Ephemeral only: SIWE nonces, OAuth flow state, rate-limit counters, job leases |

Everything is reachable from anywhere; there is no private network to
configure. The API reads configuration from its own environment, so the
connection URLs (Neon, Upstash) are set on the Fly app as secrets.

```
Browser ──► Vercel (web) ──► Fly.io (api) ──► Neon (Postgres)
                                    │
                                    └──────► Upstash (Redis)
                        Fly.io (worker) ─────► Neon, Upstash, QDay RPC
```

## Vercel — environment variables (`apps/web`)

Only these are read, and only `NEXT_PUBLIC_*` values reach the browser. Add
them in Vercel → Project → Settings → Environment Variables.

| Variable | Example | Required |
| :--- | :--- | :--- |
| `NEXT_PUBLIC_API_URL` | `https://stryde-spot-api.fly.dev` | Yes |
| `NEXT_PUBLIC_SITE_URL` | `https://strydespot.hiflames.dev` | Yes; must match an entry in the API's `API_CORS_ORIGINS` |
| `NEXT_PUBLIC_WALLETCONNECT_PROJECT_ID` | from [cloud.reown.com](https://cloud.reown.com) | Optional; without it only browser-injected wallets are offered |

Point the Vercel project root at `apps/web` with the build command
`bun install && bun run build` (or `next build` if you use npm). The
production domain **must** be listed in the API's `API_CORS_ORIGINS`, and the
SIWE domain check derives from the API's own `API_PUBLIC_URL`, not from Vercel.

## Fly.io — environment variables (`apps/api`)

Set secrets with `fly secrets set`, plain configuration in `fly.toml [env]`.

| Variable | Example | Where | Required |
| :--- | :--- | :--- | :--- |
| `ENVIRONMENT` | `production` | `fly.toml [env]` | Yes |
| `API_HOST` | `0.0.0.0` | `fly.toml [env]` | Yes |
| `API_PORT` | `8080` | `fly.toml [env]` | Yes; the binary reads `API_PORT`, not `PORT` |
| `API_PUBLIC_URL` | `https://stryde-spot-api.fly.dev` | secret | Yes; https, no trailing slash |
| `API_CORS_ORIGINS` | `https://strydespot.hiflames.dev` | secret | Yes; no localhost in production |
| `WEB_APP_URL` | `https://strydespot.hiflames.dev` | secret | Yes; origin used for links in emails |
| `DATABASE_URL` | `postgresql://user:pass@…neon.tech/neondb?sslmode=require` | secret | Yes |
| `DATABASE_MAX_CONNECTIONS` | `5` | `fly.toml [env]` | Optional; keep small, the pool is per-process. The file pins `5`; the code default is `10` |
| `REDIS_URL` | `rediss://default:…@…upstash.io:6379` | secret | Yes; `rediss://` requires the `tokio-rustls-comp` feature (added) |
| `JWT_SECRET` | `openssl rand -base64 48` | secret | Yes; ≥32 bytes, no `dev-only`/`insecure` |
| `CREDENTIAL_ENCRYPTION_KEY` | `openssl rand -base64 32` | secret | **Required in production**; encrypts stored GitHub/X tokens |
| `EMAIL_PROVIDER` | `resend` | secret | **Required in production**; `log` is refused, so the app cannot boot without a real provider |
| `EMAIL_FROM` | `StrydeSpot <no-reply@strydespot.hiflames.dev>` | secret | Yes; domain must be verified in Resend |
| `EMAIL_RESEND_API_KEY` | `re_…` | secret | Required with `EMAIL_PROVIDER=resend` |
| `GOOGLE_CLIENT_ID` / `GOOGLE_CLIENT_SECRET` / `GOOGLE_REDIRECT_URI` | | secret | All three together, or none |
| `GITHUB_CLIENT_ID` / `GITHUB_CLIENT_SECRET` / `GITHUB_REDIRECT_URI` | | secret | All three together, or none |
| `X_CLIENT_ID` / `X_CLIENT_SECRET` / `X_REDIRECT_URI` | | secret | All three together, or none |
| `WORKER_INSTANCE_ID` | `worker-1` | secret | Optional; used when leasing jobs |
| `OUTBOX_POLL_INTERVAL_MS`, `JOB_POLL_INTERVAL_MS` | `1000` | secret | Optional |
| `RATE_LIMIT_ENABLED` | `true` | `fly.toml [env]` | Optional |
| `LOG_LEVEL` | `info` | `fly.toml [env]` | Optional; JSON logs are forced in production |
| `ESCROW_RPC_URL` | `https://rpc-test.qday.info` | secret | Optional; https required when escrow is enabled |
| `ESCROW_CHAIN_ID` | `44005` | secret | Optional |
| `ESCROW_CONTRACT_ADDRESS` | `0x…` | secret | Optional; **omit the variable entirely** to run without the escrow rail (an empty string is treated as malformed and refuses boot) |
| `ESCROW_TOKEN_ADDRESS`, `_SYMBOL`, `_DECIMALS` | defaults | secret | Optional |
| `ESCROW_CONFIRMATIONS`, `ESCROW_EXPLORER_URL`, `ESCROW_SYNC_STALE_SECONDS`, `ESCROW_RPC_TIMEOUT_SECONDS` | defaults | secret | Optional |
| `ESCROW_OPERATOR_PRIVATE_KEY` (or `PRIVATE_KEY_EVM`) | `0x…` | secret | **Worker only**; enables automatic payouts; never set on the API process |
| `ESCROW_AUTOPAY_ENABLED` | `true` | secret | Optional; off stops new automatic payouts without touching locked funds |
| `ALLOW_DESTRUCTIVE_SUBMISSION_MIGRATION` | `true` | one-off | Only for the first `fly run migrate`; see below |

Because the API and worker share one app and image, the operator key is
present on both Machines. The `web` process never reads it — `worker_escrow`
is only built in `worker` mode — so a compromised API process cannot sign
payouts; the residual exposure is that the key still sits on disk in both
Machines. Keep it a Fly secret rather than putting it in `[env]`.

## First deploy

Neon and Upstash are external, so there is no `fly launch` for them. Create
them in their dashboards and note the connection strings.

```bash
# 1. Create the Fly app (apps/api is the deploy root)
cd apps/api
fly launch --name stryde-spot-api --no-deploy --region iad

# 2. Set secrets (every value below; see the tables above for required vs optional)
#    Leave ESCROW_CONTRACT_ADDRESS *unset* (not empty) to run without escrow.
fly secrets set \
  API_PUBLIC_URL=https://stryde-spot-api.fly.dev \
  API_CORS_ORIGINS=https://strydespot.hiflames.dev \
  WEB_APP_URL=https://strydespot.hiflames.dev \
  DATABASE_URL='postgresql://…' \
  REDIS_URL='rediss://…' \
  JWT_SECRET='…' \
  CREDENTIAL_ENCRYPTION_KEY='…' \
  EMAIL_PROVIDER=resend \
  EMAIL_FROM='StrydeSpot <no-reply@strydespot.hiflames.dev>' \
  EMAIL_RESEND_API_KEY='re_…' \
  ESCROW_RPC_URL=https://rpc-test.qday.info \
  ESCROW_CHAIN_ID=44005 \
  WORKER_INSTANCE_ID=worker-1

# Optional: only when the escrow contract has been deployed. Omit this line
# otherwise — an empty string is a malformed address and refuses boot.
# fly secrets set ESCROW_CONTRACT_ADDRESS=0x…
# Optional: only when automatic payouts should run.
# fly secrets set ESCROW_OPERATOR_PRIVATE_KEY=0x…

# 3. Apply migrations. 0011 deletes old submission history, so it needs
# explicit approval on a fresh database too.
fly secrets set ALLOW_DESTRUCTIVE_SUBMISSION_MIGRATION=true
fly run migrate
fly secrets unset ALLOW_DESTRUCTIVE_SUBMISSION_MIGRATION

# 4. Deploy web + worker
fly deploy

# 5. Point Vercel at the app and verify
fly logs
curl -fsS https://stryde-spot-api.fly.dev/ready   # {"status":"ready","database":true,"cache":true}
```

Migrations run once, as a one-off `fly run migrate`, never on every deploy.
If the migrate step fails, fix the cause and re-run it before deploying; the
`/ready` check fails fast on a bad DATABASE_URL or REDIS_URL, which surfaces a
mis-set secret instead of a healthy-looking but broken instance.

## Scaling and operations

- Both process groups are in one app; scale independently:
  `fly scale count web=2 worker=1`.
- The API is stateless; the worker leases jobs with `FOR UPDATE SKIP LOCKED`
  and re-queues stale leases (`reclaim_stale`), so several workers are safe.
- The `/health` and `/ready` endpoints are wired into the `http_service.checks`
  for the `web` group. The worker has no public endpoint; watch it with
  `fly logs --process worker`.
- Machine sizes live in `fly.toml [[vm]]`; `fly deploy` resets manual
  `fly scale vm` changes to the file, so edit the file instead.
- Outbound data to Neon/Upstash/QDay is ordinary egress (billed by GB); keep
  both Machines in the same region as the primary region to keep latency low.
