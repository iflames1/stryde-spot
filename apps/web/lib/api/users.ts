/** Public profile endpoints. */

import { api } from "./client"
import type { PublicProfile } from "./types"

export const users = {
    profile: (handle: string) =>
        api.get<PublicProfile>(`/api/v1/users/${encodeURIComponent(handle)}`),
}
