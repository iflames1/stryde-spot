import { cn } from "@/lib/utils"
import { SITE_NAME } from "@/lib/seo"

/**
 * The mark and name are a single SVG so their proportions stay consistent.
 */
export function Wordmark({
    className,
    markOnly = false,
}: {
    className?: string
    markOnly?: boolean
}) {
    if (markOnly) {
        return (
            <span className={cn("inline-flex items-center", className)}>
                <Mark className="size-5 shrink-0" />
                <span className="sr-only">{SITE_NAME}</span>
            </span>
        )
    }

    return (
        <span className={cn("inline-flex items-center", className)}>
            <span
                aria-hidden
                className="h-8 w-[5.125rem] shrink-0 bg-primary"
                style={{
                    maskImage: "url('/word-mark.svg')",
                    maskPosition: "center",
                    maskRepeat: "no-repeat",
                    maskSize: "100% 100%",
                    WebkitMaskImage: "url('/word-mark.svg')",
                    WebkitMaskPosition: "center",
                    WebkitMaskRepeat: "no-repeat",
                    WebkitMaskSize: "100% 100%",
                }}
            />
            <span className="sr-only">{SITE_NAME}</span>
        </span>
    )
}

/**
 * The decorative mark is hidden from assistive technology because the wordmark
 * beside it already names the product.
 */
export function Mark({ className }: { className?: string }) {
    return (
        <span
            aria-hidden
            className={cn("inline-block bg-primary", className)}
            style={{
                maskImage: "url('/logo.svg')",
                maskPosition: "center",
                maskRepeat: "no-repeat",
                maskSize: "contain",
                WebkitMaskImage: "url('/logo.svg')",
                WebkitMaskPosition: "center",
                WebkitMaskRepeat: "no-repeat",
                WebkitMaskSize: "contain",
            }}
        />
    )
}
