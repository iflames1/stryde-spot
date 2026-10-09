-- Phase 3: the Evidence and Integration Engine.
--
-- Adds two things that are deliberately not the same thing:
--
--   * `provider_connections` — a contributor's *authorisation* for StrydeSpot to
--     read their activity on an external service. This is not authentication.
--     `auth_identities` records how somebody signs in; this records what they
--     have allowed us to look at, for how long, and with which permissions. The
--     two have different lifetimes and different failure modes, and collapsing
--     them would mean that revoking a GitHub read revoked a way of signing in.
--
--   * `verification_runs` — one attempt to answer "does this evidence satisfy
--     this requirement". Append-only, because "what was checked, against what,
--     by what, and with what result" has to be answerable after the fact. The
--     Phase 4 approver and any future AI reviewer read this table; neither needs
--     it to be reshaped to do so.
--
-- Credentials are stored encrypted. The ciphertext columns are opaque strings;
-- nothing in the database can decrypt them, and the API never returns them.

-- ─── Provider connections ─────────────────────────────────────────────────────

CREATE TABLE provider_connections (
    id                uuid PRIMARY KEY,
    user_id           uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    provider          text NOT NULL,

    -- The provider's own identifier for the account, so a reconnection finds the
    -- existing row instead of creating a second one.
    provider_subject  text NOT NULL,
    handle            text,
    display_name      text,
    avatar_url        text,

    -- What the user actually granted. Stored as granted rather than as asked
    -- for: a provider may return less than was requested, and the verification
    -- engine has to know what it can actually do.
    scopes            text[] NOT NULL DEFAULT '{}',

    -- Encrypted at rest with a key that lives in configuration, never here.
    access_token_ct   text,
    refresh_token_ct  text,
    token_expires_at  timestamptz,

    -- `active` is the only state in which a check may run. `revoked` means the
    -- provider rejected the credential or the user withdrew it, and `expired`
    -- means the refresh token is gone and the user has to reconnect.
    status            text NOT NULL DEFAULT 'active',
    last_error        text,
    last_verified_at  timestamptz,
    connected_at      timestamptz NOT NULL DEFAULT now(),
    revoked_at        timestamptz,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT provider_connections_provider_valid CHECK (provider IN (
        'github', 'x'
    )),
    CONSTRAINT provider_connections_status_valid CHECK (status IN (
        'active', 'expired', 'revoked'
    )),
    CONSTRAINT provider_connections_subject_length CHECK (
        char_length(provider_subject) BETWEEN 1 AND 200
    ),
    CONSTRAINT provider_connections_handle_length CHECK (
        handle IS NULL OR char_length(handle) <= 120
    ),
    -- An active connection with no access token would look authorised and then
    -- fail every check, with an error that blames the contributor. Refusing the
    -- state outright means it can only be reached by a bug, loudly.
    CONSTRAINT provider_connections_active_has_token CHECK (
        status <> 'active' OR access_token_ct IS NOT NULL
    ),
    CONSTRAINT provider_connections_revoked_has_timestamp CHECK (
        (status = 'revoked') = (revoked_at IS NOT NULL)
    )
);

-- One connection per provider per account. Connecting GitHub again refreshes the
-- existing authorisation; it does not create a second GitHub.
CREATE UNIQUE INDEX provider_connections_user_provider_key
    ON provider_connections (user_id, provider);

-- A provider account belongs to one StrydeSpot account. If somebody signs in with
-- a second StrydeSpot account and connects the same GitHub, the second
-- connection must be refused rather than giving two accounts the same evidence
-- trail.
CREATE UNIQUE INDEX provider_connections_provider_subject_key
    ON provider_connections (provider, provider_subject);

-- Which connections a verification sweep has to consider.
CREATE INDEX provider_connections_refresh_idx
    ON provider_connections (token_expires_at)
    WHERE status = 'active' AND refresh_token_ct IS NOT NULL;

CREATE TRIGGER provider_connections_set_updated_at BEFORE UPDATE ON provider_connections
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ─── Verification runs ────────────────────────────────────────────────────────
--
-- One row per (requirement, evidence) attempt. Append-only in practice: a retry
-- writes a new row rather than overwriting the previous outcome, so the history
-- of a flaky provider stays visible instead of being flattened into its last
-- answer.
--
-- `attempt` distinguishes retries of the same check from separate checks. The
-- unique index means a retry of an *identical* attempt is impossible, which is
-- what stops a queue redelivery from producing two rows for one call.

