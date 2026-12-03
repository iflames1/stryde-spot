"use client"

import { useState } from "react"
import { useMutation, useQuery } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, auth } from "@/lib/api"
import { useAuthActions, useAuthToken, useAuthUser } from "@/stores/auth-store"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { PageContainer } from "@/components/layout/page-container"
import { Button } from "@/components/ui/button"
import { Badge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Separator } from "@/components/ui/separator"
import { Skeleton } from "@/components/ui/skeleton"
import { WalletSignIn } from "@/app/(public)/auth/_components/wallet-sign-in"
import { relativeTime } from "@/lib/format"
import { ConnectedAccounts } from "./connected-accounts"
import Link from "next/link"

/** Account settings: who you are, how you sign in, and the wallets you own. */
export function SettingsView() {
    const user = useAuthUser()
    return (
        <PageContainer width="form" className="py-10">
            <header className="mb-8 space-y-1.5">
                <h1 className="text-2xl font-semibold tracking-tight">
                    Settings
                </h1>
                <p className="text-sm text-muted-foreground">
                    Your account, the ways you sign in, and the accounts you
                    have connected for verification.
                </p>
                {user ? (
                    <Link
                        href={`/u/${user.handle}`}
                        className="inline-block text-sm font-medium underline-offset-4 hover:underline"
                    >
                        Edit public profile
                    </Link>
                ) : null}
            </header>

            <Tabs defaultValue="sign-in">
                <TabsList>
                    <TabsTrigger value="sign-in">Sign-in methods</TabsTrigger>
                    <TabsTrigger value="connections">Connected</TabsTrigger>
                    <TabsTrigger value="wallets">Wallets</TabsTrigger>
                    <TabsTrigger value="sessions">Devices</TabsTrigger>
                </TabsList>

                <TabsContent value="sign-in" className="pt-6">
                    <IdentitySettings />
                </TabsContent>
                <TabsContent value="connections" className="pt-6">
                    <ConnectedAccounts />
                </TabsContent>
                <TabsContent value="wallets" className="pt-6">
                    <WalletSettings />
                </TabsContent>
                <TabsContent value="sessions" className="pt-6">
                    <SessionSettings />
                </TabsContent>
            </Tabs>
        </PageContainer>
    )
}

