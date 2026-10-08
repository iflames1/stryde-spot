# The Stryde

## Definition

A **Stryde** is a single unit of ecosystem work — an opportunity, task, challenge, milestone, or grant — with a definable outcome, an optional reward, and an explicit set of requirements that must be satisfied for the work to be considered complete.

The Stryde is the core work primitive of StrydeSpot. Everything else in the domain either scopes it (Organization, Project), transfers it (Application, Assignment), proves it (Submission, Evidence, Verification, Review), or settles it (Payment).

## Shape

A Stryde has six constituent parts:

| Part | Meaning | Required |
| :--- | :--- | :--- |
| **Owner** | The Project it belongs to, and therefore the Organization accountable for it | Yes |
| **Definition** | Title, summary, description, deadline, capacity | Yes |
| **Kind** | What sort of work this is (see below) | Yes |
| **Reward** | What the contributor receives, and in what asset | Optional (open calls and volunteer work are valid) |
| **Requirements** | What must be true for the work to be accepted | Yes (at least one) |
| **Policy** | How multiple requirements combine (`all` / `any`) and who may decide | Yes |

**A Stryde with no reward is still a Stryde.** Grants, community actions, and reputation-only work are first-class.

## Kind

`kind` is descriptive, not behavioural. It exists so contributors can filter and so reporting is meaningful — it must never branch the state machine or the verification engine.

| Kind | Example |
| :--- | :--- |
| `task` | Fix a bug, complete a discrete piece of work |
| `bounty` | A funded, publicly open task with a fixed reward |
| `grant` | Retroactive or forward-looking funding for a larger body of work |
| `challenge` | An open competition, possibly with multiple winners |
| `milestone` | A checkpoint within a Project's roadmap |
| `content` | Writing, design, video, documentation |
| `research` | Investigation, analysis, reporting |
| `community` | Social, moderation, growth, event participation |
| `other` | Escape hatch; if `other` becomes common, a new kind is missing |

Kind is stored as an enum with a `other` value so that adding a kind is a migration, not a redesign.

## Requirements

A requirement is a structured, machine-checkable condition attached to a Stryde. It is the bridge between the work and the verification engine.

```
Stryde ──< Requirement ──> (provider, method, params)
                                 │
                                 ▼
                          Verification Engine
```

Each requirement declares:

- **provider** — which system can satisfy it (`github`, `x`, `botchain`, `url`, `api`, `file`, `human`, `ai`)
- **method** — the specific check within that provider (`pr_merged`, `issue_completed`, `post_created`, `account_interaction`, `engagement_threshold`, `tx_confirmed`, `endpoint_responds`, `file_uploaded`, `manual_approval`, `ai_assessment`)
- **params** — provider-shaped configuration (repository, threshold, contract address, URL template)
- **required** — whether it participates in the policy or is advisory
- **mode** — `automatic`, `manual`, or `hybrid`

Requirements are data, never code. A new provider adds a `(provider, method)` pair to the registry; it does not add a conditional to Stryde logic.

## Reward

A reward is a promise, not a payment. The reward describes what is owed; the payment subsystem describes how it is transferred and confirmed.

| Field | Meaning |
| :--- | :--- |
| `reward_asset` | `none`, `native`, `erc20`, or `fiat` |
| `reward_amount` | Integer in the asset's smallest unit, stored as an arbitrary-precision decimal string |
| `reward_chain_id` | Required when `native` or `erc20` (677 mainnet, 968 testnet) |
| `reward_token_address` | Required when `erc20` |
| `reward_currency` | Required when `fiat` |

Amounts are never stored as floating point. `Native` on BOT Chain means BOT (tBOT on testnet).

## Visibility and capacity

- **Visibility** — `public` (listed and indexable) or `unlisted` (reachable by link only).
- **Capacity** — how many contributors may hold an active Assignment at once. `1` for most tasks, `N` for challenges and open calls.

## Invariants

These must hold at the database and service layer, never only in the UI:

1. A Stryde always belongs to exactly one Project.
2. `status` is always a member of the lifecycle enum (database `CHECK`).
3. Status changes only through a transition the state machine permits, evaluated server-side.
4. A Stryde is immutable in `completed` and `cancelled`; nothing but an explicit dispute resolution may reopen it.
5. A Stryde with a reward may not reach `payment_pending` without an `approved` Submission.
6. Every status change emits a domain event and an audit record.
7. Deleting a Stryde is not possible once it leaves `draft`; it is `cancelled` instead.

## Lifecycle

The state machine is defined in [lifecycle.md](./lifecycle.md).
