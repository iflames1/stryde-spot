"use client"

import { useQuery } from "@tanstack/react-query"
import { strydes } from "@/lib/api"
import { StrydeCard } from "@/components/strydes/stryde-card"
import { StrydeListSkeleton } from "@/components/states/loading"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"
import { ButtonLink } from "@/components/ui/button-link"

/**
 * The newest work, fetched on the client.
 *
 * Public and unauthenticated: a visitor should see real listings before deciding
 * whether to make an account, and an empty marketing page would be a poor
 * argument.
 */
export function RecentWork() {
    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["strydes", "recent"],
        // Open Strydes only: the section is called "recently published" and sits on
        // a page arguing that the listed work is available now.
        queryFn: () =>
            strydes.search({ limit: 6, sort: "newest", status: "open" }),
    })

    if (isPending) return <StrydeListSkeleton count={3} />

    if (error)
        return <ErrorState error={error} onRetry={() => void refetch()} />

    if (!data || data.data.length === 0) {
        return (
            <EmptyState
                title="No Strydes are open yet"
                description="When a project publishes a Stryde it will appear here."
                action={
                    <ButtonLink
                        href="/auth/sign-up"
                        variant="outline"
                        size="sm"
                    >
                        Publish the first one
                    </ButtonLink>
                }
            />
        )
    }

    return (
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
            {data.data.map((stryde) => (
                <StrydeCard key={stryde.id} stryde={stryde} />
            ))}
        </div>
    )
}
