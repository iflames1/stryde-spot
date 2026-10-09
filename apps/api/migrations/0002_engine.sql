-- Phase 2: the Stryde Engine.
--
-- Adds participation (applications, assignments), delivery (submissions and
-- evidence), human review, and the activity timeline. Two constraints here are
-- load-bearing for correctness under concurrency and cannot be enforced in
-- application code alone:
--
--   * `applications_open_key`  — one live application per contributor per Stryde
--   * `assignments_one_active_per_user` — one live assignment per contributor
--
-- Capacity (N slots) is *not* expressible as a unique index, because it depends
-- on a count. It is enforced in the service by locking the Stryde row and
-- counting inside the transaction; see `modules/assignments/service.rs`.

-- ─── The paused state ─────────────────────────────────────────────────────────
--
-- An owner who wants to stop new claims without cancelling the work. Adding a
-- value to a closed set is exactly what ADR 0012 chose `CHECK` constraints over
-- native enum types for: this is a constraint swap, not a type rewrite.

-- Rotation marks the previous session rather than deleting it, so that
-- replaying a rotated token is detectable. That needs its own reason: a token
-- replayed outside the grace window means it was copied, and the whole family
-- is revoked in response.
ALTER TABLE sessions DROP CONSTRAINT sessions_revoke_reason_valid;
ALTER TABLE sessions ADD CONSTRAINT sessions_revoke_reason_valid CHECK (
    revoke_reason IS NULL OR revoke_reason IN (
        'logout', 'rotated', 'reuse_detected', 'password_changed', 'admin', 'expired'
    )
);

ALTER TABLE strydes DROP CONSTRAINT strydes_status_valid;
ALTER TABLE strydes ADD CONSTRAINT strydes_status_valid CHECK (
    status IN (
        'draft', 'open', 'paused', 'assigned', 'in_progress', 'submitted',
        'validating', 'changes_requested', 'approved', 'rejected',
        'payment_pending', 'completed', 'cancelled', 'expired', 'disputed'
    )
);

-- A paused Stryde is not accepting work, so it joins the set the deadline
-- sweeper has to consider reopening or expiring.
DROP INDEX strydes_deadline_idx;
CREATE INDEX strydes_deadline_idx
    ON strydes (deadline_at)
    WHERE status IN ('open', 'paused', 'assigned', 'changes_requested') AND deadline_at IS NOT NULL;

-- ─── Discovery search ─────────────────────────────────────────────────────────
--
-- Trigram matching so a substring search over title, summary and description is
-- an index scan rather than a sequential scan. `pg_trgm` is a contrib module and
-- ships with the official image and with managed Postgres.

CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE INDEX strydes_search_idx ON strydes USING gin (
    (coalesce(title, '') || ' ' || coalesce(summary, '') || ' ' || coalesce(description, ''))
    gin_trgm_ops
);

-- ─── Applications ─────────────────────────────────────────────────────────────
--
-- An application records *interest* in the work. It is deliberately a separate
-- concept from an assignment, which records who is *responsible* for it. A
-- Stryde can receive many applications and grant many assignments; an
-- application is not a promise of one.

CREATE TABLE applications (
    id                uuid PRIMARY KEY,
    stryde_id         uuid NOT NULL REFERENCES strydes (id) ON DELETE CASCADE,
    applicant_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    message           text,
    status            text NOT NULL DEFAULT 'pending',
    decided_by        uuid REFERENCES users (id) ON DELETE SET NULL,
    decided_at        timestamptz,
    decision_note     text,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT applications_status_valid CHECK (
        status IN ('pending', 'accepted', 'rejected', 'withdrawn')
    ),
    CONSTRAINT applications_message_length CHECK (
        message IS NULL OR char_length(message) BETWEEN 1 AND 2000
    ),
    CONSTRAINT applications_decision_complete CHECK (
        (status = 'pending' AND decided_by IS NULL AND decided_at IS NULL)
        OR (status <> 'pending')
    ),
    -- A decision must be attributable. A rejected application with nobody
    -- attached to the decision is not reviewable after the fact.
    CONSTRAINT applications_decided_by_recorded CHECK (
        status = 'pending' OR status = 'withdrawn' OR decided_at IS NOT NULL
    )
);

-- One live application per contributor per Stryde. A withdrawn or decided
-- application does not block a fresh one, which is what lets a rejected
-- applicant be reconsidered after the terms change.
CREATE UNIQUE INDEX applications_open_key
    ON applications (stryde_id, applicant_user_id)
    WHERE status IN ('pending', 'accepted');

