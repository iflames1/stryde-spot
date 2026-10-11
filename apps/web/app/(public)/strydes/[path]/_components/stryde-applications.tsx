"use client"

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import {
    ApiError,
    applications,
    strydes,
    type ApplicationView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Skeleton } from "@/components/ui/skeleton"
import { EmptyState } from "@/components/states/empty"
import { relativeTime } from "@/lib/format"

/**
 * Applicants, for whoever owns the work.
 *
 * Only rendered when the API said this viewer may see it — the endpoint refuses
 * anybody else, and the list is filtered to pending first because that is what
 * needs a decision.
 */
export function StrydeApplications({ strydeId }: { strydeId: string }) {
    const token = useAuthToken()

    const { data, isPending } = useQuery({
        queryKey: ["stryde", strydeId, "applications"],
        queryFn: () => strydes.applications(strydeId, token ?? ""),
        enabled: token !== null,
    })

    if (isPending) {
        return (
            <section className="space-y-3">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    Applicants
                </h2>
                <Skeleton className="h-20 w-full" />
            </section>
        )
    }

    const pending = (data?.data ?? []).filter(
        (application) => application.status === "pending"
    )

    return (
        <section className="space-y-3">
            <h2 className="text-base font-semibold tracking-[-0.01em]">
                Applicants
                {pending.length > 0 ? (
                    <span className="ml-2 text-xs font-normal text-muted-foreground">
                        {pending.length} waiting
                    </span>
                ) : null}
            </h2>

            {pending.length === 0 ? (
                <EmptyState
                    title="Nobody is waiting"
                    description="Applicants appear here as they come in."
                />
            ) : (
                <ul className="divide-y divide-border rounded-lg border border-border">
                    {pending.map((application) => (
                        <ApplicationRow
                            key={application.id}
                            application={application}
                            strydeId={strydeId}
                        />
                    ))}
                </ul>
            )}
        </section>
    )
}

function ApplicationRow({
    application,
    strydeId,
}: {
    application: ApplicationView
    strydeId: string
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const decide = useMutation({
        mutationFn: (action: "accept" | "reject") =>
            action === "accept"
                ? applications.accept(application.id, token ?? "")
                : applications.reject(application.id, token ?? ""),
        onSuccess: async (_, action) => {
            await queryClient.invalidateQueries({
                queryKey: ["stryde", strydeId],
            })
            toast.success(
                action === "accept"
                    ? "Accepted. The work is theirs."
                    : "Declined."
            )
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError ? error.message : "That did not work."
            )
        },
    })

    return (
        <li className="space-y-3 px-4 py-3">
            <div className="flex items-start justify-between gap-4">
                <div className="min-w-0">
                    <p className="text-sm font-medium">
                        {application.applicant_display_name}
                    </p>
                    <p className="text-xs text-muted-foreground">
                        @{application.applicant_handle} ·{" "}
                        {relativeTime(application.created_at)}
                    </p>
                </div>

                <div className="flex shrink-0 gap-2">
                    <Button
                        size="sm"
                        variant="outline"
                        onClick={() => decide.mutate("reject")}
                        disabled={decide.isPending}
                    >
                        Decline
                    </Button>
                    <Button
                        size="sm"
                        onClick={() => decide.mutate("accept")}
                        disabled={decide.isPending}
                    >
                        Accept
                    </Button>
                </div>
            </div>

            {application.message ? (
                <p className="text-sm whitespace-pre-wrap text-muted-foreground">
                    {application.message}
                </p>
            ) : null}
        </li>
    )
}
