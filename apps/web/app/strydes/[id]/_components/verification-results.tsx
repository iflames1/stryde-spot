"use client"

import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import {
    ApiError,
    verification,
    type ConditionResult,
    type VerificationReport,
    type VerificationStatus,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { verificationTone, toneClasses, toneDot } from "@/lib/status"
import { humanise, relativeTime } from "@/lib/format"
import { cn } from "@/lib/utils"

/**
 * What the checks concluded, condition by condition.
 *
 * The brief asks for four outcomes and for the contributor to be told which
 * passed and what to do about the rest, so this leads with the verdict but never
 * hides the detail: a summary that said "2 of 3 passed" without saying which would
 * leave somebody re-reading their own submission to work out what to fix.
 *
 * `inconclusive` is presented as neither good nor bad. It is the state that most
 * needs explaining, because it is the one a contributor cannot fix by working
 * harder.
 */
export function VerificationResults({
    report,
    submissionId,
}: {
    report: VerificationReport
    submissionId: string
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const retry = useMutation({
        mutationFn: () => verification.reverify(submissionId, token ?? ""),
        onSuccess: async () => {
            await queryClient.invalidateQueries({ queryKey: ["submissions"] })
            const fresh = (
                queryClient.getQueryData(["submissions"]) as
                    | { data?: { verification?: VerificationReport | null }[] }
                    | undefined
            )?.data?.[0]?.verification

            if (fresh?.status === "pending") {
                toast.message("Checking again", {
                    description: "The results will appear here when they land.",
                })
            } else {
                toast.success("Checked again.")
            }
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "That check could not be run again."
            ),
    })

    const retryable = report.conditions.some(
        (condition) => condition.retryable && condition.status !== "passed"
    )

    return (
        <div className="space-y-3 rounded-xl border border-border bg-card p-4">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <p className="text-sm font-medium">{verdict(report)}</p>

                {retryable ? (
                    <Button
                        variant="ghost"
                        size="sm"
                        className="ml-auto"
                        onClick={() => retry.mutate()}
                        disabled={retry.isPending || !token}
                    >
                        {retry.isPending ? "Checking…" : "Check again"}
                    </Button>
                ) : null}
            </div>

            {report.status === "pending" ? (
                <p className="text-xs text-muted-foreground">
                    The checks run against the providers, which takes a moment.
                    This page will show the results when they are in.
                </p>
            ) : null}

            {/* A queued check has no results yet, which is a state worth naming
                rather than an empty list with nothing under it. */}
            {report.conditions.length === 0 && report.status !== "pending" ? (
                <p className="text-xs text-muted-foreground">
                    No conditions were recorded for this Stryde.
                </p>
            ) : null}

            <ul className="space-y-2">
                {report.conditions.map((condition) => (
                    <ConditionRow
                        key={condition.requirement_id}
                        condition={condition}
                    />
                ))}
            </ul>
        </div>
    )
}

/** The one line above the detail. Says what happened, not how many of what. */
function verdict(report: VerificationReport): string {
    switch (report.status) {
        case "requirements_met":
            return "Every requirement was met."
        case "requirements_unmet":
            return report.conditions.filter((c) => c.status === "failed")
                .length === 1
                ? "One requirement was not met."
                : "Some requirements were not met."
        case "manual_review":
            return "A person will decide this one."
        case "pending":
            return "Being checked."
        case "not_run":
            return "Not checked."
    }
}

function ConditionRow({ condition }: { condition: ConditionResult }) {
    const tone = verificationTone(condition.status)

    return (
        <li className="space-y-1">
            <div className="flex flex-wrap items-center gap-2">
                <span
                    className={cn(
                        "inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-xs font-medium",
                        toneClasses(tone)
                    )}
                >
                    <span
                        aria-hidden
                        data-live={
                            condition.status === "pending" ? "" : undefined
                        }
                        className={cn("size-1.5 rounded-full", toneDot(tone))}
                    />
                    {label(condition.status)}
                </span>

                <span className="text-sm">{humanise(condition.method)}</span>

                <span className="ml-auto text-xs text-muted-foreground">
                    <time dateTime={condition.observed_at}>
                        {relativeTime(condition.observed_at)}
                    </time>
                    {/* Naming the attempt number matters when a check was retried:
                        it tells a reader this is the latest answer, not the first. */}
                    {condition.attempt > 1
                        ? ` / attempt ${condition.attempt}`
                        : ""}
                </span>
            </div>

            {condition.reason ? (
                <p className="pl-1 text-xs text-muted-foreground">
                    {condition.reason}
                </p>
            ) : null}
        </li>
    )
}

function label(status: VerificationStatus): string {
    switch (status) {
        case "passed":
            return "Passed"
        case "failed":
            return "Not met"
        case "inconclusive":
            return "Could not tell"
        case "pending":
            return "Checking"
    }
}
