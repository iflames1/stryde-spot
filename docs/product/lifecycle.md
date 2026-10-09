# Stryde Lifecycle

The Stryde lifecycle is a server-owned state machine. The frontend renders states and offers permitted actions; it never decides them.

## States

| State | Meaning | Terminal |
| :--- | :--- | :--- |
| `draft` | Being written. Not visible to anyone but the owner. | No |
| `open` | Published and accepting applications or claims. | No |
| `assigned` | A contributor holds the work and has not started. | No |
| `in_progress` | Work is underway. | No |
| `submitted` | The contributor has submitted work for evaluation. | No |
| `validating` | Evidence is being gathered and requirements evaluated. | No |
| `changes_requested` | Evaluation found the work incomplete; the contributor may revise. | No |
| `approved` | Evaluation passed. Reward, if any, is owed. | No |
| `rejected` | Evaluation failed and the work is not accepted as-is. | No |
| `payment_pending` | Settlement has been initiated and is not yet confirmed. | No |
| `completed` | The work is done and settled. | Yes |
| `cancelled` | Abandoned by the owner or contributor, or terminated by dispute resolution. | Yes |
| `expired` | Deadline passed without completion. | Yes |
| `disputed` | A party contests the outcome; resolution is pending. | No |

## Transition table

`A → B` means the transition is permitted. The **allowed actor** column names the permission required to perform it; see [authorization.md](../architecture/authorization.md).

| From | To | Trigger | Allowed actor |
| :--- | :--- | :--- | :--- |
| `draft` | `open` | `publish` | `stryde.publish` (project owner/admin) |
| `draft` | `cancelled` | `cancel` | `stryde.edit` |
| `open` | `assigned` | `assign` / `claim` | `stryde.assign` (owner) or `stryde.claim` (self, when mode allows) |
| `open` | `cancelled` | `cancel` | `stryde.edit` |
| `open` | `expired` | deadline reached | system |
| `assigned` | `in_progress` | `start` | `stryde.work` (assignee) |
| `assigned` | `open` | `unassign` / `withdraw` | `stryde.assign` or `stryde.work` |
| `assigned` | `cancelled` | `cancel` | `stryde.edit` |
| `assigned` | `expired` | deadline reached | system |
| `in_progress` | `submitted` | `submit` | `submission.create` (assignee) |
| `in_progress` | `cancelled` | `cancel` | `stryde.edit` |
| `in_progress` | `disputed` | `dispute` | `dispute.raise` |
| `submitted` | `validating` | automatic, where evaluation begins | system |
| `validating` | `changes_requested` | `request_changes` | `review.decide` |
| `validating` | `approved` | `approve` | `review.decide` |
| `validating` | `rejected` | `reject` | `review.decide` |
| `validating` | `disputed` | `dispute` | `dispute.raise` |
| `changes_requested` | `submitted` | `resubmit` | `submission.create` |
| `changes_requested` | `cancelled` | `cancel` | `stryde.edit` |
| `changes_requested` | `expired` | deadline reached | system |
| `approved` | `payment_pending` | reward is owed | `payment.release` |
| `approved` | `completed` | no reward owed | `review.decide` or system |
| `payment_pending` | `completed` | settlement confirmed | system |
| `payment_pending` | `disputed` | settlement failed or contested | `dispute.raise` |
| `rejected` | `open` | `relist` | `stryde.publish` |
| `rejected` | `cancelled` | `cancel` | `stryde.edit` |
| `disputed` | `completed` | resolution in favour of contributor | `dispute.resolve` |
| `disputed` | `cancelled` | resolution against contributor | `dispute.resolve` |
| `disputed` | `open` | resolution reopens the work | `dispute.resolve` |

Every other pair is rejected. Notably: a Stryde cannot be force-completed, cannot skip `validating`, and cannot move from `completed` or `cancelled` without an explicit dispute-resolution transition.

## Rules

1. **The transition table is authoritative.** It lives in one place in the domain layer and is covered by unit tests that assert both permitted and forbidden pairs.
2. **Transitions are transactional.** The status update, the domain event, and the audit record commit together.
3. **Concurrency is guarded.** Strydes carry a `version` column; a transition is a compare-and-swap on `(id, version)`. Two concurrent `approve` calls cannot both win.
4. **System transitions are still audited.** Deadline expiry attributes the actor to `system`, not to nobody.
5. **Guards are explicit.** A transition may carry a precondition (for example, `approved → payment_pending` requires an approved Submission and a reward). Guards return a typed error, never a silent no-op.
6. **Timestamps are recorded.** Each of `published_at`, `assigned_at`, `submitted_at`, `completed_at`, `cancelled_at` is written when its state is first entered.

## Where the review sits

`submitted` is a state the Stryde rests in, not a staging post. A contributor whose
work is waiting on a person sees `submitted`, and that is the truth: nobody is
evaluating it yet. `validating` is entered when evaluation actually begins.

In Phase 2 the evaluator is a person, so `validating` is entered and left inside
the transaction that records a decision — the Stryde never rests there, because
nothing rests in a state it passes through in the act of deciding. The state is
not skipped: `approve`, `reject` and `request_changes` are only reachable from
`validating`, and one of them is what a reviewer performs. What the transition
table guarantees is that a decision cannot be reached without passing through
evaluation, and it still holds.

When verification providers arrive, `begin_validation` moves to wherever they
start their work — the row above already says `system` — and the review flow is
unchanged by the move.

## Diagram

```mermaid
stateDiagram-v2
    [*] --> draft
    draft --> open: publish
    draft --> cancelled: cancel
    open --> assigned: assign/claim
    open --> cancelled: cancel
    open --> expired: deadline
    assigned --> in_progress: start
    assigned --> open: unassign
    assigned --> cancelled: cancel
    assigned --> expired: deadline
    in_progress --> submitted: submit
    in_progress --> disputed: dispute
    in_progress --> cancelled: cancel
    submitted --> validating
    validating --> changes_requested: request_changes
    validating --> approved: approve
    validating --> rejected: reject
    validating --> disputed: dispute
    changes_requested --> submitted: resubmit
    changes_requested --> cancelled: cancel
    changes_requested --> expired: deadline
    approved --> payment_pending: reward owed
    approved --> completed: no reward
    payment_pending --> completed: settled
    payment_pending --> disputed: settlement failed
    rejected --> open: relist
    rejected --> cancelled: cancel
    disputed --> completed: resolve for contributor
    disputed --> cancelled: resolve against
    disputed --> open: reopen
    completed --> [*]
    cancelled --> [*]
    expired --> [*]
```

## Phase 1 scope

Phase 1 implements the state enum, the transition table, the guards, the concurrency guard, event emission on transition, and unit tests. It does **not** implement submissions, reviews, disputes, or payment settlement — those states exist so the table is complete and the engine can be built against it without reshaping the domain.
