# Architecture Decision Records

Lightweight records for decisions that shape the codebase and would be expensive to reverse. Each is a decision, not a discussion.

| ADR | Decision | Status |
| :--- | :--- | :--- |
| [0001](./0001-separate-rust-api-service.md) | A separate Rust/Axum API service rather than a Next.js-only backend | Accepted |
| [0002](./0002-modular-monolith.md) | A modular monolith with enforced module boundaries | Accepted |
| [0003](./0003-postgres-and-sqlx.md) | PostgreSQL with `sqlx` and forward-only migrations | Accepted |
| [0004](./0004-identity-separate-from-wallet.md) | Identity and wallet are separate concepts | Accepted |
| [0005](./0005-session-token-model.md) | JWT access tokens plus rotating opaque refresh tokens | Accepted |
| [0006](./0006-siwe-wallet-authentication.md) | SIWE-style challenge/response for wallet authentication | Accepted |
| [0007](./0007-state-machine-for-stryde-status.md) | An explicit state machine owns Stryde status | Accepted |
| [0008](./0008-provider-abstraction.md) | Verification and payment behaviour sit behind provider traits | Accepted |
| [0009](./0009-transactional-outbox.md) | Domain events via a transactional outbox, not a broker | Accepted |
| [0010](./0010-action-based-authorization.md) | Action-based, resource-scoped authorization | Accepted |
| [0011](./0011-uuidv7-primary-keys.md) | UUIDv7 primary keys | Accepted |
| [0012](./0012-postgres-check-constraints-over-enums.md) | `CHECK` constraints on text columns instead of native enum types | Accepted |
| [0013](./0013-shared-value-vocabulary.md) | A shared kernel for closed value sets | Accepted |
| [0014](./0014-extend-rust-auth-not-better-auth.md) | Extend the Rust authentication rather than adopt Better Auth | Accepted |
