import type { Metadata } from "next"
import { notFound } from "next/navigation"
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
            <div className="mx-auto max-w-2xl px-4 py-10">
                <OrganizationSettings organizationSlug={org} />
            </div>
        </RequireAuth>
    )
}
