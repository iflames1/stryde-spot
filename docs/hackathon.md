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

**Stryde Escrow** locks the reward in a smart contract when an organization
publishes a paid task, and releases it only when the organization approves
evidence that was committed on-chain. In the product the reward is shown as an
amount of dollars; the token is the rail underneath it.

The product is not a demo bolted onto a payment widget. It is the StrydeSpot
workflow — create, publish, apply, deliver, review — with the reward made real:

1. **Create** a Stryde with a reward.
2. **Fund** it. The contract holds the tokens.
3. **Assign** the chosen contributor in the contract.
4. **Deliver** work and anchor the revision's evidence hash.
5. **Approve and pay** in one action; the contract releases the reward.
6. **Complete** the Stryde only after the settlement is verified.

## What makes it a genuine payment flow

- **The chain is authoritative for money.** The API never treats a 200 response
  as payment. It verifies the receipt, the contract event, the sender, the actor,
  the amount and `getTask` before writing a row.
- **Evidence is a commitment, not a description.** The contributor signs a hash
  derived from the exact submission revision and its evidence. Settlement names
  that hash, so the payment cannot be redirected — not by a later revision, and
  not by a re-anchor signed after approval.
- **The funder cannot take the money back after delivery.** Refunds are allowed
  before assignment, or after a timeout on an assigned task with no evidence.
  Evidence closes the refund path.
- **No custody.** There is no platform private key. The organization signs its
  own funding, assignment, settlement and refund transactions.
- **Recoverable.** Confirmations are idempotent, transaction hashes are unique per
  chain, and a reconcile endpoint replays logs to repair a lost response.

## Architecture

| Component | Responsibility |
| :--- | :--- |
| Next.js web app | Presents the workflow, connects the wallet, signs contract calls, shows verified state |
| Rust + Axum API | Application data, permissions, organization membership, submissions, evidence, chain verification |
| `StrydeEscrow` | Holds the reward, enforces the one-way state machine, emits every transition |
| PostgreSQL | Accounts, membership, Strydes, applications, submissions, evidence, observations |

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
- [ ] The Stryde is published, has one human requirement, capacity 1, and a $1
      reward.

> `$1` is stored as `1000000` smallest units of the six-decimal token. The
> interface only ever asks for the dollar amount.

### 0:00 — The problem (20 s)

> "Work platforms ask contributors to trust that a reward exists, and
> organizations to trust that work was done. Today the reward is a promise in a
> database. Stryde Escrow makes it a balance in a contract."

### 0:20 — Create the work (30 s)

1. Organization project → **New Stryde**.
2. Title: "Ship the settlement dashboard".
3. Reward: `$1`. There is no network or token field.
4. Add one requirement — the composer refuses a Stryde without one, because it
   could never be published.
5. Create the draft, then **Publish**.

> "The terms are fixed at publication. The reward is one dollar."

### 0:50 — Fund (40 s)

1. On the Stryde page, open **Reward escrow**.
2. Connect the organization wallet.
3. Press **Fund $1**. The wallet asks twice: `approve`, then `fundTask`.
4. When the panel shows **Funded**, open the transaction in the explorer.

> "This is not a database flag. The tokens left the wallet and are held by the
> contract. The API verified the receipt, the event and `getTask` before it
> showed this."

### 1:30 — Choose a contributor (30 s)

1. The contributor claims the Stryde (or the organization accepts an
   application).
2. Back in the panel → **Assign**.
3. Sign `assignContributor`.

> "Only the funding organization can name the payee, and the payee is a wallet
> the contributor verified in StrydeSpot."

### 2:00 — Deliver and commit evidence (45 s)

1. As the contributor, **Start work**.
2. **Submit work**: a summary, and in the Markdown body a heading, a list and a
   link. Use **Preview** to show the formatted result, then send.
3. The panel shows the evidence hash for this revision.
4. **Anchor evidence on-chain** and sign `submitEvidence`.

> "Delivery and commitment are one act: the hash covers this exact revision and
> its evidence, and only the contributor can sign it."

### 2:45 — Approve and pay (40 s)

1. As the organization, reload the Stryde page.
2. The panel offers **Approve and pay $1**. Press it.
3. The wallet asks once, for `settle`, which names the approved commitment.
4. The contributor's balance increases and the Stryde becomes **Completed**.

> "One action: the approval is recorded, then the settlement names the evidence it
> pays for. The contract reverts if that hash is not the anchored one."

### 3:25 — The change-request path (optional, 30 s)

1. Submit a revision, anchor it, then **Request changes**.
2. The contributor submits a new revision and anchors a **new** hash.
3. The panel refuses to pay the old commitment; only the new one settles.

### 3:55 — The guardrails (45 s)

- **Wrong wallet:** switch accounts; the panel says which address it expects.
- **Wrong network:** the panel offers **Switch network**; the API only reads 44005.
- **Idempotency:** **Refresh from chain** after settlement; the history still has
  the same transactions and a second settlement is refused.
- **Refund rule:** on a funded, unassigned task **Refund** is offered; after
  evidence it is gone.

### 4:40 — Close (20 s)

> "The application owns permissions, membership, submissions and evidence. The
> contract owns the money. Neither side can fake the other."

## If something goes wrong

| Symptom | What to do |
| :--- | :--- |
| "Transaction is not confirmed yet" | Wait a few seconds and press again; the same transaction is idempotent |
| Panel is stale after a wallet action | **Refresh from chain** |
| Wallet is on the wrong chain | **Switch network** in the panel |
| No tQDAY for gas | `https://faucet.qday.info/en` |
| No settlement tokens | The challenge faucet (tUSD8 tab) |
| API restarted mid-demo | Escrow state survives; reload the page |

## Links

- Contract: `https://explorer-test.qday.info/address/<contract>`
- Settlement: `https://explorer-test.qday.info/tx/<hash>`
- Token: `https://explorer-test.qday.info/address/0x456569838f1d43009A91ebA4263147Afd7233483`
