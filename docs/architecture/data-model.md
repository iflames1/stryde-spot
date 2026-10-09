# Data Model

Postgres 18. All identifiers are UUIDv7 (time-ordered, so primary keys are insertion-ordered and index-friendly). All timestamps are `timestamptz`. All tables carry `created_at` and `updated_at`.

Conventions:

- Money and token amounts are `numeric`, never `float`. Token amounts are integers expressed as `numeric(78, 0)` to survive any EVM `uint256`.
- Enumerations are Postgres `CHECK` constraints on `text` columns, not native enums. Adding a value is then a small migration instead of a type rewrite, and the value set lives in the domain code.
- Emails, handles, and wallet addresses are stored normalised (lowercased) with a `CHECK` enforcing it, so `UNIQUE` is genuinely case-insensitive without depending on `citext`.
- No table stores a secret in plaintext. Passwords are Argon2id hashes; tokens are SHA-256 hashes.

## Phase 1 tables

### `users`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | UUIDv7 |
| `handle` | text unique not null | lowercase, `^[a-z0-9][a-z0-9_-]{2,29}$` |
| `display_name` | text not null | |
| `avatar_url` | text null | |
| `bio` | text null | length-capped |
| `primary_email` | text null | lowercase, nullable — a wallet-only user has none |
| `email_verified_at` | timestamptz null | |
| `status` | text not null | `active` \| `suspended` \| `deactivated` |
| `platform_role` | text not null default `user` | `user` \| `admin` |
| `created_at`, `updated_at` | timestamptz not null | |

Indexes:

```sql
CREATE UNIQUE INDEX users_email_uniq ON users (primary_email) WHERE primary_email IS NOT NULL;
```

`handle` uniqueness is a plain `UNIQUE`, valid because the storage rule already forces lowercase.

Note that a User row exists with **no** auth identity in only one case: a bare profile created by an invitation flow. Phase 1 does not create such rows, but the schema permits it.

### `auth_identities`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `user_id` | uuid fk → users, `ON DELETE CASCADE` | |
| `provider` | text not null | `password` \| `google` \| `wallet` |
| `provider_subject` | text null | Google `sub`; lowercase address for wallet |
| `password_hash` | text null | Argon2id, `provider = 'password'` only |
| `wallet_id` | uuid null fk → wallets | `provider = 'wallet'` only |
| `email` | text null | sign-in email for password/google |
| `email_verified_at` | timestamptz null | Google-verified at creation |
| `metadata` | jsonb not null default `{}` | provider-specific, non-secret |
| `last_used_at` | timestamptz null | |
| `created_at`, `updated_at` | timestamptz not null | |

Constraints:

```sql
CHECK (provider IN ('password','google','wallet'))
CHECK (   (provider = 'password' AND password_hash IS NOT NULL AND provider_subject IS NULL AND wallet_id IS NULL AND email IS NOT NULL)
       OR (provider = 'google'   AND provider_subject IS NOT NULL AND password_hash IS NULL AND wallet_id IS NULL)
       OR (provider = 'wallet'   AND wallet_id IS NOT NULL AND password_hash IS NULL AND provider_subject IS NULL) )
UNIQUE (provider, provider_subject)   -- NULLs distinct, so password rows never collide
UNIQUE (user_id, provider, provider_subject)
```

A partial unique index on `(provider, email)` where `provider IN ('password','google')` prevents two accounts from owning the same sign-in email.

### `wallets`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `user_id` | uuid fk → users, `ON DELETE CASCADE` | |
| `chain_family` | text not null | `evm` |
| `chain_id` | bigint not null | 677 mainnet, 968 testnet |
| `address` | text not null | lowercase `^0x[0-9a-f]{40}$` |
| `label` | text null | user-supplied |
| `is_primary` | boolean not null default false | at most one per user |
| `verified_at` | timestamptz not null | set only after signature verification |
| `verification_method` | text not null | `siwe_signature` \| `oauth_link` |
| `last_seen_at` | timestamptz null | |
| `created_at`, `updated_at` | timestamptz not null | |

