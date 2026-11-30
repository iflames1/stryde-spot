import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { PageContainer } from "@/components/layout/page-container"
import { RequireAuth } from "@/lib/auth-guard"
import { MembersView } from "./_components/members-view"

type Params = { params: Promise<{ org: string }> }

export async function generateMetadata({ params }: Params): Promise<Metadata> {
    const { org } = await params

    return { title: `Members · ${org}` }
}

/**
 * Who is in an organization.
 *
 * Behind the session, because the API refuses the list to anybody else. Who is on
 * a team is the team's business, and a public page that named them would be
 * publishing something nobody chose to publish.
 */
export default async function MembersPage({ params }: Params) {
    const { org } = await params

    if (!/^[a-z0-9][a-z0-9-]{0,39}$/i.test(org)) notFound()

    return (
        <RequireAuth>
            <PageContainer width="form" className="py-10">
                <MembersView organizationSlug={org} />
            </PageContainer>
        </RequireAuth>
    )
}
