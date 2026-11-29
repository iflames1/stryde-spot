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
import { ContextBar } from "./context-bar"
import { isActive, primaryNavigation } from "@/lib/navigation"

/**
 * The header, everywhere.
 *
 * One header for the whole product. It carries the wordmark, the primary
 * destinations, and the controls: the theme, posting, and the account menu.
 *
 * The primary list is deliberately short — Strydes for everybody, plus the
 * dashboard once you are signed in. Everything else a signed-in reader needs
 * (Your Strydes, Organizations, Projects, Settings) lives in the account menu, so
 * the header stays a place you can read at a glance rather than a directory.
 */
export function SiteHeader() {
    const pathname = usePathname()
    const signedIn = useIsSignedIn()
    const initialising = useAuthInitialising()
    const user = useAuthUser()
    const items = primaryNavigation(signedIn)

    return (
        <div className="sticky top-0 z-40">
            <header className="border-b border-border/70 bg-background/85 backdrop-blur-md">
                <div className="mx-auto flex h-14 max-w-6xl items-center gap-5 px-4">
                    <Link
                        href="/"
                        aria-label={`${SITE_NAME} home`}
                        className="flex shrink-0 items-center rounded-md text-foreground transition-colors hover:text-primary"
                    >
                        <Wordmark />
                    </Link>

                    {/* A hairline between the brand and the sections. With two
                        destinations the header is short enough that the two read
                        as one run without it. */}
                    <span
                        aria-hidden
                        className="hidden h-5 w-px shrink-0 bg-border md:block"
                    />

                    <nav
                        aria-label="Sections"
                        className="hidden items-center gap-0.5 md:flex"
                    >
                        {items.map((item) => {
                            const active = isActive(pathname, item)

                            return (
                                <Link
                                    key={item.href}
                                    href={item.href}
                                    aria-current={active ? "page" : undefined}
                                    className={cn(
                                        "rounded-lg px-2.5 py-1.5 text-sm font-medium transition-colors",
                                        active
                                            ? "bg-secondary text-foreground"
                                            : "text-muted-foreground hover:text-foreground"
                                    )}
                                >
                                    {item.label}
                                </Link>
                            )
                        })}
                    </nav>

                    <div className="ml-auto flex items-center gap-1.5">
                        <ThemeToggle />

                        {/* Posting is the second act, after having an account;
                            offering it beside "Create account" would be the
                            same journey twice. */}
                        {signedIn ? (
                            <ButtonLink
                                href="/strydes/new"
                                size="sm"
                                className="hidden sm:inline-flex"
                            >
                                Post a Stryde
                            </ButtonLink>
                        ) : null}

                        {/* A skeleton rather than a sign-in button, so a
                            signed-in visitor does not see the wrong control
                            flash. */}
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
                    </div>
                </div>
            </header>

            <ContextBar />
        </div>
    )
}
