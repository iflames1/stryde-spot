"use client"

/**
 * Client-side providers.
 *
 * One place, mounted once, so every page gets the same query client and the same
 * wallet connection rather than each route building its own.
 */

import { useEffect, useState } from "react"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { WagmiProvider } from "wagmi"
import { ThemeProvider } from "@/components/theme-provider"
import { wagmiConfig } from "@/lib/wallet/config"
import { auth } from "@/lib/api"
import { ApiError } from "@/lib/api"
import { onSessionEvent } from "@/lib/session-channel"
import { useAuthActions } from "@/stores/auth-store"

/**
 * Restore the session on load.
 *
 * The access token lives in memory, so a page reload has nothing to start from.
 * The refresh cookie does, so one attempt is made on mount: if the cookie is
 * still good the user is signed in again without noticing, and if it is not, they
 * are simply anonymous.
 */
function SessionBootstrap() {
    const { setSession, clear, setInitialising } = useAuthActions()

    useEffect(() => {
        let cancelled = false

        async function restore() {
            try {
                const session = await auth.refresh()
                if (!cancelled) setSession(session.access_token, session.user)
            } catch {
                // A 401 here is the ordinary case for a visitor who has never
                // signed in, not a failure worth surfacing.
                if (!cancelled) clear()
            } finally {
                if (!cancelled) setInitialising(false)
            }
        }

        void restore()

        return () => {
            cancelled = true
        }
    }, [setSession, clear, setInitialising])

    // A session that ended in another tab has to end here too. Without this the
    // header keeps offering an account menu for a session the server has already
    // forgotten, and the first action taken from it fails.
    useEffect(
        () =>
            onSessionEvent((event) => {
                if (event.kind === "signed-out") clear()
            }),
        [clear]
    )

    return null
}

export function Providers({ children }: { children: React.ReactNode }) {
    const [queryClient] = useState(
        () =>
            new QueryClient({
                defaultOptions: {
                    queries: {
                        // The API is the source of truth and a stale list is
                        // worse than a brief refetch, but not so eager that
                        // every focus event hits the network.
                        staleTime: 30_000,
                        retry: (failureCount, error) => {
                            // A refusal is a decision, not a blip. Retrying a
                            // 403 or a 404 wastes time and changes nothing.
                            if (error instanceof ApiError && error.status < 500)
                                return false
                            return failureCount < 2
                        },
                        refetchOnWindowFocus: false,
                    },
                },
            })
    )

    return (
        <ThemeProvider>
            <WagmiProvider config={wagmiConfig}>
                <QueryClientProvider client={queryClient}>
                    <SessionBootstrap />
                    {children}
                </QueryClientProvider>
            </WagmiProvider>
        </ThemeProvider>
    )
}
