-- v2: funded-at-creation, multi-slot, submission-first Strydes.
--
-- This is a deliberate product cut, not a data migration. The previous model
-- (claim, assign, one contributor per escrow) is gone, and its rows describe a
-- lifecycle that no longer exists. The old Strydes, submissions, assignments,
-- applications and escrow observations are removed rather than translated: a
-- half-migrated row would be worse than none.
--
-- Forward-only. Every new column is NOT NULL with a default, or added to an
-- empty table, so this is safe to run on a live database.

-- ─── Discard the previous model ─────────────────────────────────────────────
--
-- Deleting the Strydes cascades to requirements, submissions and evidence,
-- assignments, applications, activities and escrow tasks (which cascades to
-- escrow transactions and slots). No foreign key outside this graph points at a
-- Stryde.

DELETE FROM strydes;

-- The submissions table still carries a foreign key to assignments, so the
-- column goes before the table it points at.
ALTER TABLE submissions DROP COLUMN assignment_id;

DROP TABLE IF EXISTS assignments;
DROP TABLE IF EXISTS applications;

-- ─── Strydes ────────────────────────────────────────────────────────────────

ALTER TABLE strydes
    ADD COLUMN review_mode text NOT NULL DEFAULT 'manual';

ALTER TABLE strydes
    ADD CONSTRAINT strydes_review_mode_valid CHECK (review_mode IN ('manual', 'automatic'));

-- `application_mode` described claim-versus-apply. Neither exists any more.
ALTER TABLE strydes DROP CONSTRAINT strydes_application_mode_valid;
ALTER TABLE strydes DROP COLUMN application_mode;

ALTER TABLE strydes DROP CONSTRAINT strydes_status_valid;
ALTER TABLE strydes ADD CONSTRAINT strydes_status_valid CHECK (status IN (
    'draft', 'open', 'paused', 'completed', 'cancelled'
));

-- A reward is now mandatory and always settled in the escrowed stablecoin.
-- The asset enum keeps its historical values so the Rust type and the CHECK
-- stay one set; the completeness constraint below is what makes only `erc20`
-- storable.
ALTER TABLE strydes DROP CONSTRAINT strydes_reward_complete;
ALTER TABLE strydes ADD CONSTRAINT strydes_reward_complete CHECK (
    reward_amount IS NOT NULL AND reward_amount > 0
    AND reward_chain_id IS NOT NULL
    AND reward_token_address IS NOT NULL
    AND reward_currency IS NULL
);

ALTER TABLE strydes ALTER COLUMN reward_amount SET NOT NULL;

-- Capacity is the number of paid places. A cap keeps "capacity × reward" a
-- number a person can read and the escrow can safely fund in one transaction.
ALTER TABLE strydes DROP CONSTRAINT strydes_capacity_positive;
ALTER TABLE strydes ADD CONSTRAINT strydes_capacity_between CHECK (capacity BETWEEN 1 AND 32);

DROP INDEX strydes_deadline_idx;
CREATE INDEX strydes_deadline_idx
    ON strydes (deadline_at)
    WHERE status IN ('open', 'paused') AND deadline_at IS NOT NULL;

-- ─── Submissions ────────────────────────────────────────────────────────────
--
-- A submission belongs to a contributor directly, not to an assignment. The
-- capacity is a count of paid places, so a Stryde may receive several accepted
-- submissions, one per contributor.

ALTER TABLE submissions
    ADD COLUMN contributor_user_id uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    ADD COLUMN slot_index integer;

ALTER TABLE submissions DROP CONSTRAINT submissions_status_valid;
ALTER TABLE submissions ADD CONSTRAINT submissions_status_valid CHECK (
    status IN ('submitted', 'verified', 'approved', 'rejected', 'superseded')
);

CREATE UNIQUE INDEX submissions_contributor_revision
    ON submissions (stryde_id, contributor_user_id, revision);

-- One open attempt per contributor. Reviewed and rejected revisions do not
-- block a fresh one, which is what lets a rejection be answered with a new
-- revision.
CREATE UNIQUE INDEX submissions_one_open_per_contributor
    ON submissions (stryde_id, contributor_user_id)
    WHERE status IN ('submitted', 'verified');

ALTER TABLE submissions
    ADD CONSTRAINT submissions_slot_index_between CHECK (
        slot_index IS NULL OR slot_index >= 0
    );

CREATE INDEX submissions_stryde_status_idx ON submissions (stryde_id, status);

-- ─── Escrow tasks ───────────────────────────────────────────────────────────

ALTER TABLE escrow_tasks
    DROP CONSTRAINT escrow_tasks_contributor_complete,
    DROP CONSTRAINT escrow_tasks_evidence_complete,
    DROP CONSTRAINT escrow_tasks_timestamps_ordered;

