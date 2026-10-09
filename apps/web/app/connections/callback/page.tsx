import { Suspense } from "react"
import type { Metadata } from "next"
import { ConnectionCallback } from "./_components/connection-callback"

export const metadata: Metadata = {
    title: "Connecting an account",
    // A window that exists to close itself has no business in a search index.
    robots: { index: false, follow: false },
}

/**
 * Where the provider's redirect lands.
 *
 * The API's callback redirects the popup here rather than rendering a page
 * itself, so the messaging belongs to this app and the window can close itself.
 * Wrapped in `Suspense` because it reads query parameters.
 */
export default function ConnectionCallbackPage() {
    return (
        <Suspense fallback={null}>
            <ConnectionCallback />
        </Suspense>
    )
}
