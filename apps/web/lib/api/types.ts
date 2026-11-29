/**
 * The API's response shapes.
 *
 * Hand-written to mirror the Rust types rather than generated, because the
 * generated document is a build artifact and these are the shapes the UI is
 * written against. `lib/api/contract.test.ts` checks the closed value sets
 * against the API's own vocabulary, so a server-side addition surfaces as a
 * failing test rather than as an unknown string at runtime.
 */

export type StrydeStatus =
    | "draft"
    | "pending_funding"
    | "open"
    | "paused"
    | "assigned"
    | "in_progress"
    | "submitted"
    | "validating"
    | "changes_requested"
    | "approved"
    | "rejected"
    | "payment_pending"
    | "completed"
    | "cancelled"
    | "expired"
    | "disputed"

export type StrydeKind =
    | "task"
    | "bounty"
    | "grant"
    | "challenge"
    | "milestone"
    | "content"
    | "research"
    | "community"
    | "other"

export type RewardAsset = "none" | "native" | "erc20" | "fiat"
export type Visibility = "public" | "unlisted"
export type ApplicationMode = "open" | "approval_required" | "invited"
export type ApplicationStatus =
    "pending" | "accepted" | "rejected" | "withdrawn"
export type AssignmentStatus = "active" | "completed" | "abandoned"
export type OrgRole = "owner" | "admin" | "member"
export type PlatformRole = "user" | "admin"
export type VerificationProvider =
    "github" | "x" | "chain" | "url" | "api" | "file" | "human" | "ai"
export type RequirementMode = "automatic" | "manual" | "hybrid"

/** What a client may ask a Stryde to do. */
export type Trigger =
    | "publish"
    | "cancel"
    | "assign"
    | "claim"
    | "unassign"
    | "pause"
    | "resume"
    | "start"
    | "submit"
    | "begin_validation"
    | "request_changes"
    | "approve"
    | "reject"
    | "resubmit"
    | "relist"
    | "expire"
    | "raise_dispute"
    | "resolve_for_contributor"
    | "resolve_against"
    | "reopen"
    | "release_payment"
    | "confirm_funding"
    | "complete"
    | "fail_settlement"

export type RewardView = {
    asset: RewardAsset
    /** A decimal string, never a number: token amounts must survive JSON. */
    amount: string | null
    chain_id: number | null
    token_address: string | null
    currency: string | null
    display: string | null
}

export type ViewerState = {
    can_edit: boolean
    can_publish: boolean
    is_assignee: boolean
    has_applied: boolean
    /** Whether this viewer may decide the work delivered against this Stryde. */
    can_review: boolean
}

export type StrydeView = {
    id: string
    /** The short public address. `/strydes/{path}`. */
    path: string
    project_id: string
    project_slug: string
    project_name: string
    organization_id: string
    organization_slug: string
    organization_name: string
    title: string
    summary: string | null
    description: string | null
    kind: StrydeKind
    status: StrydeStatus
    visibility: Visibility
    application_mode: ApplicationMode
    capacity: number
    reward: RewardView
    deadline_at: string | null
    published_at: string | null
    completed_at: string | null
    version: number
    created_at: string
    slots_remaining: number
    viewer: ViewerState
    available_triggers: Trigger[]
}

export type StrydeSummary = {
    id: string
    /** The short public address. `/strydes/{path}`. */
    path: string
    project_slug: string
    project_name: string
    organization_slug: string
    organization_name: string
    title: string
    summary: string | null
    kind: StrydeKind
    status: StrydeStatus
    application_mode: ApplicationMode
    reward: RewardView
    deadline_at: string | null
    published_at: string | null
    slots_remaining: number
}

export type Page = {
    next_cursor: string | null
    has_more: boolean
    count: number
}

export type StrydePage = { data: StrydeSummary[]; page: Page }

