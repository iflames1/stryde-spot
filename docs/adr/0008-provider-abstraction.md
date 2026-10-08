# ADR 0008 — Verification and payment behaviour sit behind provider traits

**Status:** Accepted
**Date:** 2026-10-08

## Context

Verification must eventually cover GitHub pull requests, X posts and engagement thresholds, BOT Chain transactions, arbitrary URLs and APIs, uploaded files, human review, and AI review. Payment must eventually cover direct transfers, onchain settlement, and possibly a fiat rail. The failure mode this invites is provider-shaped code inside domain logic: a Stryde service that imports a GitHub client, a submission service that branches on `if provider == "x"`.

## Decision

Both capabilities are defined as traits with a registry, before any provider exists.

```rust
#[async_trait] pub trait VerificationProvider { … }
#[async_trait] pub trait PaymentProvider { … }
```

Domain code depends only on the trait and a stable provider identifier. Providers are resolved from a registry built at boot from configuration. A Stryde that declares a requirement for a provider the platform cannot serve is rejected at **creation** time, not at submission time.

Providers may not write to the database and may not make authorization decisions. They answer a question; the engine persists the answer and the policy layer decides what it means.

## Consequences

**Positive**

- Adding GitHub, X, or BOT Chain is a new module implementing a trait, with no change to Stryde or Submission code.
- Providers are trivially fakeable in tests, so the engine can be tested end to end with zero external calls.
- Human review and AI review are ordinary providers, which is what makes "AI operates through explicit policies" a structural property rather than a promise.
- Failures are typed (`Transient`, `Permanent`, `Misconfigured`) rather than exceptions, so retry and alerting behaviour is decided once.

**Negative**

- The `VerificationOutcome` shape must fit providers as different as a webhook and a language model.
- A trait with no implementations is speculative until the first provider lands.

**Mitigations**

- The outcome is deliberately narrow — status, raw detail, timestamp, evidence hash — which is the intersection every provider can satisfy.
- Phase 1 ships a working `human` provider, so the abstraction is exercised rather than merely declared.
- Phase 2's first two providers (GitHub, URL) are chosen to be maximally unlike each other, to pressure the interface early.
