-- Evidence may be committed more than once per task.
--
-- The contract always allowed a contributor to replace their evidence before
-- settlement, which is what makes "request changes" work: a new revision gets a
-- new commitment, and the payer names the commitment it is paying for. 0006
-- nonetheless held one row per (task, kind), which made the second anchoring a
-- database error rather than a new fact.
--
-- Every other kind really is a single event per task: a task is funded once,
-- assigned once, settled once, refunded once. Only evidence is repeatable, so
-- only evidence is excluded from the constraint.

DROP INDEX escrow_transactions_task_kind_key;

CREATE UNIQUE INDEX escrow_transactions_task_kind_key
    ON escrow_transactions (escrow_task_id, kind)
    WHERE kind <> 'evidence';

-- The evidence history is read in block order by the panel and by
-- reconciliation, and it is now the one kind that can grow.
CREATE INDEX escrow_transactions_task_evidence_idx
    ON escrow_transactions (escrow_task_id, block_number)
    WHERE kind = 'evidence';
