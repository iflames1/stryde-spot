"use client"

import { useEffect, useState } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import {
    ApiError,
    submissions,
    type EvidenceInput,
    type RequirementView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from "@/components/ui/dialog"
import { MarkdownEditor } from "@/components/markdown/markdown-editor"

/** Where the written part of a submission waits between visits. */
function draftKey(strydeId: string): string {
    return `stryde-submission-draft:${strydeId}`
}

function readDraft(key: string): { summary: string; content: string } | null {
    if (typeof window === "undefined") return null

    try {
        const raw = window.sessionStorage.getItem(key)
        if (!raw) return null

        const value = JSON.parse(raw) as unknown
        if (typeof value !== "object" || value === null) return null

        const { summary, content } = value as Record<string, unknown>
        if (typeof summary !== "string" || typeof content !== "string") {
            return null
        }

        return { summary, content }
    } catch {
        return null
    }
}

function writeDraft(key: string, draft: { summary: string; content: string }) {
    if (typeof window === "undefined") return

    try {
        window.sessionStorage.setItem(key, JSON.stringify(draft))
    } catch {
        // A full or disabled store is not a reason to lose the submission.
    }
}

function removeDraft(key: string) {
    if (typeof window === "undefined") return

    try {
        window.sessionStorage.removeItem(key)
    } catch {
        // The draft simply outlives this dialog.
    }
}

/**
 * Deliver work.
 *
 * Every required condition gets its own evidence field, and the submit button
 * stays disabled until each one has an answer. The API enforces the same rule,
 * but a contributor should not discover it after writing everything up.
 */
export function SubmitWorkDialog({
    strydeId,
    requirements,
    hasPayoutWallet,
    open,
    onOpenChange,
}: {
    strydeId: string
    requirements: RequirementView[]
    hasPayoutWallet: boolean
    open: boolean
    onOpenChange: (open: boolean) => void
}) {
    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-2xl">
                {open ? (
                    <SubmitWorkForm
                        key={strydeId}
                        strydeId={strydeId}
                        requirements={requirements}
                        hasPayoutWallet={hasPayoutWallet}
                        onClose={() => onOpenChange(false)}
                    />
                ) : null}
            </DialogContent>
        </Dialog>
    )
}

