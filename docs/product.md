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
| **Contributor** | Submits work to open Strydes and is paid to a linked wallet. An ordinary user, not a separate account type. |
| **Organization member** | Belongs to an organization. Can browse open work. |
| **Organization admin / owner** | Creates projects and Strydes, funds them, decides submissions and releases payment. |

A person can be both. `/dashboard` is the signed-in home: your submissions, the
submissions waiting on your decision, earnings and organization activity on one
screen. `/me` holds the full lists.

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
- **Places** — how many contributors are paid (1–32).
- **A decision that follows from its conditions.** If any required condition is
  manual, the organization decides every submission. If all of them are automatic,
  the first submission whose checks pass is paid. It is derived, never chosen, so
  it cannot disagree with the checks a contributor is shown.
- **A reward per place**, mandatory and always settled in the escrowed stablecoin.
- A deadline and a visibility.

### Invariants

- A Stryde is always published against a project.
- A draft is editable; published terms are not. Changing them means a new Stryde.
- Status only changes through the transition table. There is no other write path.
- A reward is mandatory and completely described (token, chain, amount). The
  database enforces it.
- A funded Stryde's reward is `reward × places`, locked in escrow before the
  work is offered.
- Requirements are data, never code.
- A submission needs evidence for every required condition before it is accepted.

## Lifecycle

Five states, because everything about one contributor's progress lives on their
submission instead.

```
draft ──funded──▶ open ──every place paid──▶ completed
  │                 │
  │                 ├──pause──▶ paused ──resume──▶ open
  │                 └──cancel──▶ cancelled (refunded)
  └──cancel──▶ cancelled (nothing to refund)
```

| From | Trigger | To | Who |
| :--- | :--- | :--- | :--- |
| `draft` | verified funding (`TaskFunded`) | `open` | System, after the funder's transaction |
| `draft` | `cancel` | `cancelled` | Org admin (no money moved) |
| `open` | `pause` | `paused` | Org admin |
| `paused` | `resume` | `open` | Org admin |
| `open` / `paused` | `cancel` + refund | `cancelled` | Org admin, when no submission awaits a decision |
| `open` / `paused` | every place paid | `completed` | System |

A submission moves on its own:

```
submitted ──checks pass──▶ verified ──approve──▶ approved (paid, place allocated)
    │                          │
    └────reject────────────────┴──▶ rejected (the contributor may submit again)
```

Pausing stops new submissions without touching the money. A cancelled Stryde
returns every unpaid place to the organization. Review sits **after delivery and
before payment**: an approval is what authorises money to move, and it names the
submission it approved. See [escrow.md](./escrow.md).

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

An account is "new" when it has no organization and no submission.
That is a fact about activity, not age: an account created a month ago that has
done none of those still needs the same help.

The checklist appears on `/dashboard` while the account is new, and disappears
once it is not. Inside an organization, a second strip names the next step — create a
project, post a Stryde, fund it — and is shown only while the organization has no
work of its own, because a project alone produces nothing a contributor can see.

## Scope

In scope now: accounts (email, Google, wallet), organizations and projects,
Strydes with requirements and mandatory rewards, multi-place escrow funded at
posting, submissions with per-requirement evidence, automatic and human
verification, and per-place payouts.

Deliberately deferred: reputation scoring, disputes, media uploads in
submissions (the body is Markdown; evidence carries links), additional payment
rails, and any network choice in the interface.
