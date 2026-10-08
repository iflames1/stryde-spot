# ADR 0002 — A modular monolith with enforced module boundaries

**Status:** Accepted
**Date:** 2026-10-08

## Context

StrydeSpot has fifteen declared domain concepts and will grow to include verification, payments, agents, and reputation. Splitting into microservices now would mean distributed transactions between a Stryde and its requirements, and network hops between a submission and its verification — for a system with one team, one database, and no scaling pressure.

## Decision

One API service with modules (`auth`, `users`, `wallets`, `organizations`, `projects`, `strydes`, …), each with the same internal anatomy: `domain.rs`, `repo.rs`, `service.rs`, `contract.rs`, `http.rs`. Boundaries are enforced by rule: modules never reach into another module's repository or domain internals, and cross-module calls go through `contract.rs`.

## Consequences

**Positive**

- Transactions stay local, so a Stryde status change and its audit record commit together.
- Refactoring a boundary is a compile-time exercise, not a migration between services.
- A reader can navigate any module without a map, because every module has the same shape.

**Negative**

- Boundaries are discipline-enforced rather than network-enforced, so they can erode under pressure.
- One deployable means one blast radius.

**Mitigations**

- Consistent module anatomy makes a boundary violation visually obvious in review.
- A short, explicit cross-module contract list in [domain-model.md](../architecture/domain-model.md); a growing list is treated as a signal that a boundary is wrong.
- If a module genuinely needs extraction later, its `contract.rs` is already the seam.
