# Escrow and payment

## Purpose

A work platform asks contributors to trust that a reward exists, and
organizations to trust that work was done. Escrow makes the reward conditional
and the condition verifiable: the money is held by a contract and released only
against evidence the organization approved.

The contract is `contracts/src/StrydeEscrow.sol`, deployed per environment. Its
API, tests and deployment are documented in
[contracts/README.md](../contracts/README.md).

## Trust boundaries

| Layer | Authoritative for | Cannot |
| :--- | :--- | :--- |
| PostgreSQL | accounts, membership, Strydes, applications, submissions, evidence | move money |
| `StrydeEscrow` | balances, assignment, settlement | know who applied, or what a submission says |
| API | verifying the chain before recording a state | sign for the user; hold a private key |
| Browser | signing the user's own transactions | decide that a payment happened |

There is no platform key and no custodial wallet. The organization signs its own
funding, assignment, settlement and refund transactions; the contributor signs
the evidence commitment. The API only reads the chain.

## Lifecycle

```
create (application)
        │
        ▼
publish ──▶ pending_funding    ← the terms are fixed, but the work is not offered
        │
        ▼
prepare (API derives the task key)
        │
        ▼
fundTask ──────────▶ refund (only before assignment,
        │                       or after the delay with no evidence)
        ▼
open (verified funding)        ← contributors can take it on from here
        │
        ├──▶ assignContributor (the selected contributor's verified wallet)
        │           │
        │           ▼
        │    submitEvidence(evidenceHash)   ← the contributor commits to one revision
        │           │
        │           ▼
        │    settle(taskId, evidenceHash)   ← the organization approves and pays
        ▼
```

A rewarded Stryde is published into `pending_funding`, not `open`. The transition
to `open` is a consequence of a verified funding transaction — the same trust
boundary as every other escrow step — so a listing cannot promise money that was
never locked. Unpaid work, and a reward this deployment cannot escrow, opens on
publish instead, because there is nothing to wait for.

Applications and their review stay in the application database. The contract
knows one contributor, one commitment and one payout; it is not an application
system.

The organization sees the contributor it accepted as soon as the assignment
exists in StrydeSpot, before the on-chain `assignContributor` is sent. The
escrow's `assignee` is the stored assignment when the settlement row does not
name one yet; without that, funding ends in a dead end where the page tells the
administrator to choose somebody who has already been chosen.

## The wallet that acts

Every escrow write names the wallet it expects, and the API refuses one that is
not linked to the account performing it. The Stryde panel therefore offers to
link the connected wallet in place, next to Fund and Assign, rather than sending
the reader to Settings and leaving them with a `403` afterwards.

## Why the evidence hash matters

The hash is derived from the submission revision and its evidence. Settlement
names the hash it pays for, so:

- a superseded revision can never be paid,
- a re-anchor signed after approval cannot redirect the payment,
- the approval in the product and the payment on-chain refer to the same thing.

Delivery and commitment are one act for the contributor: they sign the hash of
the revision they submitted, and only they can sign it.

## Verification of every transaction

The API records a step only after checking:

1. the receipt exists with the configured confirmations,
2. the transaction succeeded,
3. it was sent to the configured contract,
4. the expected event was emitted with the expected task key, actor and amount,
5. `getTask` agrees with the event,
6. the actor is the one entitled to perform that step.

A client-side success toast is never evidence. A wallet returning a hash is the
*start* of confirmation, not the end.

## Idempotency

- Each confirmation accepts a transaction hash; replaying the same hash returns
  the same view.
- A different hash for a step that is already recorded is a conflict, not a
  second write.
- Contract state is merged monotonically (`funded → assigned →
  evidence_submitted → settled`); a late observation cannot move it backwards.

## Reconciliation

`POST /api/v1/strydes/{id}/escrow/reconcile` replays logs and repairs a lost
confirmation — for example when the browser closed between signing and the API
hearing back. Views refresh from chain when the last observation is older than
`ESCROW_SYNC_STALE_SECONDS`.

## Amounts

- Stored as `numeric(78,0)` in PostgreSQL and `uint256` on-chain.
- Sent over JSON as decimal strings, never as numbers.
- Presented in the interface as dollars (`$500`, `$125.50`).
- Token address, decimals and symbol are configuration
  (`ESCROW_TOKEN_*`), not user-facing choices.

## Configuration

| Variable | Meaning |
| :--- | :--- |
| `ESCROW_RPC_URL` | JSON-RPC endpoint |
| `ESCROW_CHAIN_ID` | Must match the contract's chain |
| `ESCROW_CONTRACT_ADDRESS` | Empty disables escrow; the rest of the product runs |
| `ESCROW_TOKEN_ADDRESS` / `_SYMBOL` / `_DECIMALS` | The settlement asset |
| `ESCROW_CONFIRMATIONS` | Blocks before a receipt is trusted |
| `ESCROW_REFUND_DELAY_SECONDS` | Must match the constructor |
| `ESCROW_EXPLORER_URL` | Links shown to users |
| `ESCROW_SYNC_STALE_SECONDS` | Age at which a view refreshes from chain |
| `ESCROW_RPC_TIMEOUT_SECONDS` | Per-request timeout |

`GET /api/v1/escrow/config` reports `enabled: false` when no contract is
configured, and the interface hides the panel rather than offering an action that
cannot succeed.

## Threat model

| Attack | Answer |
| :--- | :--- |
| Funder withdraws after work is delivered | Evidence closes the refund path; the contract refuses |
| Contributor claims a revision they did not deliver | Only the assigned contributor can anchor, and the hash must match the stored revision |
| Organization pays a revision nobody approved | Settlement names the approved hash; the contract reverts otherwise |
| Double payment | One settlement per task; the contract's state machine is one-way |
| API or database compromised | It can only misreport; it cannot move funds, and reconciliation restores the truth from chain |
| Reentrancy | Non-reentrant functions, checks-effects-interactions, explicit transfer return handling |

## Limits

- One contributor per Stryde for escrow (`capacity = 1`). Multi-slot escrow is
  out of scope.
- Refunds are pre-assignment, or post-assignment after the delay with no
  evidence. There is no dispute system.
- The contract is not upgradeable, has no owner and no rescue function.
