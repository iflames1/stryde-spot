"use client"

import { useState } from "react"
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

/**
 * Deliver work.
 *
 * One form for a first submission and a resubmission: which one it is follows
 * from the Stryde's status, and a contributor who has been asked for changes
 * should not have to find a different button.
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
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const [summary, setSummary] = useState("")
    const [content, setContent] = useState("")
    const [evidence, setEvidence] = useState<Draft[]>([])

    const mutation = useMutation({
        mutationFn: () =>
            submissions.submit(
                strydeId,
                {
                    summary,
                    content: content.trim() || null,
                    evidence: evidence.map(({ key, ...piece }) => {
                        void key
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
            toast.success(
                resubmitting ? "Revision sent for review." : "Work submitted."
            )
            reset()
            onOpenChange(false)
            await queryClient.invalidateQueries({
                queryKey: ["stryde", strydeId],
            })
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError ? error.message : "That did not send."
            ),
    })

    function reset() {
        setSummary("")
        setContent("")
        setEvidence([])
    }

    const incomplete = summary.trim().length === 0

    return (
        <Dialog
            open={open}
            onOpenChange={(next) => {
                onOpenChange(next)
                if (!next) reset()
            }}
        >
            <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-2xl">
                <DialogHeader>
                    <DialogTitle>
                        {resubmitting ? "Send a revision" : "Submit your work"}
                    </DialogTitle>
                    <DialogDescription>
                        Describe what you did and attach what a reviewer needs
                        to check it. You can revise again if changes are
                        requested.
                    </DialogDescription>
                </DialogHeader>

                <div className="space-y-5">
                    <div className="space-y-2">
                        <Label htmlFor="summary">What you did</Label>
                        <Textarea
                            id="summary"
                            value={summary}
                            onChange={(event) => setSummary(event.target.value)}
                            placeholder="The short version a reviewer reads first"
                            rows={3}
                        />
                    </div>

                    <div className="space-y-2">
                        <Label htmlFor="content">
                            Notes{" "}
                            <span className="font-normal text-muted-foreground">
                                (optional)
                            </span>
                        </Label>
                        <Textarea
                            id="content"
                            value={content}
                            onChange={(event) => setContent(event.target.value)}
                            placeholder="Decisions you made, anything worth knowing before reviewing"
                            rows={5}
                        />
                    </div>

                    <div className="space-y-3">
                        <div className="flex items-center justify-between">
                            <Label>Evidence</Label>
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

                        {evidence.length === 0 ? (
                            <p className="text-sm text-muted-foreground">
                                Optional, but a reviewer decides faster with a
                                link than without one.
                            </p>
                        ) : null}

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

                <DialogFooter>
                    <Button
                        variant="ghost"
                        onClick={() => {
                            reset()
                            onOpenChange(false)
                        }}
                    >
                        Cancel
                    </Button>
                    <Button
                        onClick={() => mutation.mutate()}
                        disabled={mutation.isPending || incomplete}
                    >
                        {mutation.isPending ? "Sending…" : "Submit for review"}
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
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
