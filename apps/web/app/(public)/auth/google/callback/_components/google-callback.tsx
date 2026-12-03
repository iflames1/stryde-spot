"use client"

import { useEffect, useMemo, useRef, useState } from "react"
import { useRouter, useSearchParams } from "next/navigation"
import { auth } from "@/lib/api"
import { useAuthActions } from "@/stores/auth-store"
import { Mark } from "@/components/brand/wordmark"

/**
 * The end of a Google sign-in.
 *
 * The API set the refresh cookie on its way through and redirected here, so the
 * session is restored the same way a reload restores one: one call to
 * `/auth/refresh`, which exchanges the cookie for a fresh access token. The
 * access token therefore never appears in a URL, which is what keeps it out of
 * history and server logs — the same reason a reload cannot hand it over
 * either.
 *
 * Three ways to arrive, each with a message of its own: the flow failed and the
 * API named why, the refresh succeeded and the visitor is being sent on, or
 * neither — an old callback link or a direct visit — where the refresh finds no
 * cookie and the visitor lands back on sign-in.
 *
 * A failed sign-in is a page rather than a redirect back to `/auth/sign-in`:
 * an unexpected failure is something to say plainly, and a redirect would turn
 * it into a blink. The page offers the way back instead.
 */
export function GoogleCallback() {
    const router = useRouter()
    const params = useSearchParams()
    const { setSession } = useAuthActions()

    // Read once. The query string does not change while this is on screen.
    const [query] = useState(() => ({
        error: params.get("error") === "1",
        reason: params.get("reason") ?? undefined,
        returnTo: params.get("return_to"),
    }))

    const { error, reason, returnTo } = query

    // The API echoes back what the sign-in started with, so a value that would
    // leave this app — a protocol-relative `//host`, or a backslash trick — is
    // refused here, where navigation actually happens.
    const target = useMemo(() => {
        if (!returnTo || !returnTo.startsWith("/")) return "/dashboard"
        if (returnTo.startsWith("//") || returnTo.includes("\\"))
            return "/dashboard"
        return returnTo
    }, [returnTo])

    const handled = useRef(false)

    useEffect(() => {
        if (handled.current) return
        handled.current = true

        if (error) return

        // The cookie is the credential; the page just has to use it. If the
        // refresh fails the cookie was not set — a misconfiguration — and the
        // visitor lands back on sign-in with the flow's reason still visible.
        auth.refresh()
            .then((session) => {
                setSession(session.access_token, session.user)
                router.replace(target)
            })
            .catch(() => {
                router.replace("/auth/sign-in")
            })
    }, [error, target, setSession, router])

    if (error) {
        return (
            <div className="mx-auto flex max-w-md flex-col items-center gap-4 px-4 py-24 text-center">
                <Mark className="size-8 text-primary" />

                <p className="text-sm font-medium">
                    Google sign-in did not complete.
                </p>
                <p className="text-sm text-muted-foreground">
                    {reason ?? "Start again to sign in."}
                </p>
                <a
                    href="/auth/sign-in"
                    className="text-sm text-muted-foreground underline decoration-border underline-offset-4 transition-colors hover:text-foreground"
                >
                    Back to sign-in
                </a>
            </div>
        )
    }

    return (
        <div className="mx-auto flex max-w-md flex-col items-center gap-4 px-4 py-24 text-center">
            <Mark className="size-8 text-primary" />

            <p className="text-sm font-medium">Signing you in…</p>
            <p className="text-sm text-muted-foreground">One moment.</p>
        </div>
    )
}
