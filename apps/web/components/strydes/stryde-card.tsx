import Link from "next/link"
import type { StrydeSummary } from "@/lib/api"
import { StatusBadge } from "./status-badge"
import { KindLabel } from "./kind-label"
import { Reward } from "./reward"
import { deadlineLabel, relativeTime } from "@/lib/format"
import { cn } from "@/lib/utils"

/**
 * A Stryde in a list.
 *
 * Ordered by what somebody scanning is deciding on: what the work is, whether
 * they can take it, what it pays, and how long they have. The organization is
 * present but secondary — it matters once the work looks interesting.
 */
export function StrydeCard({
    stryde,
    className,
}: {
    stryde: StrydeSummary
    className?: string
}) {
    const deadline = deadlineLabel(stryde.deadline_at)

    return (
        <Link
            href={`/strydes/${stryde.id}`}
            className={cn(
                "group flex flex-col gap-3 rounded-lg border border-border p-4 transition-colors hover:border-foreground/25",
                className
            )}
        >
            <div className="flex items-center justify-between gap-2">
                <StatusBadge status={stryde.status} />
                <KindLabel kind={stryde.kind} />
            </div>

            <div className="space-y-1.5">
                <h3 className="text-sm font-medium text-balance text-foreground group-hover:underline">
                    {stryde.title}
                </h3>
                {stryde.summary ? (
                    <p className="line-clamp-2 text-sm text-muted-foreground">
                        {stryde.summary}
                    </p>
                ) : null}
            </div>

            <div className="mt-auto flex items-end justify-between gap-2 pt-1">
                <div className="min-w-0 space-y-0.5">
                    <p className="truncate text-xs text-muted-foreground">
                        {stryde.organization_name}
                    </p>
                    <p className="truncate text-xs text-muted-foreground">
                        {deadline ??
                            relativeTime(
                                stryde.published_at ?? stryde.deadline_at ?? ""
                            )}
                    </p>
                </div>

                <Reward reward={stryde.reward} />
            </div>
        </Link>
    )
}
