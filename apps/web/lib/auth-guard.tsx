"use client"

import { useEffect } from "react"
import { usePathname, useRouter } from "next/navigation"
import { useAuthInitialising, useIsSignedIn } from "@/stores/auth-store"
import { Skeleton } from "@/components/ui/skeleton"

/**
 * Send a signed-out visitor to sign in.
 *
 * Waits for the session attempt to finish first. Redirecting immediately would
 * bounce somebody who is signed in and has merely reloaded the tab, which is the
 * usual way this kind of guard gets implemented and the usual reason it is
 * infuriating.
 *
 * The redirect is a convenience, not a protection: every screen behind it calls
 * the API with the caller's token, and the API decides. This only avoids showing
 * a page that cannot load.
 */
export function RequireAuth({ children }: { children: React.ReactNode }) {
    const router = useRouter()
    const pathname = usePathname()
    const signedIn = useIsSignedIn()
    const initialising = useAuthInitialising()

    useEffect(() => {
        if (!initialising && !signedIn) {
            router.replace(`/auth/sign-in?from=${encodeURIComponent(pathname)}`)
        }
    }, [initialising, signedIn, router, pathname])

    if (initialising) {
        return <DashboardSkeleton />
    }

    if (!signedIn) return null

    return <>{children}</>
}

/** A page-shaped placeholder, so the layout does not jump while the session
 * attempt resolves. */
export function DashboardSkeleton() {
    return (
        <div className="mx-auto max-w-6xl space-y-8 px-4 py-10">
            <div className="space-y-2">
                <Skeleton className="h-7 w-48" />
                <Skeleton className="h-4 w-72" />
            </div>
            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                {Array.from({ length: 3 }).map((_, index) => (
                    <Skeleton key={index} className="h-32 w-full" />
                ))}
            </div>
        </div>
    )
}
