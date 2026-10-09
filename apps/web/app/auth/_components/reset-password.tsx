"use client"

import { useState } from "react"
import { useSearchParams } from "next/navigation"
import Link from "next/link"
import { useMutation } from "@tanstack/react-query"
import { ApiError, auth } from "@/lib/api"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { ButtonLink } from "@/components/ui/button-link"

/**
 * Resetting a password.
 *
 * Two states behind one route: asking for a link, and using one. The request
 * always reports success, because the API does not reveal whether an address has
 * an account and this screen must not imply otherwise.
 */
export function ResetPassword() {
    const params = useSearchParams()
    const token = params.get("token")

    return token ? <UseToken token={token} /> : <RequestLink />
}

function RequestLink() {
    const [email, setEmail] = useState("")
    const [sent, setSent] = useState(false)

    const request = useMutation({
        mutationFn: () => auth.forgotPassword(email),
        // Reported as sent regardless: revealing whether the address exists
        // would turn this screen into a way to find out who has an account.
        onSuccess: () => setSent(true),
        onError: () => setSent(true),
    })

    if (sent) {
        return (
            <div className="space-y-4">
                <div className="rounded-lg border border-border bg-muted/40 px-4 py-3 text-sm">
                    <p className="font-medium">Check your email</p>
                    <p className="mt-1 text-muted-foreground">
                        If an account uses that address, a reset link is on its
                        way. It lasts an hour.
                    </p>
                </div>

                <Link
                    href="/auth/sign-in"
                    className="text-sm text-muted-foreground hover:text-foreground"
                >
                    Back to sign in
                </Link>
            </div>
        )
    }

    return (
        <form
            className="space-y-4"
            onSubmit={(event) => {
                event.preventDefault()
                request.mutate()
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

            <Button
                type="submit"
                className="w-full"
                disabled={request.isPending}
            >
                {request.isPending ? "Sending…" : "Send a reset link"}
            </Button>

            <Link
                href="/auth/sign-in"
                className="block text-sm text-muted-foreground hover:text-foreground"
            >
                Back to sign in
            </Link>
        </form>
    )
}

function UseToken({ token }: { token: string }) {
    const [password, setPassword] = useState("")
    const [error, setError] = useState<string | null>(null)
    const [done, setDone] = useState(false)

    const reset = useMutation({
        mutationFn: () => auth.resetPassword(token, password),
        onSuccess: () => setDone(true),
        onError: (cause) => {
            setError(
                cause instanceof ApiError
                    ? cause.message
                    : "Could not reset the password."
            )
        },
    })

    if (done) {
        return (
            <div className="space-y-4">
                <div className="rounded-lg border border-border bg-muted/40 px-4 py-3 text-sm">
                    <p className="font-medium">Password changed</p>
                    <p className="mt-1 text-muted-foreground">
                        Every device has been signed out, including any that
                        were not yours.
                    </p>
                </div>

                <ButtonLink href="/auth/sign-in" className="w-full">
                    Sign in
                </ButtonLink>
            </div>
        )
    }

    return (
        <form
            className="space-y-4"
            onSubmit={(event) => {
                event.preventDefault()
                setError(null)
                reset.mutate()
            }}
        >
            <div className="space-y-1.5">
                <Label htmlFor="password">New password</Label>
                <Input
                    id="password"
                    type="password"
                    autoComplete="new-password"
                    required
                    value={password}
                    onChange={(event) => setPassword(event.target.value)}
                />
                <p className="text-xs text-muted-foreground">
                    At least 12 characters.
                </p>
            </div>

            {error ? (
                <p className="text-sm text-destructive" role="alert">
                    {error}
                </p>
            ) : null}

            <Button type="submit" className="w-full" disabled={reset.isPending}>
                {reset.isPending ? "Changing…" : "Change password"}
            </Button>
        </form>
    )
}
