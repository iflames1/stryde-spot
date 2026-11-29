"use client"

/**
 * Onboarding progress, derived rather than remembered.
 *
 * Nothing here is a stored "step 2 of 4". Every step is a question asked of data
 * that already exists: has this account made an organization, applied to
 * anything, posted work. That means the checklist cannot drift from reality, it
 * cannot mark something done that the person did in another tab, and a person who
 * leaves for a day and comes back sees the truth rather than where they left off.
 *
 * The one thing stored is the intent picked on `/welcome`, because "what are you
 * here for" is not derivable from data until somebody has acted, and asking twice
 * is the thing to avoid.
 */

import { useSyncExternalStore } from "react"
import { useQuery } from "@tanstack/react-query"
import { applications, myWork } from "@/lib/api"
import { useMyOrganizations } from "@/lib/queries/organizations"
import { useAuthToken, useIsSignedIn } from "@/stores/auth-store"

export type Intent = "find-work" | "publish"

/**
 * Nothing to subscribe to.
 *
 * localStorage does not emit events in the tab that wrote it, and these values
 * only change through this module, on a navigation. The pattern is the
 * hydration-safe one the theme control already uses: the server snapshot is the
 * safe default and the client snapshot is the real value, so the first paint and
 * the server agree and the second corrects nothing.
 */
const subscribe = () => () => {}

const INTENT_KEY = "strydespot:intent"
/** Set once the welcome screen has been answered or skipped. */
const ONBOARDED_KEY = "strydespot:onboarded"

export function readIntent(): Intent | null {
    if (typeof window === "undefined") return null

    try {
        const value = window.localStorage.getItem(INTENT_KEY)
        return value === "find-work" || value === "publish" ? value : null
    } catch {
        return null
    }
}

export function writeIntent(intent: Intent): void {
    if (typeof window === "undefined") return

    try {
        window.localStorage.setItem(INTENT_KEY, intent)
        window.localStorage.setItem(ONBOARDED_KEY, "1")
    } catch {
        // Private mode. The welcome screen simply appears again next time,
        // which is a smaller problem than refusing to continue.
    }
}

/**
 * The welcome screen was seen and passed by.
 *
 * Recorded without an intent, because "browse first" is a legitimate answer: the
 * checklist then defaults to the contributor path, which is the one that needs no
 * organization.
 */
export function markWelcomeSeen(): void {
    if (typeof window === "undefined") return

    try {
        window.localStorage.setItem(ONBOARDED_KEY, "1")
    } catch {
        // Nothing to do; the screen simply appears again.
    }
}

export function hasAnsweredWelcome(): boolean {
    if (typeof window === "undefined") return false

    try {
        return window.localStorage.getItem(ONBOARDED_KEY) === "1"
    } catch {
        return false
    }
}

/** The stored intent, or null before it has been chosen. */
export function useStoredIntent(): Intent | null {
    return useSyncExternalStore(subscribe, readIntent, () => null)
}

/**
 * Whether the welcome screen has been answered or passed.
 *
 * `true` on the server: a server render must never assume it may redirect.
 */
export function useWelcomeSeen(): boolean {
    return useSyncExternalStore(subscribe, hasAnsweredWelcome, () => true)
}

/**
 * Whether this account is new enough to need guidance.
 *
 * "New" is not an age. It is the absence of the three things a person comes here
 * to do: join an organization, apply for work, or hold work. An account created
 * a month ago that has done none of them still needs the same help.
 */
export function useAccountActivity() {
    const token = useAuthToken()
    const signedIn = useIsSignedIn()
    const enabled = signedIn && token !== null

    const organizations = useMyOrganizations()

    const applied = useQuery({
        queryKey: ["applications", "mine"],
        queryFn: () => applications.mine(token ?? ""),
        enabled,
    })

    const work = useQuery({
        queryKey: ["work", "mine"],
        queryFn: () => myWork(token ?? ""),
        enabled,
    })

    const isPending =
        organizations.isPending || applied.isPending || work.isPending

    const organizationCount = organizations.data?.length ?? 0
    const applicationCount = applied.data?.data.length ?? 0
    const workCount = work.data?.data.length ?? 0

    return {
        isPending,
        organizationCount,
        applicationCount,
        workCount,
        /** Nothing has been started yet, so the product should offer a path. */
        isFresh:
            !isPending &&
            organizationCount === 0 &&
            applicationCount === 0 &&
            workCount === 0,
    }
}
