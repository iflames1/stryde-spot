# ADR 0001 — A separate Rust/Axum API service

**Status:** Accepted
**Date:** 2026-10-08

## Context

The stack rules permit a Next.js-only backend for light CRUD workloads and require a standalone Rust/Axum service for heavy workloads such as realtime, intense computation, and long-running work. StrydeSpot's domain is small in Phase 1 but its declared near-term work is not: a verification engine making concurrent, retried, rate-limited outbound calls; payment settlement with idempotency keys, polling, and chain confirmation; a durable job and outbox runtime; and long-lived scoped agent credentials.

## Decision

Build a separate Rust/Axum API service (`apps/api`) and a Next.js web client (`apps/web`). The API owns all domain state, authorization, persistence, events, and jobs. The web app is presentation only.

## Consequences

**Positive**

- The job, outbox, and worker runtime live where they belong, instead of being reconstructed inside serverless request handlers.
- Authorization and domain rules have exactly one enforcement point, which the web app cannot bypass.
- Wallet signature verification runs against mature Rust cryptography rather than a browser-adjacent runtime.
- The domain is a single deployable that can later be scaled by process count, and a module can be extracted behind an existing interface if it ever needs to be.

**Negative**

- Two deployments, two CI pipelines, and one more language in the repository.
- The API contract must be explicit; the web app cannot import server code.

**Mitigations**

- The API is a single binary with two entry modes (server, worker), so local development is one command.
- OpenAPI is generated from the code, so the contract is described rather than maintained by hand.
- CI runs both sides, and the web client's API layer is checked against the OpenAPI document.
