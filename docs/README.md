# StrydeSpot — Phase 0 Documentation

This directory holds the Phase 0 deliverables: the product definition and the architectural contract that Phase 1 implements. Everything here is written to be read by an engineer or an agent arriving without context.

## Product

| Document | Answers |
| :--- | :--- |
| [overview.md](./product/overview.md) | What StrydeSpot is, what it is not, who uses it, what the core use cases are |
| [stryde-definition.md](./product/stryde-definition.md) | What a Stryde is, its parts, its invariants |
| [lifecycle.md](./product/lifecycle.md) | Every state, every permitted transition, and who may trigger it |
| [mvp-boundary.md](./product/mvp-boundary.md) | What ships now, what is deferred, and which seams exist for it |

## Architecture

| Document | Answers |
| :--- | :--- |
| [system-architecture.md](./architecture/system-architecture.md) | Services, layering, module anatomy, request path, environments |
| [domain-model.md](./architecture/domain-model.md) | Entities, relationships, actors, ownership, cross-module contracts |
| [data-model.md](./architecture/data-model.md) | Tables, columns, constraints, indexes, migration policy |
| [authentication.md](./architecture/authentication.md) | Email, Google, and wallet sign-in; linking; sessions; security boundaries |
| [authorization.md](./architecture/authorization.md) | Actors, actions, resources, the permission matrix, enforcement points |
| [verification.md](./architecture/verification.md) | The verification pipeline, provider trait, policy evaluation |
| [payments.md](./architecture/payments.md) | Intent/attempt/transaction separation, idempotency, retries |
| [events.md](./architecture/events.md) | The transactional outbox, the event catalogue, jobs |
| [integrations.md](./architecture/integrations.md) | Credential handling, webhooks, provider composition |
| [api.md](./architecture/api.md) | The versioned HTTP contract and its conventions |

## Decisions

[adr/](./adr/README.md) holds fourteen lightweight ADRs covering the choices that would be expensive to reverse: the separate API service, the modular monolith, Postgres and `sqlx`, the identity/wallet split, the session model, SIWE, the Stryde state machine, provider abstraction, the outbox, action-based authorization, UUIDv7 keys, `CHECK` constraints over native enums, the shared vocabulary, and extending the Rust authentication rather than adopting Better Auth.

## Reading order

For a newcomer: [overview](./product/overview.md) → [stryde-definition](./product/stryde-definition.md) → [lifecycle](./product/lifecycle.md) → [system-architecture](./architecture/system-architecture.md) → [domain-model](./architecture/domain-model.md) → [data-model](./architecture/data-model.md).

For implementation work: [system-architecture](./architecture/system-architecture.md) → [api](./architecture/api.md) → [authorization](./architecture/authorization.md) → [data-model](./architecture/data-model.md), then the relevant ADR.

## Unresolved decisions

Deliberately left open, each with a default the current phase proceeds on:

| Question | Default Phase 1 proceeds with | Revisit when |
| :--- | :--- | :--- |
| Production email provider | `EmailSender` trait with a `LogSender` in development; a transactional provider chosen before deploy | Immediately before first production deploy |
| Production hosting for `web` | Railway, alongside the API | Before first production deploy |
| Whether to require email verification before any write | Yes for writes; reads allowed immediately after sign-in | If onboarding friction proves too high |
| Reputation algorithm | No scoring; events only | Phase 3 |
| Payment rails | Direct transfer first, escrow later | The payments phase — Phase 2 deliberately ends at `approved` |
| Whether Organizations are mandatory for solo creators | Yes — a solo creator gets a one-member Organization | If it proves to be friction |
| A WalletConnect project id | Set locally, so wallet selection goes through WalletConnect's own modal; without it the sign-in sheet falls back to listing browser-injected wallets | Before the first deploy that expects mobile or other-chain wallets |
| GitHub and X OAuth clients | Unset, so those providers are reported as unavailable and no condition needing one is configurable | Before verification against a real provider is wanted |
| A dedicated reviewer grant | Deciding a review is an organization administrator's job | When a project wants reviewers who are not administrators |
