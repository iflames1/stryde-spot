import type { Metadata } from "next"
import { PageContainer } from "@/components/layout/page-container"
import { PageHeader } from "@/components/layout/page-header"
import { ProjectsView } from "./_components/projects-view"

export const metadata: Metadata = {
    title: "Projects",
    description:
        "The projects publishing work on StrydeSpot, and what they are building.",
}

export default function ProjectsPage() {
    return (
        <PageContainer className="space-y-6 py-10">
            <PageHeader
                title="Projects"
                description="Work is published against a project. These are the teams and initiatives currently offering it."
            />

            <ProjectsView />
        </PageContainer>
    )
}
