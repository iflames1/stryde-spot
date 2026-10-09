import type { Metadata } from "next"
import { Suspense } from "react"
import { AuthShell } from "../_components/auth-shell"
import { VerifyEmail } from "../_components/verify-email"
import { Skeleton } from "@/components/ui/skeleton"

export const metadata: Metadata = {
    title: "Confirm your email",
}

export default function VerifyEmailPage() {
    return (
        <AuthShell title="Confirming your email">
            <Suspense fallback={<FormSkeleton />}>
                <VerifyEmail />
            </Suspense>
        </AuthShell>
    )
}

/** A form-shaped placeholder while the search params resolve. */
function FormSkeleton() {
    return (
        <div className="space-y-4">
            <Skeleton className="h-9 w-full" />
            <Skeleton className="h-9 w-full" />
            <Skeleton className="h-9 w-full" />
        </div>
    )
}
