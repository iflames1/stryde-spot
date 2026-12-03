"use client"

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, strydes } from "@/lib/api"
import type { ParticipationRequest as ParticipationRequestData } from "@/lib/api/strydes"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import Link from "next/link"
import { relativeTime } from "@/lib/format"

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
            {!isPending && data ? (
                <ParticipationRequestTabs
                    requests={data}
                    decisionPending={decision.isPending}
                    onDecision={(requestId, approved) =>
                        decision.mutate({ requestId, approved })
                    }
                />
            ) : null}
        </section>
    )
}

function ParticipationRequestTabs({
    requests,
    decisionPending,
    onDecision,
}: {
    requests: ParticipationRequestData[]
    decisionPending: boolean
    onDecision: (requestId: string, approved: boolean) => void
}) {
    const pending = requests.filter((request) => request.status === "pending")
    const approved = requests.filter((request) => request.status === "approved")
    const rejected = requests.filter((request) => request.status === "rejected")

    return (
        <Tabs defaultValue="pending" className="w-full">
            <TabsList className="grid h-auto w-full grid-cols-3 sm:w-fit sm:min-w-80">
                <TabsTrigger value="pending">
                    Pending <span>({pending.length})</span>
                </TabsTrigger>
                <TabsTrigger value="approved">
                    Approved <span>({approved.length})</span>
                </TabsTrigger>
                <TabsTrigger value="rejected">
                    Rejected <span>({rejected.length})</span>
                </TabsTrigger>
            </TabsList>
            {(["pending", "approved", "rejected"] as const).map((status) => {
                const byStatus = { pending, approved, rejected }[status]
                return (
                    <TabsContent
                        key={status}
                        value={status}
                        className="space-y-2 pt-3"
                    >
                        {byStatus.length === 0 ? (
                            <p className="py-3 text-sm text-muted-foreground">
                                No {status} participation requests.
                            </p>
                        ) : (
                            byStatus.map((request) => (
                                <article
                                    key={request.id}
                                    className="flex flex-col gap-3 rounded-lg border border-border p-3 sm:flex-row sm:items-center sm:justify-between sm:p-4"
                                >
                                    <div className="min-w-0 space-y-2">
                                        <Link
                                            href={`/u/${encodeURIComponent(request.contributor_handle)}`}
                                            className="flex min-w-0 items-center gap-3 rounded-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                                        >
                                            <Avatar className="size-10">
                                                {request.avatar_url ? (
                                                    <AvatarImage
                                                        src={request.avatar_url}
                                                        alt=""
                                                    />
                                                ) : null}
                                                <AvatarFallback>
                                                    {request.contributor_name
                                                        .split(" ")
                                                        .map((part) => part[0])
                                                        .join("")
                                                        .slice(0, 2)
                                                        .toUpperCase()}
                                                </AvatarFallback>
                                            </Avatar>
                                            <span className="min-w-0">
                                                <span className="block truncate text-sm font-medium">
                                                    {request.contributor_name}
                                                </span>
                                                <span className="block truncate text-xs text-muted-foreground">
                                                    @
                                                    {request.contributor_handle}
                                                </span>
                                            </span>
                                        </Link>
                                        <p className="text-xs text-muted-foreground">
                                            Requested{" "}
                                            {relativeTime(request.created_at)}
                                        </p>
                                        {request.message ? (
                                            <p className="text-sm whitespace-pre-wrap text-muted-foreground">
                                                {request.message}
                                            </p>
                                        ) : null}
                                    </div>
                                    {status !== "approved" ? (
                                        <div className="flex shrink-0 justify-end gap-2">
                                            {status === "pending" ? (
                                                <Button
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={decisionPending}
                                                    onClick={() =>
                                                        onDecision(
                                                            request.id,
                                                            false
                                                        )
                                                    }
                                                >
                                                    Reject
                                                </Button>
                                            ) : null}
                                            <Button
                                                size="sm"
                                                disabled={decisionPending}
                                                onClick={() =>
                                                    onDecision(request.id, true)
                                                }
                                            >
                                                Approve
                                            </Button>
                                        </div>
                                    ) : null}
                                </article>
                            ))
                        )}
                    </TabsContent>
                )
            })}
        </Tabs>
    )
}
