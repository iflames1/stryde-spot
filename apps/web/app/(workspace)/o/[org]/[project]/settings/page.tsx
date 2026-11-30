import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { PageContainer } from "@/components/layout/page-container"
import { ApiError, projects } from "@/lib/api"
import { RequireAuth } from "@/lib/auth-guard"
import { ProjectSettings } from "./_components/project-settings"

type Params = { params: Promise<{ org: string; project: string }> }

export const metadata: Metadata = {
    title: "Project settings",
}

export default async function ProjectSettingsPage({ params }: Params) {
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
                <ProjectSettings organizationSlug={org} projectSlug={project} />
            </PageContainer>
        </RequireAuth>
    )
}