ALTER TABLE escrow_tasks
    DROP COLUMN contributor_user_id,
    DROP COLUMN contributor_address,
    DROP COLUMN submission_id,
    DROP COLUMN evidence_hash,
    DROP COLUMN assigned_at,
    DROP COLUMN evidence_at;

ALTER TABLE escrow_tasks RENAME COLUMN amount TO amount_per_slot;

ALTER TABLE escrow_tasks
    ADD COLUMN slots integer NOT NULL DEFAULT 1,
    ADD COLUMN paid_slots integer NOT NULL DEFAULT 0,
    ADD COLUMN operator_may_pay boolean NOT NULL DEFAULT false;

ALTER TABLE escrow_tasks ALTER COLUMN slots DROP DEFAULT;

ALTER TABLE escrow_tasks DROP CONSTRAINT escrow_tasks_state_valid;
ALTER TABLE escrow_tasks ADD CONSTRAINT escrow_tasks_state_valid CHECK (state IN (
    'awaiting_funding', 'funded', 'settled', 'refunded'
));

ALTER TABLE escrow_tasks
    ADD CONSTRAINT escrow_tasks_slots_positive CHECK (slots BETWEEN 1 AND 32),
    ADD CONSTRAINT escrow_tasks_paid_slots_range CHECK (paid_slots BETWEEN 0 AND slots);

DROP INDEX IF EXISTS escrow_tasks_contributor_idx;

-- ─── Escrow slots ───────────────────────────────────────────────────────────
--
-- One row per paid place. The row is written before the transaction is signed
-- (state `reserved`) so two reviewers cannot allocate the same place, and
-- becomes `paid` only after the SlotPaid event is verified.

CREATE TABLE escrow_slots (
    id                  uuid PRIMARY KEY,
    escrow_task_id      uuid NOT NULL REFERENCES escrow_tasks (id) ON DELETE CASCADE,
    slot_index          integer NOT NULL,

    contributor_user_id uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    contributor_address text NOT NULL,

    submission_id       uuid NOT NULL REFERENCES submissions (id) ON DELETE RESTRICT,
    evidence_hash       text NOT NULL,

    state               text NOT NULL DEFAULT 'reserved',
    tx_hash             text,
    paid_at             timestamptz,

    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT escrow_slots_index_between CHECK (slot_index BETWEEN 0 AND 31),
    CONSTRAINT escrow_slots_address CHECK (contributor_address ~ '^0x[0-9a-f]{40}$'),
    CONSTRAINT escrow_slots_evidence_hash CHECK (evidence_hash ~ '^0x[0-9a-f]{64}$'),
    CONSTRAINT escrow_slots_state_valid CHECK (state IN ('reserved', 'paid')),
    CONSTRAINT escrow_slots_tx_hash CHECK (tx_hash IS NULL OR tx_hash ~ '^0x[0-9a-f]{64}$'),
    CONSTRAINT escrow_slots_paid_complete CHECK (
        (state = 'reserved' AND tx_hash IS NULL AND paid_at IS NULL)
        OR (state = 'paid' AND tx_hash IS NOT NULL AND paid_at IS NOT NULL)
    )
);

CREATE UNIQUE INDEX escrow_slots_task_slot_key
    ON escrow_slots (escrow_task_id, slot_index);
-- A contributor holds one place on a task. The service also refuses a second
-- open submission, but this is the database-level backstop.
CREATE UNIQUE INDEX escrow_slots_task_contributor_key
    ON escrow_slots (escrow_task_id, contributor_user_id);

CREATE INDEX escrow_slots_contributor_idx
    ON escrow_slots (contributor_user_id, created_at DESC);

CREATE TRIGGER escrow_slots_set_updated_at BEFORE UPDATE ON escrow_slots
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ─── Escrow transactions ────────────────────────────────────────────────────
--
-- A payout repeats once per place, so the one-kind-per-task rule no longer
-- applies to it.

ALTER TABLE escrow_transactions DROP CONSTRAINT escrow_transactions_kind_valid;
ALTER TABLE escrow_transactions ADD CONSTRAINT escrow_transactions_kind_valid CHECK (
    kind IN ('fund', 'payout', 'refund')
);

DROP INDEX escrow_transactions_task_kind_key;
CREATE UNIQUE INDEX escrow_transactions_task_kind_key
    ON escrow_transactions (escrow_task_id, kind)
    WHERE kind <> 'payout';
DROP INDEX IF EXISTS escrow_transactions_task_evidence_idx;

-- ─── Activity kinds ─────────────────────────────────────────────────────────

ALTER TABLE stryde_activities DROP CONSTRAINT stryde_activities_kind_valid;
ALTER TABLE stryde_activities ADD CONSTRAINT stryde_activities_kind_valid CHECK (
    kind IN (
        'created', 'updated', 'published', 'paused', 'resumed', 'cancelled',
        'submitted', 'rejected', 'approved', 'completed',
        'escrow_funded', 'escrow_paid', 'escrow_refunded'
    )
);
