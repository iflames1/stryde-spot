import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { PageContainer } from "@/components/layout/page-container"
import { ApiError, projects } from "@/lib/api"
import { ProjectView } from "./_components/project-view"

type Params = { params: Promise<{ org: string; project: string }> }

/**
 * A project, under the organization that runs it.
 *
 * One URL, two audiences. A contributor arriving from a shared link sees what the
 * project is and what is open. A member sees the same page plus the controls they
 * are entitled to. Splitting those into two addresses would mean two links to
 * keep in step and a public page that cannot offer management to the person who
 * owns it, which is exactly how the create action went missing before.
 */
export async function generateMetadata({ params }: Params): Promise<Metadata> {
    const { org, project } = await params

    try {
        const found = await projects.get({ organization: org, project })

        return {
            title: `${found.name} · ${found.organization_name}`,
            description:
                found.summary ??
                `Strydes published by ${found.organization_name} on StrydeSpot.`,
        }
    } catch {
        return { title: "Project" }
    }
}

export default async function ProjectPage({ params }: Params) {
    const { org, project } = await params

    // A malformed segment is a 404 rather than a request for a project whose
    // name happens to be the words in the path.
    if (!/^[a-z0-9][a-z0-9-]{0,39}$/i.test(org)) notFound()
    if (!/^[a-z0-9][a-z0-9-]{0,39}$/i.test(project)) notFound()

    try {
        await projects.get({ organization: org, project })
    } catch (error) {
        if (error instanceof ApiError && error.status === 404) notFound()
        throw error
    }

    return (
        <PageContainer className="py-10">
            <ProjectView organizationSlug={org} projectSlug={project} />
        </PageContainer>
    )
}
