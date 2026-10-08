# ADR 0012 — `CHECK` constraints on text columns instead of native enum types

**Status:** Accepted
**Date:** 2026-10-08

## Context

Several columns hold a small closed set of values: Stryde status, Stryde kind, reward asset, membership role, identity provider, job status. Postgres offers native `ENUM` types, which are compact and strict. Native enums are also awkward to change: adding a value requires `ALTER TYPE`, removing one requires a type rewrite, and reordering or renaming is worse. Two of these sets (`kind`, `status`) are explicitly expected to grow as the product finds its shape.

## Decision

Store these values in `text` columns guarded by `CHECK (col IN (…))` constraints. The authoritative value set lives in the Rust domain as an enum with `sqlx::Type`, so the compile-time type is strict even though the column is not. Adding a value is one migration that drops and recreates the constraint.

## Consequences

**Positive**

- Adding an enum value is a normal, safe migration rather than a type rewrite.
- The Rust type remains the real constraint, so domain code cannot produce an invalid value — the `CHECK` is a second line of defence against manual SQL and future services.
- Values are self-describing in `psql` and in `pg_dump` output, which matters for a schema that will be read during incident response.
- Generic tooling (reporting, migrations) handles text without knowing about custom types.

**Negative**

- Slightly more storage than a native enum.
- The constraint must be dropped and recreated to change the value set, which briefly takes an `ACCESS EXCLUSIVE` lock on the table.

**Mitigations**

- Constraint changes are batched into single migrations and applied in the release window, not at request time.
- Because the Rust enum is authoritative, the migration and the enum change are always made together and the compiler catches the omission.
