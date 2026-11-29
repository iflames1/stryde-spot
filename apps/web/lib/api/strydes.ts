/** Stryde endpoints. */

import { api, buildQuery, type Query } from "./client"
import type {
    ActivityEntry,
    ApplicationView,
    ConditionCatalog,
    PreviewedCondition,
    ConnectionProvider,
    ConnectionsResponse,
    EvidenceKind,
    RequirementView,
    ReviewDecision,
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
    application_mode?: string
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
    visibility?: string
    application_mode?: string
    capacity?: number
    reward_asset?: string
    reward_amount?: string
    reward_chain_id?: number
    reward_token_address?: string
    reward_currency?: string
    deadline_at?: string
    /** How the conditions combine. Defaults to requiring all of them. */
    requirement_policy?: "all" | "any"
    requirements?: RequirementInput[]
}

export type UpdateStrydeInput = Partial<CreateStrydeInput> & {
    clear_deadline?: boolean
    requirements?: RequirementInput[]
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
     * Create a draft against a project.
     *
     * The address is the organization and the project together, because a
     * project's slug is unique only inside its organization.
     */
    create: (
        reference: { organization: string; project: string },
        input: CreateStrydeInput,
        token: string
    ) =>
        api.post<StrydeView>(
            `/api/v1/organizations/${encodeURIComponent(reference.organization)}/projects/${encodeURIComponent(reference.project)}/strydes`,
            input,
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

    apply: (id: string, message: string | undefined, token: string) =>
        api.post<{ id: string; status: string; created_at: string }>(
            `/api/v1/strydes/${id}/apply`,
            { message },
            { token }
        ),

    claim: (id: string, version: number, token: string, message?: string) =>
        api.post<StrydeView>(
            `/api/v1/strydes/${id}/claim`,
            { version, message },
            { token }
        ),

    start: (id: string, token: string) =>
        api.post<StrydeView>(`/api/v1/strydes/${id}/start`, {}, { token }),

    abandon: (id: string, token: string) =>
        api.post<StrydeView>(`/api/v1/strydes/${id}/abandon`, {}, { token }),

    /** Applications on a Stryde. Its owners only. */
    applications: (id: string, token: string) =>
        api.get<{ data: ApplicationView[]; page: unknown }>(
            `/api/v1/strydes/${id}/applications`,
            { token }
        ),
}

export const applications = {
    accept: (applicationId: string, token: string, note?: string) =>
        api.post<{ id: string; status: string }>(
            `/api/v1/applications/${applicationId}/accept`,
            { note },
            { token }
        ),

    reject: (applicationId: string, token: string, note?: string) =>
        api.post<{ id: string; status: string }>(
            `/api/v1/applications/${applicationId}/reject`,
            { note },
            { token }
        ),

    withdraw: (applicationId: string, token: string) =>
        api.post<void>(
            `/api/v1/applications/${applicationId}/withdraw`,
            {},
            { token }
        ),

    mine: (token: string) =>
        api.get<{ data: MyApplication[] }>("/api/v1/me/applications", {
            token,
        }),
}

/** One of the caller's own applications, with the work it refers to. */
export type MyApplication = {
    id: string
    stryde_id: string
    /** Null when the Stryde was removed. */
    stryde_path: string | null
    title: string | null
    organization_name: string | null
    reward_display: string | null
    status: string
    message: string | null
    created_at: string
}

export const myWork = (token: string) =>
    api.get<{ data: import("./types").HeldWork[] }>("/api/v1/me/work", {
        token,
    })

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

/**
 * Delivering work, and deciding it.
 *
 * Not under `strydes` because the review path is addressed by submission rather
 * than by Stryde: a decision is about one revision, and the Stryde's status is a
 * consequence of it rather than the thing being changed.
 */
export const submissions = {
    /**
     * Deliver work against a Stryde.
     *
     * The same call serves a first submission and a resubmission. Which one it is
     * follows from the Stryde's status, so nothing here asks the caller to know.
     */
    submit: (strydeId: string, input: SubmitWorkInput, token: string) =>
        api.post<SubmissionView>(
            `/api/v1/strydes/${strydeId}/submissions`,
            input,
            { token }
        ),

    /**
     * Every revision delivered against a Stryde, newest first.
     *
     * Refused for anyone who is neither the contributor nor a reviewer, so the
     * caller has to have decided to show this before asking.
     */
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

    /** Record a decision on one revision. */
    review: (submissionId: string, input: ReviewInput, token: string) =>
        api.post<SubmissionView>(
            `/api/v1/submissions/${submissionId}/review`,
            input,
            { token }
        ),
}

// ─── Connected accounts ───────────────────────────────────────────────────────

/**
 * Accounts connected for verification.
 *
 * Not under `auth`, and that separation is the point: `auth.identities` are ways
 * of signing in, these are permissions to read. A person may have one without the
 * other, and revoking one must not revoke the other.
 */
export const connections = {
    list: (token: string) =>
        api.get<ConnectionsResponse>("/api/v1/me/connections", { token }),

    /**
     * Begin connecting an account.
     *
     * Returns where to send the browser rather than redirecting, so the caller can
     * open a popup and keep the reader where they were.
     *
     * `scopes` requests permissions beyond the defaults, which is how a Stryde
     * that needs to read a private repository asks for exactly that and nothing
     * more.
     */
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
    /**
     * Every condition a creator can configure.
     *
     * Public, because a contributor deciding whether to take work on needs to
     * understand what will be asked of them and that should not need an account.
     * Fetched rather than hard-coded: the catalog is the same table creation
     * validates against, so the form can only offer what can be checked.
     */
    conditions: (options?: { signal?: AbortSignal }) =>
        api.get<ConditionCatalog>("/api/v1/verification/conditions", options),

    /**
     * What the conditions being configured will ask a contributor.
     *
     * The API's own wording, so the creator reads the sentence the contributor
     * will read rather than a paraphrase kept in step by hand. It validates at
     * the same time, so a condition that cannot be stored is reported while it is
     * being written.
     */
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

    /**
     * Run a submission's checks again.
     *
     * For a condition that was `inconclusive` because a provider was briefly
     * unavailable. A failed condition is not re-run into a pass: the work itself
     * has to change, which means a new revision.
     */
    reverify: (submissionId: string, token: string) =>
        api.post<SubmissionView>(
            `/api/v1/submissions/${submissionId}/verify`,
            {},
            { token }
        ),
}
