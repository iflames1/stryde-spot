-- Reserved slots may hold a pending transaction while the worker waits for the
-- chain to confirm it. Persisting the signed payload lets retries rebroadcast
-- the same transaction instead of signing a new payout.
ALTER TABLE escrow_slots
    ADD COLUMN signed_transaction text;

ALTER TABLE escrow_slots
    DROP CONSTRAINT escrow_slots_paid_complete;

ALTER TABLE escrow_slots
    ADD CONSTRAINT escrow_slots_paid_complete CHECK (
        (state = 'reserved' AND paid_at IS NULL)
        OR (state = 'paid' AND tx_hash IS NOT NULL AND paid_at IS NOT NULL)
    ),
    ADD CONSTRAINT escrow_slots_signed_transaction_valid CHECK (
        signed_transaction IS NULL
        OR (
            tx_hash IS NOT NULL
            AND signed_transaction ~ '^0x([0-9a-fA-F]{2})+$'
        )
    );
