# Escrow and payment

## Purpose

A work platform asks contributors to trust that a reward exists, and
organizations to trust that work was done. Escrow makes the reward conditional
and the condition verifiable: the money is held by a contract and released only
against a submission the organization approved (or an automatic check passed).

## Trust boundaries

| Layer | Authoritative for | Cannot |
| :--- | :--- | :--- |
| PostgreSQL | accounts, membership, Strydes, submissions and evidence | move money |
| `StrydeEscrow` | balances, places paid, refunds | know what a submission says |
| API (HTTP) | verifying the chain before recording a state | sign for the user; hold a private key |
| API (worker) | signing an automatic payout for an opted-in task | pay a manual-review task, refund, or change an amount |
| Browser | signing the user's own transactions | decide that a payment happened |

## Lifecycle

```
create (draft + prepared task, nothing on-chain)
        │
        ▼
fundTask(amountPerSlot, slots, operatorMayPay)   ← the organization signs
        │
        ▼
open (verified funding)      ← contributors can submit from here
        │
        ├──▶ submit work (evidence for every requirement)
        │        │
        │        ├── manual:  approve ──▶ paySlot(...)   ← the organization signs
        │        └── auto:    checks pass ──▶ paySlot(...)  ← the operator signs
        │
        ▼
completed (every place paid)
```

A Stryde is created as a **draft** and its escrow task is prepared immediately.
It becomes **open** only after the funding transaction is verified, so a listing
can never promise money that was not locked. A draft that is never funded can be
discarded; a funded one is cancelled and refunded.

`paused` stops new submissions without touching the money. Work already
delivered can still be decided.

## Places

`capacity` is the number of paid places, and every place pays `reward_amount`.
`fundTask` locks `reward_amount × capacity` in one transaction.

- Manual review: the organization approves a submission, which allocates the
  lowest free place and returns the exact `paySlot` call; the organization signs
  it.
- Automatic review: the worker pays the first submission whose checks pass,
  using the operator key. The funder opted in at funding time — the value is
  derived from the Stryde's conditions (no required manual condition), and the
  `fundTask` transaction signs it. `confirm_funding` refuses a transaction whose
  flag disagrees with the current conditions, so editing a draft after preparing
  it cannot lock money under terms it no longer has.

`paySlot` reverts for an already-paid place, so two reviewers racing cannot pay
twice; the database has the same rule with a unique `(task, slot)` index.
The payout address must also differ from the address that funded the Stryde.
The API uses the contributor's preferred linked wallet when it is eligible, or
another linked wallet otherwise. If no eligible wallet exists, the contributor
must link another wallet before the payout can proceed.

## Evidence

`paySlot` anchors `keccak256("stryde-escrow-evidence:v3|stryde|submission|sha256(evidence)")`.
The API recomputes it from the approved submission and refuses a transaction
that names a different hash, so an approval cannot be moved to different work.

## Refunds and cancellation

`refundTask` returns every unpaid place to the funder, and is refused once any
place has been paid. The API additionally refuses cancellation while a
submission awaits a decision: the money is spoken for by delivered work.

## Idempotency and recovery

Every confirmation takes a transaction hash. Repeating the same hash returns the
same view; a different one for the same step is a conflict. `POST
/strydes/{id}/escrow/reconcile` replays the task's logs and repairs a
confirmation whose response was lost, including an automatic payout whose
receipt arrived after the worker gave up. An automatic payout retry can redirect
a reserved slot to an eligible wallet only before its transaction is signed or
broadcast; once a transaction is prepared, the recipient is immutable.

## Endpoints

| Method | Path | Purpose |
| :--- | :--- | :--- |
| GET | `/api/v1/escrow/config` | Contract, token, chain, operator address |
| GET | `/api/v1/strydes/{id}/escrow` | State, places, history |
| POST | `/api/v1/strydes/{id}/escrow` | Prepare the task |
| POST | `/api/v1/strydes/{id}/escrow/funding` | Verify `TaskFunded` |
| POST | `/api/v1/strydes/{id}/escrow/payout` | Verify `SlotPaid` |
| POST | `/api/v1/strydes/{id}/escrow/refund` | Verify `TaskRefunded` |
| POST | `/api/v1/strydes/{id}/escrow/reconcile` | Replay logs |
| POST | `/api/v1/submissions/{id}/approve` | Approve and return the `paySlot` call |
| POST | `/api/v1/submissions/{id}/reject` | Decline, with a reason |

## Threat model

| Attack | Refused by |
| :--- | :--- |
| Pay a submission nobody approved | `paySlot` requires the funder or an opted-in operator; the API checks the approved submission |
| Redirect a payment | Settlement names the contributor address and evidence hash; the API compares both |
| Double payment of one place | Contract refuses a paid slot; unique `(task, slot)` in the database |
| Pay beyond capacity | Contract refuses `slotIndex >= slots`; the API checks free places |
| Operator drains a manual Stryde | `operatorMayPay = false` is decided on-chain at funding |
| Operator refunds | `refundTask` is funder-only |
| Funder withdraws after delivery | Refund is refused once a place is paid; the API also refuses while work awaits a decision |
| Fee-on-transfer token | `fundTask` compares received to funded |

## Limits

- One token, one chain, one contract per deployment; not upgradeable.
- No dispute system: a rejected submission is re-submitted, and an unworked
  funded Stryde is cancelled and refunded.
- `MAX_SLOTS` is 32.
