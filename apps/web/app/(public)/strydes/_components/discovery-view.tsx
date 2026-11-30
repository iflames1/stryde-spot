"use client"

import { useMemo } from "react"
import { useInfiniteQuery } from "@tanstack/react-query"
import { strydes, type StrydeSearch } from "@/lib/api"
import {
    hasActiveFilters,
    useDiscoveryFilters,
    useFilterActions,
} from "@/stores/filters-store"
import { StrydeCard } from "@/components/strydes/stryde-card"
import { StrydeListSkeleton } from "@/components/states/loading"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"
import { Button } from "@/components/ui/button"
import { FilterBar } from "./filter-bar"

/**
 * Discovery.
 *
 * Cursor-paginated with an explicit "load more" rather than infinite scroll:
 * somebody scanning work wants to know when the list ends, and a footer that
 * never arrives makes it feel bottomless.
 */
export function DiscoveryView() {
    const filters = useDiscoveryFilters()
    const { reset } = useFilterActions()

    // The query key is derived from the filters, so a change starts a fresh
    // sequence rather than appending pages from the previous criteria.
    const query = useMemo<StrydeSearch>(
        () => ({
            q: filters.q.trim() || undefined,
            kind: filters.kind || undefined,
            status: filters.status || undefined,
            review_mode: (filters.reviewMode || undefined) as
                "manual" | "automatic" | undefined,
            has_reward: filters.hasReward || undefined,
            sort: filters.sort,
            limit: 24,
        }),
        [filters]
    )

    const {
        data,
        isPending,
        error,
        refetch,
        fetchNextPage,
        hasNextPage,
        isFetchingNextPage,
    } = useInfiniteQuery({
        queryKey: ["strydes", "discovery", query],
        queryFn: ({ pageParam, signal }) =>
            strydes.search(
                { ...query, cursor: pageParam ?? undefined },
                { signal }
            ),
        initialPageParam: null as string | null,
        getNextPageParam: (last) => last.page.next_cursor,
    })

    const results = data?.pages.flatMap((page) => page.data) ?? []

    return (
        <div className="space-y-5">
            <FilterBar />

            {isPending ? (
                <StrydeListSkeleton />
            ) : error ? (
                <ErrorState error={error} onRetry={() => void refetch()} />
            ) : results.length === 0 ? (
                hasActiveFilters(filters) ? (
                    <EmptyState
                        title="Nothing matches those filters"
                        description="Try widening them, or clear them to see everything that is open."
                        action={
                            <Button variant="outline" size="sm" onClick={reset}>
                                Clear filters
                            </Button>
                        }
                    />
                ) : (
                    <EmptyState
                        title="No work has been published yet"
                        description="When an organization publishes a Stryde, it appears here."
                    />
                )
            ) : (
                <>
                    <div className="flex items-baseline justify-between gap-4">
                        <p className="text-sm text-muted-foreground">
                            <span
                                data-numeric
                                className="font-medium text-foreground"
                            >
                                {results.length}
                                {hasNextPage ? "+" : ""}
                            </span>{" "}
                            {results.length === 1 && !hasNextPage
                                ? "Stryde"
                                : "Strydes"}
                        </p>

                        <p className="text-xs text-muted-foreground">
                            {filters.sort === "deadline"
                                ? "Soonest due first"
                                : "Newest first"}
                        </p>
                    </div>

                    <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
                        {results.map((stryde) => (
                            <StrydeCard key={stryde.id} stryde={stryde} />
                        ))}
                    </div>

                    {hasNextPage ? (
                        <div className="flex justify-center pt-2">
                            <Button
                                variant="outline"
                                onClick={() => void fetchNextPage()}
                                disabled={isFetchingNextPage}
                            >
                                {isFetchingNextPage ? "Loading…" : "Load more"}
                            </Button>
                        </div>
                    ) : null}
                </>
            )}
        </div>
    )
}
