import type { Metadata } from "next"
import { OrganizationView } from "./_components/organization-view"

type Params = { params: Promise<{ slug: string }> }

export async function generateMetadata({ params }: Params): Promise<Metadata> {
    const { slug } = await params

    try {
        const { organizations } = await import("@/lib/api")
        const organization = await organizations.get(slug)

        return {
            title: organization.name,
            description:
                organization.description ??
                `Work published by ${organization.name} on StrydeSpot.`,
        }
    } catch {
        return { title: "Organization" }
    }
}

export default async function OrganizationPage({ params }: Params) {
    const { slug } = await params

    return (
        <div className="mx-auto max-w-6xl px-4 py-10">
            <OrganizationView slug={slug} />
        </div>
    )
}
