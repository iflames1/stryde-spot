-- 0011_single_submission.sql
--
-- One submission per contributor per Stryde, and no revision history.
--
-- A rejection is final: there is no "try again with revision 2". That removes
-- the whole reason `revision` existed, so the column and its indexes go with it.
-- This is development/testnet data; the cleanup below is deliberate rather than
-- a backfill, because keeping half a model is worse than starting clean.

-- A superseded row is a revision that was already replaced. No slot ever points
-- at one (a slot is only recorded on approval), so it is removed outright.
DELETE FROM submissions WHERE status = 'superseded';

-- Work still awaiting a decision on a finished Stryde can never be decided.
-- Completion now closes these rows with a reason; historical rows are dropped
-- rather than left looking actionable.
DELETE FROM submissions s
USING strydes st
WHERE s.stryde_id = st.id
  AND st.status IN ('completed', 'cancelled')
  AND s.status IN ('submitted', 'verified');

-- Keep the accepted row, or the latest attempt when nothing was accepted.
WITH ranked AS (
    SELECT id,
           row_number() OVER (
               PARTITION BY stryde_id, contributor_user_id
               ORDER BY (status = 'approved') DESC, created_at DESC, id DESC
           ) AS position
    FROM submissions
)
DELETE FROM submissions s
USING ranked r
WHERE s.id = r.id AND r.position > 1;

DROP INDEX IF EXISTS submissions_contributor_revision;
DROP INDEX IF EXISTS submissions_one_open_per_contributor;
DROP INDEX IF EXISTS submissions_stryde_idx;

ALTER TABLE submissions DROP CONSTRAINT IF EXISTS submissions_revision_positive;
ALTER TABLE submissions DROP COLUMN revision;

ALTER TABLE submissions DROP CONSTRAINT submissions_status_valid;
ALTER TABLE submissions ADD CONSTRAINT submissions_status_valid CHECK (
    status IN ('submitted', 'verified', 'approved', 'rejected')
);

-- The rule itself, enforced where it cannot be bypassed.
CREATE UNIQUE INDEX submissions_one_per_contributor
    ON submissions (stryde_id, contributor_user_id);

CREATE INDEX IF NOT EXISTS submissions_stryde_status_idx
    ON submissions (stryde_id, status);