Constraints and indexes:

```sql
UNIQUE (chain_family, address)            -- an address belongs to exactly one account
CHECK (address = lower(address))
CREATE UNIQUE INDEX wallets_one_primary_per_user ON wallets (user_id) WHERE is_primary;
```

`UNIQUE (chain_family, address)` is the load-bearing constraint of the whole identity model: it makes "two accounts claim the same wallet" impossible rather than merely discouraged.

Uniqueness is per **chain family**, not per chain id, because an EVM address is derived from the same key on every EVM chain. Keying on `chain_id` would let two accounts claim one wallet by presenting it on 677 and 968 respectively — and whoever holds that key would then control both accounts' wallet claims. `chain_id` still records which network the wallet was verified on, but it is not part of identity.

### `sessions`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | referenced by the access JWT as `sid` |
| `user_id` | uuid fk → users, `ON DELETE CASCADE` | |
| `auth_identity_id` | uuid null fk → auth_identities, `ON DELETE SET NULL` | which method established it |
| `refresh_token_hash` | text not null unique | SHA-256 of the opaque token |
| `family_id` | uuid not null | rotation lineage |
| `rotated_from` | uuid null fk → sessions | reuse-detection chain |
| `user_agent` | text null | |
| `ip` | inet null | |
| `expires_at` | timestamptz not null | |
| `revoked_at` | timestamptz null | |
| `revoke_reason` | text null | `logout` \| `reuse_detected` \| `password_changed` \| `admin` |
| `last_used_at` | timestamptz null | |
| `created_at`, `updated_at` | timestamptz not null | |

Indexes: `(user_id) WHERE revoked_at IS NULL`, `(family_id)`, `(expires_at)` for the reaper job.

### `verification_tokens`

Durable, single-use tokens for email verification and password reset.

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `user_id` | uuid fk → users, `ON DELETE CASCADE` | |
| `purpose` | text not null | `email_verification` \| `password_reset` \| `email_change` |
| `token_hash` | text not null unique | SHA-256 |
| `target_email` | text null | for `email_change` |
| `expires_at` | timestamptz not null | short: 24h verify, 1h reset |
| `consumed_at` | timestamptz null | |
| `created_at`, `updated_at` | timestamptz not null | |

Indexes: `(user_id, purpose) WHERE consumed_at IS NULL`.

SIWE nonces are **not** here — they are short-lived and belong in Redis.

### `organizations`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `slug` | text unique not null | lowercase, `^[a-z0-9][a-z0-9-]{2,39}$` |
| `name` | text not null | |
| `description` | text null | |
| `logo_url` | text null | |
| `owner_user_id` | uuid not null fk → users | |
| `status` | text not null | `active` \| `archived` |
| `created_at`, `updated_at` | timestamptz not null | |

### `organization_members`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `organization_id` | uuid fk → organizations, `ON DELETE CASCADE` | pk part |
| `user_id` | uuid fk → users, `ON DELETE CASCADE` | pk part |
| `role` | text not null | `owner` \| `admin` \| `member` |
| `invited_by` | uuid null fk → users | |
| `created_at`, `updated_at` | timestamptz not null | |

Primary key `(organization_id, user_id)`. "An Organization always has at least one owner" is a service-layer invariant, enforced inside the same transaction that removes or demotes a member: the operation is refused if it would leave the Organization ownerless. A database constraint cannot express this without a trigger, and a trigger here would be harder to audit than the service check.

### `projects`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `organization_id` | uuid not null fk → organizations, `ON DELETE RESTRICT` | |
| `slug` | text not null | lowercase, unique per organization |
| `name` | text not null | |
| `summary` | text null | |
| `description` | text null | markdown |
| `visibility` | text not null default `public` | `public` \| `unlisted` |
| `status` | text not null default `active` | `draft` \| `active` \| `archived` |
| `created_by` | uuid not null fk → users | |
| `created_at`, `updated_at` | timestamptz not null | |

