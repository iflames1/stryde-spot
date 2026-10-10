/** Organization and project endpoints. */

import { api, buildQuery } from "./client"
import type {
    MemberView,
    OrgRole,
    OrganizationView,
    ProjectView,
    Visibility,
} from "./types"

export type CreateOrganizationInput = {
    name: string
    slug?: string
    description?: string
}

export type CreateProjectInput = {
    name: string
    slug?: string
    summary?: string
    description?: string
    visibility?: Visibility
}

export const organizations = {
    create: (input: CreateOrganizationInput, token: string) =>
        api.post<OrganizationView>("/api/v1/organizations", input, { token }),

    mine: (token: string) =>
        api.get<{ data: OrganizationView[] }>("/api/v1/me/organizations", {
            token,
        }),

    get: (reference: string, options?: { token?: string | null }) =>
        api.get<OrganizationView>(
            `/api/v1/organizations/${encodeURIComponent(reference)}`,
            options
        ),

    update: (
        reference: string,
        input: { name?: string; description?: string; logo_url?: string },
        token: string
    ) =>
        api.patch<OrganizationView>(
            `/api/v1/organizations/${encodeURIComponent(reference)}/update`,
            input,
            { token }
        ),

    members: (reference: string, token: string) =>
        api.get<MemberView[]>(
            `/api/v1/organizations/${encodeURIComponent(reference)}/members`,
            { token }
        ),

    addMember: (
        reference: string,
        handle: string,
        role: OrgRole,
        token: string
    ) =>
        api.post<MemberView>(
            `/api/v1/organizations/${encodeURIComponent(reference)}/members`,
            { handle, role },
            { token }
        ),

    changeRole: (
        reference: string,
        userId: string,
        role: OrgRole,
        token: string
    ) =>
        api.patch<void>(
            `/api/v1/organizations/${encodeURIComponent(reference)}/members/${userId}/role`,
            { role },
            { token }
        ),

    removeMember: (reference: string, userId: string, token: string) =>
        api.delete<void>(
            `/api/v1/organizations/${encodeURIComponent(reference)}/members/${userId}`,
            { token }
        ),
}

export const projects = {
    list: (query?: {
        organization?: string
        limit?: number
        cursor?: string
    }) =>
        api.get<{
            data: ProjectView[]
            page: { next_cursor: string | null; has_more: boolean }
        }>(`/api/v1/projects${buildQuery(query ?? {})}`),

    /**
     * One project, by slug or id.
     *
     * The slug is what callers should pass: it is unique across the network, so
     * it identifies exactly one project without needing its organization as
     * well, and it reads as itself in a URL.
     */
    get: (reference: string) =>
        api.get<ProjectView>(
            `/api/v1/projects/${encodeURIComponent(reference)}`
        ),

    create: (
        organizationReference: string,
        input: CreateProjectInput,
        token: string
    ) =>
        api.post<ProjectView>(
            `/api/v1/organizations/${encodeURIComponent(organizationReference)}/projects`,
            input,
            { token }
        ),

    update: (
        reference: string,
        input: {
            name?: string
            summary?: string
            description?: string
            visibility?: Visibility
        },
        token: string
    ) =>
        api.patch<ProjectView>(
            `/api/v1/projects/${encodeURIComponent(reference)}`,
            input,
            { token }
        ),

    archive: (reference: string, token: string) =>
        api.post<void>(
            `/api/v1/projects/${encodeURIComponent(reference)}/archive`,
            {},
            { token }
        ),

    strydes: (reference: string) =>
        api.get<{ data: import("./types").StrydeSummary[] }>(
            `/api/v1/projects/${encodeURIComponent(reference)}/strydes`
        ),
}
