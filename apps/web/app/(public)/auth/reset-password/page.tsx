import type { Metadata } from "next"
import { Suspense } from "react"
import { AuthShell } from "../_components/auth-shell"
import { ResetPassword } from "../_components/reset-password"
import { Skeleton } from "@/components/ui/skeleton"

export const metadata: Metadata = {
    title: "Reset your password",
}

export default function ResetPasswordPage() {
    return (
        <AuthShell title="Reset your password">
            <Suspense fallback={<FormSkeleton />}>
                <ResetPassword />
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
