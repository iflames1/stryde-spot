"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { strydes, type StrydeSummary } from "@/lib/api"
import { Skeleton } from "@/components/ui/skeleton"
import { StatusBadge } from "@/components/strydes/status-badge"
import { rewardLabel } from "@/lib/format"
import { cn } from "@/lib/utils"

/**
 * The live board beside the headline.
 *
 * Real listings, fetched from the API, rather than a mockup of them. Two reasons,
 * and the second is the one that matters: a mockup is a claim about the product,
 * and this is the product. A visitor sees actual open work before deciding
 * whether to make an account, which is also why the page needs no sign-in to be
 * worth looking at.
 *
 * It degrades honestly. On a failure it says nothing rather than showing invented
 * rows, because a fabricated listing is the one thing this panel must never do.
 */
export function HeroBoard() {
    const { data, isPending, error } = useQuery({
        queryKey: ["strydes", "hero"],
        queryFn: () =>
            strydes.search({ limit: 4, sort: "newest", status: "open" }),
        staleTime: 60_000,
    })

    const open = data?.data ?? []

    return (
        <div className="relative">
            {/* A single soft wash behind the panel, tinted to the accent. It is
                decoration, so it sits behind everything and takes no pointer
                events. */}
            <div
                aria-hidden
                className="pointer-events-none absolute -inset-6 -z-10 rounded-[2rem] bg-primary/4 blur-2xl"
            />

            <div className="overflow-hidden rounded-2xl border border-border bg-card shadow-sm">
                <header className="flex items-center gap-2 border-b border-border px-4 py-3">
                    <span
                        aria-hidden
                        data-live
                        className="size-1.5 rounded-full bg-tone-live"
                    />
                    <p className="text-sm font-medium">Open right now</p>

                    {!isPending && !error ? (
                        <span
                            data-numeric
                            className="ml-auto text-xs text-muted-foreground"
                        >
                            {open.length === 0
                                ? "none yet"
                                : `${data?.page.has_more ? "more than " : ""}${open.length} listed`}
                        </span>
                    ) : null}
                </header>

                <div className="divide-y divide-border">
                    {isPending ? (
                        <BoardSkeleton />
                    ) : error ? (
                        <p className="px-4 py-8 text-center text-sm text-muted-foreground">
                            The listings could not be loaded just now.
                        </p>
                    ) : open.length === 0 ? (
                        <p className="px-4 py-8 text-center text-sm text-muted-foreground">
                            Nothing is open at this moment. Projects publish new
                            work here as it comes up.
                        </p>
                    ) : (
                        open.map((stryde) => (
                            <BoardRow key={stryde.id} stryde={stryde} />
                        ))
                    )}
                </div>

                <footer className="border-t border-border px-4 py-3">
                    <Link
                        href="/strydes"
                        className="text-sm font-medium text-primary transition-opacity hover:opacity-80"
                    >
                        Browse everything
                    </Link>
                </footer>
            </div>
        </div>
    )
}

function BoardRow({ stryde }: { stryde: StrydeSummary }) {
    const reward = rewardLabel(stryde.reward)

    return (
        <Link
            href={`/strydes/${stryde.id}`}
            className={cn(
                "block px-4 py-3 transition-colors",
                "hover:bg-secondary/60 focus-visible:bg-secondary/60"
            )}
        >
            <div className="flex items-start justify-between gap-3">
                <p className="line-clamp-2 text-sm font-medium text-balance">
                    {stryde.title}
                </p>
                <StatusBadge
                    status={stryde.status}
                    className="mt-0.5 shrink-0"
                />
            </div>

            <div className="mt-1.5 flex items-center gap-2 text-xs text-muted-foreground">
                <span className="truncate">{stryde.organization_name}</span>
                {reward !== "No reward" ? (
                    <>
                        <span aria-hidden className="text-border">
                            /
                        </span>
                        <span
                            data-numeric
                            className="shrink-0 font-medium text-foreground"
                        >
                            {reward}
                        </span>
                    </>
                ) : null}
            </div>
        </Link>
    )
}

/** Rows shaped like the real ones, so the layout does not jump when they land. */
function BoardSkeleton() {
    return (
        <>
            {[0, 1, 2].map((row) => (
                <div key={row} className="space-y-2 px-4 py-3.5">
                    <Skeleton className="h-4 w-4/5" />
                    <Skeleton className="h-3 w-2/5" />
                </div>
            ))}
        </>
    )
}
