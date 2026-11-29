# StrydeSpot

**Where opportunities get discovered, funded and completed.**

StrydeSpot is a platform where organizations publish paid work (**Strydes**),
contributors find and deliver it, and reviewers decide whether it is done. The
reward is committed before work starts and released when the work is approved.

## Two journeys, one product

**Organizations** create a project, publish a Stryde with clear requirements and
a reward, review applications, assign a contributor, and approve the delivered
work.

**Contributors** browse opportunities, apply, track the application, deliver work
with evidence for each requirement, and get paid on approval.

Neither side needs to understand the payment rail to use the product. Amounts are
shown in dollars; settlement detail appears only when a payment is authorized.

## How payment works

The reward is held by `StrydeEscrow` on QDay Aevum Testnet and released to the
contributor when the organization approves the work. The contract is
authoritative for balances. The API verifies every transaction — receipt, event,
sender, amount and contract state — before it records a payment; the browser
never decides that a payment happened.

> **QDay Aevum Builder Challenge submission** — one complete stablecoin payment
> flow on QDay Aevum Testnet, built on the existing StrydeSpot product rather
> than as a separate demo.
>
> Chain `44005` · tUSD8 `0x456569838f1d43009A91ebA4263147Afd7233483` · six
> decimals · RPC `https://rpc-test.qday.info`
>
> The contract is deployed per environment. Until `ESCROW_CONTRACT_ADDRESS` is
> set, `GET /api/v1/escrow/config` reports `enabled: false` and the rest of
> StrydeSpot runs normally.

## The flow

1. An organization creates a Stryde with a dollar reward.
2. It funds the Stryde. The tokens move into `StrydeEscrow` and are locked.
3. A contributor is chosen in StrydeSpot and assigned in the contract.
4. The contributor delivers work and anchors the revision's **evidence hash**.
5. The organization **approves and pays in one action**; the contract releases
   the reward.
6. The Stryde becomes **Completed** only after the settlement is verified.

A change request produces a new revision, which re-anchors the commitment; the
settlement names the commitment it pays for, so a superseded revision can never
be paid.

```mermaid
sequenceDiagram
    participant Org
    participant App as StrydeSpot API
    participant Contract as StrydeEscrow (Aevum 44005)
    participant Contributor

    Org->>App: create Stryde (reward in dollars)
    Org->>Contract: fundTask(taskId, amount)
    Contract-->>App: TaskFunded (receipt verified)
    Org->>App: choose contributor
    Org->>Contract: assignContributor(taskId, contributor)
    Contract-->>App: ContributorAssigned (receipt verified)
    Contributor->>Contract: submitEvidence(taskId, evidenceHash)
    Contract-->>App: EvidenceSubmitted (hash matched to submission)
    Org->>App: approve submission
    Org->>Contract: settle(taskId, evidenceHash)
    Contract-->>Contributor: tokens
    Contract-->>App: TaskSettled (receipt + getTask verified)
    App-->>Org: Stryde Completed
```

## Why this is a real payment flow

- **Escrow is authoritative.** Balances and settlement live on-chain. The API
  writes a row only after verifying the receipt, the event and `getTask`.
- **Evidence is committed, not described.** With delivery, the contributor signs
  a hash derived from that exact revision and its evidence. Settlement names that
  hash, so payment cannot be redirected to a revision nobody approved.
- **The funder cannot take the money back after evidence exists.** A refund is
  allowed before assignment, or after a timeout on an assigned task with no
  evidence. Evidence closes that path.
- **The app cannot pay itself.** There is no platform key and no custodial
  wallet. The organization signs its own transactions.
- **Lost responses are recoverable.** Every confirmation is idempotent and a
  reconcile endpoint replays on-chain events into the database.

## Architecture

```
┌──────────────────────┐        ┌─────────────────────────────┐
│ Next.js web          │        │ Rust + Axum API             │
│ wallet via wagmi     │──API──▶│ domain, authz, evidence     │
│ escrow panel         │        │ escrow verification service  │
└──────────┬───────────┘        └──────────────┬──────────────┘
           │                                   │ JSON-RPC
           │ signs                            │ reads receipts, logs, getTask
           ▼                                   ▼
     ┌────────────────────────────────────────────────────┐
     │ StrydeEscrow on QDay Aevum Testnet (chain 44005)   │
     │ non-custodial · one-way state machine              │
     └────────────────────────────────────────────────────┘
           │                                   │
           └──────── PostgreSQL ───────────────┘
               application facts, evidence records,
               escrow observations, transaction history
```

- **PostgreSQL** is authoritative for application data, permissions,
  organization membership, submissions and evidence.
- **The contract** is authoritative for escrow balances and settlement state.
- **The API** is the bridge: it verifies the chain and refuses to record a state
  the chain does not support.

More: [architecture](./docs/architecture.md) · [escrow](./docs/escrow.md) ·
[contract](./contracts/README.md).

## Repository layout

```
stryde-spot/
├── apps/
│   ├── api/            Rust + Axum. Domain, authz, evidence, escrow verification.
│   └── web/            Next.js. Presentation and wallet-signed transactions.
├── contracts/          Foundry. StrydeEscrow, tests, deploy scripts.
├── docs/               Product, architecture, escrow, development, decisions.
├── scripts/            seed-demo.sh
└── .github/workflows   CI definitions.
```

## Stack

| Layer | Choice |
| :--- | :--- |
| API | Rust, Axum, Tokio, `sqlx`, `tracing`, `utoipa` |
| Web | Next.js (App Router), TypeScript, Tailwind, Base UI, TanStack Query, Zustand |
| Wallets | wagmi + viem + Reown AppKit; SIWE for sign-in |
| Contracts | Solidity 0.8.28, Foundry, no external contract dependencies |
| Database | PostgreSQL 18 |
| Cache / ephemeral | Redis 7 |
| Payment rail | Escrow on QDay Aevum Testnet (chain 44005) |
| Package managers | `bun` for web, `cargo` for API, `forge` for contracts |

