"use client"

import { useEffect, useState } from "react"
import { useSearchParams } from "next/navigation"
import { ApiError, auth } from "@/lib/api"
import { announceSessionEvent } from "@/lib/session-channel"
import { Skeleton } from "@/components/ui/skeleton"
import { ButtonLink } from "@/components/ui/button-link"

const MISSING = "That link is missing its confirmation code."

/**
 * The landing page for a confirmation link.
 *
 * The API treats re-opening a spent link as success, so this page has nothing to
 * guard against: whether the person clicks once, clicks twice, or arrives after
 * their mail client already followed the link, the answer is the same. It does
 * announce the confirmation, so the tab that asked them to check their mail can
 * stop saying so.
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
        if (!token) return

        let cancelled = false

        auth.verifyEmail(token)
            .then((profile) => {
                if (cancelled) return
                setState({ kind: "done" })
                announceSessionEvent({
                    kind: "email-verified",
                    email: profile.email ?? "",
                })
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
            <div className="space-y-5">
                <div>
                    <h1 className="text-lg font-semibold tracking-tight">
                        This link did not work
                    </h1>
                    <p className="mt-1.5 text-sm leading-relaxed text-muted-foreground">
                        {state.message}
                    </p>
                </div>

                <ButtonLink href="/auth/sign-in" className="w-full">
                    Sign in
                </ButtonLink>

                <p className="text-xs text-muted-foreground">
                    Signing in lets us send a fresh link to the same address.
                </p>
            </div>
        )
    }

    return (
        <div className="space-y-5">
            <div>
                <h1 className="text-lg font-semibold tracking-tight">
                    Email confirmed
                </h1>
                <p className="mt-1.5 text-sm leading-relaxed text-muted-foreground">
                    This address is yours, and it can now carry a Stryde.
                </p>
            </div>

            <ButtonLink href="/auth/sign-in" className="w-full">
                Sign in
            </ButtonLink>
        </div>
    )
}

