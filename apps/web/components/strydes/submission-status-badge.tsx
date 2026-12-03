import { cn } from "@/lib/utils"
import type { SubmissionStatus, SubmissionVerification } from "@/lib/api"
import { submissionStatusLabel } from "@/lib/format"
import { submissionTone, toneClasses, toneDot } from "@/lib/status"

/**
 * The state of one delivery.
 *
 * Distinct from `StatusBadge`, which reports the Stryde's status. The
 * verification verdict refines "submitted" into checking, waiting, or unmet.
 */
export function SubmissionStatusBadge({
    status,
    verification,
    className,
}: {
    status: SubmissionStatus
    verification?: SubmissionVerification | null
    className?: string
}) {
    const tone = submissionTone(status)

    return (
        <span
            className={cn(
                "inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-medium whitespace-nowrap",
                toneClasses(tone),
                className
            )}
        >
            <span
                aria-hidden
                data-live={status === "submitted" ? "" : undefined}
                className={cn("size-1.5 rounded-full", toneDot(tone))}
            />
            {submissionStatusLabel(status, verification)}
        </span>
    )
}
