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

    /// Whether the check needs an outbound call that may be slow or rate-limited.
    fn execution(&self) -> Execution { Execution::Async } // Async | Immediate

    /// Evaluate one requirement against one piece of evidence.
    async fn verify(
        &self,
        ctx: &VerificationContext,
        requirement: &Requirement,
        evidence: &Evidence,
    ) -> Result<VerificationOutcome, VerificationError>;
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
- **Failures are typed, not panics.** `VerificationError` distinguishes `Transient` (retry), `Permanent` (fail the requirement), and `Misconfigured` (raise an operational alert, do not blame the contributor).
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
| `github` | `pr_merged`, `pr_reviewed`, `issue_completed`, `commit_pushed`, `repo_created` | 2 | Requires a linked Integration or a public repo read |
| `x` | `post_created`, `account_interaction`, `engagement_threshold` | 2 | Requires OAuth-linked X account |
| `botchain` | `tx_confirmed`, `contract_interaction`, `token_balance`, `address_activity` | 2 | JSON-RPC against 677/968 via `reqwest` |
| `url` | `url_reachable`, `url_contains`, `url_pattern` | 2 | Cheap, useful for content and docs work |
| `api` | `endpoint_responds`, `json_path_equals` | 2 | Generic HTTP check with a JSONPath assertion |
| `file` | `file_uploaded`, `file_hash_matches`, `file_type` | 2 | Object storage |
| `human` | `manual_approval` | 1 (stub) | Always available; the fallback for everything |
| `ai` | `ai_assessment` | 3 | A provider like any other, with no special authority |

Phase 1 ships the trait, the registry, an `UnsupportedProvider` default, and a working `human` stub so that the engine is exercisable end-to-end without a single external dependency.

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

The policy layer decides how requirement results combine. Phase 1 defines the model; Phase 2 implements evaluation over real runs.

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
