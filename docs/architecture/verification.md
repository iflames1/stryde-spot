# Verification Architecture

## Purpose

Verification answers one question: **does this evidence satisfy this requirement?** It must be provider-agnostic so that adding GitHub, X, BOT Chain, an arbitrary URL, a file, a human, or an AI adds a provider — not an `if` branch in Stryde logic.

## Pipeline

```mermaid
flowchart LR
    S[Stryde] --> R[Requirements]
    R --> E[Evidence]
    E --> V[Verification Engine]
    V --> RUN[Verification Runs]
    RUN --> P[Policy Evaluation]
    P --> D{Decision}
    D -->|all required pass| PASS[requirements_met]
    D -->|any required fail| FAIL[requirements_unmet]
    D -->|inconclusive| MAN[manual_review]
```

Each box is a distinct concept with its own table and its own module:

| Stage | Input | Output |
| :--- | :--- | :--- |
| Requirement | Stryde definition | A declarative, checkable condition |
| Evidence | Contributor submission | An artefact with provenance (URI, payload, hash) |
| Verification Run | One requirement + one evidence item | A typed result: `passed`, `failed`, `error`, `pending` |
| Policy Evaluation | All runs for a submission | `requirements_met`, `requirements_unmet`, or `manual_review` |
| Decision | Policy result + review authority | `approved`, `changes_requested`, `rejected` |

## Provider interface

```rust
#[async_trait]
pub trait VerificationProvider: Send + Sync {
    /// Stable identifier used in `stryde_requirements.provider`.
    fn provider(&self) -> Provider;

    /// Methods this provider can evaluate, e.g. `pr_merged`, `tx_confirmed`.
    fn supports(&self, method: &str) -> bool;


    /// Whether a person judges this rather than a provider.
    fn is_manual(&self) -> bool { false }

    /// Evaluate one requirement against the evidence submitted for it.
    ///
    /// Returns an `Outcome`, not a `Result`. A failure to *check* is a result:
    /// forcing it through `?` is what makes an implementation describe a provider
    /// outage as failed work.
    async fn verify(
        &self,
        ctx: &VerificationContext<'_>,
        requirement: &Requirement,
        evidence: &[Evidence],
    ) -> Outcome;
}

pub struct VerificationOutcome {
    pub status: VerificationStatus, // Passed | Failed | Inconclusive | Error
    pub detail: serde_json::Value,  // provider-shaped, stored verbatim for audit
    pub observed_at: DateTime<Utc>,
    pub evidence_hash: Option<String>,
}
```

Design constraints this interface encodes:

- **Providers do no authorization and no state transitions.** They answer a question; the engine decides what the answer means.
- **Providers never write to the database.** The engine persists outcomes, so retries and audits stay coherent.
- **Failures are typed, not panics.** `VerificationFailure` distinguishes `Transient` (retry), `Permanent` (the requirement is not met), `Misconfigured` (raise an operational alert, do not blame the contributor), and `MissingAuthorization` (ask the contributor to connect an account).
- **`Inconclusive` is not `Failed`.** A private repository or an expired token must not silently reject a contributor's work; it routes to manual review.
- **Evidence hashing** lets a requirement be re-verified without trusting stored prose.

## Registry

```rust
pub struct VerificationRegistry { providers: HashMap<Provider, Arc<dyn VerificationProvider>> }

impl VerificationRegistry {
    pub fn resolve(&self, provider: Provider) -> Result<&Arc<dyn VerificationProvider>, VerificationError>;
    pub fn assert_capability(&self, provider: Provider, method: &str) -> Result<(), VerificationError>;
}
```

The registry is built once at boot from configuration. A `Stryde` referencing a provider that is not configured fails validation at **creation time**, not at submission time — an unverifiable Stryde must never be published.

## Providers

| Provider | Methods | Phase | Notes |
| :--- | :--- | :--- | :--- |
| `github` | `pr_merged`, `pr_opened`, `issue_opened`, `pr_reviewed` | 3 | Implemented. Needs a connected GitHub account |
| `x` | `post_created`, `account_interaction`, `mentions_account` | 3 | Implemented. Needs a connected X account |
| `human` | `manual_approval` | 2 | Implemented. Always available; the fallback for everything |
| `botchain` | `tx_confirmed`, `contract_interaction`, `token_balance`, `address_activity` | later | JSON-RPC against 677 / 968 |
| `url`, `api`, `file` | reachability and content checks | later | Cheap, useful for content and docs work |
| `ai` | `ai_assessment` | later | A provider like any other, with no special authority |

Phase 3 implements three providers. The `(provider, method)` vocabulary still names
the rest so a stored value and a registry key remain one closed set, but a
condition is only *configurable* if something can evaluate it. See "The catalog"
below, which is where that is decided.

## Four results, not two

The brief names four and the difference between two of them carries the most
weight:

| Result | Meaning | Retried |
| :--- | :--- | :--- |
| `passed` | The condition was verified | No |
| `failed` | The check ran and the condition is not met | No. The work has to change |
| `inconclusive` | The check could not be completed | Only if the cause was transient |
| `pending` | The check has not finished | Yes, with backoff |

**`inconclusive` is not `failed`.** A private repository, an expired token, a rate
limit or an outage is a fact about us. Collapsing it into `failed` would reject
somebody's work for a reason they cannot fix and did not cause, so it routes to
`manual_review` instead and the contributor is told what to do about it.

