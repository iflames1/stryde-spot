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
