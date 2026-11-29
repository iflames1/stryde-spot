"use client"

import Link from "next/link"
import { useIsSignedIn } from "@/stores/auth-store"

/**
 * The "you can look around" line under the hero.
 *
 * Signed-in readers get nothing, because telling somebody who already has an
 * account that browsing needs no account is the kind of copy that makes a page
 * feel like it was written for someone else.
 */
export function GuestPrompt() {
    const signedIn = useIsSignedIn()

    if (signedIn) return null

    return (
        <p className="mt-6 text-sm text-muted-foreground">
            No account needed to browse.{" "}
            <Link
                href="/auth/sign-up"
                className="font-medium text-foreground underline decoration-border underline-offset-4 hover:decoration-foreground"
            >
                Create one
            </Link>{" "}
            when you are ready to apply or publish.
        </p>
    )
}
