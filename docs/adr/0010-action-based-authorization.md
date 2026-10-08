# ADR 0010 — Action-based, resource-scoped authorization

**Status:** Accepted
**Date:** 2026-10-08

## Context

The platform will host multiple Organizations, each with Projects and Strydes, and will eventually grant authority to Reviewers, Agents, and an AI reviewer. Role names alone ("admin", "owner") do not express this: whether a user may publish a Stryde depends on which Organization owns the Project, whether the Stryde is still a draft, and whether the actor is acting as themselves or as an agent. A client-supplied role is worse than useless — it is an authority claim the server cannot verify.

## Decision

Authorization is a pure function of `(Actor, Action, Resource, Context)` living in the API service. Roles are **derived** from relationships (project ownership, organization membership, assignment rows) read from the database at decision time. Actions are named after capabilities (`StrydePublish`, `PaymentRelease`), not titles. There is one enforcement point: the domain service, called by every handler. The database enforces data invariants only; the web app enforces nothing.

Agents are a distinct `Actor` variant whose scopes are checked *and* whose authority is bounded by the owning user's authority — an agent can never exceed its creator.

## Consequences

**Positive**

- Adding an endpoint cannot accidentally skip authorization, because the check is not in the handler.
- Revoking membership takes effect on the next request; nothing is cached in a token.
- The full permission matrix is one reviewable table, so "who can do X?" has a single answer.
- `PaymentRelease` and `ReviewDecide` exist as actions before they exist as features, which is what makes delegating them to an AI reviewer a policy change rather than an architecture change.
- Private resources return `404` rather than `403` to unauthorized callers, so existence is not enumerable.

**Negative**

- Every authorization decision costs a membership lookup.
- A pure function still needs its `AuthzContext` populated correctly, which is a place to get wrong.

**Mitigations**

- Membership is resolved once per request per organization and cached in the request-scoped context.
- `AuthzContext` is constructed by one middleware and covered by integration tests that assert the matrix row by row.
