import { cn } from "@/lib/utils"
import type { StrydeStatus } from "@/lib/api"
import { statusLabel } from "@/lib/format"
import { strydeTone, toneClasses, toneDot } from "@/lib/status"

/**
 * The status of a Stryde.
 *
 * Tone carries the meaning and the label states it: a status that needs the
 * reader to act reads differently from one that is merely informative, and a
 * finished one recedes. Colour never carries it alone, because colour is not
 * available to everybody.
 *
 * `live` pulses. That is the one animation in the product that is not a
 * transition, and it is here because "open, and you could take this on" is the
 * single most useful thing on a page to notice.
 */
export function StatusBadge({
    status,
    className,
}: {
    status: StrydeStatus
    className?: string
}) {
    const tone = strydeTone(status)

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
                data-live={tone === "live" ? "" : undefined}
                className={cn("size-1.5 rounded-full", toneDot(tone))}
            />
            {statusLabel(status)}
        </span>
    )
}
