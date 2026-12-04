# Active task — Fly.io deployment config + env reference

Updated 2026-12-04. Status: implemented, reviewed, verified.

## What changed

1. **`apps/api/fly.toml`** (new): Fly.io config for the `stryde-api` binary —
   `[processes]` web=`serve` / worker=`worker` (both map to the image ENTRYPOINT
   via CMD), `[http_service]` on 8080 with `/ready` check, per-group `[[vm]]`
   (web 1gb, worker 512mb) and `[[restart]]` (on-failure ×3). Deploy root is
   `apps/api` (Dockerfile lives there).
2. **`apps/api/Cargo.toml`**: added `tokio-rustls-comp` to the `redis` crate
   features so Upstash `rediss://` URLs connect (without it the crate errors
   "Cannot connect to TCP with TLS without the tls feature"). Cargo.lock now
   pulls `tokio-rustls 0.26`/`rustls` into the redis closure.
3. **`docs/deploy.md`** (new): Vercel (3 vars) and Fly (env table) variable
   lists, first-deploy runbook (`fly launch --no-deploy` → `fly secrets set` →
   `fly run migrate` with `ALLOW_DESTRUCTIVE_SUBMISSION_MIGRATION=true` then
   unset → `fly deploy`), scaling/ops notes. Linked from README docs table.
4. **README.md**: added `docs/deploy.md` row.

## Verified (evidence)

- API reads `API_HOST`/`API_PORT`, **not** `PORT` (config.rs:406-407).
- Production validation refuses: placeholder/short `JWT_SECRET`, localhost
  CORS, non-https `API_PUBLIC_URL`, `EMAIL_PROVIDER=log`, missing
  `CREDENTIAL_ENCRYPTION_KEY`, partial OAuth triples (config.rs:589-631).
- Migration 0011 destructive guard: `migrate` in production requires
  `ALLOW_DESTRUCTIVE_SUBMISSION_MIGRATION=true` (db.rs:93-105).
- Fly maps `[processes]`/`release_command`/`fly run <cmd>` to machine CMD,
  appended to image ENTRYPOINT — verified in flyctl source (InitCmd,
  ToReleaseMachineConfig, machine/run.go:843).
- Graceful shutdown: `shutdown_signal` handles SIGTERM; kill_timeout 30s > 10s
  drain (main.rs).
- `cargo check`, `cargo clippy -D warnings`, `cargo test --lib` (371 passed),
  `cargo fmt --check` all green with the new feature.

## Reviewer findings fixed

- **High**: `ESCROW_CONTRACT_ADDRESS=''` is a malformed-address boot error
  (optional_address has no empty filter); docs now say to *omit* the var, and
  the runbook only sets it when the contract is deployed.
- **Medium**: `EMAIL_PROVIDER` must be set before boot (production refuses
  `log`); docs now mark it required. Single Fly app cannot scope the operator
  key to the worker; docs now state the real exposure (key on disk both
  Machines; web process never reads it).
- **Low**: `DATABASE_MAX_CONNECTIONS` 5 pinned in fly.toml vs code default 10 —
  noted in docs.

## Residual risks / not run

- No live Upstash `rediss://` handshake test (no creds in repo). CA bundle is
  installed in the runtime image, so chain validation should succeed.
- No `fly deploy` smoke test (no Fly account/token here); fly.toml is
  structurally validated with TOML parse only.
- `fly run migrate` semantics verified from source, not from a live app.
