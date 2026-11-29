"use client"

import { useEffect, useState } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { Plus, X } from "lucide-react"
import {
    ApiError,
    submissions,
    type EvidenceInput,
    type EvidenceKind,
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
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from "@/components/ui/select"
import { MarkdownEditor } from "@/components/markdown/markdown-editor"
import { evidenceKindLabel } from "@/lib/format"

/** The kinds a person can offer from a form. */
const KINDS: { value: EvidenceKind; hint: string }[] = [
    { value: "url", hint: "https://…" },
    { value: "text", hint: "Describe it here" },
    { value: "github_pr", hint: "https://github.com/…/pull/123" },
    { value: "onchain_tx", hint: "0x…" },
    { value: "file", hint: "https://…" },
    { value: "api_response", hint: "https://…" },
]

type Draft = EvidenceInput & { key: string }

let nextKey = 0
function blankEvidence(): Draft {
    nextKey += 1
    return {
        key: `evidence-${nextKey}`,
        requirement_id: null,
        kind: "url",
        label: null,
        uri: null,
        payload: {},
    }
}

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
        // A full or disabled store is not a reason to lose the submission the
        // person is still writing.
    }
}

function removeDraft(key: string) {
    if (typeof window === "undefined") return

    try {
        window.sessionStorage.removeItem(key)
    } catch {
        // Nothing to do; the draft simply outlives this dialog.
    }
}

/**
 * Deliver work.
 *
 * One form for a first submission and a resubmission: which one it is follows
 * from the Stryde's status, and a contributor who has been asked for changes
 * should not have to find a different button.
 *
 * The written part is preserved as it is typed, so closing the dialog or
 * navigating away does not throw away a long description of the work. That is
 * why closing is not destructive — the draft comes back on the next open, and
 * discarding it takes an explicit action.
 *
 * The API decides whether what comes out of here is enough. This form checks
 * only what it can check without guessing — that something has been written and
 * that a link is a link — and leaves the rest to the refusal, which is worded for
 * a person.
 */
