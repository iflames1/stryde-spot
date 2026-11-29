import { Skeleton } from "@/components/ui/skeleton"

/**
 * Loading placeholders.
 *
 * Each mirrors the layout of the component it replaces, so the page does not
 * jump when the content arrives. A generic spinner would be simpler and would
 * make every load feel like a reset.
 */

export function StrydeCardSkeleton() {
    return (
        <div className="flex flex-col gap-3 rounded-xl border border-border bg-card p-4">
            <div className="flex items-center justify-between gap-3">
                <div className="flex items-center gap-2">
                    <Skeleton className="size-6 rounded-md" />
                    <Skeleton className="h-3 w-24" />
                </div>
                <Skeleton className="h-4 w-12" />
            </div>
            <div className="space-y-1.5">
                <Skeleton className="h-4 w-4/5" />
                <Skeleton className="h-3.5 w-full" />
                <Skeleton className="h-3.5 w-2/3" />
            </div>
            <div className="mt-auto flex items-center gap-2 border-t border-border/70 pt-3">
                <Skeleton className="h-3 w-14" />
                <Skeleton className="h-3 w-10" />
                <Skeleton className="h-3 w-20" />
            </div>
        </div>
    )
}

export function StrydeListSkeleton({ count = 6 }: { count?: number }) {
    return (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {Array.from({ length: count }).map((_, index) => (
                <StrydeCardSkeleton key={index} />
            ))}
        </div>
    )
}

/** A detail page, mirroring the real column layout. */
export function StrydeDetailSkeleton() {
    return (
        <div className="grid gap-8 lg:grid-cols-[1fr_320px]">
            <div className="space-y-6">
                <div className="space-y-3">
                    <Skeleton className="h-5 w-32" />
                    <Skeleton className="h-8 w-3/4" />
                    <Skeleton className="h-4 w-1/2" />
                </div>
                <Skeleton className="h-40 w-full" />
            </div>
            <div className="space-y-4">
                <Skeleton className="h-32 w-full" />
                <Skeleton className="h-24 w-full" />
            </div>
        </div>
    )
}
