"use client"

import { useQuery } from "@tanstack/react-query"
import { organizations, strydes } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { StrydeCard } from "@/components/strydes/stryde-card"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"

/**
 * An organization.
 *
 * Its public face: what it is, and everything it currently has open. Membership
 * is not shown here — who is on a team is the team's business, and the API
 * refuses that list to anybody else.
 */
export function OrganizationView({ slug }: { slug: string }) {
    const token = useAuthToken()

    const organization = useQuery({
        queryKey: ["organization", slug],
        queryFn: () => organizations.get(slug, { token }),
    })

    const work = useQuery({
        queryKey: ["organization", slug, "strydes"],
        queryFn: () =>
            strydes.search({
                organization_id: organization.data?.id,
                limit: 30,
            }),
        enabled: organization.data !== undefined,
    })

    if (organization.isPending) {
        return (
            <div className="space-y-6">
                <Skeleton className="h-8 w-56" />
                <Skeleton className="h-16 w-full" />
                <Skeleton className="h-40 w-full" />
            </div>
        )
    }

    if (organization.error) {
        return (
            <ErrorState
                error={organization.error}
                onRetry={() => void organization.refetch()}
            />
        )
    }

    const data = organization.data
    const open = work.data?.data ?? []

    return (
        <div className="space-y-10">
            <header className="space-y-2">
                <h1 className="text-2xl font-semibold tracking-tight">
                    {data.name}
                </h1>
                {data.description ? (
                    <p className="max-w-2xl text-sm text-muted-foreground">
                        {data.description}
                    </p>
                ) : null}
            </header>

            <section className="space-y-4">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    Open work
                </h2>

                {work.isPending ? (
                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        {Array.from({ length: 3 }).map((_, index) => (
                            <Skeleton key={index} className="h-40 w-full" />
                        ))}
                    </div>
                ) : open.length === 0 ? (
                    <EmptyState title="Nothing open right now" />
                ) : (
                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        {open.map((stryde) => (
                            <StrydeCard key={stryde.id} stryde={stryde} />
                        ))}
                    </div>
                )}
            </section>
        </div>
    )
}
