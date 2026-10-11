import type { Metadata } from "next"
import { notFound } from "next/navigation"
import { StrydeDetail } from "./_components/stryde-detail"

type Params = { params: Promise<{ id: string }> }

/**
 * Metadata for a Stryde.
 *
 * Fetched on the server so a link to a Stryde unfurls with its real title rather
 * than the site's. A failure here is not worth surfacing: the page itself will
 * report what went wrong, and a missing preview is a smaller problem than an
 * error page.
 */
export async function generateMetadata({ params }: Params): Promise<Metadata> {
    const { id } = await params

    try {
        const { strydes } = await import("@/lib/api")
        const stryde = await strydes.get(id)

        return {
            title: stryde.title,
            description:
                stryde.summary ??
                `${stryde.organization_name} is offering work on StrydeSpot.`,
        }
    } catch {
        return { title: "Work" }
    }
}

export default async function StrydePage({ params }: Params) {
    const { id } = await params

    // A malformed identifier is a 404 rather than a request that cannot succeed.
    if (!/^[0-9a-f-]{36}$/i.test(id)) notFound()

    return (
        <div className="mx-auto max-w-6xl px-4 py-10">
            <StrydeDetail id={id} />
        </div>
    )
}
