import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { PageContainer } from "@/components/layout/page-container"
import { ApiError, projects } from "@/lib/api"
import { RequireAuth } from "@/lib/auth-guard"
import { ProjectStrydeForm } from "./_components/project-stryde-form"

type Params = { params: Promise<{ org: string; project: string }> }

export const metadata: Metadata = {
    title: "New Stryde",
}

/**
 * Publishing a Stryde into a project.
 *
 * The project is in the path and fixed by it: there is nothing to choose, so
 * there is no picker, no way to publish into the wrong project, and no reason for
 * a project identifier to appear anywhere in the interface.
 */
export default async function NewStrydePage({ params }: Params) {
    const { org, project } = await params

    if (!/^[a-z0-9][a-z0-9-]{0,39}$/i.test(org)) notFound()
    if (!/^[a-z0-9][a-z0-9-]{0,39}$/i.test(project)) notFound()

    try {
        await projects.get({ organization: org, project })
    } catch (error) {
        if (error instanceof ApiError && error.status === 404) notFound()
        throw error
    }

    return (
        <RequireAuth>
            <PageContainer width="form" className="py-10">
                <ProjectStrydeForm
                    organizationSlug={org}
                    projectSlug={project}
                />
            </PageContainer>
        </RequireAuth>
    )
}