`UNIQUE (organization_id, slug)`. `ON DELETE RESTRICT` is deliberate: deleting an Organization that owns work is not a supported operation.

### `strydes`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `project_id` | uuid not null fk → projects, `ON DELETE RESTRICT` | |
| `created_by` | uuid not null fk → users | |
| `title` | text not null | |
| `summary` | text null | |
| `description` | text null | markdown |
| `kind` | text not null | see [stryde-definition.md](../product/stryde-definition.md) |
| `status` | text not null default `draft` | lifecycle enum |
| `visibility` | text not null default `public` | `public` \| `unlisted` |
| `application_mode` | text not null default `open` | `open` \| `approval_required` \| `invited` |
| `capacity` | integer not null default 1 | `CHECK (capacity > 0)` |
| `reward_asset` | text not null default `none` | `none` \| `native` \| `erc20` \| `fiat` |
| `reward_amount` | numeric(78,0) null | integer in smallest unit |
| `reward_chain_id` | bigint null | 677 / 968 |
| `reward_token_address` | text null | lowercase, `erc20` only |
| `reward_currency` | text null | ISO 4217, `fiat` only |
| `deadline_at` | timestamptz null | |
| `published_at` | timestamptz null | |
| `assigned_at` | timestamptz null | |
| `submitted_at` | timestamptz null | |
| `completed_at` | timestamptz null | |
| `cancelled_at` | timestamptz null | |
| `version` | integer not null default 1 | optimistic concurrency |
| `metadata` | jsonb not null default `{}` | external links, non-modelled extras |
| `created_at`, `updated_at` | timestamptz not null | |

Constraints:

```sql
CHECK (status IN ('draft','open','assigned','in_progress','submitted','validating',
                  'changes_requested','approved','rejected','payment_pending',
                  'completed','cancelled','expired','disputed'))
CHECK (kind IN ('task','bounty','grant','challenge','milestone','content','research','community','other'))
CHECK (reward_asset <> 'native' OR reward_chain_id IS NOT NULL)
CHECK (reward_asset <> 'erc20'  OR (reward_chain_id IS NOT NULL AND reward_token_address IS NOT NULL))
CHECK (reward_asset <> 'fiat'   OR reward_currency IS NOT NULL)
CHECK (char_length(title) BETWEEN 8 AND 160)
```

Indexes:

```sql
CREATE INDEX strydes_project_status  ON strydes (project_id, status);
CREATE INDEX strydes_browse_open     ON strydes (status, published_at DESC) WHERE visibility = 'public';
CREATE INDEX strydes_deadline        ON strydes (deadline_at) WHERE status IN ('open','assigned','changes_requested');
```

The reward rules are one constraint, written as a single expression so preconditions and consequences cannot disagree:

```sql
CHECK ((reward_asset = 'none' AND reward_amount IS NULL)
    OR (reward_asset <> 'none' AND reward_amount IS NOT NULL AND reward_amount > 0))
```

### `stryde_requirements`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `stryde_id` | uuid not null fk → strydes, `ON DELETE CASCADE` | |
| `provider` | text not null | `github` \| `x` \| `botchain` \| `url` \| `api` \| `file` \| `human` \| `ai` |
| `method` | text not null | provider-specific |
| `params` | jsonb not null default `{}` | never contains secrets |
| `is_required` | boolean not null default true | |
| `mode` | text not null default `automatic` | `automatic` \| `manual` \| `hybrid` |
| `position` | integer not null default 0 | display order |
| `created_at`, `updated_at` | timestamptz not null | |

`UNIQUE (stryde_id, provider, method, md5(params::text))` prevents accidental duplicates. Requirements are inserted with the Stryde in one transaction and are mutable only while the Stryde is `draft`.

