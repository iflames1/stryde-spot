import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { PageContainer } from "@/components/layout/page-container"
import { StrydeDetail } from "./_components/stryde-detail"

type Params = { params: Promise<{ path: string }> }

/**
 * Metadata for a Stryde.
 *
 * Fetched on the server so a link to a Stryde unfurls with its real title rather
 * than the site's. A failure here is not worth surfacing: the page itself will
 * report what went wrong, and a missing preview is a smaller problem than an
 * error page.
 */
export async function generateMetadata({ params }: Params): Promise<Metadata> {
    const { path } = await params

    try {
        const { strydes } = await import("@/lib/api")
        const stryde = await strydes.get(path)

        return {
            title: stryde.title,
            description:
                stryde.summary ??
                `${stryde.organization_name} is offering a Stryde on StrydeSpot.`,
        }
    } catch {
        return { title: "Stryde" }
    }
}

export default async function StrydePage({ params }: Params) {
    const { path } = await params

    // A short path, or nothing. There is no second way to address a Stryde, so
    // anything else is a 404 rather than a request that cannot succeed.
    if (!/^[0-9a-z]{8}$/.test(path)) notFound()

    return (
        <PageContainer className="py-10">
            {/* Keyed by the path so moving to another Stryde starts a fresh
                page: the detail component holds the "submit work" dialog's open
                state, and a cached render of one Stryde must never be reused for
                another. */}
            <StrydeDetail key={path} reference={path} />
        </PageContainer>
    )
}
