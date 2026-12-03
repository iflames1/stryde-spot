"use client"

import { useCallback, useEffect, useRef, useState } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, connections, type ConnectionProvider } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"

/**
 * Connect an external account.
 *
 * A popup rather than a full-page redirect, and that is a product decision as
 * much as a technical one: somebody connecting GitHub from a Stryde's
 * requirements should come back to the requirements, not to a dashboard. The
 * provider sends the popup to the API's callback, which redirects it to
 * `/connections/callback` in this app; that page tells us the outcome and closes
 * itself.
 *
 * The permission list is passed to `start` rather than assumed, so a Stryde that
 * needs to read a private repository asks for that and nothing wider. Asking for
 * everything up front is easier to write and worse to be asked for.
 */
export function ConnectAccountButton({
    provider,
    scopes = [],
    label,
    variant = "default",
    size = "default",
    className,
}: {
    provider: ConnectionProvider
    /** Permissions beyond the provider's defaults. */
    scopes?: string[]
    label?: string
    variant?: "default" | "outline" | "ghost" | "secondary"
    size?: "default" | "sm" | "lg"
    className?: string
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const [opening, setOpening] = useState(false)
    const popup = useRef<Window | null>(null)

    const name = provider === "github" ? "GitHub" : "X"

    // The callback page reports back through this message, because a popup
    // cannot call into the opener directly and polling a window that has already
    // navigated away from our origin is not possible.
    const onMessage = useCallback(
        (event: MessageEvent) => {
            // Only our own origin. A message from anywhere else is not something
            // to act on.
            if (event.origin !== window.location.origin) return

            const data = event.data as
                | {
                      type?: string
                      provider?: string
                      status?: string
                      reason?: string
                  }
                | undefined

            if (data?.type !== "strydespot:connection") return
            if (data.provider !== provider) return

            setOpening(false)
            popup.current?.close()

            if (data.status === "connected") {
                toast.success(`${name} connected.`)
                void queryClient.invalidateQueries({
                    queryKey: ["connections"],
                })
            } else if (data.status === "declined") {
                toast.message(`${name} was not connected.`, {
                    description: "Nothing was changed. You can try again.",
                })
            } else {
                toast.error(`${name} could not be connected.`, {
                    description: reasonFor(data.reason),
                })
            }
        },
        [provider, name, queryClient]
    )

    useEffect(() => {
        window.addEventListener("message", onMessage)
        return () => window.removeEventListener("message", onMessage)
    }, [onMessage])

    useEffect(() => {
        if (!opening) return

        const interval = window.setInterval(() => {
            if (!popup.current?.closed) return

            popup.current = null
            setOpening(false)
            void queryClient.invalidateQueries({ queryKey: ["connections"] })
        }, 300)

        return () => window.clearInterval(interval)
    }, [opening, queryClient])

    const start = useMutation({
        mutationFn: () => connections.start(provider, token ?? "", scopes),
        onSuccess: ({ authorize_url }) => {
            const opened = window.open(
                authorize_url,
                "strydespot-connect",
                "width=600,height=760,menubar=no,toolbar=no"
            )

            if (!opened) {
                // A blocked popup is common enough to handle properly: the user
                // gets told why nothing happened and a way to proceed, rather
                // than a button that silently does nothing.
                setOpening(false)
                toast.error("The connection window was blocked.", {
                    description: `Allow pop-ups for this site, or open ${name} in a new tab from settings.`,
                })
                return
            }

            popup.current = opened
        },
        onError: (error) => {
            setOpening(false)
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : `${name} could not be connected.`
            )
        },
    })

    return (
        <Button
            variant={variant}
            size={size}
            className={className}
            disabled={!token || opening || start.isPending}
            onClick={() => {
                setOpening(true)
                start.mutate()
            }}
        >
            {opening ? "Opening…" : (label ?? `Connect ${name}`)}
        </Button>
    )
}

/**
 * What went wrong, in words.
 *
 * The callback carries a code rather than a message, because the API must not
 * put provider wording in a URL. This is the one place it becomes a sentence, and
 * the fallback is deliberately vague rather than inventing a cause.
 */
function reasonFor(reason: string | undefined): string {
    switch (reason) {
        case "invalid_token":
            return "That attempt expired or belonged to a different session. Try again."
        case "conflict":
            return "That account is already connected to a different StrydeSpot account."
        case "method_unavailable":
            return "That provider is unavailable."
        case "rate_limited":
            return "The provider is rate limiting us. Try again in a few minutes."
        default:
            return "The provider did not complete the authorisation."
    }
}
