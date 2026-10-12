"use client"

import Link from "next/link"
import { usePathname } from "next/navigation"
import { cn } from "@/lib/utils"
import { SITE_NAME } from "@/lib/seo"
import {
    useAuthInitialising,
    useAuthUser,
    useIsSignedIn,
} from "@/stores/auth-store"
import { AccountMenu } from "./account-menu"
import { OrganizationSwitcher } from "./organization-switcher"
import { Skeleton } from "@/components/ui/skeleton"
import { ButtonLink } from "@/components/ui/button-link"
import { Wordmark } from "@/components/brand/wordmark"
import { ThemeToggle } from "./theme-toggle"
import { MobileNav } from "./mobile-nav"

/**
 * The header for pages that belong to an organization, or to you.
 *
 * The same navigation as the public header plus the switcher, which is the one
 * control that only means anything once you have an organization and only tells
 * you anything while you are looking at one. Keeping it out of the public header
 * means a visitor's first impression of StrydeSpot is the work, not account
 * machinery.
 *
 * A signed-out visitor gets the identical header minus the switcher and the
 * account menu, because an organization's page is public and someone arriving
 * from a shared link should see a normal page rather than a stripped one.
 */
export function WorkspaceHeader() {
    const pathname = usePathname()
    const signedIn = useIsSignedIn()
    const initialising = useAuthInitialising()
    const user = useAuthUser()

    // The organization you are in, when the path says. Inside one, its own pages
    // are the navigation; outside one, the personal pages are.
    const segment = pathname.startsWith("/o/")
        ? pathname.slice("/o/".length).split("/")[0]
        : null

    // Members and settings are behind a session, so offering them to a visitor
    // would be a link that bounces to sign-in and a claim about the organization
    // that the visitor cannot act on. A visitor gets the public destinations
    // instead, and the organization's page is still fully readable.
    const items = !signedIn
        ? [
              { href: "/strydes", label: "Find Strydes" },
              { href: "/projects", label: "Projects" },
          ]
        : segment
          ? [
                { href: `/o/${segment}`, label: "Overview" },
                { href: `/o/${segment}/members`, label: "Members" },
                { href: `/o/${segment}/settings`, label: "Settings" },
            ]
          : [
                { href: "/organizations", label: "Organizations" },
                { href: "/me", label: "Your work" },
                { href: "/strydes", label: "Find Strydes" },
            ]

    return (
        <header className="sticky top-0 z-40 border-b border-border/70 bg-background/80 backdrop-blur-md">
            <div className="mx-auto flex h-16 max-w-6xl items-center gap-4 px-4">
                <Link
                    href="/"
                    aria-label={`${SITE_NAME} home`}
                    className="flex shrink-0 items-center rounded-md text-foreground transition-colors hover:text-primary"
                >
                    <Wordmark />
                </Link>

                <nav className="hidden items-center gap-0.5 md:flex">
                    {items.map((item) => {
                        const active =
                            item.href === "/"
                                ? pathname === "/"
                                : pathname.startsWith(item.href)

                        return (
                            <Link
                                key={item.href}
                                href={item.href}
                                aria-current={active ? "page" : undefined}
                                className={cn(
                                    "relative rounded-lg px-3 text-sm font-medium transition-colors",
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
                    {signedIn ? <OrganizationSwitcher /> : null}

                    <ThemeToggle className="hidden sm:inline-flex" />

                    {/* A skeleton rather than a sign-in button, so a signed-in
                        visitor does not see the wrong control flash. */}
                    {initialising ? (
                        <Skeleton className="h-8 w-24" />
                    ) : signedIn && user ? (
                        <AccountMenu user={user} />
                    ) : (
                        <ButtonLink
                            href="/auth/sign-in"
                            variant="ghost"
                            size="sm"
                            className="hidden sm:inline-flex"
                        >
                            Sign in
                        </ButtonLink>
                    )}

                    <MobileNav signedIn={signedIn} />
                </div>
            </div>
        </header>
    )
}
