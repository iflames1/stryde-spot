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
 * present but secondary, because it matters once the work looks interesting.
 *
 * The whole card lifts a pixel on hover rather than only changing a border. It is
 * a small thing and it is the difference between a list of rows and a list of
 * things you can pick up.
 */
export function StrydeCard({
    stryde,
    className,
}: {
    stryde: StrydeSummary
    className?: string
}) {
    const deadline = deadlineLabel(stryde.deadline_at)
    const open = stryde.status === "open"

    return (
        <Link
            href={`/strydes/${stryde.path}`}
            className={cn(
                "group relative flex flex-col gap-4 rounded-xl border border-border bg-card p-5",
                "transition-[transform,border-color,box-shadow] duration-200",
                "hover:-translate-y-0.5 hover:border-foreground/20 hover:shadow-sm",
                "active:translate-y-0",
                // An open Stryde gets a hairline of the accent down its edge, so
                // the ones you can act on separate from the ones you cannot
                // without a reader having to parse fifteen badges.
                open &&
                    "before:absolute before:inset-y-5 before:left-0 before:w-px before:rounded-full before:bg-primary/60",
                className
            )}
        >
            <div className="flex items-center justify-between gap-2">
                <StatusBadge status={stryde.status} />
                <KindLabel kind={stryde.kind} />
            </div>

            <div className="space-y-2">
                <h3 className="font-medium text-balance text-foreground">
                    {stryde.title}
                </h3>
                {stryde.summary ? (
                    <p className="line-clamp-2 text-sm text-muted-foreground">
                        {stryde.summary}
                    </p>
                ) : null}
            </div>

            <div className="mt-auto flex items-end justify-between gap-3 pt-2">
                <div className="min-w-0 space-y-1">
                    <p className="truncate text-xs font-medium text-muted-foreground">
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
