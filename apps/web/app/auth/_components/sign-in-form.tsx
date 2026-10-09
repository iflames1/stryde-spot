"use client"

import { useState } from "react"
import { useRouter, useSearchParams } from "next/navigation"
import Link from "next/link"
import { useMutation } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, auth } from "@/lib/api"
import { useAuthActions } from "@/stores/auth-store"
import { WalletSignIn } from "./wallet-sign-in"
import { GoogleSignIn } from "./google-sign-in"
import { AuthDivider } from "./auth-shell"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

/**
 * Signing in.
 *
 * All three methods are offered at once rather than behind a choice, because
 * somebody arriving here already knows which one they use.
 */
export function SignInForm() {
    const router = useRouter()
    const params = useSearchParams()
    const { setSession } = useAuthActions()

    const [email, setEmail] = useState("")
    const [password, setPassword] = useState("")
    const [error, setError] = useState<string | null>(null)

    const returnTo = params.get("from") ?? "/dashboard"

    const signIn = useMutation({
        mutationFn: () => auth.login(email, password),
        onSuccess: (session) => {
            setSession(session.access_token, session.user)
            toast.success(`Welcome back, ${session.user.display_name}.`)
            router.push(returnTo)
        },
        onError: (cause) => {
            // The API's message is deliberately identical for a wrong password
            // and an unknown address, so it is shown as it came.
            setError(
                cause instanceof ApiError
                    ? cause.message
                    : "Could not sign you in just now."
            )
        },
    })

    return (
        <div className="space-y-5">
            <form
                className="space-y-4"
                onSubmit={(event) => {
                    event.preventDefault()
                    setError(null)
                    signIn.mutate()
                }}
            >
                <div className="space-y-1.5">
                    <Label htmlFor="email">Email</Label>
                    <Input
                        id="email"
                        type="email"
                        autoComplete="email"
                        required
                        value={email}
                        onChange={(event) => setEmail(event.target.value)}
                    />
                </div>

                <div className="space-y-1.5">
                    <div className="flex items-baseline justify-between">
                        <Label htmlFor="password">Password</Label>
                        <Link
                            href="/auth/reset-password"
                            className="text-xs text-muted-foreground hover:text-foreground"
                        >
                            Forgot it?
                        </Link>
                    </div>
                    <Input
                        id="password"
                        type="password"
                        autoComplete="current-password"
                        required
                        value={password}
                        onChange={(event) => setPassword(event.target.value)}
                    />
                </div>

                {error ? (
                    <p className="text-sm text-destructive" role="alert">
                        {error}
                    </p>
                ) : null}

                <Button
                    type="submit"
                    className="w-full"
                    disabled={signIn.isPending}
                >
                    {signIn.isPending ? "Signing in…" : "Sign in"}
                </Button>
            </form>

            <AuthDivider />

            <div className="space-y-3">
                <GoogleSignIn />
                <WalletSignIn purpose="sign_in" />
            </div>
        </div>
    )
}
