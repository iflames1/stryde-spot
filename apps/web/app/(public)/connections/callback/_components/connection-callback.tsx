"use client"

import { useEffect, useState } from "react"
import { useSearchParams } from "next/navigation"
import { Mark } from "@/components/brand/wordmark"

/**
 * Reports the outcome to the window that opened this one, then closes.
 *
 * Three things happen in order and each has a failure mode worth naming: the
 * opener may already be gone because the visitor navigated away, the message must
 * go to the right origin, and the window should not linger on a page with nothing
 * on it. Each is handled rather than assumed.
 */
export function ConnectionCallback() {
    const params = useSearchParams()

    // Read once. The query string does not change while this is on screen, and
    // re-reading it on every render would re-post the message.
    const [state] = useState(() => ({
        provider: params.get("provider") ?? "",
        status: params.get("status") ?? "failed",
        reason: params.get("reason") ?? undefined,
    }))

    const { provider, status, reason } = state
    const name = provider === "github" ? "GitHub" : "X"

    useEffect(() => {
        const post = state

        // Posting to a specific origin rather than `*` keeps the outcome out of
        // reach of anything else that might be listening.
        if (window.opener) {
            window.opener.postMessage(
                {
                    type: "strydespot:connection",
                    provider: post.provider,
                    status: post.status,
                    reason: post.reason,
                },
                window.location.origin
            )
        }

        // A short pause so the outcome is legible if the window does not close,
        // which is what happens when the popup opened as a tab instead.
        const timer = window.setTimeout(() => window.close(), 1200)
        return () => window.clearTimeout(timer)
    }, [state])

    return (
        <div className="mx-auto flex max-w-md flex-col items-center gap-4 px-4 py-24 text-center">
            <Mark className="size-8 text-primary" />

            <p className="text-sm font-medium">
                {status === "connected"
                    ? `${name} connected`
                    : status === "declined"
                      ? `${name} was not connected`
                      : `${name} could not be connected`}
            </p>

            <p className="text-sm text-muted-foreground">
                {status === "connected"
                    ? "You can close this window."
                    : (reason ?? "Return to StrydeSpot to try again.")}
            </p>

            <button
                type="button"
                onClick={() => window.close()}
                className="text-sm text-muted-foreground underline decoration-border underline-offset-4 transition-colors hover:text-foreground"
            >
                Close this window
            </button>
        </div>
    )
}
