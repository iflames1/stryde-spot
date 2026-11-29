"use client"

import { useState } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import {
    ApiError,
    submissions,
    type RequirementView,
    type ReviewDecision,
    type StrydeView,
    type SubmissionView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { Separator } from "@/components/ui/separator"
import { SubmissionStatusBadge } from "@/components/strydes/submission-status-badge"
import { EmptyState } from "@/components/states/empty"
import { Markdown } from "@/components/markdown/markdown"
import { VerificationResults } from "./verification-results"
import { ErrorState } from "@/components/states/error-state"
import { Skeleton } from "@/components/ui/skeleton"
import {
    evidenceKindLabel,
    formatDate,
    relativeTime,
    reviewDecisionLabel,
} from "@/lib/format"

/**
 * The work delivered against a Stryde, and the decisions on it.
 *
 * Only rendered for the contributor holding the work and for the people who
 * judge it — the API refuses the history to anyone else, so asking on behalf of
 * a visitor would be a request made to be refused.
 *
 * Every revision is kept rather than replaced, so a change request is read
 * beside the revision it was made against. That is the difference between a
 * contributor knowing what to fix and being told to try again.
 */
export function StrydeSubmissions({
    stryde,
    requirements,
    onSubmitWork,
}: {
    stryde: StrydeView
    requirements: RequirementView[]
    onSubmitWork: () => void
}) {
    const token = useAuthToken()

    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["submissions", stryde.id],
        queryFn: () => submissions.list(stryde.id, { token, limit: 50 }),
        enabled: Boolean(token),
    })

    const revisions = data?.data ?? []
    const [latest, ...history] = revisions

    // A decision is pending, so a second revision is refused: one may wait at a
    // time. Offering the button anyway would be offering an action that cannot
    // succeed, which is worse than not offering it.
    const awaiting = latest?.status === "submitted"

    // Delivering work is finished once the work is decided one way or the other.
    // The API only accepts a submission from `in_progress` or
    // `changes_requested`. Offering the button in `assigned` would produce a
    // refusal after the contributor had written the work up.
    const canDeliver =
        stryde.viewer.is_assignee &&
        (stryde.status === "in_progress" ||
            stryde.status === "changes_requested") &&
        !awaiting

    return (
        <section className="space-y-4">
            <div className="flex items-center justify-between">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    {stryde.viewer.is_assignee
                        ? "Your submissions"
                        : "Submitted work"}
                </h2>

                {canDeliver ? (
                    <Button
                        size="sm"
                        variant={
                            stryde.status === "changes_requested"
                                ? "default"
                                : "outline"
                        }
                        onClick={onSubmitWork}
                    >
                        {revisions.length === 0
                            ? "Submit work"
                            : "Send a revision"}
                    </Button>
                ) : null}
            </div>

            {isPending ? (
                <div className="space-y-1.5 rounded-lg border border-border p-4">
                    <Skeleton className="h-4 w-40" />
                    <Skeleton className="h-4 w-full" />
                    <Skeleton className="h-4 w-3/4" />
                </div>
            ) : null}

            {error ? (
                <ErrorState error={error} onRetry={() => void refetch()} />
            ) : null}

            {awaiting ? (
                <p className="text-sm text-muted-foreground">
                    Revision {latest.revision} is with{" "}
                    {stryde.organization_name}. You can send another once a
                    decision comes back.
                </p>
            ) : null}

            {!isPending && !error && revisions.length === 0 ? (
                <EmptyState
                    title="Nothing delivered yet"
                    description={
                        stryde.viewer.is_assignee
                            ? "When the Stryde is ready, submit it here with whatever a reviewer needs to check it."
                            : "The contributor has not submitted anything yet."
                    }
                />
            ) : null}

            {latest ? (
                <Revision
                    submission={latest}
                    requirements={requirements}
                    current
                    onReviewRequested={() => void refetch()}
                />
            ) : null}

            {history.length > 0 ? (
                <details className="group">
                    <summary className="cursor-pointer text-sm text-muted-foreground hover:text-foreground">
                        {history.length} earlier{" "}
                        {history.length === 1 ? "revision" : "revisions"}
                    </summary>

                    <div className="mt-3 space-y-6 border-l border-border pl-4">
                        {history.map((submission) => (
                            <Revision
                                key={submission.id}
                                submission={submission}
                                requirements={requirements}
                            />
                        ))}
                    </div>
                </details>
            ) : null}
        </section>
    )
}

