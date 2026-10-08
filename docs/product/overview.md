# StrydeSpot — Product Overview

## What StrydeSpot is

StrydeSpot is the place where ecosystem work moves through a single, verifiable pipeline:

**Discovered → Funded → Built → Verified → Completed → Paid**

It is built for the BOT Chain ecosystem first, but the domain is not chain-specific. Chain-awareness is a capability of the platform (wallet identity, onchain verification, onchain settlement), not an assumption baked into the work primitive itself.

## What StrydeSpot is not

It is not a bounty board. A bounty board has one hard-coded shape of work: *pay X for deliverable Y, judged by a human*. StrydeSpot models **any unit of ecosystem work** — a paid task, a retroactive grant, an open challenge, a project milestone, a content request, a research question, a community action — behind one abstraction with configurable verification.

The distinction matters architecturally. If "bounty" is the primitive, verification means "a human clicks approve". If "Stryde" is the primitive, verification means "one or more requirements, each satisfied by evidence, judged by a policy".

## The long-term shape

StrydeSpot should become infrastructure for ecosystem work rather than a website that happens to host tasks. That implies:

- **The API is the product.** The web application is one client among several. Agents, integrations, and partner projects consume the same versioned API the web app consumes.
- **Work is machine-readable.** A Stryde exposes structured requirements and evidence contracts, not prose that only a human can evaluate.
- **Verification is pluggable.** GitHub, X, BOT Chain, arbitrary URLs, APIs, files, human review, and AI review are interchangeable providers behind one interface.
- **Payments are pluggable and honest.** Settlement after verification, with a strict separation between *intent*, *attempt*, and *confirmed transaction*.
- **Autonomy is policy-bound.** AI reviewers and autonomous agents act through explicit, auditable policies — never through ambient authority.

The capability map in [mvp-boundary.md](./mvp-boundary.md) records which of these exist now, which have named extension points, and which are explicitly deferred.

## Core user types

| Type | Description | Phase 1 |
| :--- | :--- | :--- |
| **Visitor** | Anonymous. Browses public projects and Strydes. No account, no wallet. | Yes |
| **User** | Authenticated account. Holds one or more authentication methods and zero or more wallets. | Yes |
| **Contributor** | A User who applies to, is assigned, and submits work. A behavioural state, not a separate account type. | Yes (identity only) |
| **Organization Member** | A User with `member` role inside an Organization. | Yes |
| **Organization Admin** | A User with `admin` role. Manages projects and Strydes for the Organization. | Yes |
| **Project Owner** | The User or Organization accountable for a Project. May be a User acting alone. | Yes |
| **Reviewer** | A User or Agent empowered to decide on a Submission, scoped to a Project or Organization. | Phase 2 |
| **Agent** | A machine actor with its own identity, scoped credentials, and no implicit human rights. | Phase 2 |
| **Platform Admin** | StrydeSpot operator. Moderation, dispute resolution, configuration. | Phase 2 |

Roles are authorization concepts resolved server-side, not account flavours. See [authorization.md](../architecture/authorization.md).

## Core use cases

### Phase 1 (the foundation)

1. **Create an account with email and password**, verify the email, then sign in.
2. **Create an account with Google**, without ever touching a wallet.
3. **Create an account with a wallet signature**, without ever providing an email.
4. **Start with a wallet account and add an email later**, then verify it.
5. **Start with an email account and link a wallet later**, proving ownership by signature.
6. **Sign in from multiple devices** and revoke a session.
7. **Browse public projects and Strydes anonymously**, then authenticate only when an action requires it.
8. **Create an Organization, add members, and create a Project.**
9. **Create a Stryde** in `draft` and publish it.
10. **Drive a Stryde through its lifecycle** only via transitions the state machine permits.

### Phase 2+ (the Stryde Engine, named here for architectural pressure only)

11. Apply to a Stryde, get assigned, submit work.
12. Attach evidence, run provider verifications, receive a review decision.
13. Trigger a payment, confirm settlement onchain, complete and record the work.
14. Let an Agent discover, apply to, submit, and complete work through the public API.

## Product principles

1. **Wallets are a capability, not a gate.** Browsing never requires one. The prompt appears when an action genuinely needs a signature, and it explains why.
2. **Identity is not a wallet.** An account can exist, persist, and be usable with no wallet at all.
3. **Backend owns truth.** No state transition, authorization decision, or reward calculation is decided in the browser.
4. **Ecosystem-neutral work primitive.** `Stryde` must not be shaped around one kind of task.
5. **Boring and extensible beats clever and complete.** Every abstraction in Phase 1 exists because a named future capability requires the seam.

## Related documents

- [stryde-definition.md](./stryde-definition.md) — what a Stryde is
- [lifecycle.md](./lifecycle.md) — the Stryde state machine
- [mvp-boundary.md](./mvp-boundary.md) — what is built now vs later
- [system-architecture.md](../architecture/system-architecture.md) — how it is built
