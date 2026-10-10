import type { Metadata } from "next"
import { DiscoveryView } from "./_components/discovery-view"

export const metadata: Metadata = {
    title: "Find Strydes",
    description:
        "Open Strydes from every project on StrydeSpot. Filter by type, reward and deadline.",
}

export default function StrydesPage() {
    return (
        <div className="mx-auto max-w-6xl px-4 py-12">
            <header className="mb-8 max-w-2xl">
                <h1 className="text-3xl font-semibold tracking-[-0.02em]">
                    Find Strydes
                </h1>
                <p className="mt-1.5 text-sm text-muted-foreground">
                    Open Strydes from every project on the network.
                </p>
            </header>

            <DiscoveryView />
        </div>
    )
}
