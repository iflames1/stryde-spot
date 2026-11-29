import type { Metadata } from "next"
import { RequireAuth } from "@/lib/auth-guard"
import { WelcomeView } from "./_components/welcome-view"

export const metadata: Metadata = {
    title: "Welcome",
}

/**
 * The first screen after an account exists.
 *
 * Deliberately not the dashboard: two people arrive here for opposite reasons,
 * and a dashboard is the one page that cannot be right for both. One question,
 * two honest answers, and then the product is shaped around the answer.
 */
export default function WelcomePage() {
    return (
        <RequireAuth>
            <WelcomeView />
        </RequireAuth>
    )
}
