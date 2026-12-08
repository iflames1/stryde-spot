# StrydeSpot

### Where opportunities get discovered, funded and completed.

StrydeSpot is a platform where organizations publish paid work (Strydes), contributors find and deliver it, and rewards are released for approved submissions.

Organizations fund rewards before work begins, giving contributors greater confidence that the agreed payment is available.

StrydeSpot brings opportunity discovery, work submission, verification, approval, and payment into one platform, with on-chain escrow powered by QDay Aevum.

## Live Application

**[https://strydespot.hiflames.dev/](https://strydespot.hiflames.dev/)**

## The Problem

Finding people to execute work is easy. Ensuring that the work gets completed and contributors actually receive their agreed rewards is harder.

Traditional opportunity platforms often rely on manual coordination and trust between organizations and contributors. Payment arrangements can be unclear, and contributors may have little assurance that rewards will be available after completing their work.

StrydeSpot addresses this by bringing opportunity discovery, work submission, approval, and payment into one platform.

## How StrydeSpot Works

### For Organizations

1. Create an organization and set up a project.
2. Publish a Stryde with a defined scope, requirements, reward, and available places.
3. Fund the reward through on-chain escrow.
4. Review submissions and approve completed work, or opt into automatic review where supported.
5. Approved contributors receive their rewards.

### For Contributors

1. Browse available Strydes.
2. Find opportunities that match their skills and interests.
3. Complete the work and submit evidence for the requirements.
4. Track submission status.
5. Receive the agreed reward when their work is approved.

## QDay Blockchain Integration

StrydeSpot integrates with **QDay Aevum Testnet** to provide an on-chain escrow and payment settlement layer.

When an organization creates a Stryde, its total reward is deposited into the `StrydeEscrow` smart contract. The funds remain in escrow until individual submissions are approved and their corresponding rewards are released.

### Escrow Workflow

1. **Funding:** An organization creates a Stryde and funds its reward through the smart contract.
2. **Submission:** Contributors submit completed work alongside supporting evidence.
3. **Approval:** The organization reviews and approves submissions, or automatic verification processes eligible submissions when enabled.
4. **Settlement:** The corresponding reward is transferred to the contributor's linked wallet.
5. **Completion:** The Stryde is marked as completed when all available reward places have been paid.

Each reward place is settled independently.

### Deployed Smart Contract

| Property         | Value                                        |
| ---------------- | -------------------------------------------- |
| Contract         | StrydeEscrow                                 |
| Network          | QDay Aevum Testnet                           |
| Chain ID         | `44005`                                      |
| Contract Address | `0xc9af3bb931ecd5e95426a817546983c6cbc12bb0` |
| Payment Token    | tUSD8                                        |
| Token Decimals   | 6                                            |
| RPC              | `https://rpc-test.qday.info`                 |

- **Contract Explorer:** [View StrydeEscrow](https://explorer-test.qday.info/address/0xc9af3bb931ecd5e95426a817546983c6cbc12bb0)
- **Payment Token:** `0x456569838f1d43009A91ebA4263147Afd7233483`

### Escrow Security and Settlement

The smart contract is authoritative for escrow balances and settlement.

- Rewards are funded before a Stryde opens for submissions.
- Each reward place can only be paid once.
- Manual-review payments require organization approval.
- Automatic-review payments are permitted only when the funder explicitly opts in.
- The platform operator cannot refund funds or change reward amounts.
- Unpaid rewards can be refunded subject to the contract's settlement conditions.
- Payment transactions are verified against receipts, emitted events, transaction details, and contract state before being recorded by the API.

The backend does not independently decide that a payment has occurred based on a frontend response or database update.

## Architecture

StrydeSpot separates application state from financial state.

```mermaid
flowchart TB
    U[Organizations & Contributors]

    subgraph APP["StrydeSpot Application"]
        WEB[Next.js Web Application]
        API[Rust + Axum API]
        DB[(PostgreSQL)]
        REDIS[(Redis)]
    end

    subgraph QDAY["QDay Aevum Testnet"]
        ESCROW[StrydeEscrow]
        TOKEN[tUSD8]
    end

    U --> WEB
    WEB -->|API Requests| API
    WEB -->|Wallet-signed Transactions| ESCROW
    API --> DB
    API --> REDIS
    API -->|JSON-RPC Reads and Verification| ESCROW
    ESCROW --> TOKEN
```

### Component Responsibilities

| Component               | Responsibility                                                                                       |
| ----------------------- | ---------------------------------------------------------------------------------------------------- |
| Next.js                 | User interface, opportunity discovery, submissions, organization management, and wallet interactions |
| Rust / Axum             | Business logic, authentication, authorization, evidence processing, and escrow verification          |
| PostgreSQL              | Organizations, projects, Strydes, submissions, evidence, and transaction records                     |
| Redis                   | Caching and ephemeral application state                                                              |
| Solidity Smart Contract | Escrow funding, reward allocation, settlement, and refunds                                           |
| QDay Aevum              | Blockchain infrastructure for escrow and payment transactions                                        |

### Trust Boundaries

- PostgreSQL is authoritative for application data, permissions, organization membership, submissions, and evidence.
- The smart contract is authoritative for escrow balances and settlement state.
- The API verifies blockchain transactions and refuses to record financial states that the contract does not support.

## Technology Stack

| Layer              | Technologies                               |
| ------------------ | ------------------------------------------ |
| Frontend           | Next.js, TypeScript, Tailwind CSS, Base UI |
| Backend            | Rust, Axum, Tokio                          |
| Database           | PostgreSQL, SQLx                           |
| Cache              | Redis                                      |
| Smart Contracts    | Solidity, Foundry                          |
| Blockchain         | QDay Aevum Testnet                         |
| Wallet Integration | wagmi, viem, Reown AppKit                  |
| Authentication     | Sign-In with Ethereum (SIWE)               |
| API Documentation  | OpenAPI 3.1                                |

## Source Code

**[GitHub Repository](https://github.com/iflames1/stryde-spot)**

The repository contains the application source code, backend services, smart contracts, deployment scripts, and supporting documentation.

### Repository Structure

```text
stryde-spot/
├── apps/
│   ├── api/             Rust + Axum API
│   └── web/             Next.js application
├── contracts/           Solidity smart contracts
├── docs/                Technical documentation
├── scripts/             Development scripts
└── .github/workflows/   CI workflows
```

## Running Locally

### Prerequisites

- Rust stable
- Bun
- Docker
- Foundry

### Setup

```bash
# Start PostgreSQL and Redis
docker compose up -d

# Configure environment variables
cp .env.example .env
cp apps/web/.env.example apps/web/.env.local

# Run database migrations
cd apps/api && cargo run -- migrate

# Start the API
cd apps/api && cargo run

# Start the worker in another terminal
cd apps/api && cargo run -- worker

# Install dependencies and start the frontend
cd apps/web && bun install && bun run dev
```

See the development documentation for complete environment configuration and setup instructions.

## Security & Reliability

StrydeSpot incorporates safeguards around financial operations and user-submitted content.

- **Transaction verification:** Blockchain receipts, events, and contract state are verified before payment records are updated.
- **Idempotent settlement:** Repeated transaction confirmations cannot create duplicate payments.
- **Access control:** Manual and automatic settlement permissions are separated.
- **Financial precision:** Token amounts use integer units rather than floating-point arithmetic.
- **Smart contract protection:** Non-reentrant functions, checks-effects-interactions, and explicit token transfer handling.
- **Content safety:** Submitted Markdown is rendered without raw HTML execution.
- **Recoverability:** On-chain events can be reconciled against application records.

## Scope & Limitations

- StrydeSpot currently operates on QDay Aevum Testnet.
- Escrow supports up to 32 reward places per Stryde.
- Rewards are denominated in tUSD8.
- Each reward place is settled independently.
- A refund returns unpaid places and is refused once a place has been paid.
- Dispute resolution is not currently implemented.
- Additional payment networks and reputation scoring are outside the current implementation.

## Further Documentation

| Document                               | Description                                        |
| -------------------------------------- | -------------------------------------------------- |
| [Product](docs/product.md)             | Product overview and Stryde lifecycle              |
| [Architecture](docs/architecture.md)   | Services, data model, and application architecture |
| [Verification](docs/verification.md)   | Submission requirements and verification logic     |
| [Escrow](docs/escrow.md)               | Escrow mechanics, settlement, and security model   |
| [Development](docs/development.md)     | Local setup, testing, and troubleshooting          |
| [Deployment](docs/deploy.md)           | Infrastructure and deployment instructions         |
| [Smart Contracts](contracts/README.md) | Contract interfaces, deployment, and testing       |

---

**StrydeSpot: Where opportunities get discovered, funded and completed.**
