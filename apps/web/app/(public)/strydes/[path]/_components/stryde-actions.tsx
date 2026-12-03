"use client"

import { useState } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import Link from "next/link"
import { ApiError, strydes, type StrydeView, type Trigger } from "@/lib/api"
import { useAuthToken, useIsSignedIn } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Textarea } from "@/components/ui/textarea"
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from "@/components/ui/dialog"

/**
 * The lifecycle controls for a Stryde.
 *
 * The buttons come from `available_triggers`, which the API computed for this
 * actor. The browser does not decide who may publish or pause; it offers what it
 * was told is available and the API refuses anything else.
 */
export function StrydeActions({
    stryde,
    onSubmitWork,
    onRequestParticipation,
    participationStatus,
}: {
    stryde: StrydeView
    /** Present for a signed-in contributor while the Stryde takes submissions. */
    onSubmitWork?: () => void
    onRequestParticipation?: string
    participationStatus?: string | null
}) {
    const token = useAuthToken()
    const signedIn = useIsSignedIn()
    const queryClient = useQueryClient()
    const requestParticipation = useMutation({
        mutationFn: () =>
            strydes.requestParticipation(
                onRequestParticipation ?? "",
                token ?? ""
            ),
        onSuccess: async () => {
            await queryClient.invalidateQueries({ queryKey: ["stryde"] })
            await queryClient.invalidateQueries({
                queryKey: ["stryde", stryde.path, "participation", token],
            })
            toast.success("Participation request sent.")
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not send the request."
            ),
    })

    if (!signedIn) {
        return (
            <div className="rounded-lg border border-border bg-muted/40 px-4 py-3">
                <p className="text-sm">
                    <Link
                        href="/auth/sign-in"
                        className="font-medium text-foreground hover:underline"
                    >
                        Sign in
                    </Link>{" "}
                    <span className="text-muted-foreground">
                        to submit work and get paid.
                    </span>
                </p>
            </div>
        )
    }

    const visible = stryde.available_triggers.filter((trigger) =>
        ACTIONS.includes(trigger)
    )

    if (
        visible.length === 0 &&
        !onSubmitWork &&
        !onRequestParticipation &&
        !participationStatus
    ) {
        return null
    }

    return (
        <div className="flex flex-wrap items-center gap-2 rounded-sm border border-border bg-primary/5 px-4 py-3">
            {stryde.viewer.has_live_submission ? (
                <p className="mr-auto text-sm">
                    Your submission is with {stryde.organization_name}. You will
                    hear back here.
                </p>
            ) : null}

            {onSubmitWork ? (
                <Button size="sm" onClick={onSubmitWork}>
                    Submit work
                </Button>
            ) : null}

            {onRequestParticipation ? (
                participationStatus === "pending" ? (
                    <p className="text-sm text-muted-foreground">
                        Participation request pending
                    </p>
                ) : (
                    <Button
                        size="sm"
                        variant="outline"
                        onClick={() => requestParticipation.mutate()}
                        disabled={requestParticipation.isPending}
                    >
                        {requestParticipation.isPending
                            ? "Sending request…"
                            : participationStatus === "rejected"
                              ? "Request again"
                              : "Request to participate"}
                    </Button>
                )
            ) : null}

            {visible.map((trigger) => (
                <TransitionButton
                    key={trigger}
                    stryde={stryde}
                    trigger={trigger}
                    token={token}
                />
            ))}
        </div>
    )
}

/**
 * The triggers offered as buttons.
 *
 * Deliberately short. Cancelling is a refund and lives in the escrow panel,
 * where the wallet is already connected.
 */
const ACTIONS: Trigger[] = ["publish", "pause", "resume"]

const LABELS: Partial<Record<Trigger, string>> = {
    publish: "Publish",
    pause: "Pause submissions",
    resume: "Resume submissions",
}

export function TransitionButton({
    stryde,
    trigger,
    token,
    label,
}: {
    stryde: StrydeView
    trigger: Trigger
    token: string | null
    label?: string
}) {
    const queryClient = useQueryClient()
    const [open, setOpen] = useState(false)
    const [note, setNote] = useState("")

    const mutation = useMutation({
        mutationFn: () =>
            strydes.transition(
                stryde.id,
                trigger,
                stryde.version,
                token ?? "",
                note || undefined
            ),
        onSuccess: async () => {
            setOpen(false)
            setNote("")
            await queryClient.invalidateQueries({ queryKey: ["stryde"] })
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            toast.success("Done.")
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError ? error.message : "That did not work."
            ),
    })

    const text = label ?? LABELS[trigger] ?? trigger

    return (
        <>
            <Button
                size="sm"
                variant="outline"
                onClick={() => setOpen(true)}
                disabled={mutation.isPending}
            >
                {text}
            </Button>

            <Dialog open={open} onOpenChange={setOpen}>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>{text}</DialogTitle>
                        <DialogDescription>
                            {trigger === "pause"
                                ? "New submissions stop immediately. Work already delivered can still be decided."
                                : "This changes what contributors can do next."}
                        </DialogDescription>
                    </DialogHeader>

                    <Textarea
                        value={note}
                        onChange={(event) => setNote(event.target.value)}
                        placeholder="Anything worth recording (optional)"
                        rows={3}
                    />

                    <DialogFooter>
                        <Button variant="ghost" onClick={() => setOpen(false)}>
                            Cancel
                        </Button>
                        <Button
                            onClick={() => mutation.mutate()}
                            disabled={mutation.isPending}
                        >
                            {mutation.isPending ? "Working…" : text}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </>
    )
}
