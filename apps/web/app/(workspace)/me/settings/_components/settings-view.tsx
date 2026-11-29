"use client"

import { useState } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, auth } from "@/lib/api"
import { useAuthToken, useAuthUser, useAuthActions } from "@/stores/auth-store"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { PageContainer } from "@/components/layout/page-container"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Badge } from "@/components/ui/badge"
import { Separator } from "@/components/ui/separator"
import { Skeleton } from "@/components/ui/skeleton"
import { WalletSignIn } from "@/app/(public)/auth/_components/wallet-sign-in"
import { relativeTime } from "@/lib/format"
import { ConnectedAccounts } from "./connected-accounts"

/** Account settings: who you are, how you sign in, and the wallets you own. */
export function SettingsView() {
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
            </header>

            <Tabs defaultValue="profile">
                <TabsList>
                    <TabsTrigger value="profile">Profile</TabsTrigger>
                    <TabsTrigger value="sign-in">Sign-in methods</TabsTrigger>
                    <TabsTrigger value="connections">Connected</TabsTrigger>
                    <TabsTrigger value="wallets">Wallets</TabsTrigger>
                    <TabsTrigger value="sessions">Devices</TabsTrigger>
                </TabsList>

                <TabsContent value="profile" className="pt-6">
                    <ProfileSettings />
                </TabsContent>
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

function ProfileSettings() {
    const user = useAuthUser()
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const { setUser } = useAuthActions()

    const [displayName, setDisplayName] = useState(user?.display_name ?? "")
    const [bio, setBio] = useState(user?.bio ?? "")

    const save = useMutation({
        mutationFn: () =>
            auth.updateMe(token ?? "", {
                display_name: displayName,
                bio,
            }),
        onSuccess: async (updated) => {
            setUser(updated)
            await queryClient.invalidateQueries({ queryKey: ["profile"] })
            toast.success("Saved.")
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError ? error.message : "Could not save."
            )
        },
    })

    if (!user) return <Skeleton className="h-40 w-full" />

    return (
        <form
            className="space-y-4"
            onSubmit={(event) => {
                event.preventDefault()
                save.mutate()
            }}
        >
            <div className="space-y-1.5">
                <Label>Handle</Label>
                <Input value={`@${user.handle}`} disabled />
                <p className="text-xs text-muted-foreground">
                    Your handle identifies you in links and cannot be changed
                    yet.
                </p>
            </div>

            <div className="space-y-1.5">
                <Label htmlFor="display-name">Display name</Label>
                <Input
                    id="display-name"
                    value={displayName}
                    onChange={(event) => setDisplayName(event.target.value)}
                />
            </div>

            <div className="space-y-1.5">
                <Label htmlFor="bio">About</Label>
                <Input
                    id="bio"
                    value={bio}
                    onChange={(event) => setBio(event.target.value)}
                    placeholder="What you work on"
                />
            </div>

            {user.email ? (
                <div className="space-y-1.5">
                    <Label>Email</Label>
                    <div className="flex items-center gap-2">
                        <Input value={user.email} disabled />
                        {user.email_verified ? (
                            <Badge variant="secondary">Confirmed</Badge>
                        ) : (
                            <Badge variant="destructive">Not confirmed</Badge>
                        )}
                    </div>
                    {!user.email_verified ? (
                        <p className="text-xs text-muted-foreground">
                            Confirming your address is what lets you publish
                            work.
                        </p>
                    ) : null}
                </div>
            ) : null}

            <Button type="submit" disabled={save.isPending}>
                {save.isPending ? "Saving…" : "Save"}
            </Button>
        </form>
    )
}

function IdentitySettings() {
    const token = useAuthToken()

    const { data, isPending, refetch } = useQuery({
        queryKey: ["identities"],
        queryFn: () => auth.identities(token ?? ""),
        enabled: token !== null,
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

    const identities = data ?? []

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
