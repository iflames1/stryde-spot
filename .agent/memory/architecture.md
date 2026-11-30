# Architecture (verified against source, 2026-11-30)

## Shape

Modular monolith API + separate Next.js client + non-custodial escrow contract.

```
apps/web (Next.js 16, App Router, React 19)
        │  REST /api/v1 (cookie session + bearer token) + SSE
apps/api (Rust, Axum 0.8, sqlx 0.9, Postgres, Redis)
        │
contracts/StrydeEscrow.sol (Foundry) on QDay Aevum Testnet (44005)
```

## API

- Layering per module: `http.rs` (routes/DTOs) → `service.rs` (policy + state
  transitions) → `repo.rs` (SQL).
- Modules: `auth`, `users`, `organizations`, `strydes`, `submissions`,
  `verification`, `escrow`, `connections`, `activity`, `wallets`, `dashboard`.
- Errors are problem documents produced by `ApiError`.
- Migrations `apps/api/migrations/NNNN_name.sql`, applied by sqlx on boot.
  Latest: `0010_multislot.sql` (v2 cut: deletes old rows, drops
  `applications`/`assignments`, adds `escrow_slots`, `review_mode`).
- **Stryde state machine is five states**: `draft`, `open`, `paused`,
  `completed`, `cancelled` (`modules/strydes/domain.rs`). Triggers: `publish`,
  `pause`, `resume`, `cancel`, `complete` (automatic).
- A Stryde is created as a draft and its escrow is prepared in the same request.
  `confirm_funding` publishes it: `draft → open` as a verified consequence.
- Submissions own per-contributor progress: `submitted`, `verified`, `approved`,
  `rejected`, `superseded`. One open submission per contributor per Stryde.
- Escrow: `escrow_tasks` (amount_per_slot, slots, paid_slots, operator_may_pay,
  state `awaiting_funding|funded|settled|refunded`) and `escrow_slots` (one row per
  allocated place: contributor, submission, evidence hash, tx). The API verifies
  receipt + event + `getTask` before writing settlement state.
- `POST /submissions/{id}/approve` records approval, allocates the lowest free
  place, and returns a `PayoutInstruction` naming the exact `paySlot` call.
- Automatic review: the **worker** (never the API process) holds the platform key
  and calls `paySlot` for tasks funded with `operatorMayPay = true`.
- Live updates: `GET /strydes/{id}/events` is an SSE stream of a fingerprint
  (`version|status|submission count|paid slots`); the client refetches on change.
- Discovery defaults to `open`, `paused`, `completed`.

## Web

- Route groups: `(public)` for discovery/auth, `(workspace)` for signed-in pages.
  `/dashboard` is the signed-in home; `/me` holds the full lists.
- Data fetching: TanStack Query; server state only, no global store for it.
- Global client stores (Zustand): `auth-store`, `dialog-store`, `filters-store`,
  `stryde-form-store` (create draft).
- Creating a Stryde funds it in one flow: create → `approve` → `fundTask` →
  confirm, with a linked wallet required first (it becomes primary).
- UI: shadcn-style components on **Base UI** (`@base-ui/react`), Tailwind v4.
- Wallet: Reown AppKit + wagmi + viem in `lib/wallet`; the ABI is
  `lib/escrow/abi.ts` (`fundTask`, `paySlot`, `refundTask`, `getTask`).

## Documentation

`docs/`: `product.md`, `architecture.md`, `verification.md`, `escrow.md`,
`development.md`, `decisions.md`, `hackathon.md`, plus `contracts/README.md`.

## Tests

- `apps/api/tests/escrow.rs` is the integration suite (real Postgres, scripted
  chain gateway): create+fund, multi-place payout, evidence coverage, wallet
  requirement, cancel guard, resubmission, pause/resume.
- Web has `typecheck`, `lint`, `build`; no unit test suite.
- Contracts: `forge test` (28 tests, including the Shanghai opcode guard).