function IdentitySettings() {
    const token = useAuthToken()
    const user = useAuthUser()
    const [currentPassword, setCurrentPassword] = useState("")
    const [newPassword, setNewPassword] = useState("")
    const [confirmPassword, setConfirmPassword] = useState("")

    const { data, isPending, refetch } = useQuery({
        queryKey: ["identities"],
        queryFn: () => auth.identities(token ?? ""),
        enabled: token !== null,
    })

    const identities = data ?? []
    const hasPassword = identities.some(
        (identity) => identity.provider === "password"
    )
    const passwordsMatch =
        newPassword.length > 0 && newPassword === confirmPassword

    const setPassword = useMutation({
        mutationFn: () =>
            auth.setPassword(token ?? "", {
                ...(hasPassword ? { current_password: currentPassword } : {}),
                new_password: newPassword,
            }),
        onSuccess: async () => {
            await refetch()
            setCurrentPassword("")
            setNewPassword("")
            setConfirmPassword("")
            toast.success(
                hasPassword
                    ? "Password updated. Other devices have been signed out."
                    : "Password sign-in added."
            )
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not save your password."
            )
        },
    })

    const unlink = useMutation({
        mutationFn: (id: string) => auth.unlinkIdentity(token ?? "", id),
        onSuccess: async () => {
            await refetch()
            toast.success("Removed.")
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not remove it."
            )
        },
    })

    if (isPending) return <Skeleton className="h-32 w-full" />

    return (
        <div className="space-y-4">
            <ul className="divide-y divide-border rounded-lg border border-border">
                {identities.map((identity) => (
                    <li
                        key={identity.id}
                        className="flex items-center justify-between gap-4 px-4 py-3"
                    >
                        <div>
                            <p className="text-sm font-medium capitalize">
                                {identity.provider}
                            </p>
                            <p className="text-xs text-muted-foreground">
                                {identity.label ?? "No address recorded"}
                            </p>
                        </div>

                        <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => unlink.mutate(identity.id)}
                            disabled={
                                identities.length <= 1 || unlink.isPending
                            }
                            title={
                                identities.length <= 1
                                    ? "This is your only way to sign in"
                                    : undefined
                            }
                        >
                            Remove
                        </Button>
                    </li>
                ))}
            </ul>

            <p className="text-xs text-muted-foreground">
                Removing every way to sign in is not possible: an account nobody
                can reach cannot be recovered.
            </p>

            <section className="space-y-4 rounded-lg border border-border p-4 sm:p-5">
                <div className="space-y-1">
                    <h3 className="text-sm font-semibold">
                        {hasPassword
                            ? "Update password"
                            : "Add password sign-in"}
                    </h3>
                    <p className="text-xs text-muted-foreground">
                        {hasPassword
                            ? "Changing your password signs out your other devices."
                            : "Use your verified account email and this password to sign in."}
                    </p>
                </div>

                <form
                    className="space-y-4"
                    onSubmit={(event) => {
                        event.preventDefault()
                        setPassword.mutate()
                    }}
                >
                    {hasPassword ? (
                        <div className="space-y-1.5">
                            <Label htmlFor="current-password">
                                Current password
                            </Label>
                            <Input
                                id="current-password"
                                type="password"
                                autoComplete="current-password"
                                required
                                value={currentPassword}
                                onChange={(event) =>
                                    setCurrentPassword(event.target.value)
                                }
                            />
                        </div>
                    ) : !user?.email_verified ? (
                        <p
                            className="text-sm text-muted-foreground"
                            role="status"
                        >
                            Verify your account email before adding password
                            sign-in.
                        </p>
                    ) : null}

                    <div className="space-y-1.5">
                        <Label htmlFor="new-password">New password</Label>
                        <Input
                            id="new-password"
                            type="password"
                            autoComplete="new-password"
                            minLength={12}
                            maxLength={256}
                            required
                            value={newPassword}
                            onChange={(event) =>
                                setNewPassword(event.target.value)
                            }
                        />
                        <p className="text-xs text-muted-foreground">
                            Use at least 12 characters.
                        </p>
                    </div>

                    <div className="space-y-1.5">
                        <Label htmlFor="confirm-password">
                            Confirm new password
                        </Label>
                        <Input
                            id="confirm-password"
                            type="password"
                            autoComplete="new-password"
                            maxLength={256}
                            required
                            value={confirmPassword}
                            aria-invalid={
                                confirmPassword.length > 0 && !passwordsMatch
                            }
                            onChange={(event) =>
                                setConfirmPassword(event.target.value)
                            }
                        />
                        {confirmPassword.length > 0 && !passwordsMatch ? (
                            <p
                                className="text-xs text-destructive"
                                role="alert"
                            >
                                The passwords do not match.
                            </p>
                        ) : null}
                    </div>

                    <Button
                        type="submit"
                        disabled={
                            newPassword.length < 12 ||
                            !passwordsMatch ||
                            (hasPassword && !currentPassword) ||
                            (!hasPassword && !user?.email_verified) ||
                            setPassword.isPending
                        }
                    >
                        {setPassword.isPending
                            ? "Saving…"
                            : hasPassword
                              ? "Update password"
                              : "Add password"}
                    </Button>
                </form>
            </section>
        </div>
    )
}

