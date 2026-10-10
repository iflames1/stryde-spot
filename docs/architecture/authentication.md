# Authentication Architecture

## Goals

1. Three ways to create an account and sign in: **email + password**, **Google**, **wallet signature**.
2. Methods are additive. Any account can gain or lose methods without changing its identity.
3. Identity is not a wallet. Wallet connection is never required to use the platform.
4. Credentials are verified server-side. The client proves possession; it never asserts ownership.
5. Compromise of one method is contained: sessions are revocable, and reuse of a rotated refresh token revokes the whole lineage.

## Identity resolution

All three flows converge on the same question: *which User does this proof belong to?*

```mermaid
flowchart TD
    START[Sign-in attempt] --> P{Method}
    P -->|password| EMAIL[Find auth_identity by email] --> VERIFY[Argon2id verify]
    P -->|google| OIDC[Validate state + id_token] --> SUB[Lookup by provider_subject]
    P -->|wallet| SIWE[Verify signature over stored nonce] --> ADDR[Lookup wallet by chain_id+address]
    SUB -->|not found| LINKQ{Signed-in user?}
    ADDR -->|not found| LINKQ
    LINKQ -->|yes| LINK[Link identity to current user]
    LINKQ -->|no| CREATE[Create User + AuthIdentity]
    VERIFY --> OK[Issue session]
    LINK --> OK
    CREATE --> OK
```

Explicit rules:

- **Never auto-merge accounts by email.** If a Google sign-in arrives with an email already used by a password account, and the user is not already signed in, the response asks them to sign in with the existing method and link Google from settings. Silent merges are an account-takeover vector.
- **Wallet collisions are conflicts, not merges.** If the address is already linked to another User, the API returns `409` with a typed error. Uniqueness is per chain *family*, so presenting the same address on a different EVM chain does not create a second claim. Resolution is a support/admin flow with an audit record.
- **The nonce is the anti-replay mechanism.** A wallet signature is only valid against a server-issued, single-use, short-lived nonce bound to that address.

## Email + password

**Registration** — `POST /api/v1/auth/register`

1. Validate email format, normalise to lowercase, validate password policy (minimum 12 characters, checked against a small common-password deny list; no forced character-class theatre).
2. Hash with **Argon2id** (memory 19 MiB, iterations 2, parallelism 1 — the OWASP baseline), via the `argon2` crate.
3. Create the User and the `password` AuthIdentity in one transaction; emit `user.created`.
4. Enqueue `email.send` with an `email_verification` token (24 h, single use).
5. Return `201` with the User. **Do not sign the user in yet** — verification first.

Registration is deliberately uniform: an existing email returns the same `201` shape and re-sends a verification email rather than revealing that the address is taken. The disclosure happens only where it must (a failed sign-in reports generically).

**Sign-in** — `POST /api/v1/auth/login`

1. Look up by normalised email. If absent, still run a dummy Argon2 verification so response time does not reveal account existence.
2. Verify the hash; on failure, increment a per-account and per-IP failure counter in Redis and return `401` with a generic message.
3. Issue a session (see below). Sign-in is **not** gated on verification: a person should be able to look around straight away. Verification gates *creating work* — an organization that owes money to contributors needs a reachable address behind it — which is enforced on the create paths with a `403` and `email_not_verified`.
4. On success, issue a session.

**Password reset** — request always returns `202`. If the account exists, enqueue a `password_reset` token (1 h). On completion: revoke every session in the lineage set with reason `password_changed`, and emit `user.password.changed`.

## Google OAuth

Authorization-code flow with PKCE, implemented server-side. The web app never sees the client secret and never receives the ID token.

1. `GET /api/v1/auth/google/start` → generate `state` and `code_verifier`, store in Redis bound to the browser's flow cookie (5 min TTL), redirect to Google.
2. `GET /api/v1/auth/google/callback` → validate `state` (single use), exchange the code with PKCE, validate the ID token: signature against Google's JWKS, `iss`, `aud`, `exp`, and `nonce`.
3. Resolve identity by `(provider='google', provider_subject=sub)`.
4. If new: create the User (`email` from the token, `email_verified_at` set because Google asserted it) plus the `google` AuthIdentity, and emit `user.created` + `email.verified`.
5. Issue a session and redirect to the web app with the access token.

`provider_subject` (`sub`) is the identity key, never the email. A user changing their Google email must not become a different account.

### Configuring a Google client

`GOOGLE_REDIRECT_URI` must be registered on the client **byte for byte** as an authorized redirect URI, or Google refuses the request before it ever reaches the API with `Error 400: redirect_uri_mismatch`. There is no way for the API to catch this, because the rejection happens on Google's consent screen and not in our callback. Locally the value is `http://localhost:8080/api/v1/auth/google/callback`; any deployment needs its own public equivalent added to the same client.

`http://localhost` is exempt from Google's HTTPS requirement for redirect URIs, but no other host is, so a staging or production origin must be HTTPS and must be listed explicitly.

## Wallet authentication

Sign-In With Ethereum (EIP-4361) message, signature verified in Rust.

**Challenge** — `POST /api/v1/auth/wallet/challenge`

```json
{ "address": "0x…", "chain_id": 968 }
```

Response:

```json
{
  "nonce": "…",
  "message": "strydespot.io wants you to sign in with your Ethereum account:\n0x…\n\nSign in to StrydeSpot.\n\nURI: https://strydespot.io\nVersion: 1\nChain ID: 968\nNonce: …\nIssued At: …\nExpiration Time: …",
  "expires_at": "…"
}
```

