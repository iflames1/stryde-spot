# Payment Architecture

## Purpose

Payments settle verified work. The architecture exists to make four things impossible:

1. Treating "payment requested" as "payment completed".
2. Paying the same approval twice.
3. Losing track of what happened to a payment between request and settlement.
4. Coupling the Stryde domain to one payment rail.

## Separation of concerns

```
Stryde (domain)          PaymentIntent         PaymentAttempt       PaymentTransaction
  approved  ─────────►   what is owed   ────►  one try via one  ──► one confirmed
  submission             and to whom           provider              transfer or refund
```

| Concept | Meaning | Mutability |
| :--- | :--- | :--- |
| **PaymentIntent** | A durable obligation: pay amount `A` of asset `X` on chain `C` to `P` for submission `S`. Idempotent by key. | Status only |
| **PaymentAttempt** | One execution of an intent through one provider — a new attempt is created per retry, never mutated. | Append-only |
| **PaymentTransaction** | A confirmed onchain or offchain fact with a reference. What auditing and reporting read. | Append-only |

Statuses are deliberately not shared across the three. An intent is `created → awaiting_funds → released` or `cancelled`. An attempt is `initiated → submitted → confirmed` or `failed`. A transaction is `pending → confirmed` or `reverted`. A `submitted` attempt is **not** a payment.

## Provider interface

```rust
#[async_trait]
pub trait PaymentProvider: Send + Sync {
    fn name(&self) -> &'static str;

    /// What this rail can do, so callers can choose without type-switching.
    fn capabilities(&self) -> PaymentCapabilities; // assets, chains, refunds, requires_funding

    /// Begin settlement. Must be safe to call twice with the same idempotency key.
    async fn release(&self, intent: &PaymentIntent, key: &IdempotencyKey) -> Result<AttemptRef, PaymentError>;

    /// Poll the authoritative state of an attempt.
    async fn poll(&self, attempt: &PaymentAttempt) -> Result<AttemptStatus, PaymentError>;

    /// Reverse a settled transaction, if the rail supports it.
    async fn refund(&self, tx: &PaymentTransaction, key: &IdempotencyKey) -> Result<AttemptRef, PaymentError>;
}
```

Provider implementations are deliberately out of Phase 1. The interface exists so Phase 2 adds `DirectTransferProvider` (platform-held funds) and `EscrowProvider` (onchain escrow contract) without touching the Stryde module.

## Idempotency

Three independent guards, because a duplicated payout is the worst failure this system can have:

1. **Database.** `payment_intents.idempotency_key` is unique. The key is derived deterministically: `sha256("stryde:{stryde_id}:submission:{submission_id}:amount:{amount}:asset:{asset}")`. A second release of the same approval cannot insert a second intent.
2. **Provider.** Every provider call carries the idempotency key. Rails that support it (any EVM transaction from a deterministic nonce, Stripe, and most APIs) deduplicate server-side.
3. **Worker.** Settlement is driven by a job whose own `idempotency_key` is unique, so a double-enqueue is a no-op.

## Lifecycle

```mermaid
sequenceDiagram
    participant S as Submission
    participant D as Stryde Service
    participant P as Payment Service
    participant W as Settlement Worker
    participant R as Payment Rail
    S->>D: review approved
    D->>P: create_intent(submission, reward)
    P->>P: upsert by idempotency_key
    D->>D: stryde → payment_pending
    P->>W: enqueue settle(intent)
    W->>P: attempt #1
    P->>R: release(intent, key)
    R-->>P: submitted, tx hash
    P->>P: attempt = submitted (NOT confirmed)
    loop until finality
        W->>R: poll(attempt)
        R-->>P: confirmed | reverted
        P->>P: record PaymentTransaction
    end
    alt confirmed
        P->>D: payment.settled
        D->>D: stryde → completed
    else reverted or exhausted
        P->>D: payment.failed
        D->>D: stryde → disputed
    end
```

## Retry and backoff

| Condition | Behaviour |
| :--- | :--- |
| Transient network failure | Retry with exponential backoff, up to 5 attempts, jittered |
| Insufficient platform funds | Intent moves to `awaiting_funds`; retry hourly; alert operators; **never** attempt again without a funds check |
| `nonce too low` / already mined | Treat as success if the transaction hash is present; reconcile rather than re-send |
| Provably permanent failure | Attempt marked `failed`, no further retry, `payment.failed` emitted |
| Finality timeout | Wait, do not resend. Confirmation depth is configuration, not a guess. |

A payment is never re-sent on the assumption that a prior attempt failed. The attempt row and the transaction table are the authority.

## Reward → settlement mapping

| `reward_asset` | Settlement |
| :--- | :--- |
| `none` | No intent. `approved → completed` directly. |
| `native` | Native transfer on `reward_chain_id` (BOT on 677, tBOT on 968) |
| `erc20` | Token transfer to `reward_token_address` |
| `fiat` | Offchain rail; requires a provider supporting `fiat` |

Amounts are `numeric(78,0)` end to end. No floating point touches a monetary value anywhere in the stack, including the web app, which receives amounts as strings.

## Auditing

Every step writes an `audit_records` entry and a `domain_events` row: intent created, attempt started, attempt failed with reason, transaction observed, confirmations reached, settlement complete, refund issued. Combined with the verification trail, "why was this person paid?" is answerable from the database without reading logs.

## Phase 1 scope

Phase 1 ships:

- The `PaymentProvider` trait, `PaymentCapabilities`, and `PaymentError` taxonomy.
- The reward model on `Stryde` (`reward_asset`, `reward_amount`, `reward_chain_id`, `reward_token_address`, `reward_currency`) with full validation.
- The `payment_pending → completed` and `payment_pending → disputed` transitions in the state machine.
- The `PaymentRelease` action in the authorization matrix.

Phase 1 does **not** ship the payment tables, any provider implementation, or any settlement worker. The tables are specified in [data-model.md](./data-model.md) and will be migrated in Phase 2 alongside the first provider.

## Related documents

- [verification.md](./verification.md) — what must be true before payment
- [lifecycle.md](../product/lifecycle.md) — the states payment drives
- [events.md](./events.md) — `payment.*` events
