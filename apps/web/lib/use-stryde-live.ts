"use client"

import { useEffect } from "react"
import { useQueryClient } from "@tanstack/react-query"
import { apiUrl } from "@/lib/config"

/**
 * Keep a Stryde's page current without a reload.
 *
 * One SSE connection per open page. The server sends a fingerprint only when
 * something a page renders has changed, and this hook turns that into cache
 * invalidations rather than a payload. Server-sent events rather than a socket
 * because the stream is one-way and reconnects by itself.
 *
 * The stream is public, so it is only available for published work. A draft
 * still refreshes through the query's own poll.
 */
export function useStrydeLive(strydeId: string | undefined) {
    const queryClient = useQueryClient()

    useEffect(() => {
        if (!strydeId || typeof window === "undefined") return

        const source = new EventSource(
            `${apiUrl()}/api/v1/strydes/${strydeId}/events`
        )

        const refresh = () => {
            void queryClient.invalidateQueries({ queryKey: ["stryde"] })
            void queryClient.invalidateQueries({
                queryKey: ["submissions", strydeId],
            })
            void queryClient.invalidateQueries({
                queryKey: ["participation-requests", strydeId],
            })
        }

        source.addEventListener("stryde", refresh)

        return () => source.close()
    }, [strydeId, queryClient])
}
