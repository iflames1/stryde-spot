-- Milestone Strydes are outside the supported kind catalogue and are removed.
DELETE FROM strydes WHERE kind = 'milestone';

ALTER TABLE strydes DROP CONSTRAINT IF EXISTS strydes_kind_valid;
ALTER TABLE strydes
    ADD CONSTRAINT strydes_kind_valid CHECK (
        kind IN ('task', 'bounty', 'grant', 'challenge', 'content',
                 'research', 'community', 'other')
    );

ALTER TABLE strydes
    ADD COLUMN application_mode text NOT NULL DEFAULT 'open';

ALTER TABLE strydes
    ADD CONSTRAINT strydes_application_mode_valid
    CHECK (application_mode IN ('open', 'approval_required', 'invited'));

CREATE TABLE participation_requests (
    id uuid PRIMARY KEY,
    stryde_id uuid NOT NULL REFERENCES strydes (id) ON DELETE CASCADE,
    contributor_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    message text,
    status text NOT NULL DEFAULT 'pending',
    decision_note text,
    decided_by uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    decided_at timestamptz,

    CONSTRAINT participation_requests_message_length
        CHECK (message IS NULL OR char_length(message) <= 1000),
    CONSTRAINT participation_requests_status_valid
        CHECK (status IN ('pending', 'approved', 'rejected'))
);

CREATE UNIQUE INDEX participation_requests_active_key
    ON participation_requests (stryde_id, contributor_user_id)
    WHERE status IN ('pending', 'approved');

ALTER TABLE users
    ADD COLUMN website_url text,
    ADD COLUMN github_url text,
    ADD COLUMN x_url text,
    ADD COLUMN other_links jsonb NOT NULL DEFAULT '[]'::jsonb,
    ADD COLUMN skills text[] NOT NULL DEFAULT '{}'::text[];
