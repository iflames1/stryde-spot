"use client"

import { useEffect, useState } from "react"
import { useSearchParams } from "next/navigation"
import { ApiError, auth } from "@/lib/api"
import { Skeleton } from "@/components/ui/skeleton"
import { ButtonLink } from "@/components/ui/button-link"

const MISSING = "That link is missing its confirmation code."

/**
 * The landing page for a confirmation link.
 *
 * The token is consumed once, so this must not run twice: a second attempt would
 * be told the link was already used, which reads like a failure to somebody who
 * did nothing wrong. The effect therefore runs once and the result is held.
 */
export function VerifyEmail() {
    const params = useSearchParams()
    const token = params.get("token")

    const [state, setState] = useState<
        | { kind: "working" }
        | { kind: "done" }
        | { kind: "failed"; message: string }
    >(token ? { kind: "working" } : { kind: "failed", message: MISSING })

    useEffect(() => {
        // A missing token is already the initial state, so the effect only has
        // work to do when there is one to consume.
        if (!token) return

        let cancelled = false

        auth.verifyEmail(token)
            .then(() => {
                if (!cancelled) setState({ kind: "done" })
            })
            .catch((error) => {
                if (cancelled) return
                setState({
                    kind: "failed",
                    message:
                        error instanceof ApiError
                            ? error.message
                            : "We could not confirm that link.",
                })
            })

        return () => {
            cancelled = true
        }
    }, [token])

    if (state.kind === "working") {
        return (
            <div className="space-y-3">
                <Skeleton className="h-16 w-full" />
                <Skeleton className="h-4 w-48" />
            </div>
        )
    }

    if (state.kind === "failed") {
        return (
            <div className="space-y-4">
                <div className="rounded-lg border border-destructive/30 bg-destructive/5 px-4 py-3 text-sm">
                    {state.message}
                </div>
                <p className="text-sm text-muted-foreground">
                    Confirmation links last 24 hours. Sign in and we can send
                    another.
                </p>
                <ButtonLink href="/auth/sign-in">Sign in</ButtonLink>
            </div>
        )
    }

    return (
        <div className="space-y-4">
            <div className="rounded-lg border border-border bg-muted/40 px-4 py-3 text-sm">
                <p className="font-medium">Address confirmed</p>
                <p className="mt-1 text-muted-foreground">
                    Your account is ready. You can publish work now.
                </p>
            </div>

            <ButtonLink href="/dashboard" className="w-full">
                Go to your dashboard
            </ButtonLink>
        </div>
    )
}
