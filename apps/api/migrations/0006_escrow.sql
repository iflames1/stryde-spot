-- Phase 5: Stryde Escrow.
--
-- An escrow task mirrors one on-chain task in `StrydeEscrow`. The database is
-- authoritative for application data, permissions and the evidence record; the
-- chain is authoritative for escrow balances and settlement state. Every write
-- here is a *verified observation* of a confirmed transaction, never a trust
-- placed in a client's claim that a transaction succeeded.
--
-- `escrow_transactions` is append-only and keyed by `(chain_id, tx_hash)`, so a
-- transaction cannot be claimed by two tasks or recorded twice. The one-kind-per-
-- task unique index matches the contract's own one-way state machine.

CREATE TABLE escrow_tasks (
    id                  uuid PRIMARY KEY,
    stryde_id           uuid NOT NULL UNIQUE REFERENCES strydes (id) ON DELETE CASCADE,

    chain_id            bigint NOT NULL,
    contract_address    text NOT NULL,
    token_address       text NOT NULL,
    token_decimals      smallint NOT NULL DEFAULT 6,

    -- bytes32 task id, derived from the Stryde uuid. A deterministic id makes
    -- retries and reconciliation find the same on-chain task.
    task_key            text NOT NULL UNIQUE,
    amount              numeric(78, 0) NOT NULL,

    -- The organization's wallet, which is the only address the contract lets
    -- assign, settle or refund.
    funder_user_id      uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    funder_address      text NOT NULL,

    contributor_user_id uuid REFERENCES users (id) ON DELETE SET NULL,
    contributor_address text,

    -- The application-side evidence that the on-chain hash commits to.
    submission_id       uuid REFERENCES submissions (id) ON DELETE SET NULL,
    evidence_hash       text,

    state               text NOT NULL DEFAULT 'awaiting_funding',

    -- Contract timestamps, observed from `getTask`. Kept for display and for
    -- telling a funder when a refund is actually available.
    funded_at           timestamptz,
    assigned_at         timestamptz,
    evidence_at         timestamptz,

    -- Reconciliation starts here: the first block in which the task existed.
    funded_block        bigint,
    last_synced_block   bigint,
    last_synced_at      timestamptz,

    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT escrow_tasks_chain_positive CHECK (chain_id > 0),
    CONSTRAINT escrow_tasks_contract_address CHECK (contract_address ~ '^0x[0-9a-f]{40}$'),
    CONSTRAINT escrow_tasks_token_address CHECK (token_address ~ '^0x[0-9a-f]{40}$'),
    CONSTRAINT escrow_tasks_task_key CHECK (task_key ~ '^0x[0-9a-f]{64}$'),
    CONSTRAINT escrow_tasks_funder_address CHECK (funder_address ~ '^0x[0-9a-f]{40}$'),
    CONSTRAINT escrow_tasks_contributor_address CHECK (
        contributor_address IS NULL OR contributor_address ~ '^0x[0-9a-f]{40}$'
    ),
    CONSTRAINT escrow_tasks_evidence_hash CHECK (
        evidence_hash IS NULL OR evidence_hash ~ '^0x[0-9a-f]{64}$'
    ),
    CONSTRAINT escrow_tasks_amount_positive CHECK (amount > 0),
    CONSTRAINT escrow_tasks_decimals_range CHECK (token_decimals BETWEEN 0 AND 36),
    CONSTRAINT escrow_tasks_state_valid CHECK (state IN (
        'awaiting_funding', 'funded', 'assigned', 'evidence_submitted',
        'settled', 'refunded'
    )),
    -- An account is only recorded alongside an address. The reverse is allowed:
    -- reconciliation may observe an address assigned outside StrydeSpot before
    -- the account is known.
    CONSTRAINT escrow_tasks_contributor_complete CHECK (
        contributor_user_id IS NULL OR contributor_address IS NOT NULL
    ),
    -- Evidence is a hash, a submission and a timestamp of observation. The
    -- contract has the first; this table ties it to the other two.
    -- A task cannot claim evidence exists without a hash. `submission_id` is
    -- nullable because reconciliation may observe an evidence hash that was
    -- anchored outside StrydeSpot; settlement still requires the application to
    -- have matched it to a submission.
    CONSTRAINT escrow_tasks_evidence_complete CHECK (
        (state NOT IN ('evidence_submitted', 'settled')) OR evidence_hash IS NOT NULL
    ),
    CONSTRAINT escrow_tasks_timestamps_ordered CHECK (
        funded_at IS NULL OR assigned_at IS NULL OR assigned_at >= funded_at
    )
);

CREATE INDEX escrow_tasks_state_idx
    ON escrow_tasks (state) WHERE state NOT IN ('settled', 'refunded');
CREATE INDEX escrow_tasks_contributor_idx
    ON escrow_tasks (contributor_user_id) WHERE contributor_user_id IS NOT NULL;

CREATE TRIGGER escrow_tasks_set_updated_at BEFORE UPDATE ON escrow_tasks
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE escrow_transactions (
    id             uuid PRIMARY KEY,
    escrow_task_id uuid NOT NULL REFERENCES escrow_tasks (id) ON DELETE CASCADE,
    chain_id       bigint NOT NULL,
    tx_hash        text NOT NULL,
    kind           text NOT NULL,
    block_number   bigint NOT NULL,
    from_address   text,
    created_at     timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT escrow_transactions_tx_hash CHECK (tx_hash ~ '^0x[0-9a-f]{64}$'),
    CONSTRAINT escrow_transactions_kind_valid CHECK (kind IN (
        'fund', 'assign', 'evidence', 'settle', 'refund'
    )),
    CONSTRAINT escrow_transactions_block_positive CHECK (block_number >= 0),
    CONSTRAINT escrow_transactions_from_address CHECK (
        from_address IS NULL OR from_address ~ '^0x[0-9a-f]{40}$'
    )
);

-- One confirmed transaction per chain. A replayed tx hash is a bug or an
-- attempt to attribute somebody else's transaction to another task.
CREATE UNIQUE INDEX escrow_transactions_chain_tx_key
    ON escrow_transactions (chain_id, tx_hash);
-- The contract permits each transition exactly once per task, so the history
-- cannot hold two successful settlements for the same task.
CREATE UNIQUE INDEX escrow_transactions_task_kind_key
    ON escrow_transactions (escrow_task_id, kind);

CREATE INDEX escrow_transactions_task_idx
    ON escrow_transactions (escrow_task_id, created_at);

-- ─── Escrow activity on the Stryde timeline ──────────────────────────────────
--
-- The lifecycle kinds describe what happened *to the work*. These describe what
-- happened *to the money*, and keeping them distinct is what lets the interface
-- say "approved" and "paid" as the two different facts they are.

ALTER TABLE stryde_activities DROP CONSTRAINT stryde_activities_kind_valid;
ALTER TABLE stryde_activities ADD CONSTRAINT stryde_activities_kind_valid CHECK (
    kind IN (
        'created', 'updated', 'published', 'paused', 'resumed', 'cancelled',
        'expired', 'relisted', 'applied', 'application_accepted',
        'application_rejected', 'application_withdrawn', 'assigned',
        'unassigned', 'started', 'submitted', 'changes_requested',
        'rejected', 'approved', 'disputed', 'completed',
        'escrow_funded', 'escrow_assigned', 'escrow_evidence_submitted',
        'escrow_settled', 'escrow_refunded'
    )
);
