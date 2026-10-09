"use client"

import { useState } from "react"
import Link from "next/link"
import { useMutation } from "@tanstack/react-query"
import { ApiError, auth } from "@/lib/api"
import { WalletSignIn } from "./wallet-sign-in"
import { GoogleSignIn } from "./google-sign-in"
import { AuthDivider } from "./auth-shell"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

/**
 * Creating an account.
 *
 * Deliberately not signed in on success. The API sends a confirmation link and
 * the account has to be confirmed before it can create work, so pretending the
 * person is fully set up would be a lie the next screen has to correct.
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
        return (
            <div className="space-y-4">
                <div className="rounded-lg border border-border bg-muted/40 px-4 py-3 text-sm">
                    <p className="font-medium">Check your email</p>
                    <p className="mt-1 text-muted-foreground">
                        We sent a confirmation link to{" "}
                        <span className="text-foreground">{email}</span>. Follow
                        it to finish setting up.
                    </p>
                </div>

                <p className="text-sm text-muted-foreground">
                    You can{" "}
                    <Link
                        href="/auth/sign-in"
                        className="text-foreground hover:underline"
                    >
                        sign in
                    </Link>{" "}
                    straight away. Confirming the address is what lets you
                    publish work.
                </p>
            </div>
        )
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
                            How you appear on work you take on.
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

            <p className="text-xs text-muted-foreground">
                Signing up with a wallet creates an account owned by that
                address. You can add an email later.
            </p>
        </div>
    )
}
