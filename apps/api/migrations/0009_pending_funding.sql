-- A rewarded Stryde is published before it is open.
--
-- Publishing fixes the terms, but contributors are only offered work whose
-- reward is already in escrow. `pending_funding` is that gap: the work exists,
-- the organization can still fund or cancel it, and nobody can take it on.
--
-- Existing rows are left where they are. A Stryde published before this rule is
-- grandfathered rather than moved backwards, because an open row may already
-- carry applications and moving it would withdraw work somebody has responded to.

ALTER TABLE strydes DROP CONSTRAINT strydes_status_valid;
ALTER TABLE strydes ADD CONSTRAINT strydes_status_valid CHECK (
    status IN (
        'draft', 'pending_funding', 'open', 'paused', 'assigned', 'in_progress',
        'submitted', 'validating', 'changes_requested', 'approved', 'rejected',
        'payment_pending', 'completed', 'cancelled', 'expired', 'disputed'
    )
);