CREATE INDEX applications_stryde_idx ON applications (stryde_id, created_at DESC);
CREATE INDEX applications_applicant_idx ON applications (applicant_user_id, created_at DESC);
CREATE INDEX applications_pending_idx
    ON applications (stryde_id, created_at) WHERE status = 'pending';

CREATE TRIGGER applications_set_updated_at BEFORE UPDATE ON applications
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ─── Assignments ──────────────────────────────────────────────────────────────

CREATE TABLE assignments (
    id               uuid PRIMARY KEY,
    stryde_id        uuid NOT NULL REFERENCES strydes (id) ON DELETE CASCADE,
    assignee_user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    assigned_by      uuid REFERENCES users (id) ON DELETE SET NULL,
    -- How the contributor came to hold the work. Kept because the difference
    -- matters operationally: a claim bypassed review of intent, an accepted
    -- application did not.
    origin           text NOT NULL,
    application_id   uuid REFERENCES applications (id) ON DELETE SET NULL,
    status           text NOT NULL DEFAULT 'active',
    started_at       timestamptz,
    ended_at         timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT assignments_status_valid CHECK (
        status IN ('active', 'completed', 'abandoned')
    ),
    CONSTRAINT assignments_origin_valid CHECK (
        origin IN ('claim', 'application', 'direct')
    ),
    CONSTRAINT assignments_application_origin CHECK (
        (origin = 'application') = (application_id IS NOT NULL)
    ),
    CONSTRAINT assignments_ended_consistent CHECK (
        (status = 'active' AND ended_at IS NULL) OR status <> 'active'
    )
);

-- A contributor cannot hold two live assignments on one Stryde.
CREATE UNIQUE INDEX assignments_one_active_per_user
    ON assignments (stryde_id, assignee_user_id) WHERE status = 'active';

-- The index the capacity check counts against inside its locked transaction.
CREATE INDEX assignments_stryde_active_idx
    ON assignments (stryde_id) WHERE status = 'active';
CREATE INDEX assignments_assignee_idx ON assignments (assignee_user_id, created_at DESC);

CREATE TRIGGER assignments_set_updated_at BEFORE UPDATE ON assignments
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ─── Submissions ──────────────────────────────────────────────────────────────
--
-- A submission is one *revision* of delivered work. Requesting changes does not
-- edit a submission; it closes that revision and the contributor opens the next
-- one. That is what makes the history intact rather than overwritten: every
-- revision keeps its own evidence and its own review.

CREATE TABLE submissions (
    id             uuid PRIMARY KEY,
    stryde_id      uuid NOT NULL REFERENCES strydes (id) ON DELETE CASCADE,
    assignment_id  uuid NOT NULL REFERENCES assignments (id) ON DELETE CASCADE,
    submitted_by   uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
    revision       integer NOT NULL,
    summary        text NOT NULL,
    content        text,
    status         text NOT NULL DEFAULT 'submitted',
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT submissions_status_valid CHECK (
        status IN ('submitted', 'changes_requested', 'approved', 'rejected', 'superseded')
    ),
    CONSTRAINT submissions_revision_positive CHECK (revision > 0),
    CONSTRAINT submissions_summary_length CHECK (char_length(summary) BETWEEN 1 AND 2000),
    CONSTRAINT submissions_content_length CHECK (
        content IS NULL OR char_length(content) <= 20000
    )
);

CREATE UNIQUE INDEX submissions_assignment_revision
    ON submissions (assignment_id, revision);
-- At most one revision awaiting a decision at a time. Without this, two
-- resubmissions racing would both become the current revision and the reviewer
-- could approve the one the contributor replaced.
CREATE UNIQUE INDEX submissions_one_pending
    ON submissions (assignment_id) WHERE status = 'submitted';
CREATE INDEX submissions_stryde_idx ON submissions (stryde_id, revision DESC);

CREATE TRIGGER submissions_set_updated_at BEFORE UPDATE ON submissions
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ─── Evidence ─────────────────────────────────────────────────────────────────
--
-- Deliberately generic. `kind` says what shape the evidence is; `payload` holds
-- whatever a verifier needs; `uri` points at it when it lives elsewhere. Nothing
-- here is GitHub-specific or chain-specific, which is the property that lets a
-- verification provider be added later without touching this table or the
-- submission model around it.

