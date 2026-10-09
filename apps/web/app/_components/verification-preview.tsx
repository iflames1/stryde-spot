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
                <h2 className="text-2xl font-semibold">
                    Requirements that check themselves
                </h2>
                <p className="mt-2 text-sm text-muted-foreground">
                    GitHub and X activity is checked the moment work is
                    delivered. Everything else is decided by a person, with the
                    reason recorded.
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
