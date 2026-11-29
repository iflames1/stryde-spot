"use client"

import Link from "next/link"
import { useAuthUser } from "@/stores/auth-store"
import { markWelcomeSeen, useStoredIntent } from "@/lib/onboarding"
import { PageContainer } from "@/components/layout/page-container"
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
        <PageContainer width="form" className="py-14">
            <div className="space-y-2">
                <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    Getting started
                </p>
                <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                    {firstName ? `Welcome, ${firstName}.` : "Welcome."}
                </h1>
                <p className="max-w-[58ch] text-sm text-pretty text-muted-foreground">
                    You can find Strydes or post them. Tell us which brings you
                    here, and we will start you in the right place — you can
                    switch at any time.
                </p>
            </div>

            <div className="mt-8">
                <IntentPicker initial={intent} />
            </div>

            <p className="mt-8 text-xs text-muted-foreground">
                Already know your way around?{" "}
                <Link
                    href="/dashboard"
                    onClick={markWelcomeSeen}
                    className="text-foreground underline underline-offset-4"
                >
                    Go to your dashboard
                </Link>
                .
            </p>
        </PageContainer>
    )
}
