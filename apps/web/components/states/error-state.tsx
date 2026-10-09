"use client"

import { ApiError } from "@/lib/api"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

/**
 * Something went wrong.
 *
 * A refusal the API described is shown as it described it, because the message
 * was written for this reader. Anything else says so plainly and offers to try
 * again rather than showing a status code.
 */
export function ErrorState({
    error,
    onRetry,
    className,
}: {
    error: unknown
    onRetry?: () => void
    className?: string
}) {
    const { title, detail } = describe(error)

    return (
        <div
            className={cn(
                "flex flex-col items-center justify-center gap-3 rounded-lg border border-border px-6 py-12 text-center",
                className
            )}
        >
            <div className="space-y-1.5">
                <p className="text-sm font-medium text-foreground">{title}</p>
                <p className="mx-auto max-w-md text-sm text-muted-foreground">
                    {detail}
                </p>
            </div>

            {onRetry ? (
                <Button variant="outline" size="sm" onClick={onRetry}>
                    Try again
                </Button>
            ) : null}
        </div>
    )
}

function describe(error: unknown): { title: string; detail: string } {
    if (error instanceof ApiError) {
        if (error.status === 404) {
            return {
                title: "Not found",
                detail: "That is not here, or you do not have access to it.",
            }
        }

        return { title: "That did not work", detail: error.message }
    }

    return {
        title: "Something went wrong",
        detail: "We could not load this. Try again in a moment.",
    }
}
