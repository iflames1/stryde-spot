/**
 * The signed-in home.
 *
 * One request rather than five: the overview shows applications, assignments,
 * reviews, earnings and organization activity together, and five separate
 * requests would be five loading states that finish in a different order on
 * every reload.
 */

import { api } from "./client"
import type { Dashboard } from "./types"

export const dashboard = {
    get: (token: string, signal?: AbortSignal) =>
        api.get<Dashboard>("/api/v1/me/dashboard", { token, signal }),

    /** The same request, named for what it returns. */
    overview: (token: string, signal?: AbortSignal) =>
        api.get<Dashboard>("/api/v1/me/dashboard", { token, signal }),
}
