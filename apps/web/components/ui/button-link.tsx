import Link from "next/link"
import { Button } from "@/components/ui/button"

/**
 * A link that looks like a button.
 *
 * Base UI renders a button's semantics on whatever element it is given, and it
 * warns when that element is not a `<button>` — because an anchor styled as a
 * button is a link, and telling assistive technology otherwise is wrong. This
 * wrapper states that once, so no call site has to remember it and none of them
 * can get it subtly wrong.
 */
export function ButtonLink({
    href,
    children,
    ...props
}: React.ComponentProps<typeof Button> & { href: string }) {
    return (
        <Button nativeButton={false} render={<Link href={href} />} {...props}>
            {children}
        </Button>
    )
}