function Revision({
    submission,
    requirements,
    current = false,
    onReviewRequested,
}: {
    submission: SubmissionView
    requirements: RequirementView[]
    current?: boolean
    onReviewRequested?: () => void
}) {
    return (
        <article className="space-y-3 rounded-lg border border-border p-4">
            <header className="flex flex-wrap items-center gap-2">
                <span className="text-sm font-medium">
                    Revision {submission.revision}
                </span>
                <SubmissionStatusBadge status={submission.status} />

                <span className="ml-auto text-xs text-muted-foreground">
                    {submission.submitted_by_handle ? (
                        <>@{submission.submitted_by_handle} · </>
                    ) : null}
                    <time dateTime={submission.created_at}>
                        {relativeTime(submission.created_at)}
                    </time>
                </span>
            </header>

            <p className="text-sm whitespace-pre-wrap">{submission.summary}</p>

            {submission.content ? (
                <Markdown className="text-muted-foreground">
                    {submission.content}
                </Markdown>
            ) : null}

            {submission.evidence.length > 0 ? (
                <ul className="space-y-1.5">
                    {submission.evidence.map((piece) => (
                        <li key={piece.id} className="text-sm">
                            <span className="text-muted-foreground">
                                {evidenceKindLabel(piece.kind)}
                                {piece.label ? ` · ${piece.label}` : ""}:
                            </span>{" "}
                            {piece.uri ? (
                                <a
                                    href={piece.uri}
                                    target="_blank"
                                    rel="noreferrer noopener"
                                    className="break-all text-foreground underline decoration-border underline-offset-2 hover:decoration-foreground"
                                >
                                    {piece.uri}
                                </a>
                            ) : (
                                <span className="break-words text-muted-foreground">
                                    {textOf(piece.payload)}
                                </span>
                            )}
                        </li>
                    ))}
                </ul>
            ) : null}

            {submission.verification ? (
                <VerificationResults
                    report={submission.verification}
                    submissionId={submission.id}
                />
            ) : null}

            {submission.review ? (
                <Decision submission={submission} requirements={requirements} />
            ) : null}

            {current && submission.actions.can_review ? (
                <ReviewForm
                    submission={submission}
                    onDone={onReviewRequested}
                />
            ) : null}
        </article>
    )
}

function Decision({
    submission,
    requirements,
}: {
    submission: SubmissionView
    requirements: RequirementView[]
}) {
    const review = submission.review
    if (!review) return null

    // Which requirements the evidence was offered against, so a reader can see
    // what was covered and what was not without cross-referencing.
    const covered = new Set(
        submission.evidence
            .map((piece) => piece.requirement_id)
            .filter((id): id is string => id !== null)
    )

    return (
        <div className="rounded-md bg-muted/50 p-3">
            <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                <span className="font-medium text-foreground">
                    {reviewDecisionLabel(review.decision)}
                </span>
                {review.reviewer_display_name || review.reviewer_handle ? (
                    <span>
                        by{" "}
                        {review.reviewer_display_name ??
                            `@${review.reviewer_handle}`}
                    </span>
                ) : null}
                <time dateTime={review.created_at}>
                    {formatDate(review.created_at)}
                </time>
            </div>

            {review.comment ? (
                <p className="mt-2 text-sm whitespace-pre-wrap">
                    {review.comment}
                </p>
            ) : null}

            {covered.size > 0 && requirements.length > 0 ? (
                <p className="mt-2 text-xs text-muted-foreground">
                    Evidence offered against{" "}
                    {covered.size === 1
                        ? "1 requirement"
                        : `${covered.size} requirements`}
                    .
                </p>
            ) : null}
        </div>
    )
}

