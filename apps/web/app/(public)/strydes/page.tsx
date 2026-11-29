import type { Metadata } from "next"
import { PageHeader } from "@/components/layout/page-header"
import { ButtonLink } from "@/components/ui/button-link"
import { DiscoveryView } from "./_components/discovery-view"

export const metadata: Metadata = {
    title: "Find work",
    description:
        "Open opportunities from every organization on StrydeSpot. Filter by type, reward and how to join.",
}

export default function StrydesPage() {
    return (
        <div className="mx-auto max-w-6xl space-y-6 px-4 py-10">
            <PageHeader
                title="Find work"
                description="Opportunities published by organizations on StrydeSpot. Read the terms, apply, deliver, and get paid when it is approved."
                actions={
                    <ButtonLink href="/strydes/new" variant="outline" size="sm">
                        Post an opportunity
                    </ButtonLink>
                }
            />

            <DiscoveryView />
        </div>
    )
}