export function SubmitWorkDialog({
    strydeId,
    requirements,
    open,
    onOpenChange,
    resubmitting,
}: {
    strydeId: string
    requirements: RequirementView[]
    open: boolean
    onOpenChange: (open: boolean) => void
    /** Whether this is a revision after a change request. */
    resubmitting: boolean
}) {
    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-2xl">
                {/* Mounted only while open, so the draft is read once, when the
                    person is in the form, rather than kept in step by an
                    effect. */}
                {open ? (
                    <SubmitWorkForm
                        // The form reads its saved draft once, at mount, so a
                        // different Stryde has to be a different mount.
                        key={strydeId}
                        strydeId={strydeId}
                        requirements={requirements}
                        resubmitting={resubmitting}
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
    resubmitting,
    onClose,
}: {
    strydeId: string
    requirements: RequirementView[]
    resubmitting: boolean
    onClose: () => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const key = draftKey(strydeId)
    const [initial] = useState(() => readDraft(key))

    const [summary, setSummary] = useState(initial?.summary ?? "")
    const [content, setContent] = useState(initial?.content ?? "")
    const [evidence, setEvidence] = useState<Draft[]>([])
    const [restored, setRestored] = useState(initial !== null)

    // Autosave. Empty fields remove the key, so a cleared form is not a draft.
    // Writing to storage is the external system this effect exists for; it never
    // sets React state.
    useEffect(() => {
        if (summary === "" && content === "") {
            removeDraft(key)
            return
        }

        writeDraft(key, { summary, content })
    }, [key, summary, content])

    const mutation = useMutation({
        mutationFn: () =>
            submissions.submit(
                strydeId,
                {
                    summary,
                    content: content.trim() || null,
                    evidence: evidence.map(({ key: rowKey, ...piece }) => {
                        void rowKey
                        return {
                            ...piece,
                            uri: piece.uri?.trim() || null,
                            label: piece.label?.trim() || null,
                        }
                    }),
                },
                token ?? ""
            ),
        onSuccess: async () => {
            // The contract needs a commitment for this exact revision, and only
            // the contributor can sign it. Saying so here is what turns
            // "submitted" into "approval will pay".
            toast.success(
                resubmitting ? "Revision sent for review." : "Work submitted."
            )
            toast.info(
                "Next: anchor this revision's evidence hash in the escrow panel so approval can pay out."
            )
            discard()
            onClose()
            await queryClient.invalidateQueries({ queryKey: ["stryde"] })
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            // The revision history is its own query. Without this the list
            // still says nothing has been delivered right after sending it.
            await queryClient.invalidateQueries({
                queryKey: ["submissions", strydeId],
            })
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError ? error.message : "That did not send."
            ),
    })

    /** Throw the draft away, on purpose. */
    function discard() {
        setSummary("")
        setContent("")
        setEvidence([])
        setRestored(false)
        removeDraft(key)
    }

    const incomplete = summary.trim().length === 0

    return (
        <>
            <DialogHeader>
                <DialogTitle>
                    {resubmitting ? "Send a revision" : "Submit your work"}
                </DialogTitle>
                <DialogDescription>
                    Describe what you did and attach what a reviewer needs to
                    check it. You can revise again if changes are requested.
                </DialogDescription>
            </DialogHeader>

            <div className="space-y-5">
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
                    <p className="text-xs text-muted-foreground">
                        One or two sentences. This is what appears on the
                        submission before the details.
                    </p>
                </div>

                <div className="space-y-2">
                    <div className="flex items-end justify-between gap-3">
                        <Label htmlFor="content">
                            Details{" "}
                            <span className="font-normal text-muted-foreground">
                                (optional)
                            </span>
                        </Label>
                    </div>
                    <MarkdownEditor
                        id="content"
                        value={content}
                        onChange={setContent}
                        placeholder="Explain what you built, the decisions you made, and anything worth knowing before reviewing. Headings, lists, links and code blocks are supported."
                    />
                </div>

                <div className="space-y-3">
                    <div className="flex items-center justify-between">
                        <div>
                            <Label>Evidence</Label>
                            <p className="text-xs text-muted-foreground">
                                Links or identifiers a reviewer can check
                                directly.
                            </p>
                        </div>
                        <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            onClick={() =>
                                setEvidence((rows) => [
                                    ...rows,
                                    blankEvidence(),
                                ])
                            }
                        >
                            <Plus aria-hidden className="size-4" />
                            Add
                        </Button>
                    </div>

                    {evidence.map((row, index) => (
                        <EvidenceRow
                            key={row.key}
                            row={row}
                            requirements={requirements}
                            onChange={(patch) =>
                                setEvidence((rows) =>
                                    rows.map((candidate, at) =>
                                        at === index
                                            ? { ...candidate, ...patch }
                                            : candidate
                                    )
                                )
                            }
                            onRemove={() =>
                                setEvidence((rows) =>
                                    rows.filter((_, at) => at !== index)
                                )
                            }
                        />
                    ))}
                </div>
            </div>

            <DialogFooter className="gap-2 sm:justify-between">
                <Button
                    type="button"
                    variant="ghost"
                    onClick={discard}
                    disabled={mutation.isPending}
                >
                    Discard draft
                </Button>

                <div className="flex gap-2">
                    <Button
                        variant="ghost"
                        onClick={onClose}
                        disabled={mutation.isPending}
                    >
                        Close
                    </Button>
                    <Button
                        onClick={() => mutation.mutate()}
                        disabled={mutation.isPending || incomplete}
                    >
                        {mutation.isPending ? "Sending…" : "Submit for review"}
                    </Button>
                </div>
            </DialogFooter>
        </>
    )
}

function EvidenceRow({
    row,
    requirements,
    onChange,
    onRemove,
}: {
    row: Draft
    requirements: RequirementView[]
    onChange: (patch: Partial<Draft>) => void
    onRemove: () => void
}) {
    const kind = row.kind
    const hint = KINDS.find((option) => option.value === kind)?.hint ?? ""

    return (
        <div className="space-y-2 rounded-md border border-border p-3">
            <div className="flex items-center gap-2">
                <Select
                    value={kind}
                    onValueChange={(value) =>
                        onChange({ kind: value as EvidenceKind })
                    }
                >
                    <SelectTrigger size="sm" aria-label="Kind of evidence">
                        <SelectValue>
                            {(value) =>
                                evidenceKindLabel(value as EvidenceKind)
                            }
                        </SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                        {KINDS.map((option) => (
                            <SelectItem key={option.value} value={option.value}>
                                {evidenceKindLabel(option.value)}
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>

                {requirements.length > 0 ? (
                    <Select
                        value={row.requirement_id ?? "none"}
                        onValueChange={(value) =>
                            onChange({
                                requirement_id:
                                    !value || value === "none" ? null : value,
                            })
                        }
                    >
                        <SelectTrigger
                            size="sm"
                            className="flex-1"
                            aria-label="Which requirement this covers"
                        >
                            <SelectValue>
                                {(value) =>
                                    !value || value === "none"
                                        ? "Any requirement"
                                        : (requirements.find(
                                              (requirement) =>
                                                  requirement.id === value
                                          )?.method ?? "Requirement")
                                }
                            </SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                            <SelectItem value="none">
                                Any requirement
                            </SelectItem>
                            {requirements.map((requirement) => (
                                <SelectItem
                                    key={requirement.id}
                                    value={requirement.id}
                                >
                                    {requirement.method}
                                </SelectItem>
                            ))}
                        </SelectContent>
                    </Select>
                ) : null}

                <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Remove this evidence"
                    onClick={onRemove}
                >
                    <X aria-hidden className="size-4" />
                </Button>
            </div>

            {kind === "text" ? (
                <Textarea
                    value={
                        typeof row.payload?.text === "string"
                            ? row.payload.text
                            : ""
                    }
                    onChange={(event) =>
                        onChange({ payload: { text: event.target.value } })
                    }
                    placeholder="What the reviewer should know"
                    rows={2}
                />
            ) : (
                <Input
                    value={row.uri ?? ""}
                    onChange={(event) => onChange({ uri: event.target.value })}
                    placeholder={hint}
                    type={kind === "onchain_tx" ? "text" : "url"}
                />
            )}

            <Input
                value={row.label ?? ""}
                onChange={(event) => onChange({ label: event.target.value })}
                placeholder="Label (optional)"
            />
        </div>
    )
}
