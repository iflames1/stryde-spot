# Event Architecture

## Purpose

Events are how StrydeSpot stays extensible without becoming a distributed system. Notifications, webhooks, verification triggers, payment settlement, reputation, and future agent event streams are all *consumers* of the same stream. No consumer gets a private side channel.

## Mechanism: transactional outbox

No message broker. A `domain_events` table plus a worker loop is sufficient, is trivially reliable, and gives exactly the property that matters: **an event exists if and only if the state change that produced it committed.**

```mermaid
sequenceDiagram
    participant S as Service
    participant DB as Postgres
    participant W as Outbox Worker
    participant H as Handlers
    participant J as background_jobs
    S->>DB: BEGIN
    S->>DB: UPDATE strydes SET status = 'open' …
    S->>DB: INSERT INTO audit_records …
    S->>DB: INSERT INTO domain_events (stryde.published, …)
    S->>DB: COMMIT
    W->>DB: SELECT … WHERE published_at IS NULL ORDER BY occurred_at FOR UPDATE SKIP LOCKED
    W->>H: dispatch event
    H->>DB: enqueue background_jobs (email.send, webhook.deliver, …)
    W->>DB: UPDATE domain_events SET published_at = now()
```

Properties this buys us:

- **Atomicity.** The event cannot be lost, and cannot fire for a rolled-back change.
- **At-least-once delivery.** The worker marks published *after* dispatch, so a crash mid-dispatch replays the event. Consumers are therefore idempotent, keyed by event `id`.
- **Ordering per aggregate.** Events are selected ordered by `occurred_at` for a given aggregate; cross-aggregate ordering is not promised.
- **Concurrency safety.** `FOR UPDATE SKIP LOCKED` lets multiple workers run without coordination.
- **No infrastructure to operate.** No broker to deploy, monitor, or lose data.

## Event envelope

```rust
pub struct DomainEvent {
    pub id: Uuid,                     // consumer idempotency key
    pub event_type: EventType,        // typed, not a string at the call site
    pub aggregate_type: AggregateType,
    pub aggregate_id: Uuid,
    pub actor: ActorRef,              // User | Agent | System
    pub occurred_at: DateTime<Utc>,
    pub payload: serde_json::Value,   // typed per event_type on the way in
    pub version: u16,                 // schema version, so consumers can migrate
}
```

`version` is present from day one because the first schema change to an event is inevitable, and retrofitting versioning to a live stream is far more expensive than carrying one integer.

## Event catalogue

| Event | Emitted when | Key payload | Phase |
| :--- | :--- | :--- | :--- |
| `user.created` | Registration or first OAuth/wallet sign-in | `user_id`, `method`, `handle` | 1 |
| `user.updated` | Profile change | `user_id`, `changed_fields` | 1 |
| `user.suspended` | Admin action | `user_id`, `reason` | 1 |
| `email.verified` | Verification token consumed | `user_id`, `email` | 1 |
| `session.created` | Successful authentication | `user_id`, `session_id`, `method` | 1 |
| `session.revoked` | Logout, admin revoke, or reuse detection | `session_id`, `reason` | 1 |
| `session.reuse_detected` | A rotated refresh token was replayed | `user_id`, `family_id` | 1 |
| `wallet.linked` | Wallet bound to a user after signature verification | `user_id`, `wallet_id`, `chain_id`, `address` | 1 |
| `wallet.unlinked` | Wallet removed | `user_id`, `wallet_id` | 1 |
| `identity.linked` / `identity.unlinked` | Auth method added or removed | `user_id`, `provider` | 1 |
| `organization.created` / `organization.updated` | Org changes | `organization_id` | 1 |
| `organization.member.added` / `.removed` / `.role_changed` | Membership changes | `organization_id`, `user_id`, `role` | 1 |
| `project.created` / `project.updated` / `project.archived` | Project changes | `project_id`, `organization_id` | 1 |
| `stryde.created` | Stryde drafted | `stryde_id`, `project_id`, `kind` | 1 |
| `stryde.published` | `draft → open` | `stryde_id`, `deadline_at` | 1 |
| `stryde.status.changed` | Every transition | `stryde_id`, `from`, `to`, `trigger`, `actor` | 1 |
| `stryde.cancelled` / `stryde.expired` | Terminal paths | `stryde_id`, `reason` | 1 |
| `stryde.requirement.added` | Requirement attached | `stryde_id`, `requirement_id`, `provider` | 1 |
| `application.created` / `.accepted` / `.rejected` | Application flow | `stryde_id`, `user_id` | 2 |
| `stryde.assigned` | `open → assigned` | `stryde_id`, `assignee_user_id` | 2 |
| `submission.created` / `submission.submitted` | Work submitted | `submission_id`, `revision` | 2 |
| `evidence.attached` | Evidence recorded | `submission_id`, `requirement_id`, `provider` | 2 |
| `verification.started` / `verification.completed` | Verification run lifecycle | `submission_id`, `requirement_id`, `status` | 2 |
| `review.created` / `review.completed` | Reviewer decision | `submission_id`, `decision`, `reviewer` | 2 |
| `payment.intent.created` | Reward obligation recorded | `intent_id`, `amount`, `asset` | 2 |
| `payment.attempt.created` / `payment.attempt.failed` | Settlement attempts | `intent_id`, `provider`, `error` | 2 |
| `payment.released` | Confirmed transaction observed | `intent_id`, `tx_hash`, `chain_id` | 2 |
| `payment.failed` | Settlement abandoned | `intent_id`, `reason` | 2 |
| `stryde.completed` | `→ completed` | `stryde_id`, `contributor_id` | 2 |
| `dispute.raised` / `dispute.resolved` | Dispute flow | `stryde_id`, `resolution` | 3 |
| `reputation.changed` | Reputation-affecting fact | `user_id`, `delta`, `reason` | 3 |
| `agent.created` / `agent.token.issued` / `agent.token.revoked` | Agent lifecycle | `agent_id`, `scopes` | 2 |

