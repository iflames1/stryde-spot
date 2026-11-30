import { cn } from "@/lib/utils"

/**
 * The width of a page.
 *
 * Two widths, not five. `wide` is for a surface you scan — a listing, a Stryde,
 * a dashboard, an organization — and `form` is for a single column of fields or
 * prose. Page widths drifting apart one page at a time is how a product starts to
 * feel assembled rather than designed; keeping the choice here makes the answer
 * the same everywhere.
 */
export function PageContainer({
    width = "wide",
    className,
    children,
}: {
    width?: "wide" | "form"
    className?: string
    children: React.ReactNode
}) {
    return (
        <div
            className={cn(
                "mx-auto w-full px-4",
                width === "wide" ? "max-w-6xl" : "max-w-3xl",
                className
            )}
        >
            {children}
        </div>
    )
}
