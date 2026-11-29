# StrydeEscrow

A single, non-upgradeable escrow contract for StrydeSpot tasks, denominated in
the official QDay Aevum Testnet stablecoin **tUSD8**
(`0x456569838f1d43009A91ebA4263147Afd7233483`, six decimals).

There is no owner, no proxy and no rescue function. The token and the refund
delay are fixed at deployment, so the terms cannot change after money is locked.

## State machine

```
        fundTask                 assignContributor            submitEvidence
None ───────────▶ Funded ─────────────────────▶ Assigned ──────────────────▶ EvidenceSubmitted
                    │                              │                              │    ▲
                    │ refund                       │ refund after delay            │    │ re-anchor
                    ▼                              ▼                              │    │ (new revision)
                 Refunded                       Refunded                          │    └───┘
                                                                                  │
                                                          settle (funder, named)  ▼
                                                                               Settled
```

`submitEvidence` may be called again while the task is unsettled, so a review that
requests changes produces a **new commitment for the new revision**. `settle`
takes the commitment it is paying for and reverts if the anchored hash differs,
so a re-anchor between approval and signature cannot redirect the payment.

| State | Meaning | Who can move it | Next |
| :--- | :--- | :--- | :--- |
| `None` | No task with this id | anyone with the token | `Funded` |
| `Funded` | Tokens are locked | the funder | `Assigned`, `Refunded` |
| `Assigned` | A contributor is named | the funder (`assign`) | `EvidenceSubmitted`, `Refunded` after delay |
| `EvidenceSubmitted` | Evidence hash anchored | the funder (`settle`) | `Settled` |
| `Settled` | Contributor paid | — | terminal |
| `Refunded` | Funder repaid | — | terminal |

Every transition is one-way. A task id can be funded once; a task can be settled
or refunded once.

## API

| Function | Caller | Effect |
| :--- | :--- | :--- |
| `fundTask(bytes32 taskId, uint256 amount)` | funder | `transferFrom` the funder, record the task |
| `assignContributor(bytes32 taskId, address contributor)` | funder | Name the payee |
| `submitEvidence(bytes32 taskId, bytes32 evidenceHash)` | assigned contributor | Commit the evidence, or replace it for a new revision |
| `settle(bytes32 taskId, bytes32 expectedEvidenceHash)` | funder | Pay the contributor against the named commitment |
| `refund(bytes32 taskId)` | funder | Return the funds, mark refunded |
| `getTask(bytes32 taskId)` | anyone | Read the task |
| `taskExists(bytes32 taskId)` | anyone | Whether the id was funded |

### Events

```solidity
event TaskFunded(bytes32 indexed taskId, address indexed funder, uint256 amount);
event ContributorAssigned(bytes32 indexed taskId, address indexed contributor);
event EvidenceSubmitted(bytes32 indexed taskId, address indexed contributor, bytes32 indexed evidenceHash);
event TaskSettled(bytes32 indexed taskId, address indexed contributor, uint256 amount);
event TaskRefunded(bytes32 indexed taskId, address indexed funder, uint256 amount);
```

The task id is derived deterministically by the API from the Stryde UUID:

```text
taskId = bytes32(stryde_uuid_bytes || 16 zero bytes)
```

## Refund rules

- **Before assignment:** the funder can reclaim at any time.
- **After assignment, no evidence:** the funder can reclaim once
  `refundDelay` has elapsed since assignment. This prevents an unresponsive
  contributor from locking funds forever.
- **After evidence:** no refund. The only on-chain outcome is settlement, and
  settlement must name the anchored commitment.

There is no dispute system. Evidence closes the refund path, which is the
intended safety property: the funder cannot take back money from delivered work.

## EVM target: Shanghai, not Cancun

QDay Aevum Testnet supports `PUSH0` (Shanghai) but **not** `MCOPY` (Cancun).
Foundry's solc 0.8.28 build defaults to Cancun, and the resulting bytecode
compiles, deploys and reads perfectly — then reverts with
`invalid opcode: MCOPY` inside the first function that copies memory. That is
`fundTask`, because it encodes a call to the token.

The symptom is worth recognising: the transaction fails with `status: 0x0`,
**no logs**, and `gasUsed` equal to the gas limit. There is no revert reason
because the chain does not know the opcode.

`foundry.toml` therefore pins:

```toml
solc_version = "0.8.28"
evm_version = "shanghai"
```

Two guards keep it pinned:

- `test/EvmCompatibility.t.sol` walks the compiled runtime bytecode (skipping
  `PUSH` data) and fails on `MCOPY`, `TLOAD`, `TSTORE`, `BLOBHASH` or
  `BLOBBASEFEE`. It also asserts the walker can *see* `PUSH0`, so a broken scanner
  cannot pass silently.
- `script/check-evm-version.sh` performs the same check on the built artifact, and
  `script/preflight.sh` runs it before a deploy.

Raising `evm_version` is therefore a deliberate act that fails a test first.

## Security properties

- **Checks-effects-interactions and a reentrancy guard.** State is written before
  the token transfer, and `nonReentrant` blocks a token that calls back.
