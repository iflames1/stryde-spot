# ADR 0009 — Domain events via a transactional outbox, not a broker

**Status:** Accepted
**Date:** 2026-10-08

## Context

Notifications, webhooks, verification triggers, settlement, reputation, and future agent event streams all need to know when things happen. A message broker would provide that, at the cost of a second stateful system to deploy, monitor, back up, and reason about — and it would introduce the classic dual-write problem: the database commits, the publish fails, and the event is lost, or the publish succeeds and the transaction rolls back, and the event is a lie.

## Decision

A `domain_events` table written in the same transaction as the state change it describes, drained by a worker using `SELECT … FOR UPDATE SKIP LOCKED`, dispatched in-process to registered handlers, and marked published afterwards. At-least-once delivery with consumers keyed on the event ID for idempotency. Event payloads carry a schema `version` from the start.

Background work that is *intended* rather than *observed* uses a separate `background_jobs` table with its own retry, backoff, and lease semantics.

## Consequences

**Positive**

- An event exists if and only if the state change committed. The dual-write problem does not exist.
- Crash-safe: an unmarked event replays; a crashed worker's lease expires and its job reappears.
- No new infrastructure. The entire mechanism is `sqlx` and one worker loop.
- The outbox doubles as an audit trail of everything the system has done.
- Because handlers run in-process, a handler can open its own transaction and do real work without an RPC boundary.

**Negative**

- Throughput is bounded by Postgres; a very high event volume would eventually need a broker.
- Dispatch latency is a polling interval rather than push.
- At-least-once means every consumer must be idempotent.

**Mitigations**

- The dispatcher is the single place that would change if a broker were ever needed; the domain writes to a table, not to a transport, so this decision is cheap to revisit.
- Polling is short-interval with a notify-on-insert wake-up available if latency becomes a concern.
- Idempotency is mandatory by construction: the event ID is the deduplication key, and there is nowhere else to get one.