export type RequirementView = {
    id: string
    provider: VerificationProvider
    method: string
    params: unknown
    is_required: boolean
    mode: RequirementMode
    /** What the contributor has to do, in one sentence. Written by the same
     * function the creator's preview uses, so the two cannot disagree. */
    summary: string
    /** Whether a provider settles this or a person does. */
    automatic: boolean
    /** The account a contributor has to connect, when one is needed. */
    connection_required: ConnectionProvider | null
    /** The permissions a check needs, in plain language. */
    required_access: string[]
}

export type ActivityEntry = {
    id: string
    kind: string
    actor_type: "user" | "agent" | "system"
    actor_id: string | null
    actor_handle: string | null
    summary: string
    detail: unknown
    created_at: string
}

export type PublicProfile = {
    id: string
    handle: string
    display_name: string
    avatar_url: string | null
    bio: string | null
    created_at: string
}

export type OwnProfile = {
    id: string
    handle: string
    display_name: string
    avatar_url: string | null
    bio: string | null
    email: string | null
    email_verified: boolean
    status: "active" | "suspended" | "deactivated"
    platform_role: PlatformRole
    created_at: string
}

export type SessionSummary = {
    id: string
    user_agent: string | null
    created_at: string
    last_used_at: string | null
    expires_at: string
    revoked: boolean
    revoke_reason: string | null
    current: boolean
}

export type IdentitySummary = {
    id: string
    provider: "password" | "google" | "wallet"
    label: string | null
    email_verified: boolean
    last_used_at: string | null
    created_at: string
}

export type WalletView = {
    id: string
    chain_id: number
    address: string
    short_address: string
    label: string | null
    is_primary: boolean
    verified: boolean
    created_at: string
}

export type OwnedOrganization = {
    id: string
    slug: string
    name: string
    description: string | null
    logo_url: string | null
    viewer_role: OrgRole | null
    created_at: string
}

export type OrganizationView = OwnedOrganization

export type MemberView = {
    user_id: string
    handle: string
    display_name: string
    avatar_url: string | null
    role: OrgRole
    joined_at: string
}

export type ProjectView = {
    id: string
    organization_id: string
    organization_slug: string
    organization_name: string
    slug: string
    name: string
    summary: string | null
    description: string | null
    visibility: Visibility
    status: "draft" | "active" | "archived"
    created_at: string
}

export type ApplicationView = {
    id: string
    stryde_id: string
    applicant_user_id: string
    applicant_handle: string
    applicant_display_name: string
    applicant_avatar_url: string | null
    message: string | null
    status: ApplicationStatus
    decision_note: string | null
    created_at: string
    decided_at: string | null
}

export type HeldWork = {
    stryde_id: string
    /** The short public path. `/strydes/{path}` is the only address it has. */
    path: string
    title: string
    project_slug: string
    organization_name: string
    status: StrydeStatus
    assignment_status: AssignmentStatus
    reward_display: string | null
    created_at: string
}

export type SessionResponse = {
    access_token: string
    expires_at: string
    user: OwnProfile
}

export type RegisterResponse = {
    user: OwnProfile
    verification_email_sent: boolean
}

export type WalletChallengeResponse = {
    message: string
    nonce: string
    expires_at: string
    chain_id: number
}

/** The RFC 9457 problem document the API returns for every failure. */
export type ProblemDetails = {
    type: string
    title: string
    status: number
    code: string
    detail: string
    instance?: string
    request_id?: string
    errors?: { field: string; message: string }[]
}

// ─── Delivery and review ──────────────────────────────────────────────────────

export type SubmissionStatus =
    "submitted" | "changes_requested" | "approved" | "rejected" | "superseded"

export type ReviewDecision = "approved" | "rejected" | "changes_requested"

/**
 * What shape a piece of evidence is.
 *
 * Deliberately general: a GitHub pull request and an on-chain transaction are
 * shapes of artefact, not integrations, and adding a verifier that reads them
 * does not change this list.
 */
export type EvidenceKind =
    "text" | "url" | "file" | "onchain_tx" | "api_response" | "github_pr"

export type EvidenceView = {
    id: string
    requirement_id: string | null
    kind: EvidenceKind
    label: string | null
    uri: string | null
    payload: Record<string, unknown>
    created_at: string
}