- **Safe transfer handling.** Both boolean-returning and non-returning ERC-20
  tokens are accepted; an explicit `false` is a revert.
- **Under-collateralisation guard.** The contract measures the balance delta and
  refuses fee-on-transfer tokens that would leave the task short.
- **Explicit authorization.** Only the funder assigns, settles or refunds; only
  the assigned contributor submits evidence.
- **No double settlement.** `settle` requires `EvidenceSubmitted`, checks the
  named hash, and writes `Settled` before paying.
- **The payment names its evidence.** A re-anchor after approval makes `settle`
  revert with `EvidenceMismatch(anchored, expected)` rather than paying against a
  revision nobody approved.
- **Non-zero guards.** Task id, amount, contributor and evidence hash must be
  non-zero; the contributor cannot be the funder.

## Tests

28 tests cover the happy path, every failure path, time-dependent refunds,
reentrancy with a hostile token, and the constructor guards.

```bash
cd contracts
forge install foundry-rs/forge-std --no-git   # first time only
forge test -vv
```

## Deploy

`script/Deploy.s.sol` deploys against the official tUSD8.

**The deployer has no role after deployment.** There is no owner, no admin and no
upgrade path, so the deploying wallet cannot pause, settle, refund or withdraw
anything. It only needs gas; it does not need tUSD8. Deploying with the
organization's own wallet is therefore normal and safe.

### 1. Keep the key out of your shell history

Import the deployer key into an encrypted Foundry keystore once. The key is
prompted for, never echoed, never exported, and never written to a file:

```bash
cast wallet import aevum-deployer --interactive
```

### 2. Check the wallet before spending gas

```bash
./script/preflight.sh <deployer-address>
```

It confirms the RPC is chain 44005, the wallet holds tQDAY for gas, and the token
at the configured address really reports six decimals. A wrong network or an
empty wallet is a message here rather than a revert after a wallet prompt.

### 3. Deploy

```bash
REFUND_DELAY_SECONDS=1209600 \
forge script script/Deploy.s.sol:Deploy \
  --rpc-url https://rpc-test.qday.info \
  --account aevum-deployer \
  --broadcast
```

`--account` reads the keystore and prompts for its password. Use this rather than
`--private-key`, which puts the key in your shell history and in the process
list.

Environment overrides, all optional:

| Variable | Default | Meaning |
| :--- | :--- | :--- |
| `TUSD8_ADDRESS` | the official tUSD8 | Token the escrow accepts |
| `REFUND_DELAY_SECONDS` | `1209600` (14 days) | Delay before an assigned, unevidenced task can be refunded |
| `AEVUM_RPC_URL` | `https://rpc-test.qday.info` | Used by `preflight.sh` |

Copy the printed address into the API's `ESCROW_CONTRACT_ADDRESS`, and make
`ESCROW_REFUND_DELAY_SECONDS` equal the constructor value.

### Local (anvil)

`script/DeployLocal.s.sol` deploys a mock six-decimal token and the escrow to
`anvil`, for a fully local end-to-end run. The key below is anvil's well-known
account #0; it is public, funded only on your machine, and must never be used on
a real network:

```bash
anvil --chain-id 44005
forge script script/DeployLocal.s.sol:DeployLocal \
  --rpc-url http://127.0.0.1:8545 \
  --private-key 0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80 \
  --broadcast
```

## Verify

The QDay explorer exposes a Blockscout-compatible API:

```bash
forge verify-contract <address> src/StrydeEscrow.sol:StrydeEscrow \
  --chain 44005 \
  --verifier blockscout \
  --verifier-url https://explorer-test.qday.info/api \
  --constructor-args "$(cast abi-encode 'constructor(address,uint64)' \
      "$TUSD8_ADDRESS" 1209600)"
```

If the explorer's verification endpoint changes, verification is optional for
the flow; the deployed bytecode and the public source in this repository are
enough for an independent reviewer to compare.

## Network

| Field | Value |
| :--- | :--- |
| Network | QDay Aevum Testnet |
| Chain ID | `44005` |
| RPC | `https://rpc-test.qday.info` |
| Explorer | `https://explorer-test.qday.info` |
| Native currency | `tQDAY` (18 decimals) |
| tUSD8 | `0x456569838f1d43009A91ebA4263147Afd7233483` (6 decimals) |
| Faucet | `https://faucet.qday.info/en` |

## Design decisions

- **One contract, many tasks.** A deployment serves every Stryde; a per-task
  contract would multiply deployment cost and complicate reconciliation.
- **Deterministic task ids.** The API and the browser derive the same id without
  a round trip, so a retried funding request targets the same task.
- **Opaque evidence hash.** The contract stores a commitment, not the evidence.
  StrydeSpot verifies that the hash matches the submission; the contract only
  enforces that it exists before settlement.
- **No admin escape hatch.** An owner key would be a custody risk and a central
  point of failure. The trade-off is that a bug is not patchable in place; the
  contract is small and tested for that reason.
