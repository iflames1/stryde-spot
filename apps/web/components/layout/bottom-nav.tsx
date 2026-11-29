"use client"

import Link from "next/link"
import { usePathname } from "next/navigation"
import { Compass, LayoutDashboard, LogIn } from "lucide-react"
import { useIsSignedIn } from "@/stores/auth-store"
import { bottomNavigation, isActive } from "@/lib/navigation"
import { cn } from "@/lib/utils"

const ICONS: Record<string, typeof Compass> = {
    "/dashboard": LayoutDashboard,
    "/strydes": Compass,
    "/auth/sign-in": LogIn,
}

/**
 * The navigation bar on a phone.
 *
 * The same destinations the header has on desktop, in the same order, so the map
 * does not change when the screen does. Two items is the whole list: a bar that
 * duplicates the account menu would be a second place to keep in step.
 *
 * Real links, so they open in a new tab and are announced as links.
 */
export function BottomNav() {
    const pathname = usePathname()
    const signedIn = useIsSignedIn()
    const items = bottomNavigation(signedIn)

    return (
        <nav
            aria-label="Primary"
            className={cn(
                "fixed inset-x-0 bottom-0 z-40 border-t border-border bg-background/95 backdrop-blur-md md:hidden",
                "pb-[env(safe-area-inset-bottom)]"
            )}
        >
            <ul
                className="grid"
                style={{
                    gridTemplateColumns: `repeat(${items.length}, minmax(0, 1fr))`,
                }}
            >
                {items.map((item) => {
                    const active = isActive(pathname, item)
                    const Icon = ICONS[item.href] ?? Compass

                    return (
                        <li key={item.href}>
                            <Link
                                href={item.href}
                                aria-current={active ? "page" : undefined}
                                className={cn(
                                    "flex flex-col items-center gap-1 py-2 text-[0.625rem] font-medium transition-colors",
                                    active
                                        ? "text-foreground"
                                        : "text-muted-foreground"
                                )}
                            >
                                <Icon
                                    aria-hidden
                                    className={cn(
                                        "size-5",
                                        active && "stroke-[2.25]"
                                    )}
                                />
                                {item.label}
                            </Link>
                        </li>
                    )
                })}
            </ul>
        </nav>
    )
}