### `domain_events` (outbox)

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | event id, used for consumer idempotency |
| `event_type` | text not null | e.g. `stryde.published` |
| `aggregate_type` | text not null | `stryde`, `user`, … |
| `aggregate_id` | uuid not null | |
| `actor_type` | text not null | `user` \| `agent` \| `system` |
| `actor_id` | uuid null | |
| `payload` | jsonb not null | |
| `occurred_at` | timestamptz not null | |
| `published_at` | timestamptz null | null until dispatched |
| `attempts` | integer not null default 0 | |
| `last_error` | text null | |

Index: `CREATE INDEX domain_events_unpublished ON domain_events (occurred_at) WHERE published_at IS NULL;`

### `background_jobs`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `kind` | text not null | `email.send`, `session.reap`, `stryde.expire`, … |
| `payload` | jsonb not null | |
| `status` | text not null default `queued` | `queued` \| `running` \| `succeeded` \| `failed` \| `dead` |
| `run_at` | timestamptz not null default now() | backoff target |
| `attempts` | integer not null default 0 | |
| `max_attempts` | integer not null default 5 | |
| `locked_by` | text null | worker instance id |
| `locked_at` | timestamptz null | lease expiry |
| `last_error` | text null | |
| `idempotency_key` | text null unique | prevents duplicate enqueue |
| `created_at`, `updated_at` | timestamptz not null | |

Index: `CREATE INDEX background_jobs_ready ON background_jobs (run_at) WHERE status = 'queued';`

### `audit_records`

| Column | Type | Notes |
| :--- | :--- | :--- |
| `id` | uuid pk | |
| `actor_type` | text not null | `user` \| `agent` \| `system` |
| `actor_id` | uuid null | |
| `action` | text not null | `stryde.status.changed`, `wallet.linked`, … |
| `resource_type` | text not null | |
| `resource_id` | uuid null | |
| `before` | jsonb null | |
| `after` | jsonb null | |
| `ip` | inet null | |
| `user_agent` | text null | |
| `request_id` | text null | correlates with logs |
| `created_at` | timestamptz not null | |

Append-only: no `UPDATE` or `DELETE` is performed by application code. Indexes on `(resource_type, resource_id, created_at DESC)` and `(actor_type, actor_id, created_at DESC)`.

## Phase 2 tables

These are documented so that Phase 1 decisions do not have to be revisited. They are **not** part of the Phase 1 migration.

| Table | Key columns | Notable constraint |
| :--- | :--- | :--- |
| `applications` | `stryde_id`, `applicant_user_id`, `message`, `status` | partial unique on `(stryde_id, applicant_user_id) WHERE status IN ('pending','accepted')` |
| `assignments` | `stryde_id`, `assignee_user_id`, `assigned_by`, `status` | partial unique on `(stryde_id, assignee_user_id) WHERE status = 'active'`; unique index enforcing `capacity` exercised in service layer |
| `submissions` | `assignment_id`, `stryde_id`, `revision`, `status`, `summary`, `content` | `UNIQUE (assignment_id, revision)` |
| `submission_evidence` | `submission_id`, `requirement_id`, `kind`, `uri`, `payload`, `content_hash` | `CHECK` requiring a link, a payload or `kind = 'text'` |
| `reviews` | `submission_id`, `reviewer_user_id`, `reviewer_agent_id`, `decision`, `comment` | `CHECK ((reviewer_user_id IS NULL) <> (reviewer_agent_id IS NULL))` |
| `payment_intents` | `submission_id`, `stryde_id`, `payer_organization_id`, `payee_user_id`, `amount`, `asset`, `chain_id`, `status`, `idempotency_key` | `UNIQUE (idempotency_key)` |
| `payment_attempts` | `intent_id`, `provider`, `attempt_no`, `status`, `provider_ref`, `error` | `UNIQUE (intent_id, attempt_no)` |
| `payment_transactions` | `attempt_id`, `kind`, `tx_hash`, `chain_id`, `from_address`, `to_address`, `amount`, `confirmations`, `status`, `confirmed_at` | `UNIQUE (chain_id, tx_hash)` |
| `provider_connections` | see Phase 3 below | — |
| `agents` | `owner_user_id`, `name`, `handle`, `scopes`, `status`, `revoked_at` | unique `handle` |
| `agent_tokens` | `agent_id`, `key_hash`, `prefix`, `expires_at`, `revoked_at` | `UNIQUE (key_hash)`; only the prefix is ever displayed |
| `reputation_events` | `subject_user_id`, `kind`, `delta`, `source_type`, `source_id` | append-only |
| `notifications` | `user_id`, `kind`, `payload`, `read_at` | index on `(user_id, created_at DESC)` |

