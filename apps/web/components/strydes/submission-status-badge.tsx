import { cn } from "@/lib/utils"
import type { SubmissionStatus } from "@/lib/api"
import { submissionStatusLabel } from "@/lib/format"

/**
 * The state of one delivered revision.
 *
 * Distinct from `StatusBadge`, which reports the Stryde's status. The two differ
 * while a revision is under review, and a contributor tracking their own work
 * cares about the revision.
 */
export function SubmissionStatusBadge({
    status,
    className,
}: {
    status: SubmissionStatus
    className?: string
}) {
    const pending = status === "submitted"

    return (
        <span
            className={cn(
                "inline-flex items-center gap-1.5 rounded-full border border-transparent px-2 py-0.5 text-xs font-medium",
                status === "approved" && "bg-chart-3/20 text-foreground",
                status === "changes_requested" &&
                    "bg-destructive/10 text-destructive",
                status === "rejected" && "bg-muted text-muted-foreground",
                (status === "superseded" || pending) &&
                    "bg-muted text-muted-foreground",
                className
            )}
        >
            {pending ? (
                <span
                    aria-hidden
                    className="size-1.5 animate-pulse rounded-full bg-chart-4"
                />
            ) : null}
            {submissionStatusLabel(status)}
        </span>
    )
}
