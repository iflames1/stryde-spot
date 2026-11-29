"use client"

import { useState } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import Link from "next/link"
import {
    ApiError,
    strydes,
    type StrydeStatus,
    type StrydeView,
    type Trigger,
} from "@/lib/api"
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
    DialogTrigger,
} from "@/components/ui/dialog"
import { ApplyDialog } from "./apply-dialog"

/**
 * What the viewer can do here.
 *
 * The buttons come from `available_triggers`, which the API computed for this
 * actor. That is deliberate: the browser does not decide who may publish or
 * claim, it offers what it was told is available and the API refuses anything
 * else. A second implementation of the rules here would be a second thing to
 * keep in step, and the one that drifts would be the one users see.
 */
export function StrydeActions({
    stryde,
    onSubmitWork,
}: {
    stryde: StrydeView
    /** Present only for the contributor holding the work. */
    onSubmitWork?: () => void
}) {
    const token = useAuthToken()
    const signedIn = useIsSignedIn()

    // Applying is a distinct act from the lifecycle triggers, because in
    // approval-required mode there is no transition to pull — only interest to
    // record.
    const canApply =
        signedIn &&
        stryde.status === "open" &&
        stryde.application_mode !== "open" &&
        !stryde.viewer.has_applied &&
        !stryde.viewer.is_assignee

    const canClaim =
        signedIn &&
        stryde.available_triggers.includes("claim") &&
        !stryde.viewer.is_assignee

    const visible = stryde.available_triggers.filter((trigger) =>
        ACTIONS.includes(trigger)
    )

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
                        to claim or apply for this work.
                    </span>
                </p>
            </div>
        )
    }

    if (stryde.viewer.has_applied) {
        return (
            <div className="rounded-sm border border-border bg-muted/40 px-4 py-3">
                <p className="text-sm">
                    Your application is with {stryde.organization_name}. You
                    will hear back here.
                </p>
            </div>
        )
    }

    if (stryde.viewer.is_assignee) {
        return (
            <div className="flex flex-wrap items-center gap-2 rounded-sm border border-border bg-primary/5 px-4 py-3">
                <p className="mr-auto text-sm">This Stryde is yours.</p>

                {/* Absent while a revision is under review: one may wait at a
                    time, so the button would only produce a refusal. */}
                {onSubmitWork &&
                (stryde.status === "in_progress" ||
                    stryde.status === "changes_requested") ? (
                    <Button size="sm" onClick={onSubmitWork}>
                        {stryde.status === "changes_requested"
                            ? "Send a revision"
                            : "Submit work"}
                    </Button>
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

    if (!canApply && !canClaim && visible.length === 0) {
        return null
    }

    return (
        <div className="flex flex-wrap items-center gap-2">
            {canClaim ? (
                <TransitionButton
                    stryde={stryde}
                    trigger="claim"
                    token={token}
                    variant="default"
                    label="Claim this Stryde"
                />
            ) : null}

            {canApply ? <ApplyDialog strydeId={stryde.id} /> : null}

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
 * Deliberately a short list. The lifecycle has more transitions than a
 * contributor-facing page should show, and the rest are either automatic or
 * belong to a review flow that has its own screen.
 *
 * `submit` is absent because delivering work is a form rather than a button
 * press — it needs a summary and whatever evidence backs it — and the API
 * refuses it without those. Requesting changes, approving and rejecting are
 * likewise part of the review panel below the work, not the header.
 */
const ACTIONS: Trigger[] = [
    "publish",
    "pause",
    "resume",
    "start",
    "unassign",
    "cancel",
]

const LABELS: Partial<Record<Trigger, string>> = {
    publish: "Publish",
    pause: "Pause",
    resume: "Reopen",
    start: "Start work",
    unassign: "Give back",
    cancel: "Cancel",
}

/** Triggers that need a reason, because the consequence is not obvious. */
const NEEDS_CONFIRMATION: Trigger[] = ["cancel", "unassign"]

export function TransitionButton({
    stryde,
    trigger,
    token,
    variant = "outline",
    label,
}: {
    stryde: StrydeView
    trigger: Trigger
    token: string | null
    variant?: "default" | "outline" | "ghost" | "destructive"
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
        onSuccess: async (updated) => {
            setOpen(false)
            setNote("")
            await queryClient.invalidateQueries({
                queryKey: ["stryde"],
            })
            // The lists show the state too, so they are refreshed as well.
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            toast.success(successMessage(trigger, updated.status))
        },
        onError: (error) => {
            // A version conflict means somebody else moved it; reloading is the
            // fix, and saying so is more useful than a generic failure.
            if (
                error instanceof ApiError &&
                error.code === "version_conflict"
            ) {
                void queryClient.invalidateQueries({
                    queryKey: ["stryde"],
                })
            }
            toast.error(
                error instanceof ApiError ? error.message : "That did not work."
            )
        },
    })

    const text = label ?? LABELS[trigger] ?? trigger

    if (!NEEDS_CONFIRMATION.includes(trigger)) {
        return (
            <Button
                variant={variant}
                size="sm"
                onClick={() => mutation.mutate()}
                disabled={mutation.isPending}
            >
                {mutation.isPending ? "Working…" : text}
            </Button>
        )
    }

    return (
        <Dialog open={open} onOpenChange={setOpen}>
            <DialogTrigger
                render={
                    <Button
                        variant={variant === "default" ? "outline" : variant}
                        size="sm"
                        disabled={mutation.isPending}
                    />
                }
            >
                {text}
            </DialogTrigger>

            <DialogContent>
                <DialogHeader>
                    <DialogTitle>{text}?</DialogTitle>
                    <DialogDescription>
                        {trigger === "cancel"
                            ? "The work is withdrawn. Any contributor holding it loses the assignment."
                            : "The work returns to the pool and somebody else can take it on."}
                    </DialogDescription>
                </DialogHeader>

                <div className="space-y-2">
                    <label htmlFor="note" className="text-sm font-medium">
                        Reason{" "}
                        <span className="font-normal text-muted-foreground">
                            (optional, shown in the history)
                        </span>
                    </label>
                    <Textarea
                        id="note"
                        value={note}
                        onChange={(event) => setNote(event.target.value)}
                        placeholder="Anything the next person should know"
                        rows={3}
                    />
                </div>

                <DialogFooter>
                    <Button variant="ghost" onClick={() => setOpen(false)}>
                        Keep it
                    </Button>
                    <Button
                        variant="destructive"
                        onClick={() => mutation.mutate()}
                        disabled={mutation.isPending}
                    >
                        {mutation.isPending ? "Working…" : text}
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    )
}

function successMessage(trigger: Trigger, status?: StrydeStatus): string {
    switch (trigger) {
        case "publish":
            // A rewarded Stryde is not offered yet. Saying it was would be the
            // small lie that makes the empty board confusing.
            return status === "pending_funding"
                ? "Published. Fund the reward and it opens to contributors."
                : "Published. Contributors can find it now."
        case "claim":
            return "It is yours."
        case "start":
            return "Marked as started."
        case "submit":
            return "Submitted for review."
        case "pause":
            return "Paused. Nobody new can take it on."
        case "resume":
            return "Open again."
        case "unassign":
            return "Handed back."
        case "cancel":
            return "Cancelled."
        default:
            return "Done."
    }
}
