import Link from "next/link"
import { Wordmark } from "@/components/brand/wordmark"

/**
 * The footer.
 *
 * Two link groups, each pointing somewhere a visitor can act on. No network
 * list: settlement infrastructure is not a destination, and a block explorer
 * here would frame the product as a chain tool.
 */
export function SiteFooter() {
    return (
        <footer className="mt-24 border-t border-border">
            <div className="mx-auto grid max-w-6xl gap-10 px-4 py-12 sm:grid-cols-[1.5fr_1fr_1fr_1fr]">
                <div className="space-y-3">
                    <Wordmark className="text-foreground" />
                    <p className="max-w-xs text-sm text-muted-foreground">
                        Where opportunities get discovered, funded and
                        completed.
                    </p>
                </div>

                <div className="space-y-3">
                    <p className="text-sm font-medium">Discover</p>
                    <ul className="space-y-2 text-sm">
                        {[
                            { href: "/strydes", label: "Strydes" },
                            {
                                href: "/auth/sign-up",
                                label: "Create an account",
                            },
                        ].map((item) => (
                            <li key={item.href}>
                                <Link
                                    href={item.href}
                                    className="text-muted-foreground transition-colors hover:text-foreground"
                                >
                                    {item.label}
                                </Link>
                            </li>
                        ))}
                    </ul>
                </div>

                <div className="space-y-3">
                    <p className="text-sm font-medium">For organizations</p>
                    <ul className="space-y-2 text-sm">
                        {[
                            {
                                href: "/organizations",
                                label: "Your organizations",
                            },
                            { href: "/strydes/new", label: "Post a Stryde" },
                            { href: "/dashboard", label: "Your dashboard" },
                        ].map((item) => (
                            <li key={item.href}>
                                <Link
                                    href={item.href}
                                    className="text-muted-foreground transition-colors hover:text-foreground"
                                >
                                    {item.label}
                                </Link>
                            </li>
                        ))}
                    </ul>
                </div>

                <div className="space-y-3">
                    <p className="text-sm font-medium">Legal</p>
                    <ul className="space-y-2 text-sm">
                        {[
                            { href: "/privacy", label: "Privacy Policy" },
                            { href: "/terms", label: "Terms of Service" },
                        ].map((item) => (
                            <li key={item.href}>
                                <Link
                                    href={item.href}
                                    className="text-muted-foreground transition-colors hover:text-foreground"
                                >
                                    {item.label}
                                </Link>
                            </li>
                        ))}
                    </ul>
                </div>
            </div>

            <div className="mx-auto max-w-6xl border-t border-border px-4 py-6">
                <p className="text-xs text-muted-foreground">
                    Payments are held in escrow until the work is approved.
                </p>
            </div>
        </footer>
    )
}