export type ReviewView = {
    id: string
    decision: ReviewDecision
    comment: string | null
    reviewer_user_id: string | null
    reviewer_handle: string | null
    reviewer_display_name: string | null
    created_at: string
}

/** One revision of delivered work. */
export type SubmissionView = {
    id: string
    stryde_id: string
    revision: number
    submitted_by: string
    submitted_by_handle: string | null
    summary: string
    content: string | null
    status: SubmissionStatus
    created_at: string
    evidence: EvidenceView[]
    review: ReviewView | null
    verification: VerificationReport | null
    actions: { can_review: boolean }
}

export type SubmissionPage = {
    data: SubmissionView[]
    page: Page
}

// ─── Connected accounts ───────────────────────────────────────────────────────

export type ConnectionProvider = "github" | "x"

export type ConnectionStatus = "active" | "expired" | "revoked"

/**
 * A provider account connected for verification.
 *
 * Deliberately has no token field. There is no shape here that could carry one,
 * so the interface cannot leak what it never receives.
 */
export type ConnectionView = {
    id: string
    provider: ConnectionProvider
    handle: string | null
    display_name: string | null
    avatar_url: string | null
    scopes: string[]
    status: ConnectionStatus
    refreshable: boolean
    token_expires_at: string | null
    last_verified_at: string | null
    connected_at: string
    /** What checks using this will be able to read, in plain language. */
    access_summary: string
}

export type AvailableProvider = {
    provider: ConnectionProvider
    display_name: string
    access_summary: string
}

export type ConnectionsResponse = {
    data: ConnectionView[]
    available: AvailableProvider[]
}

// ─── Verification ─────────────────────────────────────────────────────────────

export type VerificationStatus =
    "passed" | "failed" | "inconclusive" | "pending"

export type SubmissionVerification =
    | "not_run"
    | "pending"
    | "requirements_met"
    | "requirements_unmet"
    | "manual_review"

export type VerificationFailure =
    "transient" | "permanent" | "misconfigured" | "missing_authorization"

/** One condition's result. */
export type ConditionResult = {
    requirement_id: string
    provider: VerificationProvider
    method: string
    status: VerificationStatus
    reason: string | null
    attempt: number
    retryable: boolean
    observed_at: string
    detail: Record<string, unknown>
}

/** The verification results for one revision. */
export type VerificationReport = {
    status: SubmissionVerification
    conditions: ConditionResult[]
    awaiting_review: number
    any_failed: boolean
}

/** How a condition's field is presented. */
export type FieldKind =
    "text" | "reference" | "choice" | "number" | "words" | "hours"

export type ConditionField = {
    name: string
    label: string
    kind: FieldKind
    required: boolean
    help: string
    choices: string[]
}

export type ConditionGroup = "github" | "x" | "custom"

/** One condition a creator can configure. */
export type ConditionOption = {
    group: ConditionGroup
    group_label: string
    group_help: string
    provider: VerificationProvider
    method: string
    label: string
    help: string
    fields: ConditionField[]
    automatic: boolean
    connection_required: ConnectionProvider | null
    /** What the contributor will be asked for. */
    example: string
}

export type ConditionCatalog = { data: ConditionOption[] }

/** One configured condition, in the words a contributor will read. */
export type PreviewedCondition = {
    summary: string
    valid: boolean
    problem: string | null
}

// ─── Escrow ───────────────────────────────────────────────────────────────────

export type EscrowState =
    | "awaiting_funding"
    | "funded"
    | "assigned"
    | "evidence_submitted"
    | "settled"
    | "refunded"

export type EscrowTransactionKind =
    "fund" | "assign" | "evidence" | "settle" | "refund"

/** What the escrow rail is, and whether it is available on this deployment. */
export type EscrowConfig = {
    enabled: boolean
    chain_id: number
    rpc_url: string
    explorer_url: string
    contract_address: string | null
    token_address: string
    token_symbol: string
    token_decimals: number
    refund_delay_seconds: number
    confirmations: number
}

