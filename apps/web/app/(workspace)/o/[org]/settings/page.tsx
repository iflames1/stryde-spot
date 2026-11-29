import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { PageContainer } from "@/components/layout/page-container"
import { RequireAuth } from "@/lib/auth-guard"
import { OrganizationSettings } from "./_components/organization-settings"

type Params = { params: Promise<{ org: string }> }

export const metadata: Metadata = {
    title: "Organization settings",
}

export default async function OrganizationSettingsPage({ params }: Params) {
    const { org } = await params

    if (!/^[a-z0-9][a-z0-9-]{0,39}$/i.test(org)) notFound()

    return (
        <RequireAuth>
            <PageContainer width="form" className="py-10">
                <OrganizationSettings organizationSlug={org} />
            </PageContainer>
        </RequireAuth>
    )
}
