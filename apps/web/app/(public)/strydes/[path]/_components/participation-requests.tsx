"use client"

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, strydes } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Skeleton } from "@/components/ui/skeleton"

export function ParticipationRequests({ strydeId }: { strydeId: string }) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const queryKey = ["participation-requests", strydeId]
    const { data, isPending, error } = useQuery({
        queryKey,
        queryFn: () => strydes.participationRequests(strydeId, token ?? ""),
        enabled: token !== null,
    })

    const decision = useMutation({
        mutationFn: ({
            requestId,
            approved,
        }: {
            requestId: string
            approved: boolean
        }) => strydes.decideParticipation(requestId, token ?? "", approved),
        onSuccess: async () => {
            await queryClient.invalidateQueries({ queryKey })
            toast.success("Participation request updated.")
        },
        onError: (cause) =>
            toast.error(
                cause instanceof ApiError
                    ? cause.message
                    : "Could not update the request."
            ),
    })

    return (
        <section className="space-y-3">
            <h2 className="text-base font-semibold">Participation requests</h2>
            {isPending ? <Skeleton className="h-20 w-full" /> : null}
            {error ? (
                <p className="text-sm text-destructive" role="alert">
                    Could not load participation requests.
                </p>
            ) : null}
            {!isPending && data?.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                    No requests yet.
                </p>
            ) : null}
            {data?.map((request) => (
                <article
                    key={request.id}
                    className="flex flex-wrap items-center justify-between gap-3 border-b border-border py-3"
                >
                    <div className="min-w-0">
                        <p className="text-sm font-medium">
                            {request.contributor_name}{" "}
                            <span className="font-normal text-muted-foreground">
                                @{request.contributor_handle}
                            </span>
                        </p>
                        {request.message ? (
                            <p className="mt-1 text-sm whitespace-pre-wrap text-muted-foreground">
                                {request.message}
                            </p>
                        ) : null}
                        {request.status !== "pending" ? (
                            <p className="mt-1 text-xs text-muted-foreground capitalize">
                                {request.status}
                            </p>
                        ) : null}
                    </div>
                    {request.status === "pending" ? (
                        <div className="flex gap-2">
                            <Button
                                size="sm"
                                variant="outline"
                                disabled={decision.isPending}
                                onClick={() =>
                                    decision.mutate({
                                        requestId: request.id,
                                        approved: false,
                                    })
                                }
                            >
                                Decline
                            </Button>
                            <Button
                                size="sm"
                                disabled={decision.isPending}
                                onClick={() =>
                                    decision.mutate({
                                        requestId: request.id,
                                        approved: true,
                                    })
                                }
                            >
                                Approve
                            </Button>
                        </div>
                    ) : null}
                </article>
            ))}
        </section>
    )
}
