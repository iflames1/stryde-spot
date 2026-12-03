-- Coordinate transaction nonces across worker instances sharing the operator
-- wallet. Counters only advance together with a persisted signed transaction.
CREATE TABLE escrow_operator_nonces (
    chain_id        bigint NOT NULL CHECK (chain_id > 0),
    operator_address text NOT NULL CHECK (operator_address ~ '^0x[0-9a-f]{40}$'),
    next_nonce      bigint NOT NULL CHECK (next_nonce >= 0),
    updated_at      timestamptz NOT NULL DEFAULT now(),

    PRIMARY KEY (chain_id, operator_address)
);
