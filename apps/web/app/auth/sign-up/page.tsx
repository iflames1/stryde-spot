import type { Metadata } from "next"
import Link from "next/link"
import { AuthShell } from "../_components/auth-shell"
import { SignUpForm } from "../_components/sign-up-form"

export const metadata: Metadata = {
    title: "Create an account",
    description:
        "Create a StrydeSpot account with an email address or a wallet.",
}

export default function SignUpPage() {
    return (
        <AuthShell
            title="Create an account"
            description="No wallet needed. You can add one later if you take on paid work."
            footer={
                <>
                    Already have one?{" "}
                    <Link
                        href="/auth/sign-in"
                        className="text-foreground hover:underline"
                    >
                        Sign in
                    </Link>
                </>
            }
        >
            <SignUpForm />
        </AuthShell>
    )
}