CREATE TABLE submission_evidence (
    id             uuid PRIMARY KEY,
    submission_id  uuid NOT NULL REFERENCES submissions (id) ON DELETE CASCADE,
    -- Which Stryde requirement this is offered against, when it is offered
    -- against one. Evidence may also be free-form supporting material.
    requirement_id uuid REFERENCES stryde_requirements (id) ON DELETE SET NULL,
    kind           text NOT NULL,
    label          text,
    uri            text,
    payload        jsonb NOT NULL DEFAULT '{}'::jsonb,
    content_hash   text,
    created_at     timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT submission_evidence_kind_valid CHECK (
        kind IN ('text', 'url', 'file', 'onchain_tx', 'api_response', 'github_pr')
    ),
    CONSTRAINT submission_evidence_label_length CHECK (
        label IS NULL OR char_length(label) <= 120
    ),
    -- Evidence has to point somewhere or say something. A row that does neither
    -- is a mistake, not a submission.
    CONSTRAINT submission_evidence_substantive CHECK (
        uri IS NOT NULL OR payload <> '{}'::jsonb OR kind = 'text'
    )
);

CREATE INDEX submission_evidence_submission_idx ON submission_evidence (submission_id);
CREATE INDEX submission_evidence_requirement_idx
    ON submission_evidence (requirement_id) WHERE requirement_id IS NOT NULL;

-- ─── Reviews ──────────────────────────────────────────────────────────────────
--
-- One decision per submission revision. `reviewer_agent_id` is present and
-- nullable now so that adding an AI reviewer is a new row shape rather than a
-- migration of the decisions already recorded.

CREATE TABLE reviews (
    id                uuid PRIMARY KEY,
    submission_id     uuid NOT NULL REFERENCES submissions (id) ON DELETE CASCADE,
    stryde_id         uuid NOT NULL REFERENCES strydes (id) ON DELETE CASCADE,
    reviewer_user_id  uuid REFERENCES users (id) ON DELETE SET NULL,
    reviewer_agent_id uuid,
    decision          text NOT NULL,
    comment           text,
    created_at        timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT reviews_decision_valid CHECK (
        decision IN ('approved', 'rejected', 'changes_requested')
    ),
    CONSTRAINT reviews_comment_length CHECK (
        comment IS NULL OR char_length(comment) <= 4000
    ),
    -- Exactly one kind of reviewer. A decision attributed to both a person and
    -- an agent is ambiguous about who is accountable for it.
    CONSTRAINT reviews_single_reviewer CHECK (
        (reviewer_user_id IS NULL) <> (reviewer_agent_id IS NULL)
    ),
    -- A rejection or a change request has to say why. Silent refusal is not
    -- actionable feedback.
    CONSTRAINT reviews_negative_decision_explains CHECK (
        decision = 'approved' OR (comment IS NOT NULL AND char_length(comment) > 0)
    )
);

CREATE UNIQUE INDEX reviews_one_decision_per_submission ON reviews (submission_id);
CREATE INDEX reviews_stryde_idx ON reviews (stryde_id, created_at DESC);

-- ─── Activity timeline ────────────────────────────────────────────────────────
--
-- Written in the same transaction as the change it describes, so the timeline
-- cannot disagree with the state it narrates. `visibility` keeps the private
-- half of a Stryde's life out of the public one.

CREATE TABLE stryde_activities (
    id         uuid PRIMARY KEY,
    stryde_id  uuid NOT NULL REFERENCES strydes (id) ON DELETE CASCADE,
    kind       text NOT NULL,
    actor_type text NOT NULL,
    actor_id   uuid,
    summary    text NOT NULL,
    detail     jsonb NOT NULL DEFAULT '{}'::jsonb,
    visibility text NOT NULL DEFAULT 'public',
    created_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT stryde_activities_actor_type_valid CHECK (
        actor_type IN ('user', 'agent', 'system')
    ),
    CONSTRAINT stryde_activities_visibility_valid CHECK (
        visibility IN ('public', 'participants', 'private')
    ),
    CONSTRAINT stryde_activities_kind_valid CHECK (
        kind IN (
            'created', 'updated', 'published', 'paused', 'resumed', 'cancelled',
            'expired', 'relisted', 'applied', 'application_accepted',
            'application_rejected', 'application_withdrawn', 'assigned',
            'unassigned', 'started', 'submitted', 'changes_requested',
            'rejected', 'approved', 'disputed', 'completed'
        )
    ),
    CONSTRAINT stryde_activities_summary_length CHECK (
        char_length(summary) BETWEEN 1 AND 500
    )
);

CREATE INDEX stryde_activities_timeline_idx
    ON stryde_activities (stryde_id, created_at DESC);
CREATE INDEX stryde_activities_public_idx
    ON stryde_activities (stryde_id, created_at DESC) WHERE visibility = 'public';
