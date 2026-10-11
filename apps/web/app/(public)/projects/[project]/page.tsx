import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { ApiError, projects } from "@/lib/api"
import { ProjectView } from "./_components/project-view"

type Params = { params: Promise<{ project: string }> }

/**
 * A project, addressed by its slug.
 *
 * An id in the path still resolves, because links already shared should keep
 * working. Anything else is treated as a slug, so a URL that names nothing is a
 * 404 rather than a page that renders an error state under a 200.
 */
export async function generateMetadata({ params }: Params): Promise<Metadata> {
    const { project: reference } = await params

    try {
        const project = await projects.get(reference)

        return {
            title: project.name,
            description:
                project.summary ??
                `Strydes published by ${project.organization_name} on StrydeSpot.`,
        }
    } catch {
        return { title: "Project" }
    }
}

export default async function ProjectPage({ params }: Params) {
    const { project: reference } = await params

    if (!/^[a-z0-9][a-z0-9-]{2,39}$/i.test(reference)) notFound()

    try {
        await projects.get(reference)
    } catch (error) {
        if (error instanceof ApiError && error.status === 404) notFound()
        throw error
    }

    return (
        <div className="mx-auto max-w-6xl px-4 py-10">
            <ProjectView reference={reference} />
        </div>
    )
}
