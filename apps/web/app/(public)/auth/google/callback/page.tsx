import { Suspense } from "react"
import type { Metadata } from "next"
import { GoogleCallback } from "./_components/google-callback"

export const metadata: Metadata = {
    title: "Signing you in",
    robots: { index: false, follow: false },
}

/**
 * Where the API's Google callback sends the browser.
 *
 * The API completes the authorization-code exchange, sets the refresh cookie,
 * and redirects here. This page restores the session from that cookie and
 * continues — so the JSON the API would otherwise render is never what the
 * person sees, and the access token never appears in a URL.
 *
 * Wrapped in `Suspense` because it reads query parameters.
 */
export default function GoogleCallbackPage() {
    return (
        <Suspense fallback={null}>
            <GoogleCallback />
        </Suspense>
    )
}
