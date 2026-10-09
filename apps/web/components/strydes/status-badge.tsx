import { cn } from "@/lib/utils"
import type { StrydeStatus } from "@/lib/api"
import { statusLabel } from "@/lib/format"

/**
 * The status of a Stryde.
 *
 * Tone carries meaning: a status that needs the reader to act reads differently
 * from one that is simply informative, and a finished one recedes. Colour alone
 * does not carry it — the label is always present — because colour is not
 * available to everybody.
 */
export function StatusBadge({
    status,
    className,
}: {
    status: StrydeStatus
    className?: string
}) {
    const tone = toneFor(status)

    return (
        <span
            className={cn(
                "inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-xs font-medium",
                tone,
                className
            )}
        >
            <span
                aria-hidden
                className={cn("size-1.5 rounded-full", dotFor(status))}
            />
            {statusLabel(status)}
        </span>
    )
}

function toneFor(status: StrydeStatus): string {
    switch (status) {
        case "open":
            return "border-transparent bg-primary/10 text-primary"
        case "assigned":
        case "in_progress":
            return "border-transparent bg-chart-2/15 text-foreground"
        case "submitted":
        case "validating":
            return "border-transparent bg-chart-4/15 text-foreground"
        case "changes_requested":
            return "border-transparent bg-destructive/10 text-destructive"
        case "approved":
            return "border-transparent bg-chart-3/20 text-foreground"
        case "completed":
            return "border-transparent bg-muted text-muted-foreground"
        case "cancelled":
        case "expired":
        case "rejected":
            return "border-transparent bg-muted text-muted-foreground"
        case "disputed":
            return "border-transparent bg-destructive/10 text-destructive"
        case "payment_pending":
            return "border-transparent bg-chart-4/20 text-foreground"
        case "paused":
        case "draft":
            return "border-border bg-transparent text-muted-foreground"
    }
}

function dotFor(status: StrydeStatus): string {
    switch (status) {
        case "open":
            return "bg-primary"
        case "in_progress":
        case "assigned":
            return "bg-chart-2"
        case "changes_requested":
        case "disputed":
            return "bg-destructive"
        case "approved":
            return "bg-chart-3"
        default:
            return "bg-muted-foreground"
    }
}