function SubmitWorkForm({
    strydeId,
    requirements,
    hasPayoutWallet,
    onClose,
}: {
    strydeId: string
    requirements: RequirementView[]
    hasPayoutWallet: boolean
    onClose: () => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const key = draftKey(strydeId)
    const [initial] = useState(() => readDraft(key))

    const [summary, setSummary] = useState(initial?.summary ?? "")
    const [content, setContent] = useState(initial?.content ?? "")
    const [answers, setAnswers] = useState<Record<string, string>>({})
    const [restored, setRestored] = useState(initial !== null)

    useEffect(() => {
        if (summary === "" && content === "") {
            removeDraft(key)
            return
        }

        writeDraft(key, { summary, content })
    }, [key, summary, content])

    const required = requirements.filter(
        (requirement) => requirement.is_required
    )

    const missing = required.filter(
        (requirement) => (answers[requirement.id] ?? "").trim() === ""
    )

    const mutation = useMutation({
        mutationFn: () => {
            const evidence: EvidenceInput[] = required.map((requirement) => ({
                requirement_id: requirement.id,
                kind: "url",
                label: requirement.summary,
                uri: answers[requirement.id]?.trim() ?? "",
                payload: {},
            }))

            return submissions.submit(
                strydeId,
                {
                    summary,
                    content: content.trim() || null,
                    evidence,
                },
                token ?? ""
            )
        },
        onSuccess: async () => {
            toast.success("Work submitted.")
            toast.info(
                "Your submission is being checked. You will hear back on this page."
            )
            setSummary("")
            setContent("")
            setAnswers({})
            setRestored(false)
            removeDraft(key)
            onClose()
            await queryClient.invalidateQueries({ queryKey: ["stryde"] })
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            await queryClient.invalidateQueries({
                queryKey: ["submissions", strydeId],
            })
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError ? error.message : "That did not send."
            ),
    })

    const incomplete = summary.trim().length === 0 || missing.length > 0

    return (
        <>
            <DialogHeader>
                <DialogTitle>Submit your work</DialogTitle>
                <DialogDescription>
                    Show that every requirement is met. The organization pays
                    from the reward already in escrow.
                </DialogDescription>
            </DialogHeader>

            <div className="space-y-5">
                {!hasPayoutWallet ? (
                    <div className="rounded-md border border-tone-attention/40 bg-tone-attention/10 px-3 py-2 text-sm">
                        Link a payout wallet before submitting. The reward is
                        sent straight to it — connect and link below, then come
                        back.
                    </div>
                ) : null}

                {restored ? (
                    <div className="flex items-center gap-2 rounded-md border border-border bg-muted/40 px-3 py-2 text-xs text-muted-foreground">
                        <span className="mr-auto">
                            Your last draft was restored.
                        </span>
                        <button
                            type="button"
                            onClick={() => {
                                setSummary("")
                                setContent("")
                                setRestored(false)
                                removeDraft(key)
                            }}
                            className="font-medium text-foreground underline underline-offset-2"
                        >
                            Start over
                        </button>
                    </div>
                ) : null}

                <div className="space-y-2">
                    <Label htmlFor="summary">What you did</Label>
                    <Textarea
                        id="summary"
                        value={summary}
                        onChange={(event) => setSummary(event.target.value)}
                        placeholder="The short version a reviewer reads first"
                        rows={2}
                    />
                </div>

                <div className="space-y-2">
                    <Label htmlFor="content">
                        Details{" "}
                        <span className="font-normal text-muted-foreground">
                            (optional)
                        </span>
                    </Label>
                    <MarkdownEditor
                        id="content"
                        value={content}
                        onChange={setContent}
                        placeholder="Explain what you built, the decisions you made, and anything worth knowing before reviewing."
                    />
                </div>

                <div className="space-y-3">
                    <Label>Evidence</Label>
                    <p className="text-xs text-muted-foreground">
                        One link for every requirement. Nothing is submitted
                        until all of them are filled.
                    </p>

                    {required.map((requirement) => (
                        <div key={requirement.id} className="space-y-1.5">
                            <Label
                                htmlFor={`evidence-${requirement.id}`}
                                className="text-xs font-medium"
                            >
                                {requirement.summary}
                            </Label>
                            <Input
                                id={`evidence-${requirement.id}`}
                                value={answers[requirement.id] ?? ""}
                                onChange={(event) =>
                                    setAnswers((current) => ({
                                        ...current,
                                        [requirement.id]: event.target.value,
                                    }))
                                }
                                placeholder="https://…"
                            />
                        </div>
                    ))}
                </div>

                {missing.length > 0 ? (
                    <p className="text-xs text-muted-foreground">
                        {missing.length === 1
                            ? "1 requirement still needs evidence."
                            : `${missing.length} requirements still need evidence.`}
                    </p>
                ) : null}
            </div>

            <DialogFooter className="gap-2 sm:justify-between">
                <Button
                    type="button"
                    variant="ghost"
                    onClick={() => {
                        setSummary("")
                        setContent("")
                        setAnswers({})
                        setRestored(false)
                        removeDraft(key)
                    }}
                    disabled={mutation.isPending}
                >
                    Discard draft
                </Button>

                <div className="flex gap-2">
                    <Button variant="ghost" onClick={onClose}>
                        Close
                    </Button>
                    <Button
                        onClick={() => mutation.mutate()}
                        disabled={
                            mutation.isPending || incomplete || !hasPayoutWallet
                        }
                    >
                        {mutation.isPending ? "Sending…" : "Submit for review"}
                    </Button>
                </div>
            </DialogFooter>
        </>
    )
}
