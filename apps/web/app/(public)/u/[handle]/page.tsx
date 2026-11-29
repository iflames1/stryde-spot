import type { Metadata } from "next"
import { PageContainer } from "@/components/layout/page-container"
import { ProfileView } from "./_components/profile-view"

type Params = { params: Promise<{ handle: string }> }

export async function generateMetadata({ params }: Params): Promise<Metadata> {
    const { handle } = await params

    try {
        const { users } = await import("@/lib/api")
        const profile = await users.profile(handle)

        return {
            title: profile.display_name,
            description:
                profile.bio ?? `${profile.display_name} on StrydeSpot.`,
        }
    } catch {
        return { title: "Profile" }
    }
}

export default async function ProfilePage({ params }: Params) {
    const { handle } = await params

    return (
        <PageContainer width="form" className="py-10">
            <ProfileView handle={handle} />
        </PageContainer>
    )
}
