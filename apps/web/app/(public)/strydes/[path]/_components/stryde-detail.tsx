"use client"

import { useState } from "react"
import { useQuery } from "@tanstack/react-query"
import { strydes } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { useStrydeLive } from "@/lib/use-stryde-live"
import { StrydeDetailSkeleton } from "@/components/states/loading"
import { ErrorState } from "@/components/states/error-state"
import { StrydeHeader } from "./stryde-header"
import { StrydeRequirements } from "./stryde-requirements"
import { StrydeActions } from "./stryde-actions"
import { StrydeTimeline } from "./stryde-timeline"
import { StrydeAside } from "./stryde-aside"
import { StrydeSubmissions } from "./stryde-submissions"
import { SubmitWorkDialog } from "./stryde-submit-form"
import { ParticipationRequests } from "./participation-requests"
import { StrydeEscrow } from "./stryde-escrow"
import { StrydeDraftRequirements } from "./stryde-draft-requirements"

/**
 * One Stryde.
 *
 * Readable without an account. What the viewer may do is taken from the API's
 * own `viewer` and `available_triggers` rather than recomputed here.
 */
export function StrydeDetail({ reference }: { reference: string }) {
    const token = useAuthToken()
    const [submitting, setSubmitting] = useState(false)

    const {
        data: stryde,
        isPending,
        error,
        refetch,
    } = useQuery({
        queryKey: ["stryde", reference, token ? "signed-in" : "anonymous"],
        queryFn: () => strydes.get(reference, { token }),
        // The stream pushes changes; this is the fallback when a connection
        // cannot be held open.
        refetchInterval: 15_000,
    })

    useStrydeLive(stryde?.id)

    const { data: requirements } = useQuery({
        queryKey: ["stryde", reference, "requirements"],
        queryFn: () => strydes.requirements(stryde!.id),
        enabled: stryde !== undefined,
    })

    const { data: participationStatus } = useQuery({
        queryKey: ["stryde", reference, "participation", token],
        queryFn: () => strydes.participationStatus(stryde!.id, token),
        enabled: stryde !== undefined && token !== null,
    })

    const { data: timeline } = useQuery({
        queryKey: ["stryde", reference, "timeline"],
        queryFn: () => strydes.timeline(stryde!.id, { token, limit: 25 }),
        enabled: stryde !== undefined,
    })

    if (isPending) return <StrydeDetailSkeleton />
    if (error)
        return <ErrorState error={error} onRetry={() => void refetch()} />

    // Delivered work is between the contributor and the reviewers. The API
    // refuses the history to anyone else, so asking on behalf of a visitor would
    // be a request made to be refused.
    const seesSubmissions =
        stryde.viewer.is_contributor || stryde.viewer.can_review

    const canSubmit =
        stryde.status === "open" &&
        stryde.slots_remaining > 0 &&
        !stryde.viewer.is_contributor &&
        (stryde.application_mode === "open" ||
            participationStatus === "approved")

    const canRequestParticipation =
        stryde.status === "open" &&
        stryde.slots_remaining > 0 &&
        !stryde.viewer.is_contributor &&
        stryde.application_mode === "approval_required" &&
        participationStatus !== "approved"

    return (
        <div className="grid gap-8 lg:grid-cols-[minmax(0,1fr)_320px] lg:items-start">
            <div className="min-w-0 space-y-8 lg:col-start-1 lg:row-start-1">
                <StrydeHeader stryde={stryde} />

                <StrydeActions
                    stryde={stryde}
                    onSubmitWork={
                        canSubmit ? () => setSubmitting(true) : undefined
                    }
                    onRequestParticipation={
                        canRequestParticipation ? stryde.id : undefined
                    }
                    participationStatus={participationStatus}
                />

                <StrydeDraftRequirements
                    stryde={stryde}
                    requirementCount={requirements?.data.length}
                />

                <StrydeEscrow stryde={stryde} />
            </div>

            <StrydeAside
                stryde={stryde}
                className="lg:col-start-2 lg:row-span-2 lg:row-start-1"
            />

            <div className="min-w-0 space-y-8 lg:col-start-1 lg:row-start-2">
                {stryde.description ? (
                    <section className="space-y-2">
                        <h2 className="text-base font-semibold tracking-[-0.01em]">
                            About this work
                        </h2>
                        <div className="text-sm whitespace-pre-wrap text-muted-foreground">
                            {stryde.description}
                        </div>
                    </section>
                ) : null}

                <StrydeRequirements requirements={requirements?.data ?? []} />

                {stryde.application_mode === "approval_required" &&
                stryde.viewer.can_review ? (
                    <ParticipationRequests strydeId={stryde.id} />
                ) : null}

                {seesSubmissions ? (
                    <StrydeSubmissions
                        stryde={stryde}
                        onSubmitWork={
                            canSubmit ? () => setSubmitting(true) : undefined
                        }
                    />
                ) : null}

                <StrydeTimeline entries={timeline?.data ?? []} />
            </div>

            <SubmitWorkDialog
                strydeId={stryde.id}
                requirements={requirements?.data ?? []}
                open={submitting}
                onOpenChange={setSubmitting}
            />
        </div>
    )
}
