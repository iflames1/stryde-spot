import { humanise } from "@/lib/format"

/**
 * What sort of work this is.
 *
 * Descriptive only — it helps somebody find the work they want, and carries no
 * rule about how the work proceeds.
 */
export function KindLabel({ kind }: { kind: string }) {
    return (
        <span className="text-xs tracking-wide text-muted-foreground uppercase">
            {humanise(kind)}
        </span>
    )
}
