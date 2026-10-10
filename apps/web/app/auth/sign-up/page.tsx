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
            description="With your email, Google, or a wallet."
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
