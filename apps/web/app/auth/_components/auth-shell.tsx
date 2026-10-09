import Link from "next/link"
import { SITE_NAME } from "@/lib/seo"

/**
 * The frame around every auth screen.
 *
 * Narrow and centred, with one clear thing to do. Auth pages are where somebody
 * is most likely to give up, so nothing competes for attention.
 */
export function AuthShell({
    title,
    description,
    children,
    footer,
}: {
    title: string
    description?: string
    children: React.ReactNode
    footer?: React.ReactNode
}) {
    return (
        <div className="mx-auto flex min-h-[calc(100svh-3.5rem)] max-w-md flex-col justify-center px-4 py-12">
            <Link
                href="/"
                className="mb-8 text-sm font-semibold tracking-tight"
            >
                {SITE_NAME}
            </Link>

            <div className="space-y-1.5">
                <h1 className="text-xl font-semibold tracking-tight">
                    {title}
                </h1>
                {description ? (
                    <p className="text-sm text-muted-foreground">
                        {description}
                    </p>
                ) : null}
            </div>

            <div className="mt-6">{children}</div>

            {footer ? (
                <div className="mt-6 text-sm text-muted-foreground">
                    {footer}
                </div>
            ) : null}
        </div>
    )
}

/** A divider with a word in it, for between sign-in methods. */
export function AuthDivider({ label = "or" }: { label?: string }) {
    return (
        <div className="relative">
            <div className="absolute inset-0 flex items-center">
                <span className="w-full border-t border-border" />
            </div>
            <div className="relative flex justify-center">
                <span className="bg-background px-2 text-xs text-muted-foreground">
                    {label}
                </span>
            </div>
        </div>
    )
}
