import type { Metadata } from "next"
import { PageContainer } from "@/components/layout/page-container"
import { PageHeader } from "@/components/layout/page-header"
import { ButtonLink } from "@/components/ui/button-link"
import { DiscoveryView } from "./_components/discovery-view"

export const metadata: Metadata = {
    title: "Find Strydes",
    description:
        "Open Strydes from every organization on StrydeSpot. Filter by type, reward and how to join.",
}

export default function StrydesPage() {
    return (
        <PageContainer className="space-y-6 py-10">
            <PageHeader
                title="Find Strydes"
                description="Strydes published by organizations on StrydeSpot. Read the terms, apply, deliver, and get paid when it is approved."
                actions={
                    <ButtonLink href="/strydes/new" variant="outline" size="sm">
                        Post a Stryde
                    </ButtonLink>
                }
            />

            <DiscoveryView />
        </PageContainer>
    )
}
