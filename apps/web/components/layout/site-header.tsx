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
import { Wordmark } from "@/components/brand/wordmark"
import { ThemeToggle } from "./theme-toggle"
import { MobileNav } from "./mobile-nav"
import { OrganizationSwitcher } from "./organization-switcher"

const NAVIGATION = [
    { href: "/strydes", label: "Strydes" },
    { href: "/projects", label: "Projects" },
]

export function SiteHeader() {
    const pathname = usePathname()
    const signedIn = useIsSignedIn()
    const initialising = useAuthInitialising()
    const user = useAuthUser()

    return (
        <header className="sticky top-0 z-40 border-b border-border/70 bg-background/80 backdrop-blur-md">
            <div className="mx-auto flex h-16 max-w-6xl items-center gap-6 px-4">
                <Link
                    href="/"
                    aria-label={`${SITE_NAME} home`}
                    className="rounded-md text-foreground transition-colors hover:text-primary"
                >
                    <Wordmark />
                </Link>

                <nav className="hidden items-center gap-0.5 md:flex">
                    {NAVIGATION.map((item) => {
                        const active = pathname.startsWith(item.href)

                        return (
                            <Link
                                key={item.href}
                                href={item.href}
                                aria-current={active ? "page" : undefined}
                                className={cn(
                                    "relative rounded-lg px-3 py-2 text-sm font-medium transition-colors",
                                    active
                                        ? "text-foreground"
                                        : "text-muted-foreground hover:text-foreground"
                                )}
                            >
                                {item.label}
                                {active ? (
                                    <span
                                        aria-hidden
                                        className="absolute inset-x-3 -bottom-[1px] h-0.5 rounded-full bg-primary"
                                    />
                                ) : null}
                            </Link>
                        )
                    })}
                </nav>

                <div className="ml-auto flex items-center gap-2">
                    {/* Only for somebody who belongs to an organization. For
                        everyone else the header is the same as it is for a
                        visitor, which is what keeps discovery free of
                        account chrome. */}
                    {signedIn && user ? (
                        <OrganizationSwitcher />
                    ) : null}

                    <ThemeToggle className="hidden sm:inline-flex" />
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
                                className="hidden sm:inline-flex"
                            >
                                Sign in
                            </ButtonLink>
                            <ButtonLink
                                href="/auth/sign-up"
                                size="sm"
                                className="hidden sm:inline-flex"
                            >
                                Create account
                            </ButtonLink>
                        </>
                    )}

                    <MobileNav signedIn={signedIn} />
                </div>
            </div>
        </header>
    )
}
