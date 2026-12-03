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
    "draft" | "open" | "paused" | "completed" | "cancelled"

export type StrydeKind =
    | "task"
    | "bounty"
    | "grant"
    | "challenge"
    | "content"
    | "research"
    | "community"
    | "other"

export type RewardAsset = "none" | "native" | "erc20" | "fiat"
export type Visibility = "public" | "unlisted"
/** How a delivered submission is decided. */
export type ReviewMode = "manual" | "automatic"
export type ApplicationMode = "open" | "approval_required" | "invited"
export type OrgRole = "owner" | "admin" | "member"
export type PlatformRole = "user" | "admin"
export type VerificationProvider =
    "github" | "x" | "chain" | "url" | "api" | "file" | "human" | "ai"
export type RequirementMode = "automatic" | "manual" | "hybrid"

/** What a client may ask a Stryde to do. */
export type Trigger = "publish" | "pause" | "resume" | "cancel" | "complete"

export type RewardView = {
    asset: RewardAsset
    /** A decimal string, never a number: token amounts must survive JSON. */
    amount: string | null
    chain_id: number | null
    token_address: string | null
    currency: string | null
    display: string | null
    /** Every place together, e.g. `$1,500`. */
    total_display: string | null
}

export type ViewerState = {
    can_edit: boolean
    can_publish: boolean
    can_pause: boolean
    can_review: boolean
    can_cancel: boolean
    is_contributor: boolean
    has_live_submission: boolean
    signed_in: boolean
    has_payout_wallet: boolean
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
    application_mode: ApplicationMode
    visibility: Visibility
    review_mode: ReviewMode
    capacity: number
    slots_filled: number
    slots_remaining: number
    reward: RewardView
    deadline_at: string | null
    published_at: string | null
    completed_at: string | null
    version: number
    created_at: string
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
    review_mode: ReviewMode
    capacity: number
    reward: RewardView
    deadline_at: string | null
    published_at: string | null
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
    params: Record<string, unknown>
    is_required: boolean
    mode: RequirementMode
    /** What the contributor has to do, in one sentence. Written by the same
     * function the creator's preview uses, so the two cannot disagree. */
    summary: string
    /** Whether a provider settles this or a person does. */
    automatic: boolean
    /** Whether the contributor has to supply a link for this check. */
    requires_evidence: boolean
    /** The account a contributor has to connect, when one is needed. */
    connection_required: ConnectionProvider | null
    /** The permissions a check needs, in plain language. */
    required_access: string[]
    /** The permission identifiers to request when connecting. */
    required_scopes: string[]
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
    website_url: string | null
    github_url: string | null
    x_url: string | null
    other_links: { label: string; url: string }[]
    skills: string[]
    completed_strydes: number
    organizations_worked_with: number
    approved_contributions: number
    contribution_history: {
        stryde_path: string
        title: string
        organization_name: string
        completed_at: string | null
    }[]
    created_at: string
}

export type OwnProfile = {
    id: string
    handle: string
    display_name: string
    avatar_url: string | null
    bio: string | null
    website_url: string | null
    github_url: string | null
    x_url: string | null
    other_links: { label: string; url: string }[]
    skills: string[]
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
    "submitted" | "verified" | "approved" | "rejected"

export type ReviewDecision = "approved" | "rejected"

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

export type ReviewerKind = "person" | "stryde_bot"

export type ReviewView = {
    id: string
    decision: ReviewDecision
    comment: string | null
    reviewer_user_id: string | null
    reviewer_handle: string | null
    reviewer_display_name: string | null
    /** Who decided: an organization member or the platform's Stryde Bot. */
    reviewer_kind: ReviewerKind
    created_at: string
}

export type PayoutStatus = "requested" | "processing" | "failed" | "paid"

/** One delivery of work. */
export type SubmissionView = {
    id: string
    stryde_id: string
    contributor_user_id: string
    contributor_handle: string | null
    summary: string
    content: string | null
    status: SubmissionStatus
    slot_index: number | null
    created_at: string
    evidence: EvidenceView[]
    review: ReviewView | null
    verification: VerificationReport | null
    payout_status: PayoutStatus | null
    actions: { can_review: boolean; can_request_payout: boolean }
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

/** The verification results for one submission. */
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

export type ConditionGroup = "manual" | "github" | "x"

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

export type EscrowState = "awaiting_funding" | "funded" | "settled" | "refunded"

export type EscrowTransactionKind = "fund" | "payout" | "refund"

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
    confirmations: number
    /** The wallet that settles automatic Strydes, when one is configured. */
    operator_address: string | null
}

export type EscrowActions = {
    can_refund: boolean
    can_reconcile: boolean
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
}

export type EscrowSlot = {
    slot_index: number
    contributor_address: string
    state: "reserved" | "paid"
    tx_hash: string | null
    paid_at: string | null
}

export type EscrowView = {
    stryde_id: string
    task_key: string
    chain_id: number
    contract_address: string
    token_address: string
    token_symbol: string
    token_decimals: number
    amount_per_slot: string
    amount_per_slot_display: string
    total_display: string
    slots: number
    paid_slots: number
    slots_filled: number
    operator_may_pay: boolean
    state: EscrowState
    funder_address: string
    funded_at: string | null
    last_synced_at: string | null
    slots_paid: EscrowSlot[]
    actions: EscrowActions
    transactions: EscrowTransaction[]
    explorer: EscrowExplorer
}

export type EscrowViewer = {
    is_organization_admin: boolean
    is_contributor: boolean
    has_payout_wallet: boolean
}

export type EscrowResponse = {
    config: EscrowConfig
    escrow: EscrowView | null
    eligible: boolean
    ineligible_reason: string | null
    viewer: EscrowViewer
}

/** The transaction that pays one place. */
export type PayoutInstruction = {
    stryde_id: string
    submission_id: string
    slot_index: number
    amount_display: string
    contract_address: string
    chain_id: number
    call: {
        function: string
        task_key: string
        slot_index: number
        contributor: string
        evidence_hash: string
    }
}

// ─── Dashboard ────────────────────────────────────────────────────────────────

export type DashboardSubmission = {
    id: string
    stryde_id: string
    stryde_path: string
    title: string
    organization_name: string
    status: SubmissionStatus
    reward_display: string | null
    slots_filled: number
    capacity: number
    created_at: string
}

/** A submission waiting on the caller's decision as an administrator. */
export type DashboardReview = {
    submission_id: string
    stryde_id: string
    stryde_path: string
    title: string
    organization_name: string
    contributor_name: string
    submitted_at: string
}

/** A payout fact about the caller's own work. */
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

/** Everything the signed-in home shows. */
export type Dashboard = {
    submissions: {
        total: number
        open: number
        approved: number
        recent: DashboardSubmission[]
    }
    reviews: {
        pending: number
        recent: DashboardReview[]
    }
    earnings: {
        paid_amount: string
        paid_display: string
        pending_amount: string
        pending_display: string
        recent: DashboardEarning[]
    }
    activity: DashboardActivity[]
}
