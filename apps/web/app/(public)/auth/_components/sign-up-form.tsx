"use client"

import { useEffect, useState } from "react"
import Link from "next/link"
import { useMutation } from "@tanstack/react-query"
import { ApiError, auth } from "@/lib/api"
import { onSessionEvent } from "@/lib/session-channel"
import { WalletSignIn } from "./wallet-sign-in"
import { GoogleSignIn } from "./google-sign-in"
import { AuthDivider } from "./auth-shell"
import { Button } from "@/components/ui/button"
import { ButtonLink } from "@/components/ui/button-link"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

/**
 * Creating an account.
 *
 * Not signed in on success. The API sends a confirmation link and the address has
 * to be confirmed before the account can publish, so pretending the person is
 * fully set up would be a lie the next screen has to correct.
 */
export function SignUpForm() {
    const [displayName, setDisplayName] = useState("")
    const [email, setEmail] = useState("")
    const [password, setPassword] = useState("")
    const [errors, setErrors] = useState<Record<string, string>>({})
    const [sent, setSent] = useState(false)

    const register = useMutation({
        mutationFn: () =>
            auth.register({
                email,
                password,
                display_name: displayName,
            }),
        onSuccess: () => setSent(true),
        onError: (cause) => {
            if (cause instanceof ApiError) {
                // Field errors are attached to the input that caused them, so a
                // form with two problems does not make somebody guess.
                setErrors(cause.fieldErrors())
                if (cause.fields.length === 0) {
                    setErrors({ form: cause.message })
                }
                return
            }

            setErrors({ form: "Could not create the account just now." })
        },
    })

    if (sent) {
        return <AwaitingConfirmation email={email} />
    }

    return (
        <div className="space-y-5">
            <form
                className="space-y-4"
                onSubmit={(event) => {
                    event.preventDefault()
                    setErrors({})
                    register.mutate()
                }}
            >
                <div className="space-y-1.5">
                    <Label htmlFor="display_name">Your name</Label>
                    <Input
                        id="display_name"
                        autoComplete="name"
                        required
                        value={displayName}
                        onChange={(event) => setDisplayName(event.target.value)}
                    />
                    {errors.display_name ? (
                        <p className="text-xs text-destructive">
                            {errors.display_name}
                        </p>
                    ) : (
                        <p className="text-xs text-muted-foreground">
                            How you appear on Strydes you take on.
                        </p>
                    )}
                </div>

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
                    {errors.email ? (
                        <p className="text-xs text-destructive">
                            {errors.email}
                        </p>
                    ) : null}
                </div>

                <div className="space-y-1.5">
                    <Label htmlFor="password">Password</Label>
                    <Input
                        id="password"
                        type="password"
                        autoComplete="new-password"
                        required
                        value={password}
                        onChange={(event) => setPassword(event.target.value)}
                    />
                    {errors.password ? (
                        <p className="text-xs text-destructive">
                            {errors.password}
                        </p>
                    ) : (
                        <p className="text-xs text-muted-foreground">
                            At least 12 characters. A phrase beats a clever
                            password.
                        </p>
                    )}
                </div>

                {errors.form ? (
                    <p className="text-sm text-destructive" role="alert">
                        {errors.form}
                    </p>
                ) : null}

                <Button
                    type="submit"
                    className="w-full"
                    disabled={register.isPending}
                >
                    {register.isPending ? "Creating…" : "Create account"}
                </Button>
            </form>

            <AuthDivider />

            <div className="space-y-3">
                <GoogleSignIn />
                <WalletSignIn purpose="sign_in" />
            </div>
        </div>
    )
    return (
        <div className="space-y-5">
            <form
                className="space-y-4"
                onSubmit={(event) => {
                    event.preventDefault()
                    setErrors({})
                    register.mutate()
                }}
            >
                <div className="space-y-1.5">
                    <Label htmlFor="display_name">Your name</Label>
                    <Input
                        id="display_name"
                        autoComplete="name"
                        required
                        value={displayName}
                        onChange={(event) => setDisplayName(event.target.value)}
                    />
                    {errors.display_name ? (
                        <p className="text-xs text-destructive">
                            {errors.display_name}
                        </p>
                    ) : (
                        <p className="text-xs text-muted-foreground">
                            How you appear on Strydes you take on.
                        </p>
                    )}
                </div>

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
                    {errors.email ? (
                        <p className="text-xs text-destructive">
                            {errors.email}
                        </p>
                    ) : null}
                </div>

                <div className="space-y-1.5">
                    <Label htmlFor="password">Password</Label>
                    <Input
                        id="password"
                        type="password"
                        autoComplete="new-password"
                        required
                        value={password}
                        onChange={(event) => setPassword(event.target.value)}
                    />
                    {errors.password ? (
                        <p className="text-xs text-destructive">
                            {errors.password}
                        </p>
                    ) : (
                        <p className="text-xs text-muted-foreground">
                            At least 12 characters. A phrase beats a clever
                            password.
                        </p>
                    )}
                </div>

                {errors.form ? (
                    <p className="text-sm text-destructive" role="alert">
                        {errors.form}
                    </p>
                ) : null}

                <Button
                    type="submit"
                    className="w-full"
                    disabled={register.isPending}
                >
                    {register.isPending ? "Creating…" : "Create account"}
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

/**
 * Waiting for the address to be confirmed.
 *
 * The person leaves to open their mail, so this screen is the one they come back
 * to, and it has to be right when they do. Two things make that work. The tab
 * that confirms announces it, so this one updates without being touched. And if
 * no announcement arrives, because the link was opened in another browser, the
 * step forward is a button rather than a dead end: signing in is the same action
 * either way.
 */
function AwaitingConfirmation({ email }: { email: string }) {
    const [confirmed, setConfirmed] = useState(false)

    const resend = useMutation({
        mutationFn: () => auth.resendVerification(email),
    })

    useEffect(
        () =>
            onSessionEvent((event) => {
                if (event.kind === "email-verified") setConfirmed(true)
            }),
        []
    )

    if (confirmed) {
        return (
            <div className="space-y-5">
                <div>
                    <h1 className="text-lg font-semibold tracking-tight">
                        Email confirmed
                    </h1>
                    <p className="mt-1.5 text-sm leading-relaxed text-muted-foreground">
                        <span className="text-foreground">{email}</span> is
                        yours. Sign in to start using it.
                    </p>
                </div>

                <ButtonLink href="/auth/sign-in" className="w-full">
                    Sign in
                </ButtonLink>
            </div>
        )
    }

    return (
        <div className="space-y-5">
            <div>
                <h1 className="text-lg font-semibold tracking-tight">
                    Check your email
                </h1>
                <p className="mt-1.5 text-sm leading-relaxed text-muted-foreground">
                    We sent a link to{" "}
                    <span className="text-foreground">{email}</span>. Opening it
                    confirms the address, and this page will notice.
                </p>
            </div>

            <ButtonLink
                href="/auth/sign-in"
                variant="outline"
                className="w-full"
            >
                I have confirmed it
            </ButtonLink>

            <p className="text-xs text-muted-foreground">
                Not there?{" "}
                <button
                    type="button"
                    className="text-foreground underline-offset-4 hover:underline"
                    disabled={resend.isPending}
                    onClick={() => resend.mutate()}
                >
                    {resend.isPending ? "Sending…" : "Send it again"}
                </button>
                {resend.isSuccess ? ". Sent." : ""} Or{" "}
                <Link
                    href="/auth/sign-in"
                    className="text-foreground underline-offset-4 hover:underline"
                >
                    sign in
                </Link>{" "}
                with a different address.
            </p>
        </div>
    )
}
