"use client"

import { useQuery } from "@tanstack/react-query"
import {
    organizations,
    projects,
    type OrganizationView,
    type ProjectView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"

/**
 * The organizations the viewer belongs to.
 *
 * One hook, one query key, one shape. Two components were each fetching
 * `["organizations", "mine"]` with their own `queryFn`, and one returned the
 * response envelope while the other returned the array inside it. React Query
 * caches by key alone, so whichever mounted first won and the other received the
 * wrong shape — which is how clicking "New Stryde" from a project card crashed with
 * `organizations?.map is not a function` while opening the creation page
 * directly worked.
 *
 * Sharing the hook is the fix rather than aligning the two functions: a key that
 * two places can define is a key that will drift again.
 */
export function useMyOrganizations() {
    const token = useAuthToken()

    return useQuery({
        queryKey: ["organizations", "mine"],
        queryFn: async (): Promise<OrganizationView[]> => {
            const response = await organizations.mine(token ?? "")
            return response.data
        },
        enabled: token !== null,
    })
}

/**
 * The projects one organization runs.
 *
 * Keyed by the organization so switching between them does not serve one's
 * projects under another's heading. This is the query that makes an
 * organization's page show its own work rather than everybody's.
 */
export function useOrganizationProjects(organizationId: string | undefined) {
    return useQuery({
        queryKey: ["organization", organizationId, "projects"],
        queryFn: async (): Promise<ProjectView[]> => {
            const response = await projects.list({
                organization: organizationId,
                limit: 50,
            })
            return response.data
        },
        enabled: organizationId !== undefined,
    })
}

/**
 * One organization, as the current session sees it.
 *
 * The session is part of the cache key, and that is the whole point. Without it
 * the first request wins for everybody: a page loaded signed out caches
 * `viewer_role: null`, and a signed-in viewer then reads that cached answer,
 * concludes they are not a member, and is never offered the controls they are
 * entitled to. Which is exactly how the New Stryde action went missing on a
 * project page while working on the organization page beside it, where the
 * organization had been fetched after signing in.
 *
 * Keyed by presence rather than by the token itself, because the token rotates
 * and a key that changed with it would refetch on every refresh.
 */
export function useOrganization(reference: string | undefined) {
    const token = useAuthToken()

    return useQuery({
        queryKey: ["organization", reference, token !== null],
        queryFn: () => organizations.get(reference!, { token }),
        enabled: reference !== undefined,
    })
}
