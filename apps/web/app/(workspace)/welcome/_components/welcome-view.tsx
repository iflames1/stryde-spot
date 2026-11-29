"use client"

import Link from "next/link"
import { useAuthUser } from "@/stores/auth-store"
import { markWelcomeSeen, useStoredIntent } from "@/lib/onboarding"
import { IntentPicker } from "@/components/onboarding/intent-picker"

/**
 * The welcome screen.
 *
 * The stored intent is read through `useSyncExternalStore` rather than during
 * render: it lives in localStorage, which the server cannot see, so reading it on
 * the first pass would render a selection the server did not.
 */
export function WelcomeView() {
    const user = useAuthUser()
    const intent = useStoredIntent()

    const firstName = user?.display_name.split(" ")[0]

    return (
        <div className="mx-auto max-w-2xl px-4 py-14">
            <div className="space-y-2">
                <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    Getting started
                </p>
                <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                    {firstName ? `Welcome, ${firstName}.` : "Welcome."}
                </h1>
                <p className="max-w-[58ch] text-sm text-pretty text-muted-foreground">
                    StrydeSpot is two things depending on which side you are on.
                    Tell us which, and we will start you in the right place —
                    you can switch at any time.
                </p>
            </div>

            <div className="mt-8">
                <IntentPicker initial={intent} />
            </div>

            <p className="mt-8 text-xs text-muted-foreground">
                Already know your way around?{" "}
                <Link
                    href="/me"
                    onClick={markWelcomeSeen}
                    className="text-foreground underline underline-offset-4"
                >
                    Go to your work
                </Link>
                .
            </p>
        </div>
    )
}
