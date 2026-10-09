"use client"

import { useQuery } from "@tanstack/react-query"
import { verification, type ConditionGroup } from "@/lib/api"
import { Skeleton } from "@/components/ui/skeleton"

/**
 * What can be checked, read from the catalog the creation flow uses.
 *
 * Fetched rather than written into the page, so this cannot advertise a kind of
 * verification that does not exist. That is the failure mode worth avoiding here:
 * a marketing claim about automatic verification that a creator then cannot
 * configure would be worse than saying nothing.
 */
export function VerificationPreview() {
    const { data, isPending, error } = useQuery({
        queryKey: ["verification", "conditions"],
        queryFn: () => verification.conditions(),
        staleTime: 300_000,
    })

    // Nothing on a failure. An empty section is better than an invented one.
    if (error) return null

    const groups = new Map<ConditionGroup, string>()
    for (const option of data?.data ?? []) {
        if (!groups.has(option.group))
            groups.set(option.group, option.group_help)
    }

    return (
        <section className="border-t border-border py-16">
            <div className="max-w-[60ch]">
                <h2 className="text-2xl font-semibold tracking-[-0.02em]">
                    Requirements that check themselves
                </h2>
                <p className="mt-1.5 text-sm text-muted-foreground">
                    A creator states what finishing the work means. Where a
                    provider can see it, StrydeSpot checks it and says which
                    requirement passed. Where nobody can, a person decides and
                    the reason is recorded.
                </p>
            </div>

            <div className="mt-10 grid gap-px overflow-hidden rounded-xl border border-border bg-border sm:grid-cols-3">
                {isPending ? (
                    <>
                        <CardSkeleton />
                        <CardSkeleton />
                        <CardSkeleton />
                    </>
                ) : (
                    [...groups.entries()].map(([group, help]) => (
                        <div key={group} className="space-y-3 bg-card p-6">
                            <h3 className="text-sm font-semibold capitalize">
                                {group === "x" ? "X" : group}
                            </h3>
                            <p className="text-sm text-muted-foreground">
                                {help}
                            </p>
                        </div>
                    ))
                )}
            </div>

            <p className="mt-6 text-sm text-muted-foreground">
                One account, connected once, reused by every Stryde that needs
                it.
            </p>
        </section>
    )
}

function CardSkeleton() {
    return (
        <div className="space-y-3 bg-card p-6">
            <Skeleton className="h-4 w-20" />
            <Skeleton className="h-4 w-full" />
            <Skeleton className="h-4 w-3/4" />
        </div>
    )
}
