# Product

## What StrydeSpot is

StrydeSpot is the place where opportunities get discovered, funded and completed.

An organization publishes work, a contributor finds it, does it, and is paid when
the work is approved. Both sides can see the same state at every step.

It is a work platform, not a crypto product. Wallet identity, on-chain
verification and settlement are capabilities of the platform; none of them are
part of what a user has to understand to use it.

## Who uses it

| Type | What they do |
| :--- | :--- |
| **Visitor** | Browses published work and public programs. No account needed. |
| **Contributor** | Applies for work, is assigned, delivers it, gets paid. An ordinary user, not a separate account type. |
| **Organization member** | Belongs to an organization. Can browse and claim open work. |
| **Organization admin / owner** | Creates projects and Strydes, reviews applications, assigns contributors, approves work and releases payment. |

A person can be both. `/dashboard` is the signed-in home: applications,
assignments, submissions awaiting a decision, earnings and organization activity
on one screen. `/me` holds the full lists of work and applications, and both are
reachable from anywhere, so managing an organization never hides the work you
were assigned.

## The Stryde

A **Stryde** is a single unit of work published by an organization: a task, a
bounty, a grant, a challenge, a milestone, a piece of content, a research
question, or a community action.

It has:

- **A project.** Every Stryde belongs to one, and a project belongs to an
  organization.
- **A title and summary** — what it is, in the words a contributor reads first.
- **Requirements** — one or more checks that define what finishing means. Each
  has a provider (`github`, `x`, `chain`, `url`, `api`, `file`, `human`, `ai`),
  a method, parameters, and a mode (`automatic`, `manual`, `hybrid`).
- **A policy** — whether every requirement must be met or any one of them.
- **A reward** — optional. Amounts are stored as integers in the smallest unit;
  the interface presents them as dollars.
- **A capacity**, a deadline, a visibility, and how contributors join
  (`open`, `approval_required`, `invited`).

### Invariants

- A Stryde is always published against a project.
- A draft is editable; published terms are not. Changing them means a new Stryde.
- Status only changes through the transition table. There is no other write path.
- A reward is either completely absent or completely described
  (`asset`, `amount`, and the fields that asset needs). The database enforces it.
- Requirements are data, never code.

## Lifecycle

A rewarded Stryde is published before it is open. Publishing fixes the terms
and puts the Stryde in `pending_funding`; the escrow module moves it to `open`
once a funding transaction has been verified against the contract. Until then
it is visible to the organization and to nobody else, because offering work
whose money is not yet held is a promise the product cannot keep. Unpaid work,
and a reward this deployment cannot escrow, opens on publish.

```
draft ──publish──▶ pending_funding ──funded──▶ open ──assign/claim──▶ assigned ──start──▶ in_progress
  │                    │                          │                        │                    │
  │                    ├──cancel──▶ cancelled     ├──pause──▶ paused       │                    ├─submit─▶ submitted
  └──cancel──▶ cancelled                          └──cancel─▶ cancelled    │                    │            │
                                                                           │                    │      ┌─────┴─────┐
                                                                           │                    │      ▼           ▼
                                                                           │                    │  validating   changes_requested
                                                                           │                    │      │           │
                                                                           │                    │      ▼           └─▶ in_progress
                                                                           │                    │  approved ──pay──▶ payment_pending ──▶ completed
                                                                           └────────────────────┴──▶ cancelled
```

| From | Trigger | To | Who |
| :--- | :--- | :--- | :--- |
| `draft` | `publish` | `pending_funding` | Org admin |
| `draft` | `publish` | `open` (unpaid, or escrow unavailable) | Org admin |
| `draft` | `cancel` | `cancelled` | Org admin |
| `pending_funding` | `confirm_funding` | `open` | System, after verified funding |
| `pending_funding` | `cancel` | `cancelled` | Org admin |
| `open` | `claim` | `assigned` | Any eligible contributor (mode `open`) |
| `open` | `assign` | `assigned` | Org admin (after accepting an application) |
| `open` | `pause` | `paused` | Org admin |
| `paused` | `resume` | `open` | Org admin |
| `assigned` | `start` | `in_progress` | Assigned contributor |
| `assigned` | `abandon` | `open` | Assigned contributor |
| `in_progress` | `submit` | `submitted` | Assigned contributor |
| `submitted` | `validate` | `validating` | System |
| `submitted` | `request_changes` | `changes_requested` | Org admin |
| `submitted` | `reject` | `rejected` | Org admin |
| `validating` | `approve` | `approved` | Org admin |
| `validating` | `request_changes` | `changes_requested` | Org admin |
| `changes_requested` | `submit` | `submitted` | Assigned contributor |
| `approved` | `settle` | `payment_pending` | System |
| `payment_pending` | `complete` | `completed` | System |
| any non-terminal | `cancel` | `cancelled` | Org admin |
| any non-terminal | `expire` | `expired` | System |

Review sits **after delivery and before payment**, which is the ordering the whole
product depends on: an approval is what authorises money to move, and it names
the revision it approved. See [escrow.md](./escrow.md).

## Onboarding

Two people arrive for opposite reasons, and a single home cannot be right for
both. So the first stop is `/welcome`, which asks one question with two honest
answers:

- **Find a Stryde** → the listing. A contributor is never asked to create an
  organization.
- **Post Strydes** → the organization form, because publishing requires one.

The product's noun is **Stryde**, not "work" or "opportunity": navigation says
"Strydes" and "Your Strydes", CTAs say "Post a Stryde", and a list is counted in
Strydes. "Opportunity" survives only in the positioning line, where it
describes the market rather than an object in the product.

The answer is stored, because it is not derivable from data until somebody acts.
Progress is *not* stored: every checklist step is a question asked of real data —
has this account made an organization, applied to anything, posted work — so a
step done in another tab is done here, and nothing can be marked complete that is
not.

An account is "new" when it has no organization, no application and no held work.
That is a fact about activity, not age: an account created a month ago that has
done none of those still needs the same help.

The checklist appears on `/dashboard` while the account is new, and disappears
once it is not. Inside an organization, a second strip names the next step — create a
project, post a Stryde, fund it — and is shown only while the organization has no
work of its own, because a project alone produces nothing a contributor can see.

## Scope

In scope now: accounts (email, Google, wallet), organizations and projects,
Strydes with requirements and rewards, applications, assignments, submissions
with evidence, automatic and human verification, and on-chain escrow settlement.

Deliberately deferred: reputation scoring, disputes, multi-contributor escrow,
media uploads in submissions (the body is Markdown; evidence carries links),
additional payment rails, and any network choice in the interface.
