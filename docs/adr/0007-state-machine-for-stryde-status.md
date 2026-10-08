# ADR 0007 — An explicit state machine owns Stryde status

**Status:** Accepted
**Date:** 2026-10-08

## Context

A Stryde moves through up to fourteen states with side effects at each step: deadlines expire, rewards become payable, contributors become assignable, payments trigger. The natural drift is to let each feature add its own status check — a `status == 'open'` guard in an assign handler, an `if status != 'approved'` guard in a payment handler. Within a phase or two, the set of legal transitions exists only as the union of scattered conditionals, and it is impossible to answer "what can happen to a Stryde in state X?" without reading the whole codebase.

## Decision

One transition table is the single authority. It is data in the domain layer, mapping `(from_state, trigger) → to_state` plus an allowed-permission and an optional guard. Every status change goes through one service function that consults the table, checks the guard, performs a compare-and-swap on `(id, version)`, writes the audit record, and emits an event — in one transaction. The HTTP surface exposes a single `POST /strydes/{id}/transitions` endpoint rather than verb-shaped routes.

## Consequences

**Positive**

- "What can happen next?" is answerable by reading one table.
- Illegal transitions are impossible to reach by inventing a new endpoint, because there is only one endpoint.
- The table is directly testable: unit tests assert every permitted pair succeeds and every other pair is rejected.
- Adding a state or a trigger is a table edit plus a migration, not a hunt through handlers.
- Optimistic concurrency makes double-approval and concurrent assignment impossible rather than unlikely.

**Negative**

- Some transitions need preconditions that a pure table cannot express, so a guard closure is needed alongside it.
- A generic transition endpoint is less immediately readable than `POST /publish`.

**Mitigations**

- Guards are typed functions with explicit errors, kept next to the table, so the whole rule set is one file.
- The web app still exposes `Publish`, `Cancel`, and `Assign` as distinct affordances; only the wire format is unified.
- The transition enum appears in the OpenAPI document, so a client sees the available triggers for the current state without guessing.
