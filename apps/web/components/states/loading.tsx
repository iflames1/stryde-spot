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
        <div className="space-y-3 rounded-lg border border-border p-4">
            <div className="flex items-center gap-2">
                <Skeleton className="h-5 w-20" />
                <Skeleton className="h-5 w-16" />
            </div>
            <Skeleton className="h-5 w-3/4" />
            <Skeleton className="h-4 w-full" />
            <Skeleton className="h-4 w-2/3" />
            <div className="flex items-center justify-between pt-1">
                <Skeleton className="h-4 w-24" />
                <Skeleton className="h-4 w-16" />
            </div>
        </div>
    )
}

export function StrydeListSkeleton({ count = 6 }: { count?: number }) {
    return (
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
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
