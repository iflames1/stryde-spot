"use client"

import { useState } from "react"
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
import { AEVUM_TESTNET } from "@/lib/chains"
import { strydeEscrowAbi } from "@/lib/escrow/abi"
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
 * The work delivered against a Stryde.
 *
 * An organization sees the queue and decides each submission. Approving pays:
 * the API records the approval and returns the exact `paySlot` call, the wallet
 * signs it, and the API verifies the receipt before marking the place paid.
 */
export function StrydeSubmissions({
    stryde,
    onSubmitWork,
}: {
    stryde: StrydeView
    onSubmitWork?: () => void
}) {
    const token = useAuthToken()
    const [rejecting, setRejecting] = useState<string | null>(null)

    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["submissions", stryde.id],
        queryFn: () => submissions.list(stryde.id, { token, limit: 50 }),
        enabled: Boolean(token),
    })

    const revisions = data?.data ?? []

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
                            ? "When you are ready, submit the work with evidence for every requirement."
                            : "Nobody has submitted work yet."
                    }
                />
            ) : null}

            {revisions.map((submission) => (
                <article
                    key={submission.id}
                    className="space-y-3 rounded-lg border border-border p-4"
                >
                    <header className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-medium">
                            Revision {submission.revision}
                        </span>
                        <SubmissionStatusBadge status={submission.status} />

                        <span className="ml-auto text-xs text-muted-foreground">
                            {submission.contributor_handle ? (
                                <>@{submission.contributor_handle} · </>
                            ) : null}
                            <time dateTime={submission.created_at}>
                                {relativeTime(submission.created_at)}
                            </time>
                        </span>
                    </header>

                    <p className="text-sm whitespace-pre-wrap">
                        {submission.summary}
                    </p>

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
                                        {piece.label ? ` · ${piece.label}` : ""}
                                        :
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
                        <div className="rounded-md bg-muted/50 p-3">
                            <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                                <span className="font-medium text-foreground">
                                    {reviewDecisionLabel(
                                        submission.review.decision
                                    )}
                                </span>
                                {submission.review.reviewer_display_name ||
                                submission.review.reviewer_handle ? (
                                    <span>
                                        by{" "}
                                        {submission.review
                                            .reviewer_display_name ??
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

                    {submission.actions.can_review &&
                    stryde.status !== "cancelled" ? (
                        <ReviewActions
                            stryde={stryde}
                            submission={submission}
                            rejecting={rejecting === submission.id}
                            onRejecting={(open) =>
                                setRejecting(open ? submission.id : null)
                            }
                            onDone={() => void refetch()}
                        />
                    ) : null}
                </article>
            ))}
        </section>
    )
}

function ReviewActions({
    stryde,
    submission,
    rejecting,
    onRejecting,
    onDone,
}: {
    stryde: StrydeView
    submission: SubmissionView
    rejecting: boolean
    onRejecting: (open: boolean) => void
    onDone: () => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const { address, isConnected } = useAccount()
    const chainId = useChainId()
    const { switchChainAsync } = useSwitchChain()
    const { writeContractAsync } = useWriteContract()
    const publicClient = usePublicClient({ chainId: AEVUM_TESTNET.chainId })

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
                throw new Error("Connect the funding wallet to pay.")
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
            onRejecting(false)
            await refresh()
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError ? error.message : "That did not save."
            ),
    })

    return (
        <div className="rounded-md border border-border p-3">
            <Separator className="mb-3" />

            <div className="flex flex-wrap items-center gap-2">
                <span className="mr-auto text-sm font-medium">
                    Decide this submission
                </span>

                <Button
                    size="sm"
                    variant="outline"
                    onClick={() => onRejecting(!rejecting)}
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
                            onClick={() => onRejecting(false)}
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
