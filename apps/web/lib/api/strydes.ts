/** Stryde endpoints. */

import { api, buildQuery, type Query } from "./client"
import type {
    ApplicationMode,
    ActivityEntry,
    ConditionCatalog,
    PreviewedCondition,
    ConnectionProvider,
    ConnectionsResponse,
    EscrowResponse,
    EvidenceKind,
    PayoutInstruction,
    RequirementView,
    ReviewDecision,
    ReviewMode,
    StrydePage,
    StrydeView,
    SubmissionPage,
    SubmissionView,
    Trigger,
} from "./types"

export type StrydeSearch = {
    project_id?: string
    organization_id?: string
    kind?: string
    status?: string
    review_mode?: ReviewMode
    has_reward?: boolean
    reward_asset?: string
    deadline_after?: string
    q?: string
    include_unlisted?: boolean
    sort?: "newest" | "deadline"
    limit?: number
    cursor?: string
}

export type RequirementInput = {
    provider: string
    method: string
    params?: Record<string, unknown>
    is_required?: boolean
    mode?: string
}

export type CreateStrydeInput = {
    title: string
    summary?: string
    description?: string
    kind: string
    application_mode: ApplicationMode
    visibility?: string
    capacity: number
    /** The reward for one place, as a whole number in the smallest unit. */
    reward_amount: string
    reward_chain_id: number
    reward_token_address: string
    /** The wallet the organization funds from. Must be linked to the account. */
    funder_address: string
    requirement_policy?: "all" | "any"
    requirements?: RequirementInput[]
}

export type ParticipationRequest = {
    id: string
    contributor_handle: string
    contributor_name: string
    avatar_url: string | null
    message: string | null
    status: "pending" | "approved" | "rejected"
    created_at: string
}

export type UpdateStrydeInput = Partial<CreateStrydeInput> & {
    clear_deadline?: boolean
    requirements?: RequirementInput[]
}

/** A created Stryde and the escrow task that funds it. */
export type CreatedStryde = {
    stryde: StrydeView
    escrow: EscrowResponse
}

export type CancelResult = {
    stryde: StrydeView
    /** Sign `refundTask` and confirm it when true. */
    refund_required: boolean
}

export const strydes = {
    search: (query: StrydeSearch, options?: { signal?: AbortSignal }) =>
        api.get<StrydePage>(
            `/api/v1/strydes${buildQuery(query as Query)}`,
            options
        ),

    /** One Stryde, by its short path. */
    get: (
        reference: string,
        options?: { token?: string | null; signal?: AbortSignal }
    ) =>
        api.get<StrydeView>(
            `/api/v1/strydes/${encodeURIComponent(reference)}`,
            options
        ),

    requirements: (id: string) =>
        api.get<{ data: RequirementView[] }>(
            `/api/v1/strydes/${id}/requirements`
        ),

    timeline: (
        id: string,
        options?: { token?: string | null; limit?: number }
    ) =>
        api.get<{ data: ActivityEntry[] }>(
            `/api/v1/strydes/${id}/timeline${buildQuery({ limit: options?.limit })}`,
            options
        ),

    /**
     * Create a draft and prepare its escrow task.
     *
     * The response carries the task key and total the client signs for. The
     * Stryde is not opened until that funding is confirmed.
     */
    create: (
        reference: { organization: string; project: string },
        input: CreateStrydeInput,
        token: string
    ) =>
        api.post<CreatedStryde>(
            `/api/v1/organizations/${encodeURIComponent(reference.organization)}/projects/${encodeURIComponent(reference.project)}/strydes`,
            input,
            { token }
        ),

    requestParticipation: (id: string, token: string, message?: string) =>
        api.post<void>(
            `/api/v1/strydes/${encodeURIComponent(id)}/participation-requests`,
            { message },
            { token }
        ),
    participationStatus: (id: string, token?: string | null) =>
        api.get<string | null>(
            `/api/v1/strydes/${encodeURIComponent(id)}/participation`,
            { token }
        ),
    participationRequests: (id: string, token: string) =>
        api.get<ParticipationRequest[]>(
            `/api/v1/strydes/${encodeURIComponent(id)}/participation-requests`,
            { token }
        ),
    decideParticipation: (
        requestId: string,
        token: string,
        approved: boolean
    ) =>
        api.post<void>(
            `/api/v1/participation-requests/${encodeURIComponent(requestId)}`,
            { approved },
            { token }
        ),

    update: (id: string, input: UpdateStrydeInput, token: string) =>
        api.patch<StrydeView>(`/api/v1/strydes/${id}`, input, { token }),

    /** Move a Stryde. The version makes it a compare-and-swap. */
    transition: (
        id: string,
        trigger: Trigger,
        version: number,
        token: string,
        note?: string
    ) =>
        api.post<StrydeView>(
            `/api/v1/strydes/${id}/transitions`,
            { trigger, version, note },
            { token }
        ),

    /**
     * Cancel. A funded Stryde answers `refund_required`, and the caller then
     * signs a refund and confirms it through the escrow endpoint.
     */
    cancel: (id: string, version: number, token: string) =>
        api.post<CancelResult>(
            `/api/v1/strydes/${id}/cancel`,
            { version },
            { token }
        ),

    /** Discard an unfunded draft. */
    discard: (id: string, token: string) =>
        api.delete<void>(`/api/v1/strydes/${id}`, { token }),
}