- The nonce is generated with a CSPRNG, stored in Redis as `siwe:nonce:{nonce} → {address, chain_id, purpose, expires_at}`, TTL 5 minutes, single use.
- `purpose` distinguishes `sign_in` from `link_wallet`.

**Verify** — `POST /api/v1/auth/wallet/verify` with `{ message, signature }`

1. Parse the message; recompute the EIP-4361 string from the typed fields rather than trusting the raw text.
2. Look up and **delete** the nonce (single use, regardless of outcome).
3. Assert the message's `address`, `chain_id`, `domain`, `uri`, and `expirationTime` match the challenge and the API's configured origin.
4. Recover the signer from the EIP-191 `personal_sign` hash, using `alloy`'s recover helper. Compare addresses case-insensitively.
5. If `purpose = link_wallet`, require an authenticated session and bind to that user; otherwise resolve-or-create the account.

Verification never touches a private key and never asks for one. Only a signature is transmitted.

**Supported chains.** BOT Chain mainnet (`677`) and testnet (`968`). Chain metadata (name, RPC URL, explorer URL, native currency) lives in one module in both the API and the web app, seeded from the values below, so adding a chain is a one-place change.

| Chain | ID | RPC | Explorer | Native |
| :--- | :--- | :--- | :--- | :--- |
| BOT Chain Mainnet | 677 | `https://rpc.botchain.ai` | `https://scan.botchain.ai` | BOT |
| BOT Chain Testnet | 968 | `https://rpc.bohr.life` | `https://scan.bohr.life` | tBOT |

## Session model

Two tokens with different lifetimes and different jobs.

| Token | Form | Lifetime | Storage | Job |
| :--- | :--- | :--- | :--- | :--- |
| Access | JWT (HS256), claims `sub`, `sid`, `exp`, `iat`, `jti` | 15 minutes | in memory (web) or `Authorization` header | Fast authorization without a database round-trip |
| Refresh | 256-bit opaque random | 30 days, sliding | `httpOnly` `Secure` `SameSite=Lax` cookie scoped to `/api/v1/auth`, *and* hashed in `sessions` | Long-lived session continuity |

Rules:

1. **The JWT is not authority.** It carries identity only. Every authorization decision loads current roles from the database — a suspended user's valid token must stop working immediately.
2. **Rotation on every refresh.** Each refresh issues a new refresh token and marks the old row rotated. Presenting an already-rotated token means theft: revoke the entire `family_id` and emit `session.reuse_detected`.
3. **Revocation is real.** `POST /api/v1/auth/logout` revokes the current session; `DELETE /api/v1/auth/sessions/{id}` revokes one; "sign out everywhere" revokes all of a user's sessions.
4. **Only the hash is stored.** The refresh token and every durable token are stored as SHA-256 hashes; a database leak does not yield usable credentials.
5. **`sid` is checked.** Middleware verifies the session row is unrevoked and unexpired, so a stolen JWT is useless once its session is revoked.

## Account linking

Linking is available only to an authenticated user and always requires proof of the new method.

| Action | Endpoint | Proof required |
| :--- | :--- | :--- |
| Link Google | `POST /api/v1/me/identities/google/start` | Google OIDC round-trip while signed in |
| Link wallet | wallet challenge with `purpose: link_wallet` | Signature over server nonce |
| Add email + password | `POST /api/v1/me/identities/password` | Existing session; new email verified by token |
| Add email to wallet account | `PATCH /api/v1/me` then verification token | Token emailed to the address |
| Remove identity | `DELETE /api/v1/me/identities/{id}` | Refused if it is the user's only method |

Removing the last authentication method is impossible — that would orphan the account. Removing a wallet that is the only identity is similarly refused.

## Wallet linking UX contract

The web app may request a wallet only for an action that genuinely needs one:

| Action | Wallet needed | Reason shown |
| :--- | :--- | :--- |
| Browse projects and Strydes | No | — |
| View profiles | No | — |
| Sign in with wallet | Yes | "Sign a message to prove you own this wallet. This is free and creates no transaction." |
| Link a wallet to an account | Yes | "Sign a message to prove you own this wallet." |
| Fund a Stryde | Yes | "Approve a transaction to fund this Stryde." |
| Receive a BOT Chain reward | Yes | "Add a wallet so rewards can be sent to you." |
| Withdraw funds | Yes | "Sign to authorize this withdrawal." |
| Onchain verification | Yes | "Approve a transaction to submit onchain evidence." |

Nothing authenticates, connects, or requests a chain switch without an explicit user action. `useWalletPrompt().require(reason)` is the only entry point.

## Security boundaries

| Boundary | Rule |
| :--- | :--- |
| Credentials vs wallet ownership | Separate tables, separate code paths, separate audit actions |
| Secrets at rest | Only hashes for passwords, sessions, and tokens; only encrypted ciphertext for integration credentials |
| Secrets in logs | Never. Token values, password bodies, and signatures are redacted by the tracing layer. |
| Enumerability | Sign-in and reset responses do not reveal account existence |
| Rate limits | Per IP and per identity on `register`, `login`, `challenge`, `verify`, and password reset |
| Email change | Requires the current password (or a fresh OAuth/wallet proof), plus verification of the new address |
| Session hijack | Rotating refresh tokens with lineage revocation on reuse |
| CSRF | Refresh/logout are cookie-based, so they require a double-submit CSRF token or same-site `Origin` assertion |

## Related documents

- [authorization.md](./authorization.md) — what an authenticated actor may do
- [api.md](./api.md) — endpoint contracts
- [data-model.md](./data-model.md) — `users`, `auth_identities`, `wallets`, `sessions`
