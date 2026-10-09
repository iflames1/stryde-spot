"use client"

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import {
    ApiError,
    connections,
    type ConnectionProvider,
    type ConnectionView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Skeleton } from "@/components/ui/skeleton"
import { ConnectAccountButton } from "@/components/connections/connect-account"
import { connectionTone, toneClasses, toneDot } from "@/lib/status"
import { cn } from "@/lib/utils"
import { relativeTime } from "@/lib/format"

/**
 * Accounts connected for verification.
 *
 * Separate from sign-in methods, and the copy says so, because the distinction is
 * one a person has to understand to use this safely: a GitHub account connected
 * here is StrydeSpot being able to *read* your repositories, not another way to
 * log in, and disconnecting it takes nothing away from how you sign in.
 *
 * Connecting is per provider and done once. Every Stryde that needs GitHub uses
 * the same authorisation, which is what stops a contributor being asked to
 * reconnect for every piece of work they take on.
 */
export function ConnectedAccounts() {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const { data, isPending, error } = useQuery({
        queryKey: ["connections"],
        queryFn: () => connections.list(token ?? ""),
        enabled: Boolean(token),
    })

    const unlink = useMutation({
        mutationFn: (provider: ConnectionProvider) =>
            connections.unlink(provider, token ?? ""),
        onSuccess: async (_result, provider) => {
            toast.success(
                provider === "github"
                    ? "GitHub disconnected."
                    : "X disconnected."
            )
            await queryClient.invalidateQueries({ queryKey: ["connections"] })
        },
        onError: (cause) =>
            toast.error(
                cause instanceof ApiError
                    ? cause.message
                    : "That did not disconnect."
            ),
    })

    if (isPending) {
        return (
            <div className="space-y-3">
                <Skeleton className="h-20 w-full rounded-xl" />
                <Skeleton className="h-20 w-full rounded-xl" />
            </div>
        )
    }

    if (error) {
        return (
            <p className="text-sm text-muted-foreground">
                Your connected accounts could not be loaded just now.
            </p>
        )
    }

    const connected = data?.data ?? []
    const available = data?.available ?? []

    return (
        <div className="space-y-6">
            <div className="space-y-1.5">
                <p className="text-sm text-muted-foreground">
                    StrydeSpot reads your activity on these services to check
                    requirements automatically. They are not ways to sign in,
                    and disconnecting one does not affect your account.
                </p>
            </div>

            {connected.length > 0 ? (
                <ul className="space-y-3">
                    {connected.map((connection) => (
                        <ConnectionRow
                            key={connection.id}
                            connection={connection}
                            onDisconnect={() =>
                                unlink.mutate(connection.provider)
                            }
                            disconnecting={unlink.isPending}
                        />
                    ))}
                </ul>
            ) : (
                <div className="rounded-xl border border-dashed border-border px-5 py-8 text-center">
                    <p className="text-sm font-medium">Nothing connected yet</p>
                    <p className="mx-auto mt-1 max-w-sm text-sm text-muted-foreground">
                        Connect an account when a Stryde needs one, or here if
                        you would rather do it now.
                    </p>
                </div>
            )}

            {available.length > 0 ? (
                <div className="space-y-3">
                    <p className="text-sm font-medium">Available</p>
                    <ul className="space-y-3">
                        {available.map((provider) => (
                            <li
                                key={provider.provider}
                                className="flex flex-wrap items-center gap-3 rounded-xl border border-border px-5 py-4"
                            >
                                <div className="min-w-0 flex-1 space-y-1">
                                    <p className="text-sm font-medium">
                                        {provider.display_name}
                                    </p>
                                    <p className="text-xs text-muted-foreground">
                                        {provider.access_summary}
                                    </p>
                                </div>

                                <ConnectAccountButton
                                    provider={provider.provider}
                                    variant="outline"
                                    size="sm"
                                />
                            </li>
                        ))}
                    </ul>
                </div>
            ) : null}

            {connected.length === 0 && available.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                    This deployment has no verification providers configured, so
                    there is nothing to connect.
                </p>
            ) : null}
        </div>
    )
}

function ConnectionRow({
    connection,
    onDisconnect,
    disconnecting,
}: {
    connection: ConnectionView
    onDisconnect: () => void
    disconnecting: boolean
}) {
    const tone = connectionTone(connection.status)
    const name = connection.provider === "github" ? "GitHub" : "X"

    return (
        <li className="rounded-xl border border-border px-5 py-4">
            <div className="flex flex-wrap items-start gap-3">
                <div className="min-w-0 flex-1 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-2">
                        <p className="text-sm font-medium">{name}</p>
                        <span
                            className={cn(
                                "inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-xs font-medium",
                                toneClasses(tone)
                            )}
                        >
                            <span
                                aria-hidden
                                className={cn(
                                    "size-1.5 rounded-full",
                                    toneDot(tone)
                                )}
                            />
                            {connection.status === "active"
                                ? "Working"
                                : connection.status === "expired"
                                  ? "Expired"
                                  : "Revoked"}
                        </span>

                        {connection.handle ? (
                            <span className="truncate text-xs text-muted-foreground">
                                {connection.handle}
                            </span>
                        ) : null}
                    </div>

                    <p className="text-xs text-muted-foreground">
                        {connection.access_summary}
                    </p>

                    <p className="text-xs text-muted-foreground">
                        {connection.status === "active"
                            ? connection.last_verified_at
                                ? `Last used ${relativeTime(connection.last_verified_at)}`
                                : `Connected ${relativeTime(connection.connected_at)}`
                            : "Reconnect to keep using this for verification."}
                    </p>
                </div>

                <div className="flex shrink-0 items-center gap-2">
                    {connection.status !== "active" ? (
                        <ConnectAccountButton
                            provider={connection.provider}
                            label="Reconnect"
                            variant="outline"
                            size="sm"
                        />
                    ) : null}

                    <Button
                        variant="ghost"
                        size="sm"
                        onClick={onDisconnect}
                        disabled={disconnecting}
                    >
                        Disconnect
                    </Button>
                </div>
            </div>
        </li>
    )
}
