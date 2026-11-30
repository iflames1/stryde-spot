# QDay Aevum Builder Challenge

**Track:** Decentralized Payments / business payment tool
**Network:** QDay Aevum Testnet (chain `44005`)
**Token:** tUSD8 `0x456569838f1d43009A91ebA4263147Afd7233483` (six decimals)

## The problem

Work platforms run on trust in two directions. A contributor cannot see whether a
reward is real until the work is done. An organization cannot see whether the work
is done until it has paid. Both sides rely on a platform database and on each
other's good behaviour.

For stablecoin payments to be useful here, the money has to be conditional and
the condition has to be verifiable. A "Pay" button does not achieve either: it
moves funds, but the decision to move them is still a private database write.

## The solution

**Stryde Escrow** locks the reward for every place in a smart contract when an
organization posts a paid task, and releases one place each time a submission is
accepted. In the product the reward is shown as dollars; the token is the rail
underneath it.

The product is not a demo bolted onto a payment widget. It is the StrydeSpot
workflow — post, deliver, review — with the reward made real:

1. **Post** a Stryde: `places`, reward per place, conditions.
2. **Fund** it in the same step. The contract holds `reward × places`.
3. **Deliver.** Anyone with a linked wallet may submit, with evidence for every
   requirement.
4. **Approve and pay**, or let an automatic Stryde pay the first submission that
   passes.
5. **Complete** the Stryde only after every place is verified as paid.

## What makes it a genuine payment flow

- **The chain is authoritative for money.** The API never treats a 200 response
  as payment. It verifies the receipt, the contract event, the sender, the actor,
  the amount and `getTask` before writing a row.
- **Evidence is a commitment, not a description.** The contributor signs a hash
  derived from the exact submission revision and its evidence. Settlement names
  that hash, so the payment cannot be redirected — not by a later revision, and
  not by a re-anchor signed after approval.
- **The funder cannot take the money back after delivery.** A refund returns every
  unpaid place and is refused once one has been paid; the API also refuses
  cancellation while a submission awaits a decision.
- **The platform's authority is bounded on-chain.** The platform wallet may pay a
  place only for a task whose funder opted in at funding time, only the fixed
  amount, once per place. A manual-review task forbids it entirely, and it can
  never refund.
- **Recoverable.** Confirmations are idempotent, transaction hashes are unique per
  chain, and a reconcile endpoint replays logs to repair a lost response.

## Architecture

| Component | Responsibility |
| :--- | :--- |
| Next.js web app | Presents the workflow, connects the wallet, signs contract calls, shows verified state |
| Rust + Axum API | Application data, permissions, organization membership, submissions, evidence, chain verification |
| `StrydeEscrow` | Holds the reward, enforces the one-way state machine, emits every transition |
| PostgreSQL | Accounts, membership, Strydes, submissions, evidence, escrow observations |

More detail: [architecture.md](./architecture.md) · [escrow.md](./escrow.md) ·
[contracts/README.md](../contracts/README.md).

## Demo script

**Length:** 4–5 minutes.

### Before recording

- [ ] `ESCROW_CONTRACT_ADDRESS` is set; `cargo run -- check-config` reports escrow
      configured on chain 44005.
- [ ] `GET /api/v1/escrow/config` returns `"enabled": true`.
- [ ] API and web are pointed at the same deployment.
- [ ] Organization wallet: linked, holds tQDAY for gas and at least the reward in
      the settlement token. The faucet dispenses 1 token per address per 24 h, so
      keep the demo reward at $1 unless you have claimed more.
- [ ] Contributor wallet: linked, holds tQDAY for gas.
- [ ] Both wallets are on QDay Aevum Testnet (44005).
- [ ] A project exists; the Stryde is posted during the demo (2 places, $1 each).
- [ ] `ESCROW_OPERATOR_PRIVATE_KEY` (or `PRIVATE_KEY_EVM`) is set in the worker
      environment if the automatic-review path is shown.

> `$1` is stored as `1000000` smallest units of the six-decimal token. The
> interface only ever asks for the dollar amount.

### 0:00 — The problem (20 s)

> "Work platforms ask contributors to trust that a reward exists, and
> organizations to trust that work was done. Today the reward is a promise in a
> database. Stryde Escrow makes it a balance in a contract."

### 0:20 — Post and fund (50 s)

1. Organization project → **New Stryde**.
2. Title: "Ship the settlement dashboard", **Places**: 2, **Reward per place**:
   `$1`. There is no network or token field; the summary reads `$2 will be
   locked`.
3. Link the funding wallet if it is not linked yet, then **Post and lock $2**.
   The wallet asks twice: `approve`, then `fundTask`.
4. The Stryde opens the moment the funding is verified.

> "Posting and funding are one action. The Stryde does not exist as an offer
> until the contract holds the money, and the API verified the receipt, the event
> and `getTask` before it opened it."

### 1:10 — Deliver (45 s)

1. As the contributor, **Submit work**. A wallet has to be linked — that is where
   the reward goes.
2. Every requirement has its own evidence field; the button stays disabled until
   all of them are filled.
3. Send. The page updates live: the organization sees the submission without a
   reload.

> "Evidence is per requirement, not a free-text box. The API refuses a submission
> that does not cover the conditions the organization set."

### 1:55 — Approve and pay (40 s)

1. As the organization, press **Approve and pay $1**.
2. The wallet asks once, for `paySlot`, naming the place, the contributor and the
   evidence hash.
3. The contributor's balance increases and the place shows **paid**.

> "One action: the approval is recorded and the payout names the evidence it pays
> for. The contract reverts if that hash is not the one it holds."

### 2:35 — Automatic review (optional, 40 s)

1. A Stryde posted with **Pay the first that passes** funds with
   `operatorMayPay = true`.
2. A submission whose checks pass is paid by the platform wallet, with no
   organization present.

> "The platform's power is on-chain bounded: it can pay this fixed amount, once
> per place, only because the funder opted in. A manual-review Stryde forbids it,
> and it can never refund."

### 3:15 — The guardrails (45 s)

- **Wrong wallet:** the panel says which address it expects.
- **Wrong network:** the panel offers **Switch network**; the API only reads 44005.
- **Idempotency:** **Refresh from chain** after a payout; the history still has
  the same transactions and a second payout of the place is refused.
- **Cancel:** on a funded Stryde with no pending submission, **Cancel and refund**
  returns every unpaid place; once a place is paid it is refused.

### 4:40 — Close (20 s)

> "The application owns permissions, membership, submissions and evidence. The
> contract owns the money. Neither side can fake the other."

## If something goes wrong

| Symptom | What to do |
| :--- | :--- |
| "Transaction is not confirmed yet" | Wait a few seconds and press again; the same transaction is idempotent |
| "Link a wallet before submitting" | Connect and link a wallet in the dialog; it becomes the payout address |
| Panel is stale after a wallet action | **Refresh from chain** |
| Wallet is on the wrong chain | **Switch network** in the panel |
| No tQDAY for gas | `https://faucet.qday.info/en` |
| No settlement tokens | The challenge faucet (tUSD8 tab) |
| API restarted mid-demo | Escrow state survives; reload the page |

## Links

- Contract: `https://explorer-test.qday.info/address/<contract>`
- Settlement: `https://explorer-test.qday.info/tx/<hash>`
- Token: `https://explorer-test.qday.info/address/0x456569838f1d43009A91ebA4263147Afd7233483`
