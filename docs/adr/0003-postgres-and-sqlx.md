# ADR 0003 — PostgreSQL with `sqlx` and forward-only migrations

**Status:** Accepted
**Date:** 2026-10-08

## Context

The domain requires real referential integrity (a Stryde belongs to a Project belongs to an Organization), partial unique indexes (one primary wallet per user, an address claimed once globally), presence constraints that depend on multiple columns (reward fields must agree with `reward_asset`), and reliable transactional semantics for the outbox. The workload is relational and modest in volume, but correctness-critical because it governs money and work attribution.

## Decision

PostgreSQL as the single durable store, accessed through `sqlx` with compile-time-checked queries and `sqlx::migrate!` for forward-only numbered migrations. No ORM.

## Consequences

**Positive**

- Partial unique indexes express invariants that application code would otherwise have to police under concurrency.
- `CHECK` constraints keep invalid states out of the database even when a bug slips past the service layer.
- Compile-time query checking catches schema drift at build time rather than in production.
- `FOR UPDATE SKIP LOCKED` gives the outbox and job queue safe multi-worker claiming with no extra infrastructure.

**Negative**

- `sqlx` requires a live database (or a checked-in offline cache) at build time.
- No ORM conveniences, so row mapping is manual.
- Migrations are forward-only; a mistake is fixed by a new migration.

**Mitigations**

- CI provisions Postgres so the integration suite runs against a real database, never a mock.
- Row mapping is confined to `repo.rs`, so the manual cost is paid in one predictable place.
- The two-step add-and-backfill pattern for destructive changes is documented in [data-model.md](../architecture/data-model.md).

## Addendum — how queries are actually written (Phase 1)

This ADR states the intent to use compile-time-checked queries. What Phase 1
actually ships is more specific, and recording the difference is the point of an
addendum:

- **Fixed statements** use `sqlx::query` with explicit `.bind()` calls and
  explicit row extraction, which keeps the SQL readable in place and free of the
  macro's inference puzzles when a column is nullable, cast, or computed.
- **Dynamic statements** — the list endpoints whose filters are optional — use
  `QueryBuilder`, which is the conventional approach and unavoidable once a
  `WHERE` clause is assembled at runtime.
- **Compile-time macros** remain the intent for repository queries as the
  modules that own them land, at which point the `.sqlx` offline cache is
  generated and committed so the image builds without a database. The Dockerfile
  already sets `SQLX_OFFLINE=true` for that moment.

The trade-off being accepted in the meantime: a parameter or column type that
`Row::get` cannot coerce panics at runtime rather than failing the build. That is
covered by the integration suite, which exercises every statement that exists,
rather than by the compiler.
