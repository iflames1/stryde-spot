import type { Metadata } from "next"
import { ProjectsView } from "./_components/projects-view"

export const metadata: Metadata = {
    title: "Projects",
    description:
        "The projects publishing work on StrydeSpot, and what they are building.",
}

export default function ProjectsPage() {
    return (
        <div className="mx-auto max-w-6xl px-4 py-10">
            <header className="mb-8 max-w-2xl">
                <h1 className="text-2xl font-semibold tracking-tight">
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
