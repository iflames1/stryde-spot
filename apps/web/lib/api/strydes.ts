/** Stryde endpoints. */

import { api, buildQuery, type Query } from "./client"
import type {
    ActivityEntry,
    ApplicationView,
    RequirementView,
    StrydePage,
    StrydeView,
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

    get: (
        id: string,
        options?: { token?: string | null; signal?: AbortSignal }
    ) => api.get<StrydeView>(`/api/v1/strydes/${id}`, options),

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

    create: (projectId: string, input: CreateStrydeInput, token: string) =>
        api.post<StrydeView>(`/api/v1/projects/${projectId}/strydes`, input, {
            token,
        }),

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
        api.get<{
            data: {
                id: string
                stryde_id: string
                status: string
                message: string | null
                created_at: string
            }[]
        }>("/api/v1/me/applications", { token }),
}

export const myWork = (token: string) =>
    api.get<{ data: import("./types").HeldWork[] }>("/api/v1/me/work", {
        token,
    })