That distinction is why GitHub's 404 needed handling rather than trusting: a 404
means "not there" for a public repository and "not visible to us" for a private
one, and the same status code for both. The repository is asked about first, which
removes the ambiguity before anything is concluded about its contents.

## The catalog

`modules/verification/params.rs` is one table: every condition, the fields it
takes, the permissions it needs, which account it needs, and the sentence
describing it to a contributor. Four things read it and cannot disagree:

- the creator's form, which serves it over `GET /api/v1/verification/conditions`
- validation at Stryde creation, which refuses a condition nothing can evaluate
- the contributor's requirement list, which shows the same sentence
- the engine, which asks it which account a condition needs

Two of those were declared twice during implementation and the integration suite
proved they could disagree: the catalog said `github/pr_merged` needed a GitHub
account while the provider said it needed none. The provider trait no longer has
the method.

## Connected accounts

Credentials live in `provider_connections`, which is deliberately not
`auth_identities`. An identity is how somebody signs in; a connection is what they
have allowed us to read. Separate lifetimes, because revoking a GitHub read must
not remove a way of signing in.

- Tokens are encrypted with ChaCha20-Poly1305 under a key in configuration. A dump
  of the table yields ciphertext, and no API response has a field for a token.
- `CREDENTIAL_ENCRYPTION_KEY` is required in production. Deriving one from the JWT
  secret would make a routine rotation silently strand every stored token.
- One connection per provider per account, reused across every Stryde. A second
  StrydeSpot account cannot claim a provider account already connected to another.
- Reconnecting clears the previous failure and re-runs the flow through consent,
  which is how an *additional* permission is granted rather than silently
  reusing a narrower grant.

## Running checks

Verification is queued, not run inside the submit transaction. A Stryde's
conditions are outbound calls and holding its row lock across them would block
every other writer. The revision is written as `pending` in the same transaction
that queues the job, so there is no window in which a submission has no verdict
and nothing scheduled to produce one.

A decided revision is never re-checked. A later answer cannot be allowed to
contradict a recorded decision, and re-running a `failed` check on demand would
let somebody retry until a flaky provider happened to say yes.

## Where this leaves the earlier plan

The policy layer described below is implemented as `all` and `any`, stored on the
Stryde. `AtLeast(n)` and expression policies are not, and the brief does not ask
for them.

## Requirements as data

A requirement is stored, never compiled in:

```json
{
  "provider": "github",
  "method": "pr_merged",
  "params": { "repository": "botchain/core", "base_branch": "dev", "require_linked_author": true },
  "is_required": true,
  "mode": "automatic"
}
```

Validation rules per `(provider, method)` live in a `params` schema owned by the provider module. A requirement whose `params` do not validate against that schema is rejected at Stryde creation with a field-level error.

## Policy

The policy layer decides how requirement results combine, and it is implemented.
Two policies: `all`, the default, and `any`.

| Policy | Every required condition | Verdict |
| :--- | :--- | :--- |
| `all` | all passed | `requirements_met` |
| `all` | any failed | `requirements_unmet` |
| `all` | none failed, some pending | `pending` |
| `all` | none failed, some inconclusive | `manual_review` |
| `any` | any passed | `requirements_met` |
| `any` | none passed, some pending | `pending` |
| `any` | none passed, none pending, some inconclusive | `manual_review` |
| `any` | none passed, none pending | `requirements_unmet` |

A failure is decisive under `all` even while another check is still running:
retrying a condition whose requirement is already unmet only delays the answer.
A condition with no run at all is treated as `pending`, never as passed, so a
missing result can never be read as success. Conditions that are not `is_required`
are recorded and do not decide anything.

```
policy:  All | Any | AtLeast(n) | Expression
mode:    All   → every is_required requirement must be Passed
         Any   → at least one is_required requirement must be Passed
automatic_approval: bool   → if true and policy is satisfied, approval needs no human
```

Guard rails:

- `automatic_approval = true` is refused when any participating requirement has `mode = 'manual'`. Human-only requirements cannot be auto-approved.
- `Inconclusive` never satisfies a requirement under `All`.
- A `failed` result may be retried; a `Permanent` error may not, until the evidence changes (enforced by `evidence.content_hash`).

## Verification and audit

Every run persists: which requirement, which evidence, which provider and method, the raw provider response, the timing, and the resulting status. Combined with the `audit_records` entry for each decision, this answers — for any Stryde — *what was checked, against what, by whom or what, and with what result*. That is the requirement the eventual AI reviewer must satisfy, which is why it is built into the storage model from the start.

## Failure handling

| Failure | Behaviour |
| :--- | :--- |
| Provider timeout | Retry with exponential backoff via `background_jobs`; up to 3 attempts |
| Provider rate limit | Honour `Retry-After`, requeue; never mark the requirement failed |
| Provider outage | Requirement becomes `Inconclusive`, submission routes to `manual_review`, contributor is not penalised |
| Misconfigured integration | Operational alert; submission routes to `manual_review` |
| Evidence mismatch (hash changed) | Requirement fails with an explicit `evidence_changed` reason |

## Related documents

- [payments.md](./payments.md) — what happens after approval
- [events.md](./events.md) — how verification progress is published
- [data-model.md](./data-model.md) — `stryde_requirements`, `evidence`, `verification_runs`
