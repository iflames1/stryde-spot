"use client"

import Link from "next/link"
import { usePathname } from "next/navigation"
import { cn } from "@/lib/utils"
import { SITE_NAME } from "@/lib/seo"
import {
    useAuthInitialising,
    useIsSignedIn,
    useAuthUser,
} from "@/stores/auth-store"
import { AccountMenu } from "./account-menu"
import { Skeleton } from "@/components/ui/skeleton"
import { ButtonLink } from "@/components/ui/button-link"

const NAVIGATION = [
    { href: "/strydes", label: "Work" },
    { href: "/projects", label: "Projects" },
]

export function SiteHeader() {
    const pathname = usePathname()
    const signedIn = useIsSignedIn()
    const initialising = useAuthInitialising()
    const user = useAuthUser()

    return (
        <header className="sticky top-0 z-40 border-b border-border bg-background/85 backdrop-blur-sm">
            <div className="mx-auto flex h-14 max-w-6xl items-center gap-6 px-4">
                <Link
                    href="/"
                    className="text-sm font-semibold tracking-tight text-foreground"
                >
                    {SITE_NAME}
                </Link>

                <nav className="flex items-center gap-1">
                    {NAVIGATION.map((item) => {
                        const active = pathname.startsWith(item.href)

                        return (
                            <Link
                                key={item.href}
                                href={item.href}
                                className={cn(
                                    "rounded-md px-2.5 py-1.5 text-sm transition-colors",
                                    active
                                        ? "text-foreground"
                                        : "text-muted-foreground hover:text-foreground"
                                )}
                            >
                                {item.label}
                            </Link>
                        )
                    })}
                </nav>

                <div className="ml-auto flex items-center gap-2">
                    {/* A skeleton rather than a sign-in button, so a signed-in
                        visitor does not see the wrong control flash. */}
                    {initialising ? (
                        <Skeleton className="h-8 w-24" />
                    ) : signedIn && user ? (
                        <AccountMenu user={user} />
                    ) : (
                        <>
                            <ButtonLink
                                href="/auth/sign-in"
                                variant="ghost"
                                size="sm"
                            >
                                Sign in
                            </ButtonLink>
                            <ButtonLink href="/auth/sign-up" size="sm">
                                Create account
                            </ButtonLink>
                        </>
                    )}
                </div>
            </div>
        </header>
    )
}
