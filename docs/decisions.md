# Decisions

The choices that would be expensive to reverse. Each entry states the decision,
the reason, and what would make it worth revisiting.

## 1. A separate Rust API, not Next.js server routes

**Decision.** The rules live in `apps/api` (Rust + Axum), and the web app is one
client of a versioned HTTP API.

**Why.** The rules have to hold for every client — web, integrations, agents. A
framework-embedded server would put them behind the framework and duplicate them
the first time anything else needed them.

**Revisit if** the product is genuinely single-client and the deployment cost of
the second service outweighs that.

## 2. A modular monolith

**Decision.** One deployable API, with modules that own their tables and expose
services; no shared table access between modules.

**Why.** A distributed system would need transactions across module boundaries
for things that are one fact (assign a contributor, record an approval). Modules
give the boundaries without the network.

**Revisit if** a module needs independent scaling or a different failure domain —
verification workers are the plausible first candidate.

## 3. PostgreSQL and SQLx

**Decision.** PostgreSQL is the source of truth; queries are checked at compile
time by `sqlx`.

**Why.** The domain is relational (membership, ownership, state transitions) and
the invariants are enforceable in SQL. Compile-time checked queries keep the
schema and the code honest without an ORM hiding the SQL.

**Revisit if** a workload demands a specialised store. It would be added beside
PostgreSQL, not instead of it.

## 4. Identity separate from wallet

**Decision.** A user is an account. Wallets, email/password and Google are
identities attached to it; an EVM address can be claimed once by anyone.

**Why.** People change wallets, and a product that treats an address as the
account strands someone who loses a key. Separating them also lets a contributor
be paid to an address that is not how they sign in.

## 5. Short access token, rotated refresh token

**Decision.** A 15-minute JWT access token held in memory, and a rotating refresh
token in an `httpOnly` cookie with reuse detection.

**Why.** A stolen access token expires quickly and cannot be used to sustain a
session; the refresh token never touches JavaScript. Rotation makes a replayed
token detectable.

## 6. SIWE for wallet sign-in

**Decision.** Wallet authentication is EIP-4361 message signing, not a
transaction.

**Why.** Signing is free, works on any network the wallet is on, and proves the
same thing. A transaction costs gas and fails for a user with no funds — which is
exactly the user a testnet product has.

## 7. A declared state machine for Strydes

**Decision.** Status changes only through a transition table, addressed by one
endpoint with a version for compare-and-swap.

**Why.** Work has an order (approval before payment, delivery before review) and
a status column written from anywhere would eventually contradict it. One door
makes illegal transitions impossible rather than unlikely.

## 8. Verification as a provider abstraction

**Decision.** Requirements are data; providers implement a trait and are
registered at boot.

**Why.** Every new way to check work is otherwise a branch in Stryde logic.
Requirements-as-data also means the catalog can be served to clients, so the
interface cannot offer a check the build cannot do.

## 9. A transactional outbox

**Decision.** Domain events are written in the same transaction as the change and
relayed by a worker.

**Why.** Notifying after commit loses events; notifying inside the transaction
can roll back a fact. The outbox is the only way to have both.

## 10. Action-based authorization

**Decision.** One decision function over `(actor, action, resource)`; resources
are built from the row that was read.

**Why.** Scattered owner checks are how privilege bugs happen. A single function
is testable, auditable, and refuses by default.

## 11. UUIDv7 primary keys

**Decision.** Time-ordered UUIDs for every primary key.

**Why.** Insert locality stays healthy without exposing a sequence, and ids are
generated in the application, which keeps tests and workers simple.

## 12. `CHECK` constraints instead of native enums

**Decision.** Closed sets are `text` columns with a `CHECK`.

**Why.** Adding a value is a one-line migration, and reordering a Rust enum can
never silently change what is stored. The current SQL *is* the specification of
the set.

## 13. One shared vocabulary

**Decision.** Status and kind wording lives in the API's domain types and the
web app's `lib/vocabulary.ts` / `lib/format.ts`; components do not inline labels.

**Why.** A status is called one thing on a card, in a filter and on a detail
page. One place per side is what makes that true after a rename.

## 14. Extend the Rust authentication rather than adopting Better Auth

**Decision.** Authentication is part of the API, using the same migrations and
the same authorization model.

**Why.** A second identity system would own sessions the rest of the API has to
trust, and reconciling two session models is a permanent tax. Wallet linking and
SIWE would have had to be built on top either way.

## 15. A non-custodial on-chain escrow

**Decision.** Rewards are held by `StrydeEscrow`; organizations sign their own
transactions and the API verifies them.

**Why.** A "Pay" button that writes a database row is not a payment. Custody
would make the platform a money transmitter and a single point of theft. The
contract is authoritative for settlement; the API is authoritative for
everything else.

**Revisit if** a jurisdiction or a rail requires custodial settlement; it would be
an additional rail, not a replacement.

## 16. Settlement on one network, presented as money

**Decision.** The product settles on QDay Aevum Testnet (44005) and shows
amounts in dollars. The interface offers no network or token choice.

**Why.** Which chain holds the reward is our plumbing. A contributor deciding
whether to apply cares about the amount and the terms; a network picker is a
question they should not have to answer, and a multi-chain selector would be a
feature the product does not have.