## Quick start

Requires Docker (or local PostgreSQL/Redis), Rust stable, Bun and Foundry.

```bash
# 1. Infrastructure
docker compose up -d

# 2. Environment
cp .env.example .env
cp apps/web/.env.example apps/web/.env.local

# 3. Database
cd apps/api && cargo run -- migrate

# 4. API
cd apps/api && cargo run

# 5. Worker, in a second terminal
cd apps/api && cargo run -- worker

# 6. Web
cd apps/web && bun install && bun run dev
```

Optional, for a database that looks like a product rather than a test run:

```bash
set -a; . ./.env; set +a
./scripts/seed-demo.sh reset
```

| URL | Purpose |
| :--- | :--- |
| `GET /health` | Liveness |
| `GET /ready` | Readiness (database + cache) |
| `GET /api/v1/chains` | The settlement network |
| `GET /api/v1/escrow/config` | Escrow contract, token and decimals |
| `GET /api/v1/strydes/{id}/escrow` | Escrow state and transaction history |
| `GET /api/v1/openapi.json` | Generated OpenAPI 3.1 document |
| `GET /docs` | Interactive reference (development only) |

If PostgreSQL or Redis is already listening on the default ports, set
`POSTGRES_PORT` / `REDIS_PORT` in `.env` and point `DATABASE_URL` / `REDIS_URL`
at the free ports.

## Deploy the escrow contract

The token and the refund delay are fixed at deployment, so the terms cannot
change after money is locked. There is no owner, no admin and no upgrade path:
the deployer has no role afterwards. The deployer needs tQDAY for gas, not
tokens.

```bash
cd contracts
forge install foundry-rs/forge-std --no-git   # first time only

forge test

# 1. Import the deployer key into an encrypted keystore.
cast wallet import aevum-deployer --interactive

# 2. Check the network and the wallet before spending gas.
./script/preflight.sh <deployer-address>

# 3. Deploy.
REFUND_DELAY_SECONDS=1209600 \
forge script script/Deploy.s.sol:Deploy \
  --rpc-url https://rpc-test.qday.info \
  --account aevum-deployer \
  --broadcast
```

Then set the printed address in the API environment and restart it:

```dotenv
ESCROW_CONTRACT_ADDRESS=0x...
```

`cargo run -- check-config` should report
`escrow: configured (chain 44005)`, and
`curl localhost:8080/api/v1/escrow/config` should return `"enabled": true`.

> **The build targets Shanghai.** QDay Aevum supports `PUSH0` but not Cancun's
> `MCOPY`. A default 0.8.28 build deploys fine and then reverts with
> `invalid opcode: MCOPY` inside `fundTask`. `evm_version` is pinned in
> `contracts/foundry.toml` and guarded by a test plus `script/preflight.sh`.

## Verifying a change

```bash
# Contracts
cd contracts && forge fmt --check && forge test

# API
cd apps/api
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets        # integration tests need DATABASE_URL and REDIS_URL

# Web
cd apps/web
bun run format:check && bun run lint && bun run typecheck && bun run build
```

The integration suites talk to a real PostgreSQL and Redis. The escrow lifecycle
test uses a real database and a scripted chain gateway, so authorization,
idempotency and state merges are exercised without depending on a public node.

## Security model

- **No private keys in the application.** The API can only read the chain.
- **Receipts are verified, not trusted.** Status, confirmations, contract
  address, event signature, task key, actor, sender and amount are checked.
- **Contract state is cross-checked.** A valid event on the wrong state is
  refused; `getTask` must agree.
- **Amounts are integers.** `numeric(78,0)` in PostgreSQL, `uint256` on-chain,
  decimal strings over JSON. A dollar amount is entered in the interface and
  converted once.
- **Idempotent confirmations.** Replaying a transaction returns the same view;
  a different transaction for the same step is a conflict.
- **Submitted content is not HTML.** The body is Markdown, rendered without raw
  HTML, so a stored script cannot execute in a reviewer's browser.
- **Safe token movement.** Non-reentrant functions, checks-effects-interactions,
  explicit transfer return handling, and a fee-on-transfer guard.

## Scope and limitations

- Escrow supports **one contributor per Stryde** (`capacity = 1`). Multi-slot
  escrow is deliberately out of scope for the challenge.
- Refunds are pre-assignment, or post-assignment after the contract's delay with
  **no evidence**. There is no dispute system.
- The contract is deployed per environment, not upgradeable, with no owner and no
  rescue function.
- Media uploads in submissions are disabled; the body is Markdown and evidence
  can be a link or a file reference.
- Reputation scoring, disputes and additional payment rails are not implemented.

## Documentation

| Document | Answers |
| :--- | :--- |
| [docs/product.md](./docs/product.md) | What the product is, who uses it, the Stryde and its lifecycle |
| [docs/architecture.md](./docs/architecture.md) | Services, layering, domain, data model, API, events, web app |
| [docs/verification.md](./docs/verification.md) | How a requirement is checked, and what the four results mean |
| [docs/escrow.md](./docs/escrow.md) | Trust boundaries, settlement, idempotency, threat model |
| [docs/development.md](./docs/development.md) | Environment, local setup, demo data, tests, troubleshooting |
| [docs/decisions.md](./docs/decisions.md) | The choices that would be expensive to reverse |
| [docs/hackathon.md](./docs/hackathon.md) | The submission text and the demo script |
| [contracts/README.md](./contracts/README.md) | Contract API, tests, deployment and security model |
