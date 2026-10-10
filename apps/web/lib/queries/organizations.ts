"use client"

import { useQuery } from "@tanstack/react-query"
import { organizations, type OrganizationView } from "@/lib/api"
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