## Phase 3 tables

### `provider_connections`

What a contributor has allowed StrydeSpot to read on an external service. Not an
authentication method, which is why it is a separate table from `auth_identities`
rather than another `provider` value in it.

| Column | Notes |
| :--- | :--- |
| `user_id`, `provider`, `provider_subject` | The provider's own identifier for the account, never the handle: a renamed account is the same account |
| `handle`, `display_name`, `avatar_url` | For the interface |
| `scopes` | What was *granted*, not what was asked for. A provider may return less than was requested |
| `access_token_ct`, `refresh_token_ct`, `token_expires_at` | Ciphertext. ChaCha20-Poly1305 under `CREDENTIAL_ENCRYPTION_KEY`; nothing in the database can read them |
| `status` | `active`, `expired`, `revoked`. Only `active` may be used |
| `last_error`, `last_verified_at` | What the interface reports, and what makes a broken connection visible rather than a mystery |

Constraints that are load-bearing:

- `UNIQUE (user_id, provider)` — connecting again refreshes the authorisation. A
  second row would give one account two GitHub credentials with different scopes
  and nothing to say which a check should use.
- `UNIQUE (provider, provider_subject)` — a provider account belongs to one
  StrydeSpot account. Two accounts sharing one GitHub would make "who did this
  work" ambiguous, which is the question verification exists to answer.
- `status <> 'active' OR access_token_ct IS NOT NULL` — an active connection with
  no token would look authorised and then fail every check with an error blaming
  the contributor.
- `(status = 'revoked') = (revoked_at IS NOT NULL)` — the timestamp and the state
  cannot disagree.

### `verification_runs`

One attempt to answer "does this evidence satisfy this requirement". Append-only in
practice: a retry writes a new row rather than overwriting the previous outcome, so
the history of a flaky provider stays visible instead of being flattened into its
last answer.

| Column | Notes |
| :--- | :--- |
| `stryde_id`, `submission_id`, `requirement_id` | What was checked |
| `evidence_id` | Nullable: some checks read the provider directly and need no submitted artefact |
| `connection_id` | Which credential was used, kept so a result stays explainable after the connection is replaced or deleted (`ON DELETE SET NULL`) |
| `provider`, `method`, `attempt` | `UNIQUE (requirement_id, submission_id, attempt)`, which is what stops a queue redelivery producing two rows for one call |
| `status` | `passed`, `failed`, `inconclusive`, `pending` |
| `detail` | The provider's reply, verbatim. Deliberately not summarised into prose |
| `reason` | The contributor-facing explanation. `CHECK` requires one for `failed` |
| `failure_kind` | `transient`, `permanent`, `misconfigured`, `missing_authorization` |
| `duration_ms`, `observed_at` | Timing, for the audit |

`submissions.verification_status` carries the combined verdict, written by the same
transaction that writes the runs. Denormalised on purpose: the reviewer's queue and
the contributor's own view both need "is this ready to look at" without aggregating
the runs table on every read.

### `strydes.requirement_policy`

`all` or `any`. Stored on the Stryde rather than derived from the requirements,
because "all of these" and "any of these" are different asks that happen to share a
requirement list.

## Migration policy

1. Migrations are forward-only and immutable once merged.
2. Every migration is `sqlx` numbered (`0001_init.sql`, `0002_…`).
3. Destructive changes ship in two steps: add-and-backfill, then remove.
4. Constraints are added in the same migration as the column they guard.
5. CI runs migrations against an empty database, then runs the integration suite against it.
