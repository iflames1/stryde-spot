import Link from "next/link"
import { cn } from "cn"
import { buttonVariants } from "@/components/ui/button"
import type { VariantProps } from "class-variance-authority"

/**
 * A link that looks like a button.
 *
 * A plain anchor wearing the button's styling, rather than a button wrapping a
 * link. Base UI's button takes over the click for its own purposes, and a link
 * rendered through it stops navigating: the element carried the right href and
 * the click did nothing, which is invisible in markup and only shows up when
 * somebody tries to use it.
 *
 * An anchor is also the honest element. It goes somewhere, so assistive
 * technology should announce it as a link, and a button semantically means "this
 * does something here".
 */
export function ButtonLink({
    href,
    children,
    className,
    variant = "default",
    size = "default",
    ...props
}: React.ComponentProps<typeof Link> &
    VariantProps<typeof buttonVariants>) {
    return (
        <Link
            href={href}
            data-slot="button"
            className={cn(buttonVariants({ variant, size, className }))}
            {...props}
        >
            {children}
        </Link>
    )
}
