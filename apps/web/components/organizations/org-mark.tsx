import { cn } from "@/lib/utils"

/**
 * An organization's mark.
 *
 * An avatar rather than a logo, because most organizations have no logo and a
 * grey placeholder repeated down a list is noise. The mark is deterministic: the
 * same name always gets the same tone, so a reader starts recognizing
 * organizations before they finish reading the names.
 */

const TONES = [
    "bg-primary/12 text-primary",
    "bg-tone-good/12 text-tone-good",
    "bg-tone-attention/12 text-tone-attention",
    "bg-tone-warn/12 text-tone-warn",
    "bg-secondary text-secondary-foreground",
]

const SIZES = {
    sm: "size-6 rounded-md text-[0.625rem]",
    md: "size-8 rounded-lg text-xs",
    lg: "size-11 rounded-xl text-sm",
}

export function OrgMark({
    name,
    size = "md",
    className,
}: {
    name: string
    size?: keyof typeof SIZES
    className?: string
}) {
    const initials = name
        .split(/\s+/)
        .filter(Boolean)
        .slice(0, 2)
        .map((word) => word[0])
        .join("")
        .toUpperCase()

    let hash = 0
    for (const character of name) {
        hash = (hash * 31 + character.codePointAt(0)!) % 1_000_003
    }

    return (
        <span
            aria-hidden
            className={cn(
                "inline-flex shrink-0 items-center justify-center font-semibold",
                SIZES[size],
                TONES[hash % TONES.length],
                className
            )}
        >
            {initials || "?"}
        </span>
    )
}
