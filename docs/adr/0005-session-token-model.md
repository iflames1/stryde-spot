# ADR 0005 — JWT access tokens plus rotating opaque refresh tokens

**Status:** Accepted
**Date:** 2026-10-08

## Context

The API must serve two very different clients: a browser session that should persist for weeks, and future agents that must present credentials on every request. A pure server-side session table makes every request a database round-trip. A pure stateless JWT cannot be revoked, which is unacceptable for a platform that will move money and must be able to cut off a compromised account immediately.

## Decision

Issue both. A short-lived JWT access token (15 minutes) carries identity only. A long-lived opaque refresh token (30 days, sliding) is stored as a SHA-256 hash in `sessions`, delivered in an `httpOnly`, `Secure`, `SameSite=Lax` cookie scoped to the auth path, and rotated on every use. Presenting an already-rotated token revokes the entire `family_id` and emits `session.reuse_detected`.

The JWT is explicitly **not** authority: roles and membership are read from the database on every authorization decision.

## Consequences

**Positive**

- Stolen access tokens expire quickly, and stolen refresh tokens are detectable — reuse proves theft.
- Revocation is immediate and real: the standard claims nothing, so revoking a session row stops a still-valid JWT.
- The browser never has to hold a long-lived credential in JavaScript-accessible storage.
- Session listing and per-device sign-out are a natural product feature rather than an afterthought.

**Negative**

- Two token types means more surface area in the auth middleware.
- Sliding refresh with rotation requires a reuse-detection window to tolerate legitimate concurrent refreshes.
- Authorization still costs a database read, so the JWT buys latency only where identity is the only question.

**Mitigations**

- Reuse detection uses a short grace window keyed on the token family rather than strict single-use, so a racing legitimate refresh does not log the user out.
- Membership lookups are request-scoped and cached once per organization per request.
