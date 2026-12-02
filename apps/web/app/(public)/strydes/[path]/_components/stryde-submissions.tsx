"use client"

import { useEffect, useId, useRef, useState } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import {
    useAccount,
    useChainId,
    usePublicClient,
    useSwitchChain,
    useWriteContract,
} from "wagmi"
import type { Address, Hex } from "viem"
import {
    ApiError,
    escrow as escrowApi,
    submissions,
    type StrydeView,
    type SubmissionView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { openWalletModal } from "@/lib/wallet/config"
import { AEVUM_TESTNET } from "@/lib/chains"
import { strydeEscrowAbi } from "@/lib/escrow/abi"
import { Button } from "@/components/ui/button"
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from "@/components/ui/dialog"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { SubmissionStatusBadge } from "@/components/strydes/submission-status-badge"
import { EmptyState } from "@/components/states/empty"
import { Markdown } from "@/components/markdown/markdown"
import { VerificationResults } from "./verification-results"
import { ErrorState } from "@/components/states/error-state"
import { Skeleton } from "@/components/ui/skeleton"
import { cn } from "@/lib/utils"
import {
    evidenceKindLabel,
    formatDate,
    relativeTime,
    reviewDecisionLabel,
} from "@/lib/format"

/**
 * The work delivered against a Stryde.
 *
 * The list stays compact so a full queue can be scanned without scrolling each
 * submission: one line per delivery, and the detail reads in a dialog where the
 * organization also decides. Approving pays: the API records the approval and
 * returns the exact `paySlot` call, the wallet signs it, and the API verifies the
 * receipt before marking the place paid.
 */
export function StrydeSubmissions({
    stryde,
    onSubmitWork,
}: {
    stryde: StrydeView
    onSubmitWork?: () => void
}) {
    const token = useAuthToken()
    const [openId, setOpenId] = useState<string | null>(null)
    const [rejecting, setRejecting] = useState(false)

    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["submissions", stryde.id],
        queryFn: () => submissions.list(stryde.id, { token, limit: 50 }),
        enabled: Boolean(token),
    })

    const revisions = data?.data ?? []
    // Read from the refreshed list rather than copied into state, so a decision
    // made in the dialog is what the dialog then shows.
    const opened = revisions.find((item) => item.id === openId) ?? null

    function show(submission: SubmissionView, startRejecting = false) {
        setRejecting(startRejecting)
        setOpenId(submission.id)
    }

    return (
        <section className="space-y-4">
            <div className="flex items-center justify-between">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    {stryde.viewer.is_contributor
                        ? "Your submissions"
                        : "Submitted work"}
                </h2>

                {onSubmitWork && !stryde.viewer.has_live_submission ? (
                    <Button size="sm" variant="outline" onClick={onSubmitWork}>
                        Submit work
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

            {!isPending && !error && revisions.length === 0 ? (
                <EmptyState
                    title="Nothing delivered yet"
                    description={
                        stryde.viewer.is_contributor
                            ? "When you are ready, submit the work for review."
                            : "Nobody has submitted work yet."
                    }
                />
            ) : null}

            <div className="grid gap-3">
                {revisions.map((submission) => (
                    <SubmissionCard
                        key={submission.id}
                        stryde={stryde}
                        submission={submission}
                        onOpen={() => show(submission)}
                        onReject={() => show(submission, true)}
                    />
                ))}
            </div>

            <Dialog
                open={opened !== null}
                onOpenChange={(open) => {
                    if (!open) {
                        setOpenId(null)
                        setRejecting(false)
                    }
                }}
            >
                <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-3xl">
                    {opened ? (
                        <>
                            <DialogHeader>
                                <DialogTitle className="flex flex-wrap items-center gap-2 pr-8">
                                    Revision {opened.revision}
                                    <SubmissionStatusBadge
                                        status={opened.status}
                                    />
                                </DialogTitle>
                                <DialogDescription>
                                    {opened.contributor_handle
                                        ? `@${opened.contributor_handle} · `
                                        : ""}
                                    {relativeTime(opened.created_at)}
                                </DialogDescription>
                            </DialogHeader>

                            <SubmissionDetail submission={opened} />

                            {opened.actions.can_review &&
                            stryde.status !== "cancelled" ? (
                                <ReviewActions
                                    key={opened.id}
                                    stryde={stryde}
                                    submission={opened}
                                    startRejecting={rejecting}
                                    onDone={() => void refetch()}
                                />
                            ) : null}
                        </>
                    ) : null}
                </DialogContent>
            </Dialog>
        </section>
    )
}

/**
 * A delivery, small enough to scan.
 *
 * One row: what it is on the left, what can be done about it on the right, so the
 * width of the page is used instead of stacking a third line under the summary.
 * The whole card opens the review dialog, because that is what a reviewer wants
 * from a click. Reject is beside it because that decision is usually known from
 * the summary alone.
 */
function SubmissionCard({
    stryde,
    submission,
    onOpen,
    onReject,
}: {
    stryde: StrydeView
    submission: SubmissionView
    onOpen: () => void
    onReject: () => void
}) {
    const canReview =
        submission.actions.can_review && stryde.status !== "cancelled"

    return (
        <article
            onClick={onOpen}
            className="flex cursor-pointer items-center gap-3 rounded-lg border border-border px-4 py-3 transition-colors hover:border-foreground/25"
        >
            <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                    <span className="text-sm font-medium">
                        Revision {submission.revision}
                    </span>
                    <SubmissionStatusBadge status={submission.status} />

                    <span className="text-xs text-muted-foreground">
                        {submission.contributor_handle ? (
                            <>@{submission.contributor_handle} · </>
                        ) : null}
                        <time dateTime={submission.created_at}>
                            {relativeTime(submission.created_at)}
                        </time>
                    </span>
                </div>

                <p className="mt-0.5 line-clamp-1 text-sm text-muted-foreground">
                    {submission.summary}
                </p>
            </div>

            <div className="flex shrink-0 items-center gap-2">
                {canReview ? (
                    <Button
                        size="sm"
                        variant="ghost"
                        onClick={(event) => {
                            event.stopPropagation()
                            onReject()
                        }}
                    >
                        Reject
                    </Button>
                ) : null}
                <Button
                    size="sm"
                    variant="outline"
                    onClick={(event) => {
                        event.stopPropagation()
                        onOpen()
                    }}
                >
                    Open
                </Button>
            </div>
        </article>
    )
}

/** Everything the contributor delivered, for the reviewer to read. */
function SubmissionDetail({ submission }: { submission: SubmissionView }) {
    return (
        <div className="space-y-4">
            <section className="space-y-1.5">
                <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    What you did
                </h3>
                <Collapsible collapsedHeight="max-h-40">
                    <p className="text-sm whitespace-pre-wrap text-muted-foreground">
                        {submission.summary}
                    </p>
                </Collapsible>
            </section>

            {submission.content ? (
                <section className="space-y-1.5">
                    <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                        Details
                    </h3>
                    <Collapsible collapsedHeight="max-h-64">
                        <Markdown className="text-muted-foreground">
                            {submission.content}
                        </Markdown>
                    </Collapsible>
                </section>
            ) : null}

            {submission.evidence.length > 0 ? (
                <section className="space-y-1.5">
                    <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                        Evidence
                    </h3>
                    <ul className="space-y-1.5 rounded-lg border border-border p-3">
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
                </section>
            ) : null}

            {submission.verification ? (
                <VerificationResults
                    report={submission.verification}
                    submissionId={submission.id}
                />
            ) : null}

            {submission.review ? (
                <div className="rounded-md bg-muted/50 p-3">
                    <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                        <span className="font-medium text-foreground">
                            {reviewDecisionLabel(submission.review.decision)}
                        </span>
                        {submission.review.reviewer_display_name ||
                        submission.review.reviewer_handle ? (
                            <span>
                                by{" "}
                                {submission.review.reviewer_display_name ??
                                    `@${submission.review.reviewer_handle}`}
                            </span>
                        ) : null}
                        <time dateTime={submission.review.created_at}>
                            {formatDate(submission.review.created_at)}
                        </time>
                    </div>

                    {submission.review.comment ? (
                        <p className="mt-2 text-sm whitespace-pre-wrap">
                            {submission.review.comment}
                        </p>
                    ) : null}
                </div>
            ) : null}
        </div>
    )
}

function ReviewActions({
    stryde,
    submission,
    startRejecting = false,
    onDone,
}: {
    stryde: StrydeView
    submission: SubmissionView
    /** Opened from the card's Reject button, so the reason is already asked for. */
    startRejecting?: boolean
    onDone: () => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const { address, isConnected } = useAccount()
    const chainId = useChainId()
    const { switchChainAsync } = useSwitchChain()
    const { writeContractAsync } = useWriteContract()
    const publicClient = usePublicClient({ chainId: AEVUM_TESTNET.chainId })

    const [rejecting, setRejecting] = useState(startRejecting)
    const [comment, setComment] = useState("")
    const [busy, setBusy] = useState<string | null>(null)

    async function refresh() {
        await queryClient.invalidateQueries({ queryKey: ["stryde"] })
        await queryClient.invalidateQueries({
            queryKey: ["submissions", submission.stryde_id],
        })
        onDone()
    }

    /** Approve, then sign the payout the API names. */
    const approve = useMutation({
        mutationFn: async () => {
            if (!isConnected || !address) {
                // Paying is a signature, so the wallet has to be there. Ask for
                // it instead of making the reviewer hunt for a connect button.
                openWalletModal()
                throw new Error(
                    "Connect the wallet that funds this Stryde, then approve again."
                )
            }

            if (chainId !== AEVUM_TESTNET.chainId) {
                await switchChainAsync({ chainId: AEVUM_TESTNET.chainId })
            }

            const instruction = await submissions.approve(
                submission.id,
                token ?? ""
            )

            setBusy("pay")

            const hash = await writeContractAsync({
                address: instruction.contract_address as Address,
                abi: strydeEscrowAbi,
                functionName: "paySlot",
                args: [
                    instruction.call.task_key as Hex,
                    instruction.call.slot_index,
                    instruction.call.contributor as Address,
                    instruction.call.evidence_hash as Hex,
                ],
                chainId: AEVUM_TESTNET.chainId,
            })

            if (!publicClient) {
                throw new Error("The QDay Aevum network is unavailable.")
            }

            const receipt = await publicClient.waitForTransactionReceipt({
                hash,
            })
            if (receipt.status !== "success") {
                throw new Error("The payout reverted on-chain.")
            }

            await escrowApi.confirmPayout(
                stryde.id,
                submission.id,
                hash,
                token ?? ""
            )

            return instruction
        },
        onSuccess: async (instruction) => {
            toast.success(`Paid ${instruction.amount_display}.`)
            setBusy(null)
            await refresh()
        },
        onError: (error) => {
            setBusy(null)
            toast.error(
                error instanceof ApiError ? error.message : String(error)
            )
        },
    })

    const reject = useMutation({
        mutationFn: () =>
            submissions.reject(submission.id, comment.trim(), token ?? ""),
        onSuccess: async () => {
            toast.success("Rejected. The contributor can try again.")
            setComment("")
            setRejecting(false)
            await refresh()
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError ? error.message : "That did not save."
            ),
    })

    return (
        <div className="space-y-3 rounded-lg border border-border p-3">
            <div className="flex flex-wrap items-center gap-2">
                <span className="mr-auto text-sm font-medium">
                    Decide this submission
                </span>

                <Button
                    size="sm"
                    variant="outline"
                    onClick={() => setRejecting(!rejecting)}
                >
                    Reject
                </Button>
                <Button
                    size="sm"
                    onClick={() => approve.mutate()}
                    disabled={approve.isPending || busy !== null}
                >
                    {busy === "pay"
                        ? "Paying…"
                        : `Approve and pay ${stryde.reward.display ?? ""}`}
                </Button>
            </div>

            {rejecting ? (
                <div className="mt-3 space-y-2">
                    <Label htmlFor={`comment-${submission.id}`}>
                        What has to change{" "}
                        <span className="font-normal text-muted-foreground">
                            (required, shown to the contributor)
                        </span>
                    </Label>
                    <Textarea
                        id={`comment-${submission.id}`}
                        value={comment}
                        onChange={(event) => setComment(event.target.value)}
                        rows={3}
                        placeholder="Be specific enough that the next attempt can be right"
                    />
                    <div className="flex items-center gap-2">
                        <Button
                            size="sm"
                            variant="destructive"
                            onClick={() => reject.mutate()}
                            disabled={reject.isPending || comment.trim() === ""}
                        >
                            {reject.isPending ? "Saving…" : "Reject submission"}
                        </Button>
                        <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => setRejecting(false)}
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

/**
 * Written work, contained.
 *
 * A submission can be long enough to push the decision out of view, so it is
 * clipped to a readable height with a fade and a Read more control instead of
 * running the length of the dialog. Whether the control is needed is measured,
 * not assumed from a character count, so a short submission has none.
 */
function Collapsible({
    children,
    collapsedHeight,
}: {
    children: React.ReactNode
    /** The Tailwind max-height class applied while collapsed. */
    collapsedHeight: string
}) {
    const id = useId()
    const box = useRef<HTMLDivElement>(null)
    const [expanded, setExpanded] = useState(false)
    const [clipped, setClipped] = useState(false)

    useEffect(() => {
        const element = box.current
        if (!element || expanded) return

        const measure = () =>
            setClipped(element.scrollHeight > element.clientHeight + 2)

        measure()

        const observer = new ResizeObserver(measure)
        observer.observe(element)
        return () => observer.disconnect()
    }, [children, expanded])

    return (
        <div className="space-y-1.5">
            <div
                id={id}
                ref={box}
                className={cn(
                    "rounded-lg border border-border bg-muted/20 p-3",
                    expanded ? null : collapsedHeight,
                    !expanded && clipped
                        ? "overflow-hidden [mask-image:linear-gradient(to_bottom,black_70%,transparent)]"
                        : null
                )}
            >
                {children}
            </div>

            {clipped || expanded ? (
                <Button
                    size="sm"
                    variant="ghost"
                    aria-expanded={expanded}
                    aria-controls={id}
                    onClick={() => setExpanded(!expanded)}
                >
                    {expanded ? "Show less" : "Read more"}
                </Button>
            ) : null}
        </div>
    )
}