CREATE TABLE verification_runs (
    id                uuid PRIMARY KEY,
    stryde_id         uuid NOT NULL REFERENCES strydes (id) ON DELETE CASCADE,
    submission_id     uuid NOT NULL REFERENCES submissions (id) ON DELETE CASCADE,
    requirement_id    uuid NOT NULL REFERENCES stryde_requirements (id) ON DELETE CASCADE,
    -- Nullable because some checks read the provider directly and need no
    -- submitted artefact. The evidence requirement is per method, not per table.
    evidence_id       uuid REFERENCES submission_evidence (id) ON DELETE SET NULL,
    -- Which connection was used, when the check needed one. Kept so a result can
    -- be explained after the connection is revoked or replaced.
    connection_id     uuid REFERENCES provider_connections (id) ON DELETE SET NULL,

    provider          text NOT NULL,
    method            text NOT NULL,
    attempt           integer NOT NULL DEFAULT 1,

    status            text NOT NULL,
    -- Provider-shaped, stored verbatim. This is the audit record of what the
    -- provider actually said, and it is deliberately not summarised into prose.
    detail            jsonb NOT NULL DEFAULT '{}'::jsonb,
    -- The contributor-facing explanation, when the result needs one.
    reason            text,
    -- Classifies a non-terminal failure so a retry can decide what to do without
    -- re-reading the provider error. See `VerificationFailure`.
    failure_kind      text,

    evidence_hash     text,
    duration_ms       integer,
    observed_at       timestamptz NOT NULL DEFAULT now(),
    created_at        timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT verification_runs_status_valid CHECK (status IN (
        'passed', 'failed', 'inconclusive', 'pending'
    )),
    CONSTRAINT verification_runs_failure_kind_valid CHECK (failure_kind IS NULL OR failure_kind IN (
        'transient', 'permanent', 'misconfigured', 'missing_authorization'
    )),
    CONSTRAINT verification_runs_provider_valid CHECK (provider IN (
        'github', 'x', 'human'
    )),
    CONSTRAINT verification_runs_attempt_positive CHECK (attempt > 0),
    CONSTRAINT verification_runs_duration_non_negative CHECK (
        duration_ms IS NULL OR duration_ms >= 0
    ),
    -- A `failed` result is a statement about the contributor's work, so it has to
    -- carry a reason. `inconclusive` does not: it is a statement about us.
    CONSTRAINT verification_runs_failed_explains CHECK (
        status <> 'failed' OR (reason IS NOT NULL AND char_length(reason) > 0)
    )
);

CREATE UNIQUE INDEX verification_runs_attempt_key
    ON verification_runs (requirement_id, submission_id, attempt);

-- The reviewer's read: every condition for one submission, in order.
CREATE INDEX verification_runs_submission_idx
    ON verification_runs (submission_id, requirement_id, attempt DESC);

-- The retry sweep: pending or retryable rows, oldest first.
CREATE INDEX verification_runs_retry_idx
    ON verification_runs (status, failure_kind, created_at)
    WHERE status = 'pending' OR failure_kind = 'transient';

CREATE INDEX verification_runs_stryde_idx ON verification_runs (stryde_id, created_at DESC);

-- ─── Submission verification state ────────────────────────────────────────────
--
-- Denormalised onto the submission for one reason: the reviewer's queue and the
-- contributor's own view both need "is this ready to look at" without aggregating
-- the runs table on every read. It is written only by the engine, in the same
-- transaction that writes the run.

ALTER TABLE submissions ADD COLUMN verification_status text NOT NULL DEFAULT 'not_run';
ALTER TABLE submissions ADD COLUMN verified_at timestamptz;

ALTER TABLE submissions ADD CONSTRAINT submissions_verification_status_valid CHECK (
    verification_status IN (
        'not_run', 'pending', 'requirements_met', 'requirements_unmet', 'manual_review'
    )
);

-- A verification timestamp without a result would be a state nothing can explain.
ALTER TABLE submissions ADD CONSTRAINT submissions_verified_has_status CHECK (
    (verified_at IS NULL) OR (verification_status <> 'not_run')
);

CREATE INDEX submissions_verification_idx
    ON submissions (stryde_id, verification_status)
    WHERE verification_status IN ('requirements_met', 'manual_review');

-- ─── Requirement policy ───────────────────────────────────────────────────────
--
-- How the individual conditions combine. Stored on the Stryde rather than derived
-- from the requirements, because "all of these" and "any of these" are different
-- asks that happen to share a requirement list.
--
-- The default is `all`: a creator who configures three conditions almost always
-- means all three, and the alternative has to be chosen deliberately.

ALTER TABLE strydes ADD COLUMN requirement_policy text NOT NULL DEFAULT 'all';
ALTER TABLE strydes ADD COLUMN verification_summary text;

ALTER TABLE strydes ADD CONSTRAINT strydes_requirement_policy_valid CHECK (
    requirement_policy IN ('all', 'any')
);

ALTER TABLE strydes ADD CONSTRAINT strydes_verification_summary_length CHECK (
    verification_summary IS NULL OR char_length(verification_summary) <= 400
);

-- ─── Requirement mode is now meaningful ───────────────────────────────────────
--
-- Phase 2 stored `mode` and ignored it. Phase 3 acts on it: an `automatic`
-- requirement is checked by a provider and does not need a person, a `manual` one
-- needs a person, and `hybrid` needs the provider to pass before a person looks.
-- The set does not change, so this is documentation rather than a migration.

COMMENT ON COLUMN stryde_requirements.mode IS
    'automatic: a provider decides. manual: a person decides. hybrid: a provider '
    'must pass first, then a person decides.';
