import Link from "next/link"
import { Wordmark } from "@/components/brand/wordmark"
import { BOT_MAINNET, BOT_TESTNET } from "@/lib/chains"

/**
 * The footer.
 *
 * No eyebrow labels over the two link groups: the column headings are the
 * category, and a small uppercase label above a heading that already says
 * "Explore" is a label for a label.
 */
export function SiteFooter() {
    return (
        <footer className="mt-24 border-t border-border">
            <div className="mx-auto grid max-w-6xl gap-10 px-4 py-12 sm:grid-cols-[1.5fr_1fr_1fr]">
                <div className="space-y-3">
                    <Wordmark className="text-foreground" />
                    <p className="max-w-xs text-sm text-muted-foreground">
                        Where BOT Chain ecosystem work is discovered, funded,
                        built, verified and paid.
                    </p>
                </div>

                <div className="space-y-3">
                    <p className="text-sm font-medium">Explore</p>
                    <ul className="space-y-2 text-sm">
                        {[
                            { href: "/strydes", label: "Find Strydes" },
                            { href: "/projects", label: "Projects" },
                            { href: "/o/", label: "Organizations" },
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
                    <p className="text-sm font-medium">Networks</p>
                    <ul className="space-y-2 text-sm">
                        {[BOT_MAINNET, BOT_TESTNET].map((chain) => (
                            <li key={chain.chainId}>
                                <a
                                    href={chain.explorerUrl}
                                    target="_blank"
                                    rel="noreferrer"
                                    className="group inline-flex items-center gap-1.5 text-muted-foreground transition-colors hover:text-foreground"
                                >
                                    {chain.name}
                                    <span
                                        aria-hidden
                                        className="text-xs opacity-0 transition-opacity group-hover:opacity-100"
                                    >
                                        &#8599;
                                    </span>
                                </a>
                            </li>
                        ))}
                    </ul>
                </div>
            </div>
        </footer>
    )
}
