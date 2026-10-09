import { cn } from "@/lib/utils"
import { SITE_NAME } from "@/lib/seo"

/**
 * The mark and the name.
 *
 * The mark is inlined rather than loaded as an image so it inherits
 * `currentColor`: one file serves the header, the footer and the favicon-adjacent
 * places, and the accent lives in CSS rather than baked into the asset. It is the
 * same path as `public/logo.svg`, which exists for the cases that need a file.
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
 * The mark itself: two interlocking brackets, which is a stride.
 *
 * `aria-hidden` because the wordmark beside it already names the product, and a
 * decorative glyph read aloud is noise.
 */
export function Mark({ className }: { className?: string }) {
    return (
        <svg
            viewBox="0 0 1000 1000"
            fill="currentColor"
            aria-hidden
            className={className}
        >
            <path d="M587.604 367H500V387C529.81 387 559.328 392.871 586.869 404.279C614.41 415.687 639.435 432.407 660.514 453.486C681.593 474.565 698.313 499.59 709.721 527.131C721.129 554.672 727 584.19 727 614C727 643.81 721.129 673.328 709.721 700.869C698.313 728.41 681.593 753.435 660.514 774.514C639.435 795.593 614.41 812.313 586.869 823.721C560.252 834.746 531.789 840.598 503 840.979V841H343L406.396 634H500V614C470.19 614 440.672 608.129 413.131 596.721C385.59 585.313 360.565 568.593 339.486 547.514C318.407 526.435 301.687 501.41 290.279 473.869C278.871 446.328 273 416.81 273 387C273 357.19 278.871 327.672 290.279 300.131C301.687 272.59 318.407 247.565 339.486 226.486C360.565 205.407 385.59 188.687 413.131 177.279C437.897 167.021 464.262 161.24 491 160.179V160H651L587.604 367Z" />
        </svg>
    )
}
