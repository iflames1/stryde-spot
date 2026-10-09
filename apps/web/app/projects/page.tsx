import type { Metadata } from "next"
import { ProjectsView } from "./_components/projects-view"

export const metadata: Metadata = {
    title: "Projects",
    description:
        "The projects publishing work on StrydeSpot, and what they are building.",
}

export default function ProjectsPage() {
    return (
        <div className="mx-auto max-w-6xl px-4 py-12">
            <header className="mb-8 max-w-2xl">
                <h1 className="text-3xl font-semibold tracking-[-0.02em]">
                    Projects
                </h1>
                <p className="mt-1.5 text-sm text-muted-foreground">
                    Who is publishing work, and what they are building.
                </p>
            </header>

            <ProjectsView />
        </div>
    )
}