The catalogue is a convention, not a closed set. Event names are `snake_case`, past tense, `<aggregate>.<fact>`.

## Consumers

| Consumer | Trigger | Phase |
| :--- | :--- | :--- |
| Audit recorder | Any event | 1 |
| Email sender | `email.verified`, `session.reuse_detected`, `organization.member.added` | 1 |
| Notification fan-out | Any user-facing event | 2 |
| Webhook dispatcher | Subscribed event types per Integration | 2 |
| Verification engine | `submission.submitted` | 2 |
| Settlement worker | `review.completed` with `decision = approve` | 2 |
| Deadline reaper | Timer, not an event: scans for expiring Strydes | 1 |
| Agent event stream | Any event, filtered by scope | 3 |

Consumers register against a handler trait and are dispatched in-process:

```rust
#[async_trait]
pub trait EventHandler: Send + Sync {
    fn name(&self) -> &'static str;
    fn handles(&self, event_type: EventType) -> bool;
    async fn handle(&self, event: &DomainEvent, ctx: &HandlerContext) -> Result<(), HandlerError>;
}
```

`HandlerError::Transient` requeues the event with backoff; `HandlerError::Permanent` records the failure and moves on, so one broken consumer cannot block an aggregate forever.

## Jobs

Events are facts; jobs are intentions. They are separate tables because they have different retry semantics.

```rust
pub struct Job {
    pub kind: JobKind,          // typed enum: EmailSend, SessionReap, StrydeExpire, …
    pub payload: serde_json::Value,
    pub run_at: DateTime<Utc>,  // backoff target
    pub max_attempts: u32,
    pub idempotency_key: Option<String>,
}
```

| Job | Schedule | Purpose | Phase |
| :--- | :--- | :--- | :--- |
| `email.send` | On demand | Deliver verification, reset, and notification email | 1 |
| `session.reap` | Cron (hourly) | Delete expired and long-revoked sessions | 1 |
| `stryde.expire` | Cron (5 min) | Apply `→ expired` to Strydes past their deadline | 1 |
| `outbox.dispatch` | Continuous | Drain `domain_events` | 1 |
| `verification.run` | On demand | Execute a provider check | 2 |
| `payment.settle` | On demand + cron | Attempt and reconcile settlement | 2 |
| `webhook.deliver` | On demand | Deliver with retries to Integration endpoints | 2 |

Workers claim rows with `FOR UPDATE SKIP LOCKED`, hold a lease (`locked_by`, `locked_at`), and release it on completion. A crashed worker's lease expires and the job becomes visible again — so a process kill cannot strand work.

## Non-goals

- No broker, no Kafka, no NATS, no Redis Streams. Redis is used for ephemeral signals, never as the durable event log.
- No cross-service choreography. There is one service.
- No event sourcing. `domain_events` is an outbox and an audit trail, not the primary store. State lives in tables and is read directly.

These are reversible decisions: the outbox is the seam. If a broker ever becomes necessary, the dispatcher is the single place that changes.

## Related documents

- [system-architecture.md](./system-architecture.md) — worker runtime and layering
- [verification.md](./verification.md) — the largest consumer
- [payments.md](./payments.md) — settlement triggered by events
