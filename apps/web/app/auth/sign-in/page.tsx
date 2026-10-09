import type { Metadata } from "next"
import Link from "next/link"
import { Suspense } from "react"
import { AuthShell } from "../_components/auth-shell"
import { SignInForm } from "../_components/sign-in-form"
import { Skeleton } from "@/components/ui/skeleton"

export const metadata: Metadata = {
    title: "Sign in",
    description: "Sign in to StrydeSpot.",
}

export default function SignInPage() {
    return (
        <AuthShell
            title="Sign in"
            description="With your email, Google, or a wallet."
            footer={
                <>
                    New here?{" "}
                    <Link
                        href="/auth/sign-up"
                        className="text-foreground hover:underline"
                    >
                        Create an account
                    </Link>
                </>
            }
        >
            <Suspense fallback={<FormSkeleton />}>
                <SignInForm />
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
