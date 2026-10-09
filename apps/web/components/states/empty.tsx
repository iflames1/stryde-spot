import type { ReactNode } from "react"
import { cn } from "@/lib/utils"

/**
 * Nothing here.
 *
 * Three different reasons for an empty list read very differently to a person,
 * and conflating them is the usual reason a product feels like it is hiding
 * something: there is nothing yet, nothing matches what was asked for, or the
 * viewer has not been given access. The caller picks.
 */
export function EmptyState({
    title,
    description,
    action,
    className,
}: {
    title: string
    description?: string
    action?: ReactNode
    className?: string
}) {
    return (
        <div
            className={cn(
                "flex flex-col items-center justify-center gap-3 rounded-lg border border-dashed border-border px-6 py-14 text-center",
                className
            )}
        >
            <div className="space-y-1.5">
                <p className="text-sm font-medium text-foreground">{title}</p>
                {description ? (
                    <p className="mx-auto max-w-md text-sm text-muted-foreground">
                        {description}
                    </p>
                ) : null}
            </div>
            {action}
        </div>
    )
}
