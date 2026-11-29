import { cn } from "@/lib/utils"

/**
 * The heading of a page in the workspace.
 *
 * One shape for every page that has a title, a sentence explaining it, and
 * actions: the reader learns where to look once. Wrapping on small screens is
 * part of the shape rather than something each caller has to remember.
 */
export function PageHeader({
    title,
    description,
    actions,
    className,
}: {
    title: string
    description?: string
    actions?: React.ReactNode
    className?: string
}) {
    return (
        <header
            className={cn(
                "flex flex-wrap items-end justify-between gap-x-6 gap-y-4",
                className
            )}
        >
            <div className="max-w-[62ch] min-w-0 space-y-1.5">
                <h1 className="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-balance">
                    {title}
                </h1>
                {description ? (
                    <p className="text-sm text-pretty text-muted-foreground">
                        {description}
                    </p>
                ) : null}
            </div>

            {actions ? (
                <div className="flex shrink-0 items-center gap-2">
                    {actions}
                </div>
            ) : null}
        </header>
    )
}