function WalletSettings() {
    const token = useAuthToken()

    const { data, isPending, refetch } = useQuery({
        queryKey: ["wallets"],
        queryFn: () => auth.wallets(token ?? ""),
        enabled: token !== null,
    })

    const setPrimary = useMutation({
        mutationFn: (id: string) => auth.setPrimaryWallet(token ?? "", id),
        onSuccess: async () => {
            await refetch()
            toast.success("That wallet is now primary.")
        },
    })

    const remove = useMutation({
        mutationFn: (id: string) => auth.removeWallet(token ?? "", id),
        onSuccess: async () => {
            await refetch()
            toast.success("Removed.")
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not remove it."
            )
        },
    })

    if (isPending) return <Skeleton className="h-32 w-full" />

    const wallets = data ?? []

    return (
        <div className="space-y-5">
            {wallets.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                    No wallets linked. A wallet is only needed to sign in with
                    one, or to receive a reward.
                </p>
            ) : (
                <ul className="divide-y divide-border rounded-lg border border-border">
                    {wallets.map((wallet) => (
                        <li
                            key={wallet.id}
                            className="flex items-center justify-between gap-4 px-4 py-3"
                        >
                            <div className="min-w-0">
                                <div className="flex items-center gap-2">
                                    <p className="font-mono text-sm">
                                        {wallet.short_address}
                                    </p>
                                    {wallet.is_primary ? (
                                        <Badge variant="secondary">
                                            Primary
                                        </Badge>
                                    ) : null}
                                </div>
                                <p className="text-xs text-muted-foreground">
                                    linked {relativeTime(wallet.created_at)}
                                </p>
                            </div>

                            <div className="flex shrink-0 gap-1">
                                {!wallet.is_primary ? (
                                    <Button
                                        variant="ghost"
                                        size="sm"
                                        onClick={() =>
                                            setPrimary.mutate(wallet.id)
                                        }
                                    >
                                        Make primary
                                    </Button>
                                ) : null}
                                <Button
                                    variant="ghost"
                                    size="sm"
                                    onClick={() => remove.mutate(wallet.id)}
                                >
                                    Remove
                                </Button>
                            </div>
                        </li>
                    ))}
                </ul>
            )}

            <Separator />

            <div className="space-y-2">
                <p className="text-sm font-medium">Link a wallet</p>
                <p className="text-xs text-muted-foreground">
                    You will sign a message to prove the wallet is yours. It
                    costs nothing and sends no transaction.
                </p>

                <div className="max-w-sm">
                    <WalletSignIn
                        purpose="link_wallet"
                        onLinked={() => void refetch()}
                    />
                </div>
            </div>
        </div>
    )
}

function SessionSettings() {
    const token = useAuthToken()
    const { clear } = useAuthActions()

    const { data, isPending, refetch } = useQuery({
        queryKey: ["sessions"],
        queryFn: () => auth.sessions(token ?? ""),
        enabled: token !== null,
    })

    const revoke = useMutation({
        mutationFn: (id: string) => auth.revokeSession(token ?? "", id),
        onSuccess: async () => {
            await refetch()
            toast.success("Signed out of that device.")
        },
    })

    const revokeAll = useMutation({
        mutationFn: () => auth.revokeAllSessions(token ?? ""),
        onSuccess: () => {
            clear()
            toast.success("Signed out everywhere.")
        },
    })

    if (isPending) return <Skeleton className="h-32 w-full" />

    return (
        <div className="space-y-4">
            <ul className="divide-y divide-border rounded-lg border border-border">
                {(data ?? []).map((session) => (
                    <li
                        key={session.id}
                        className="flex items-center justify-between gap-4 px-4 py-3"
                    >
                        <div className="min-w-0">
                            <div className="flex items-center gap-2">
                                <p className="truncate text-sm">
                                    {session.user_agent ?? "Unknown device"}
                                </p>
                                {session.current ? (
                                    <Badge variant="secondary">
                                        This device
                                    </Badge>
                                ) : null}
                            </div>
                            <p className="text-xs text-muted-foreground">
                                started {relativeTime(session.created_at)}
                            </p>
                        </div>

                        {!session.current ? (
                            <Button
                                variant="ghost"
                                size="sm"
                                onClick={() => revoke.mutate(session.id)}
                            >
                                Sign out
                            </Button>
                        ) : null}
                    </li>
                ))}
            </ul>

            <Button
                variant="outline"
                onClick={() => revokeAll.mutate()}
                disabled={revokeAll.isPending}
            >
                Sign out everywhere
            </Button>
        </div>
    )
}
