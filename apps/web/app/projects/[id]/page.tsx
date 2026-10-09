import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { ProjectView } from "./_components/project-view"

type Params = { params: Promise<{ id: string }> }

export async function generateMetadata({ params }: Params): Promise<Metadata> {
    const { id } = await params

    try {
        const { projects } = await import("@/lib/api")
        const project = await projects.get(id)

        return {
            title: project.name,
            description:
                project.summary ??
                `Work published by ${project.organization_name} on StrydeSpot.`,
        }
    } catch {
        return { title: "Project" }
    }
}

export default async function ProjectPage({ params }: Params) {
    const { id } = await params

    if (!/^[0-9a-f-]{36}$/i.test(id)) notFound()

    return (
        <div className="mx-auto max-w-6xl px-4 py-10">
            <ProjectView id={id} />
        </div>
    )
}