// ─── Delivery and review ──────────────────────────────────────────────────────

export type EvidenceInput = {
    requirement_id?: string | null
    kind: EvidenceKind
    label?: string | null
    uri?: string | null
    payload?: Record<string, unknown>
}

export type SubmitWorkInput = {
    summary: string
    content?: string | null
    evidence?: EvidenceInput[]
}

export type ReviewInput = {
    decision: ReviewDecision
    comment?: string | null
}

export const submissions = {
    /** Deliver work. A linked payout wallet is required. */
    submit: (strydeId: string, input: SubmitWorkInput, token: string) =>
        api.post<SubmissionView>(
            `/api/v1/strydes/${strydeId}/submissions`,
            input,
            { token }
        ),

    /** Every submission the viewer may read. */
    list: (
        strydeId: string,
        options?: {
            token?: string | null
            limit?: number
            signal?: AbortSignal
        }
    ) =>
        api.get<SubmissionPage>(
            `/api/v1/strydes/${strydeId}/submissions${buildQuery({
                limit: options?.limit,
            })}`,
            options
        ),

    /**
     * Approve a submission. The response names the exact `paySlot` call to
     * sign; the place is paid when that transaction is confirmed.
     */
    approve: (submissionId: string, token: string) =>
        api.post<PayoutInstruction>(
            `/api/v1/submissions/${submissionId}/approve`,
            {},
            { token }
        ),

    /** Queue or retry the contributor's automatic payout. */
    requestPayout: (submissionId: string, token: string) =>
        api.post<SubmissionView>(
            `/api/v1/submissions/${submissionId}/payout`,
            {},
            { token }
        ),

    /** Decline a submission. The reason is required. */
    reject: (submissionId: string, comment: string, token: string) =>
        api.post<SubmissionView>(
            `/api/v1/submissions/${submissionId}/reject`,
            { decision: "rejected", comment },
            { token }
        ),
}

// ─── Connected accounts ───────────────────────────────────────────────────────

export const connections = {
    list: (token: string) =>
        api.get<ConnectionsResponse>("/api/v1/me/connections", { token }),

    start: (provider: ConnectionProvider, token: string, scopes?: string[]) =>
        api.post<{ authorize_url: string; state: string }>(
            `/api/v1/me/connections/${provider}/start${buildQuery({
                scopes: scopes?.join(","),
            })}`,
            {},
            { token }
        ),

    unlink: (provider: ConnectionProvider, token: string) =>
        api.delete<void>(`/api/v1/me/connections/${provider}`, { token }),
}

// ─── Verification ─────────────────────────────────────────────────────────────

export const verification = {
    conditions: (options?: { signal?: AbortSignal }) =>
        api.get<ConditionCatalog>("/api/v1/verification/conditions", options),

    preview: (
        conditions: {
            provider: string
            method: string
            params: Record<string, unknown>
        }[]
    ) =>
        api.post<{ data: PreviewedCondition[] }>(
            "/api/v1/verification/preview",
            {
                conditions,
            }
        ),

    checkGithubRepository: (repository: string, token: string) =>
        api.post<{ is_public: boolean }>(
            "/api/v1/verification/github-repository",
            { repository },
            { token }
        ),

    reverify: (submissionId: string, token: string) =>
        api.post<SubmissionView>(
            `/api/v1/submissions/${submissionId}/verify`,
            {},
            { token }
        ),
}
