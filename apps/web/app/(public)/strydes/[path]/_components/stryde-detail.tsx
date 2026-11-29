"use client"

import { useState } from "react"
import { useQuery } from "@tanstack/react-query"
import { strydes } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { StrydeDetailSkeleton } from "@/components/states/loading"
import { ErrorState } from "@/components/states/error-state"
import { StrydeHeader } from "./stryde-header"
import { StrydeRequirements } from "./stryde-requirements"
import { StrydeActions } from "./stryde-actions"
import { StrydeTimeline } from "./stryde-timeline"
import { StrydeAside } from "./stryde-aside"
import { StrydeApplications } from "./stryde-applications"
import { StrydeSubmissions } from "./stryde-submissions"
import { SubmitWorkDialog } from "./stryde-submit-form"
import { StrydeEscrow } from "./stryde-escrow"
import { StrydeDraftRequirements } from "./stryde-draft-requirements"

/**
 * One Stryde.
 *
 * Readable without an account. What the viewer may do is taken from the API's
 * own `viewer` and `available_triggers` rather than recomputed here: the backend
 * owns the rules, and a second opinion in the browser is a second thing to keep
 * in step.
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
    })

    const { data: requirements } = useQuery({
        queryKey: ["stryde", reference, "requirements"],
        queryFn: () => strydes.requirements(stryde!.id),
        enabled: stryde !== undefined,
    })

    const { data: timeline } = useQuery({
        queryKey: ["stryde", reference, "timeline"],
        // The timeline route takes the Stryde's id. Handing it the short path
        // was a 400 on every page load, and the section below rendered empty.
        queryFn: () => strydes.timeline(stryde!.id, { token, limit: 25 }),
        enabled: stryde !== undefined,
    })

    if (isPending) return <StrydeDetailSkeleton />
    if (error)
        return <ErrorState error={error} onRetry={() => void refetch()} />

    // Delivered work is between the contributor and the reviewers. The API
    // refuses the history to anyone else, so asking for it on behalf of a
    // visitor would be a request made to be refused.
    const seesSubmissions =
        stryde.viewer.is_assignee || stryde.viewer.can_review

    return (
        <div className="grid gap-8 lg:grid-cols-[minmax(0,1fr)_320px] lg:items-start">
            <div className="min-w-0 space-y-8 lg:col-start-1 lg:row-start-1">
                <StrydeHeader stryde={stryde} />

                <StrydeActions
                    stryde={stryde}
                    onSubmitWork={
                        stryde.viewer.is_assignee
                            ? () => setSubmitting(true)
                            : undefined
                    }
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

                {seesSubmissions ? (
                    <StrydeSubmissions
                        stryde={stryde}
                        requirements={requirements?.data ?? []}
                        onSubmitWork={() => setSubmitting(true)}
                    />
                ) : null}

                {stryde.viewer.can_edit ||
                stryde.available_triggers.includes("assign") ? (
                    <StrydeApplications strydeId={stryde.id} />
                ) : null}

                <StrydeTimeline entries={timeline?.data ?? []} />
            </div>

            <SubmitWorkDialog
                strydeId={stryde.id}
                requirements={requirements?.data ?? []}
                open={submitting}
                onOpenChange={setSubmitting}
                resubmitting={stryde.status === "changes_requested"}
            />
        </div>
    )
}
