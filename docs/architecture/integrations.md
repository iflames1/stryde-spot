# Integration Architecture

## Purpose

Integrations are how StrydeSpot talks to systems it does not own — GitHub, X, BOT Chain, and later object storage, email providers, and payment rails. The architecture exists so that adding a provider is additive, and so that credentials belonging to a User or Organization never become platform-wide authority.

## Two directions, two mechanisms

| Direction | Mechanism | Used for |
| :--- | :--- | :--- |
| **Outbound** | An `Integration` row holding encrypted credentials, used by a provider implementation | Reading a PR, posting to X, querying an RPC, sending email |
| **Inbound** | Webhook receiver with signature verification, mapped to a domain event | GitHub PR events, X activity, chain confirmations |

Outbound integrations are **never** required for the platform to function. Reading public GitHub data or querying a public RPC needs no credentials at all, and verification must degrade to `Inconclusive` rather than fail when credentials are missing.

## Integration model

```rust
pub struct Integration {
    pub id: IntegrationId,
    pub owner_type: OwnerType,      // Organization | User | Platform
    pub owner_id: Uuid,
    pub provider: Provider,         // github | x | botchain | …
    pub external_account: String,   // login, handle, or address
    pub scopes: Vec<String>,
    pub status: IntegrationStatus,  // active | expired | revoked | error
    pub credentials: Ciphertext,    // never plaintext, never returned by an API
    pub metadata: serde_json::Value,
    pub expires_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
}
```

### Ownership scoping

An integration belongs to an **Organization**, a **User**, or the **Platform**. This matters because it determines whose authority a provider call carries:

- **Organization integration** — used for that Organization's Projects and Strydes. A GitHub App installation on an org repo is the canonical example.
- **User integration** — used for that user's own contributions. A X account linked to prove a post is the canonical example.
- **Platform integration** — platform-owned infrastructure credentials: an email provider, an RPC endpoint, a block explorer API key. Never a user's identity.

A provider call must resolve *which* integration it is using, and that resolution is part of the verification attempt's audit record. "Which credentials proved this?" must always be answerable.

## Credential handling

| Rule | Implementation |
| :--- | :--- |
| Never plaintext at rest | Envelope-encrypted with a key from the environment (`INTEGRATION_ENCRYPTION_KEY`), AES-256-GCM with a per-record nonce |
| Never returned by an API | Responses expose provider, account, scopes, status, and expiry — never tokens |
| Never logged | The tracing layer redacts by field name (`token`, `secret`, `authorization`, `signature`, `password`) |
| Rotatable | Re-encryption is a migration job; the key id is stored alongside the ciphertext so old records stay readable during rotation |
| Revocable | Revoking sets `status = revoked` and zeroes the ciphertext; historical audit records keep the reference, not the secret |

OAuth tokens use the refresh-token pattern for providers that support it, with a `platform::jobs` job that refreshes ahead of expiry and marks `status = expired` when refresh fails, so verification degrades predictably instead of failing at the moment of use.

## Provider implementation shape

```rust
#[async_trait]
pub trait IntegrationProvider: Send + Sync {
    fn provider(&self) -> Provider;

    /// Begin an OAuth/connect flow, returning a URL and opaque state.
    async fn begin_connect(&self, owner: OwnerRef, scopes: &[String]) -> Result<ConnectStart, IntegrationError>;

    /// Complete a connect flow from the callback parameters.
    async fn complete_connect(&self, state: &str, params: &ConnectParams) -> Result<Integration, IntegrationError>;

    /// Verify an inbound webhook's authenticity.
    fn verify_webhook(&self, headers: &HeaderMap, body: &[u8]) -> Result<(), IntegrationError>;

    /// Translate a provider webhook into a domain event, if it maps to one.
    fn translate_webhook(&self, payload: &serde_json::Value) -> Result<Option<DomainEventDraft>, IntegrationError>;

    /// Cheap liveness/permission probe for status reporting.
    async fn health(&self, integration: &Integration) -> Result<IntegrationStatus, IntegrationError>;
}
```

Verification providers and integration providers are separate traits that compose: the `github` verification provider asks the integration layer for a client, then asks GitHub a question. This keeps the verification engine free of OAuth concerns and the integration layer free of policy.

## Inbound webhooks

```
POST /api/v1/webhooks/{provider}
```

1. Read the raw body (never a re-serialised JSON value — the signature covers bytes).
2. Verify the signature using the provider's secret (`verify_webhook`).
3. Reject replays: the delivery id is recorded with a short TTL.
4. Translate to a domain event draft, or ignore if the event is not modelled.
5. Enqueue processing as a `background_jobs` job. **Never** do slow work in the request.
6. Return `202` immediately. Providers retry on non-2xx, so a slow handler causes duplicate deliveries.

Webhook endpoints are unauthenticated by session but authenticated by signature, rate-limited by source IP, and never trusted for authorization decisions — a webhook can only produce evidence, and evidence is always judged by the policy layer.

## Provider status

| Provider | Direction | Phase | Notes |
| :--- | :--- | :--- | :--- |
| Email (verification/reset) | Outbound | 1 | `EmailSender` trait with a `LogSender` for development; a transactional provider behind the same trait in production |
| BOT Chain RPC | Outbound | 1 (read-only) | Public JSON-RPC, no credentials needed; used for chain metadata and later for verification |
| GitHub | Both | 2 | OAuth app + webhooks; public reads without credentials |
| X | Both | 2 | OAuth 2.0 PKCE; engagement thresholds are the hard part, not the auth |
| Object storage | Outbound | 2 | File evidence; presigned uploads, hash recorded server-side |
| Payment rail | Outbound | 2 | See [payments.md](./payments.md) |

## Phase 1 scope

Phase 1 ships:

- The `EmailSender` trait with a development `LogSender` and a configurable production implementation, used by registration, verification, and password reset.
- Chain metadata for BOT Chain mainnet (677) and testnet (968) as a single source shared by the API and the web app.
- The `Integration`/`IntegrationProvider` boundary documented and modelled in code as a trait with no implementations, so Phase 2 providers plug in rather than introduce a new concept.

Phase 1 does **not** ship OAuth integrations, webhook receivers, object storage, or encrypted credential storage. The `integrations` table is specified in [data-model.md](./data-model.md) and migrates in Phase 2 with the first provider.

## Related documents

- [verification.md](./verification.md) — the primary consumer of integrations
- [events.md](./events.md) — webhook translation produces domain events
- [authentication.md](./authentication.md) — why an integration is not an identity
