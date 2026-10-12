import { cn } from "@/lib/utils"
import { SITE_NAME } from "@/lib/seo"
import Image from "next/image"

/**
 * The mark and the name.
 *
 * The name is set in the interface font at a tight tracking rather than a
 * separate display face. A wordmark in a second typeface would be a second thing
 * to keep consistent for six letters.
 */
export function Wordmark({
    className,
    markOnly = false,
}: {
    className?: string
    markOnly?: boolean
}) {
    return (
        <span className={cn("inline-flex items-center gap-2", className)}>
            <Mark className="size-5 shrink-0" />
            {markOnly ? (
                <span className="sr-only">{SITE_NAME}</span>
            ) : (
                <span className="text-[0.9375rem] font-semibold tracking-[-0.02em]">
                    {SITE_NAME}
                </span>
            )}
        </span>
    )
}

/**
 * The decorative mark is hidden from assistive technology because the wordmark
 * beside it already names the product.
 */
export function Mark({ className }: { className?: string }) {
    return (
        <Image
            src="/logo.svg"
            alt=""
            width={1000}
            height={1000}
            aria-hidden
            className={className}
        />
    )
}