export type EscrowActions = {
    can_fund: boolean
    can_confirm_funding: boolean
    can_confirm_assignment: boolean
    can_confirm_evidence: boolean
    /** Approve the submitted revision and release its reward in one action. */
    can_approve_and_pay: boolean
    can_settle: boolean
    can_refund: boolean
    can_reconcile: boolean
}

export type EscrowAssignee = {
    user_id: string
    handle: string
    display_name: string
    wallet_address: string | null
    wallet_short: string | null
}

export type EscrowPendingSubmission = {
    id: string
    revision: number
    status: SubmissionStatus
    /** The exact bytes32 the contributor must anchor on-chain. */
    evidence_hash: string
    created_at: string
}

export type EscrowTransaction = {
    kind: EscrowTransactionKind
    tx_hash: string
    block_number: number
    explorer_url: string
    created_at: string
}

export type EscrowExplorer = {
    contract_url: string | null
    token_url: string | null
    funder_url: string | null
    contributor_url: string | null
}

export type EscrowView = {
    stryde_id: string
    task_key: string
    chain_id: number
    contract_address: string
    token_address: string
    token_symbol: string
    token_decimals: number
    /** Smallest unit, as a decimal string. */
    amount: string
    amount_display: string
    state: EscrowState
    funder_address: string
    contributor_address: string | null
    evidence_hash: string | null
    submission_id: string | null
    funded_at: string | null
    assigned_at: string | null
    evidence_at: string | null
    last_synced_at: string | null
    transactions: EscrowTransaction[]
    actions: EscrowActions
    assignee: EscrowAssignee | null
    pending_submission: EscrowPendingSubmission | null
    /** The commitment a settlement must name. Null unless paying is possible. */
    settlement_evidence_hash: string | null
    /** The revision a settlement would pay for. */
    settlement_submission_id: string | null
    explorer: EscrowExplorer
}

export type EscrowViewer = {
    is_organization_admin: boolean
    is_contributor: boolean
    can_settle_reward: boolean
}

export type EscrowResponse = {
    config: EscrowConfig
    escrow: EscrowView | null
    eligible: boolean
    ineligible_reason: string | null
    viewer: EscrowViewer
}

// ─── Dashboard ────────────────────────────────────────────────────────────────

/** One application, as the overview shows it. */
export type DashboardApplication = {
    id: string
    stryde_path: string
    title: string
    organization_name: string
    status: ApplicationStatus
    created_at: string
}

/** A submission waiting on the caller's decision as an administrator. */
export type DashboardReview = {
    submission_id: string
    revision: number
    stryde_id: string
    stryde_path: string
    title: string
    organization_name: string
    contributor_name: string
    submitted_at: string
}

/** A settlement fact about the caller's own work. */
export type DashboardEarning = {
    stryde_id: string
    stryde_path: string
    title: string
    organization_name: string
    /** `settled` is paid; anything else still live is pending. */
    state: string
    amount: string
    amount_display: string
    at: string
}

export type DashboardActivity = {
    kind: string
    summary: string
    actor_handle: string | null
    stryde_id: string
    stryde_path: string
    title: string
    organization_slug: string
    organization_name: string
    created_at: string
}

/**
 * Everything the signed-in home shows.
 *
 * Derived server-side from the same facts the rest of the product writes, so
 * the counts and the rows beside them cannot disagree.
 */
export type Dashboard = {
    applications: {
        total: number
        awaiting_decision: number
        recent: DashboardApplication[]
    }
    assignments: {
        active: number
        /** Held work whose latest submission is waiting on a decision. */
        awaiting_review: number
        recent: HeldWork[]
    }
    reviews: {
        pending: number
        recent: DashboardReview[]
    }
    earnings: {
        /** Minor units, as a decimal string. Never parse the display form. */
        paid_amount: string
        paid_display: string
        pending_amount: string
        pending_display: string
        recent: DashboardEarning[]
    }
    activity: DashboardActivity[]
}