function ReviewForm({
    submission,
    onDone,
}: {
    submission: SubmissionView
    onDone?: () => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const [decision, setDecision] = useState<ReviewDecision | null>(null)
    const [comment, setComment] = useState("")

    const mutation = useMutation({
        mutationFn: (chosen: ReviewDecision) =>
            submissions.review(
                submission.id,
                { decision: chosen, comment: comment.trim() || null },
                token ?? ""
            ),
        onSuccess: async (_result, chosen) => {
            setDecision(null)
            setComment("")
            toast.success(
                chosen === "approved"
                    ? "Approved."
                    : chosen === "rejected"
                      ? "Rejected."
                      : "Changes requested."
            )
            await queryClient.invalidateQueries({
                queryKey: ["stryde"],
            })
            await queryClient.invalidateQueries({
                queryKey: ["submissions", submission.stryde_id],
            })
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            onDone?.()
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "That decision did not save."
            ),
    })

    const needsReason = decision !== null && decision !== "approved"
    const blocked = decision === null || (needsReason && !comment.trim())

    return (
        <div className="rounded-md border border-border p-3">
            <Separator className="mb-3" />

            <div className="flex flex-wrap items-center gap-2">
                <span className="mr-auto text-sm font-medium">
                    Decide this revision
                </span>

                <Button
                    size="sm"
                    variant={
                        decision === "changes_requested" ? "default" : "outline"
                    }
                    onClick={() => setDecision("changes_requested")}
                >
                    Request changes
                </Button>
                <Button
                    size="sm"
                    variant={
                        decision === "rejected" ? "destructive" : "outline"
                    }
                    onClick={() => setDecision("rejected")}
                >
                    Reject
                </Button>
                <Button
                    size="sm"
                    variant={decision === "approved" ? "default" : "outline"}
                    onClick={() => setDecision("approved")}
                >
                    Approve
                </Button>
            </div>

            {decision ? (
                <div className="mt-3 space-y-2">
                    <Label htmlFor={`comment-${submission.id}`}>
                        {decision === "approved"
                            ? "A note for the record"
                            : "What has to change"}{" "}
                        <span className="font-normal text-muted-foreground">
                            {decision === "approved"
                                ? "(optional)"
                                : "(required, and shown to the contributor)"}
                        </span>
                    </Label>

                    <Textarea
                        id={`comment-${submission.id}`}
                        value={comment}
                        onChange={(event) => setComment(event.target.value)}
                        placeholder={
                            decision === "approved"
                                ? "Anything worth recording about this handover"
                                : "Be specific enough that the next revision can be right"
                        }
                        rows={3}
                    />

                    <div className="flex items-center gap-2">
                        <Button
                            size="sm"
                            variant={
                                decision === "rejected"
                                    ? "destructive"
                                    : "default"
                            }
                            onClick={() => mutation.mutate(decision)}
                            disabled={mutation.isPending || blocked}
                        >
                            {mutation.isPending
                                ? "Saving…"
                                : reviewDecisionLabel(decision)}
                        </Button>
                        <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => {
                                setDecision(null)
                                setComment("")
                            }}
                        >
                            Cancel
                        </Button>
                    </div>
                </div>
            ) : null}
        </div>
    )
}

/** The readable part of an evidence payload, when there is one. */
function textOf(payload: Record<string, unknown>): string {
    const text = payload.text
    if (typeof text === "string" && text.trim() !== "") return text

    const encoded = JSON.stringify(payload)
    return encoded === "{}" ? "No detail attached" : encoded
}
