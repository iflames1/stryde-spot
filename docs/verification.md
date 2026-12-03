# Verification

Verification answers one question: **does this evidence satisfy this requirement?**
It is provider-agnostic by design — adding GitHub, X, on-chain state, a URL, an
API, a file, a human, or an AI adds a provider, never an `if` branch in Stryde
logic.

## Pipeline

```
submission delivered
  → for each requirement, evaluate the condition
      → automatic: the provider can decide
      → hybrid:    the provider checks, a person confirms
      → manual:    a person decides
  → record a verification run per condition (result, reason, attempt)
  → evaluate the policy (all / any)
  → the submission's report: requirements_met | requirements_unmet |
                              manual_review | pending | not_run
```

A submission does not wait for checks to be a submission. Delivery happens,
checks are queued, and the reviewer sees the report when it arrives. A slow
provider cannot make work un-deliverable.

## Four results, not two

| Result | Means |
| :--- | :--- |
| `passed` | The condition was satisfied. |
| `failed` | It was evaluated and not satisfied. The reason names what was missing. |
| `manual_review` | A person has to decide, either because the mode is manual or because the provider could not. |
| `pending` | Queued, or still running. |

`error` is deliberately not a result: a provider outage routes to a person rather
than failing the contributor's work.

## Provider interface

A provider declares what it can check and evaluates one condition:

```rust
trait VerificationProvider {
    fn provider(&self) -> VerificationProvider;
    fn supports(&self, method: &str) -> bool;
    async fn check(&self, condition: &Condition, ctx: &CheckContext)
        -> Result<ConditionOutcome, ProviderError>;
}
```

`ProviderError::CannotCheck` means "not my call"; it becomes `manual_review`.
`ProviderError::Transport` is retried and, if it persists, also routes to a
person.

A provider is registered unconditionally at boot when the build supports its
*condition*, even if the deployment cannot connect an account yet. Whether a
condition exists is a fact about the build; whether a contributor can connect is
a deployment decision. Registering conditionally would make the same Stryde valid
on one deployment and invalid on another.

## Providers

| Provider | Conditions | Notes |
| :--- | :--- | :--- |
| `github` | `pr_merged`, `pr_opened`, `issue_opened`, `pr_reviewed` | Reads the contributor's connected GitHub account; current checks support public repositories |
| `x` | `post_created`, `account_interaction`, `mentions_account` | Reads the contributor's connected X account |
| `human` | `manual_approval` | A person decides; a place to describe what to submit |
| `chain` | on-chain state | Reserved: the enum exists, the catalog offers no condition yet |

The catalog is served by `GET /api/v1/verification/conditions` and is what the
create form and the landing page both read. A condition cannot be configured
that the build cannot evaluate.

## Requirements as data

`stryde_requirements` stores `provider`, `method`, `params`, `mode`,
`is_required`, and `position`. There is no code path that interprets a Stryde's
prose to decide completion.

Policies combine them:

- `all` — every required condition must pass.
- `any` — one of the required conditions is enough.

`is_required = false` makes a condition informational: it is evaluated and shown,
but does not gate completion.

## Delivering evidence

A submission carries:

- a `summary` (required, short),
- `content` (Markdown, optional, long-form),
- `evidence[]`: `{ kind, uri?, label?, payload?, requirement_id? }`.

Evidence kinds: `url`, `text`, `github_pr`, `onchain_tx`, `file`,
`api_response`. The evidence hash used by escrow is derived from the submission
and its evidence, so it commits to both.

## Re-running a check

`POST /api/v1/submissions/{id}/verify` re-evaluates the conditions. Each attempt
is a new row: a second attempt never rewrites the first, because "we checked it
twice and the first answer was different" is information a reviewer needs.

## Reading a report

`GET /api/v1/strydes/{id}/submissions` returns, per submission, the conditions,
the result of each, and the reason. The UI shows the failing condition's reason
verbatim — a contributor who has to guess what failed cannot fix it.
