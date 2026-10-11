"use client"

import { useState } from "react"
import Link from "next/link"
import { usePathname } from "next/navigation"
import { Menu } from "lucide-react"
import { cn } from "@/lib/utils"
import { Button } from "@/components/ui/button"
import { ButtonLink } from "@/components/ui/button-link"
import {
    Sheet,
    SheetClose,
    SheetContent,
    SheetHeader,
    SheetTitle,
    SheetTrigger,
} from "@/components/ui/sheet"
import { ThemeToggle } from "./theme-toggle"

/** The same destinations the desktop nav has, plus the ones that did not fit. */
const NAVIGATION = [
    { href: "/strydes", label: "Find Strydes" },
    { href: "/projects", label: "Projects" },
]

const ACCOUNT = [
    { href: "/organizations", label: "Organizations" },
    { href: "/me", label: "Your work" },
    { href: "/strydes/new", label: "Post a Stryde" },
    { href: "/me/settings", label: "Settings" },
]

/**
 * The nav on small screens.
 *
 * Below `md` there is no room for the links and two actions, so a row of them
 * overflows the viewport. This is the sheet that replaces them, and it is why the
 * header no longer forces the whole page to scroll sideways at 390px.
 *
 * The theme control is repeated in here rather than only in the header, because
 * on the smallest screens the header's copy is hidden and the sheet is the only
 * place a visitor can reach it.
 */
export function MobileNav({ signedIn }: { signedIn: boolean }) {
    const [open, setOpen] = useState(false)
    const pathname = usePathname()

    const items = signedIn ? [...NAVIGATION, ...ACCOUNT] : NAVIGATION

    return (
        <Sheet open={open} onOpenChange={setOpen}>
            <SheetTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon"
                        className="md:hidden"
                        aria-label="Open menu"
                    />
                }
            >
                <Menu aria-hidden className="size-5" />
            </SheetTrigger>

            <SheetContent side="right" className="w-72 gap-0">
                <SheetHeader className="border-b border-border px-4 py-4">
                    <SheetTitle className="text-sm">Menu</SheetTitle>
                </SheetHeader>

                <nav className="flex flex-col p-2">
                    {items.map((item) => {
                        const active = pathname === item.href

                        return (
                            <SheetClose
                                key={item.href}
                                render={
                                    <Link
                                        href={item.href}
                                        className={cn(
                                            "rounded-lg px-3 py-2.5 text-sm transition-colors",
                                            active
                                                ? "bg-secondary font-medium text-foreground"
                                                : "text-muted-foreground hover:bg-secondary hover:text-foreground"
                                        )}
                                    />
                                }
                            >
                                {item.label}
                            </SheetClose>
                        )
                    })}
                </nav>

                <div className="mt-auto space-y-4 border-t border-border p-4">
                    {!signedIn ? (
                        <div className="grid gap-2">
                            <ButtonLink
                                href="/auth/sign-up"
                                size="lg"
                                className="w-full"
                            >
                                Create account
                            </ButtonLink>
                            <ButtonLink
                                href="/auth/sign-in"
                                variant="outline"
                                size="lg"
                                className="w-full"
                            >
                                Sign in
                            </ButtonLink>
                        </div>
                    ) : null}

                    <div className="flex items-center justify-between">
                        <span className="text-xs text-muted-foreground">
                            Theme
                        </span>
                        <ThemeToggle />
                    </div>
                </div>
            </SheetContent>
        </Sheet>
    )
}
