"use client"

import { useState } from "react"
import { toast } from "sonner"
import { ApiError, auth } from "@/lib/api"
import { Button } from "@/components/ui/button"

/**
 * Sign in with Google.
 *
 * The API runs the whole authorization-code flow and hands back a URL. The
 * browser is sent there rather than the app opening a popup, because the flow
 * has to come back to the API's callback and anything cleverer here would
 * duplicate what it already does.
 *
 * An unconfigured deployment answers 503, which is reported as such rather than
 * as a failure.
 */
export function GoogleSignIn() {
    const [redirecting, setRedirecting] = useState(false)

    async function begin() {
        setRedirecting(true)

        try {
            const { authorization_url } = await auth.googleStart("/dashboard")
            window.location.assign(authorization_url)
        } catch (error) {
            setRedirecting(false)

            if (error instanceof ApiError && error.status === 503) {
                toast.error(
                    "Google sign-in is not available on this deployment."
                )
                return
            }

            toast.error("Could not start Google sign-in.")
        }
    }

    return (
        <Button
            type="button"
            variant="outline"
            className="w-full"
            onClick={() => void begin()}
            disabled={redirecting}
        >
            {redirecting ? "Redirecting…" : "Continue with Google"}
        </Button>
    )
}
