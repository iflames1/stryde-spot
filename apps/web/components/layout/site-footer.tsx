import Link from "next/link"
import { SITE_NAME } from "@/lib/seo"
import { BOT_MAINNET, BOT_TESTNET } from "@/lib/chains"

/** The footer, with the networks the platform actually settles on. */
export function SiteFooter() {
    return (
        <footer className="border-t border-border">
            <div className="mx-auto grid max-w-6xl gap-8 px-4 py-10 sm:grid-cols-3">
                <div className="space-y-2">
                    <p className="text-sm font-medium">{SITE_NAME}</p>
                    <p className="text-sm text-muted-foreground">
                        Where ecosystem work is discovered, funded, built,
                        verified and paid.
                    </p>
                </div>

                <div className="space-y-2">
                    <p className="text-xs tracking-wide text-muted-foreground uppercase">
                        Explore
                    </p>
                    <ul className="space-y-1.5 text-sm">
                        <li>
                            <Link
                                href="/strydes"
                                className="text-muted-foreground transition-colors hover:text-foreground"
                            >
                                Find work
                            </Link>
                        </li>
                        <li>
                            <Link
                                href="/projects"
                                className="text-muted-foreground transition-colors hover:text-foreground"
                            >
                                Projects
                            </Link>
                        </li>
                    </ul>
                </div>

                <div className="space-y-2">
                    <p className="text-xs tracking-wide text-muted-foreground uppercase">
                        Networks
                    </p>
                    <ul className="space-y-1.5 text-sm">
                        {[BOT_MAINNET, BOT_TESTNET].map((chain) => (
                            <li key={chain.chainId}>
                                <a
                                    href={chain.explorerUrl}
                                    target="_blank"
                                    rel="noreferrer"
                                    className="text-muted-foreground transition-colors hover:text-foreground"
                                >
                                    {chain.name}
                                </a>
                            </li>
                        ))}
                    </ul>
                </div>
            </div>
        </footer>
    )
}
