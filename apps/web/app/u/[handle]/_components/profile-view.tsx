"use client"

import { useQuery } from "@tanstack/react-query"
import { users } from "@/lib/api"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"
import { formatDate } from "@/lib/format"

/**
 * A public profile.
 *
 * Only what the API publishes: no email, no platform role, no wallet addresses.
 * A profile is what somebody has chosen to tell people about themselves.
 */
export function ProfileView({ handle }: { handle: string }) {
    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["profile", handle],
        queryFn: () => users.profile(handle),
    })

    if (isPending) {
        return (
            <div className="space-y-4">
                <Skeleton className="size-16 rounded-full" />
                <Skeleton className="h-6 w-40" />
                <Skeleton className="h-4 w-full" />
            </div>
        )
    }

    if (error)
        return <ErrorState error={error} onRetry={() => void refetch()} />

    const initials = data.display_name
        .split(" ")
        .map((part) => part[0])
        .join("")
        .slice(0, 2)
        .toUpperCase()

    return (
        <div className="space-y-6">
            <header className="flex items-start gap-4">
                <Avatar className="size-16">
                    {data.avatar_url ? (
                        <AvatarImage src={data.avatar_url} alt="" />
                    ) : null}
                    <AvatarFallback>{initials}</AvatarFallback>
                </Avatar>

                <div className="space-y-1">
                    <h1 className="text-xl font-semibold tracking-tight">
                        {data.display_name}
                    </h1>
                    <p className="text-sm text-muted-foreground">
                        @{data.handle}
                    </p>
                </div>
            </header>

            {data.bio ? (
                <p className="text-sm whitespace-pre-wrap text-muted-foreground">
                    {data.bio}
                </p>
            ) : null}

            <p className="text-xs text-muted-foreground">
                Joined {formatDate(data.created_at)}
            </p>
        </div>
    )
}
