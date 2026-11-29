# Architecture (verified against source)

## Shape

Modular monolith API + separate Next.js client + non-custodial escrow contract.

```
apps/web (Next.js 16, App Router, React 19)
        │  REST /api/v1 (cookie session + bearer token)
apps/api (Rust, Axum 0.8, sqlx 0.9, Postgres, Redis)
        │
contracts/StrydeEscrow.sol (Foundry) on QDay Aevum Testnet (44005)
```

## API

- Layering per module: `http.rs` (routes/DTOs) → `service.rs` (policy + state
  transitions) → `repo.rs` (SQL). Cross-cutting code in `authz/`, `platform/`.
- Modules: `auth`, `users`, `organizations`, `strydes`, `applications`,
  `assignments`, `submissions`, `verification`, `escrow`, `connections`,
  `activity`, `wallets`, and `dashboard` (a read-only projection that owns no
  tables and serves `GET /api/v1/me/dashboard`).
- Errors are problem documents (`application/problem+json`) produced by
  `ApiError`.
- Migrations: `apps/api/migrations/NNNN_name.sql`, applied by sqlx on boot.
  Latest ids: `0006_escrow.sql`, `0007_escrow_evidence_history.sql`.
- State machine for `StrydeStatus` (`draft` → `pending_funding` → `open` →
  `assigned` → `in_progress` → `submitted` → `validating` → `approved` →
  `payment_pending` → `completed`, plus `changes_requested`, `paused`,
  `cancelled`, `expired`, `disputed`). Transitions are declared, not implied.
  A rewarded Stryde is published into `pending_funding`; only a verified funding
  opens it (`confirm_funding`, an automatic trigger the escrow module applies).
  Unpaid work, and a deployment without escrow, opens on publish.
- Verification: `VerificationProvider` trait + registry; requirements carry a
  provider, mode (`automatic`/`manual`/`hybrid`), and policy.
- Escrow: API verifies receipt + event + `getTask` before writing settlement
  state. Chain is authoritative for balances. Reconcile endpoint replays logs.

## Web

- Route groups: `(public)` for discovery/auth, `(workspace)` for signed-in
  organization and personal pages. The signed-in home is `/dashboard`; `/me`
  holds the full held-work and application lists.
- Data fetching: TanStack Query; server state only, no global store for it.
- Global client stores (Zustand): `auth-store` (session/token), `dialog-store`,
  `filters-store`, `stryde-form-store` (create draft).
- UI: shadcn-style components built on **Base UI** (`@base-ui/react`), Tailwind
  v4 with CSS variables in `app/globals.css`. Icons: lucide.
- Design tokens: cool slate neutrals, deep-petrol primary, five semantic tones
  (`live`, `attention`, `good`, `warn`, `bad`), radius 0.75rem. Fonts: Space
  Grotesk (display), Manrope (body), Geist Mono (identifiers/amounts).
- Wallet: Reown AppKit + wagmi + viem in `lib/wallet`.
- API client: `lib/api/*` typed wrappers over `client.ts`; shared view/mutation
  types in `lib/api/types.ts`; status wording in `lib/vocabulary.ts` and
  `lib/format.ts`.

## Documentation

Seven documents in `docs/`: `product.md`, `architecture.md`, `verification.md`,
`escrow.md`, `development.md`, `decisions.md`, `hackathon.md`, plus
`contracts/README.md`. The ADR folder was folded into `decisions.md`; do not
re-create per-topic architecture files without reason.

## Tests

- `apps/api/tests/*.rs` are integration tests against a real Postgres
  (`engine`, `escrow`, `http_contract`, `submissions`, `verification`).
- Web has `typecheck` and `lint`; no unit test suite yet.
- Contracts: Foundry tests in `contracts/test`.
