# Domain Model

This document defines the domain concepts, their relationships, and which of them exist in Phase 1.

## Concepts

| Concept | Definition | Phase 1 |
| :--- | :--- | :--- |
| **User** | A person's account. Owns authentication methods and wallets. Exists without either being a wallet. | Implemented |
| **AuthIdentity** | One authentication method attached to a User: password, Google, or wallet. | Implemented |
| **Wallet** | A chain address owned by a User. Chain-aware. Never stores a private key. | Implemented |
| **Session** | An authenticated device/session, revocable, with rotation lineage. | Implemented |
| **Organization** | A team or project group that owns Projects. Has members and roles. | Implemented |
| **Project** | A body of work owned by an Organization. Groups Strydes and scopes authorization and reputation. | Implemented |
| **Stryde** | The core unit of work. | Implemented |
| **Requirement** | A structured, machine-checkable condition attached to a Stryde. | Implemented |
| **Application** | A User's request to be assigned a Stryde. | Phase 2 |
| **Assignment** | The binding of a User to a Stryde as its contributor. | Phase 2 |
| **Submission** | Work delivered against an Assignment. Versioned by revision. | Phase 2 |
| **Evidence** | A concrete artefact offered toward a Requirement: PR URL, post ID, tx hash, file, payload. | Phase 2 |
| **VerificationRun** | One execution of one provider check against one piece of Evidence. | Phase 2 |
| **Review** | A decision on a Submission, made by a human or an agent. | Phase 2 |
| **PaymentIntent** | The intent to pay a specific amount for a specific accepted Submission. Idempotent. | Phase 2 |
| **PaymentAttempt** | One try at settling an intent through one provider. | Phase 2 |
| **PaymentTransaction** | A settled, confirmed transfer or refund. | Phase 2 |
| **ReputationEvent** | An immutable record of a reputation-affecting fact. | Phase 3 |
| **Integration** | A connection to an external system (GitHub, X, BOT Chain) on behalf of a User or Organization. | Phase 2 |
| **Agent** | A machine actor with its own identity and scoped credentials. | Phase 2 |
| **Notification** | A message delivered to a User as a consequence of a domain event. | Phase 2 |
| **AuditRecord** | Who did what, to what, when, with before/after state. | Implemented |
| **DomainEvent** | A typed fact published transactionally with the state change that produced it. | Implemented |

## Relationships

```mermaid
erDiagram
    USER ||--o{ AUTH_IDENTITY : "authenticates with"
    USER ||--o{ WALLET : owns
    USER ||--o{ SESSION : "signed in via"
    USER }o--o{ ORGANIZATION : "member of"
    ORGANIZATION ||--o{ PROJECT : owns
    PROJECT ||--o{ STRYDE : contains
    USER ||--o{ STRYDE : "created by"
    STRYDE ||--o{ REQUIREMENT : requires
    USER ||--o{ APPLICATION : submits
    STRYDE ||--o{ APPLICATION : receives
    STRYDE ||--o{ ASSIGNMENT : assigns
    USER ||--o{ ASSIGNMENT : works
    ASSIGNMENT ||--o{ SUBMISSION : produces
    SUBMISSION ||--o{ EVIDENCE : offers
    REQUIREMENT ||--o{ EVIDENCE : satisfied_by
    EVIDENCE ||--o{ VERIFICATION_RUN : checked_by
    SUBMISSION ||--o{ REVIEW : decided_by
    USER ||--o{ REVIEW : "human reviewer"
    AGENT ||--o{ REVIEW : "agent reviewer"
    SUBMISSION ||--o{ PAYMENT_INTENT : settles
    PAYMENT_INTENT ||--o{ PAYMENT_ATTEMPT : "attempted by"
    PAYMENT_ATTEMPT ||--o{ PAYMENT_TRANSACTION : results_in
    USER ||--o{ REPUTATION_EVENT : subject
    USER ||--o{ NOTIFICATION : receives
    ORGANIZATION ||--o{ INTEGRATION : connects
    USER ||--o{ AGENT : owns
    USER ||--o{ AUDIT_RECORD : actor
```

Entities drawn but marked Phase 2/3 appear here because they constrain Phase 1 schema decisions — for example, `REVIEW` must permit exactly one of a human or an agent decider, which is why `Actor` is a first-class type from the beginning.

## The work pipeline

```
Organization → Project → Stryde → Application/Assignment → Submission
   → Verification/Review → Payment → Completion
```

Every arrow is a state transition the backend owns. Each step:

1. is authorized against an action, not a role name,
2. validates preconditions in the domain layer,
3. writes state and events in one transaction,
4. records an audit entry with actor attribution.

## Identity model

The single most important structural decision: **identity and wallet are separate concepts.**

```
User
 ├── AuthIdentity[]      (password | google | wallet)
 └── Wallet[]            (chain-aware, verified by signature)
```

Consequences:

- A User with zero wallets is normal and fully functional.
- A User with zero `password` and zero `google` identities signed in with a wallet is normal.
- A wallet's ownership is a *verified claim*, recorded on the wallet, not merely implied by having signed in with it.
- A `wallet` AuthIdentity references the `Wallet` row it authenticates, so signing in with a wallet and owning a wallet are the same fact, recorded once.
- An address is unique per chain *family*, so it cannot be claimed by two accounts — including by presenting it on a different EVM chain. Claiming an address already linked elsewhere is an explicit, auditable conflict, never a silent merge.

Future identity work (passkeys, additional OAuth providers, social recovery) extends `AuthIdentity.provider` without touching `User`.

## Actor

Authorization decisions take an actor. Modelling agents now costs one enum and prevents an authority hole later.

```rust
pub enum Actor {
    Anonymous,
    User { id: UserId, platform_role: PlatformRole },
    Agent { id: AgentId, owner: UserId, scopes: Vec<Scope> },
    System,
}
```

`System` exists so scheduled transitions (deadline expiry, settlement polling) are attributable rather than anonymous.

## Ownership and accountability

- Every Stryde has a **Project** owner, and therefore an **Organization** accountable for it.
- Every Project has an Organization. A solo creator gets a one-member Organization, which keeps one ownership model instead of two. This is what makes "Project Owner" a role inside an Organization rather than a parallel concept.
- Every state change records the actor. Once AI and autonomous payment exist, "who or what decided this" must be answerable from the database alone.

## Cross-module contracts

Modules never reach into each other's repositories. The Phase 1 contracts are:

| Caller | Contract | Purpose |
| :--- | :--- | :--- |
| `auth` | `users::contract::find_or_create_by_email` | Resolve or create the account behind a sign-in |
| `auth` | `wallets::contract::resolve_or_link` | Resolve a wallet address to an owner, or attach it |
| `organizations` | `users::contract::assert_active` | Membership requires a live user |
| `projects` | `organizations::contract::authorize_org_action` | Project mutations defer to Organization roles |
| `strydes` | `projects::contract::load_project` | Stryde creation needs project ownership and visibility |
| `*` | `audit::contract::record` | Uniform audit writes |

Keeping this list short is intentional: a long contract list means the module boundaries are wrong.
