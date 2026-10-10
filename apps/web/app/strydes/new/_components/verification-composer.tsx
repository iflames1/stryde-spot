"use client"

import { useEffect, useState } from "react"
import { useQuery } from "@tanstack/react-query"
import { ArrowLeft, Check, Plus, X } from "lucide-react"
import {
    verification,
    type ConditionOption,
    type RequirementView,
} from "@/lib/api"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Skeleton } from "@/components/ui/skeleton"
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
import { cn } from "@/lib/utils"

/** A condition being configured, before it becomes a requirement. */
export type DraftCondition = {
    key: string
    provider: string
    method: string
    params: Record<string, unknown>
}

export type Policy = "all" | "any"

const GROUP_ORDER = ["github", "x", "custom"] as const

let nextKey = 0
function blankKey(): string {
    nextKey += 1
    return `condition-${nextKey}`
}

/**
 * "How should submission to this Stryde be verified?"
 *
 * One dialog, up to three steps: who checks it, which check, and what the check
 * needs. The previous shape of this step was a picker that expanded inside the
 * form with an editor appearing beneath it, so adding a condition pushed
 * everything below it down the page and left the creator scrolling to find what
 * they had just opened. A dialog holds the whole task in one place, keeps the page
 * still, and has an obvious ending.
 *
 * The wording at every step comes from the API. The catalog decides which
 * conditions can be offered and which fields each needs; the preview endpoint
 * decides how a configured condition reads. So the sentence approved here is the
 * sentence a contributor is shown later, because it is the same function.
 */
export function VerificationComposer({
    conditions,
    policy,
    onConditionsChange,
    onPolicyChange,
    errors,
}: {
    conditions: DraftCondition[]
    policy: Policy
    onConditionsChange: (conditions: DraftCondition[]) => void
    onPolicyChange: (policy: Policy) => void
    errors: Record<string, string>
}) {
    const { data, isPending, error } = useQuery({
        queryKey: ["verification", "conditions"],
        queryFn: () => verification.conditions(),
        staleTime: 300_000,
    })

    const catalog = data?.data ?? []

    /** The condition the dialog is open for, or null when it is closed. */
    const [editing, setEditing] = useState<DraftCondition | null>(null)
    /** The position being edited, or null when a new one is being written. */
    const [editingIndex, setEditingIndex] = useState<number | null>(null)

    function openForNew() {
        setEditing({ key: blankKey(), provider: "", method: "", params: {} })
        setEditingIndex(null)
    }

    function openForEdit(condition: DraftCondition, index: number) {
        setEditing({ ...condition })
        setEditingIndex(index)
    }

    function remove(key: string) {
        onConditionsChange(
            conditions.filter((condition) => condition.key !== key)
        )
    }

    function commit(condition: DraftCondition) {
        if (editingIndex === null) {
            onConditionsChange([...conditions, condition])
        } else {
            onConditionsChange(
                conditions.map((existing, index) =>
                    index === editingIndex ? condition : existing
                )
            )
        }

        setEditing(null)
        setEditingIndex(null)
    }

    return (
        <section className="space-y-5">
            <div className="space-y-1.5">
                <h2 className="text-lg font-semibold tracking-[-0.01em]">
                    How should submission to this Stryde be verified?
                </h2>
                <p className="max-w-[65ch] text-sm text-muted-foreground">
                    Anything StrydeSpot can check itself is checked when work is
                    submitted. What it cannot check, you decide yourself.
                </p>
            </div>

            {error ? (
                <p className="rounded-lg border border-border bg-muted/40 px-4 py-3 text-sm text-muted-foreground">
                    Conditions could not be loaded. Reload to try again.
                </p>
            ) : null}

            {isPending && !error ? (
                <Skeleton className="h-16 w-full rounded-xl" />
            ) : null}

            {!isPending && !error && conditions.length === 0 ? (
                <div className="rounded-xl border border-dashed border-border px-5 py-6 text-center">
                    <p className="text-sm font-medium">Nothing is checked yet</p>
                    <p className="mx-auto mt-1 max-w-[46ch] text-sm text-muted-foreground">
                        A Stryde needs at least one, so it is clear what
                        finishing it means.
                    </p>
                </div>
            ) : null}

            {conditions.length > 0 ? (
                <ul className="space-y-2">
                    {conditions.map((condition, index) => (
                        <ConditionRow
                            key={condition.key}
                            catalog={catalog}
                            condition={condition}
                            position={index + 1}
                            onEdit={() => openForEdit(condition, index)}
                            onRemove={() => remove(condition.key)}
                        />
                    ))}
                </ul>
            ) : null}

            {!isPending && !error ? (
                <Button type="button" variant="outline" onClick={openForNew}>
                    <Plus aria-hidden className="size-4" />
                    {conditions.length === 0
                        ? "Add a condition"
                        : "Add another condition"}
                </Button>
            ) : null}

            {conditions.length > 1 ? (
                <div className="space-y-2 rounded-xl border border-border p-4">
                    <Label>Does the contributor have to do all of these?</Label>
                    <div className="grid gap-2 sm:grid-cols-2">
                        <PolicyButton
                            active={policy === "all"}
                            onClick={() => onPolicyChange("all")}
                            title="All of them"
                            body="Every condition has to be met."
                        />
                        <PolicyButton
                            active={policy === "any"}
                            onClick={() => onPolicyChange("any")}
                            title="Any one of them"
                            body="Meeting one is enough."
                        />
                    </div>
                </div>
            ) : null}

            {errors.requirements ? (
                <p className="text-sm text-destructive">
                    {errors.requirements}
                </p>
            ) : null}

            {errors.params ? (
                <p className="text-sm text-destructive">{errors.params}</p>
            ) : null}

            {editing ? (
                <ConditionDialog
                    key={editingIndex ?? "new"}
                    catalog={catalog}
                    draft={editing}
                    position={editingIndex === null ? null : editingIndex + 1}
                    onCancel={() => {
                        setEditing(null)
                        setEditingIndex(null)
                    }}
                    onSave={commit}
                />
            ) : null}
        </section>
    )
}

/** One configured condition, in the contributor's words. */
function ConditionRow({
    catalog,
    condition,
    position,
    onEdit,
    onRemove,
}: {
    catalog: ConditionOption[]
    condition: DraftCondition
    position: number
    onEdit: () => void
    onRemove: () => void
}) {
    const option = find(catalog, condition)

    return (
        <li className="flex items-start gap-3 rounded-xl border border-border p-4">
            <span
                aria-hidden
                data-numeric
                className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full bg-primary/12 text-xs font-medium text-primary"
            >
                {position}
            </span>

            <div className="min-w-0 flex-1">
                <p className="text-sm leading-relaxed">
                    {option ? describe(option, condition) : "This condition"}
                </p>
                <p className="mt-0.5 text-xs text-muted-foreground">
                    {option?.automatic
                        ? `Checked automatically${
                              option.connection_required
                                  ? ` through the contributor's ${label(option.connection_required)} account`
                                  : ""
                          }`
                        : "You decide this one yourself"}
                </p>
            </div>

            <div className="flex shrink-0 items-center gap-1">
                <Button type="button" variant="ghost" size="sm" onClick={onEdit}>
                    Edit
                </Button>
                <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Remove condition ${position}`}
                    onClick={onRemove}
                >
                    <X aria-hidden className="size-4" />
                </Button>
            </div>
        </li>
    )
}

function find(
    catalog: ConditionOption[],
    condition: DraftCondition
): ConditionOption | undefined {
    return catalog.find(
        (candidate) =>
            candidate.provider === condition.provider &&
            candidate.method === condition.method
    )
}

function label(provider: string): string {
    return provider === "github" ? "GitHub" : provider === "x" ? "X" : provider
}

type Step = "source" | "condition" | "configure"

/**
 * Configuring one condition, one question at a time.
 *
 * "Who should check this" comes before "what has to be true", because that is the
 * order the knowledge arrives in: somebody knows whether their rule is about
 * GitHub, about X, or about something only they can judge, well before they know
 * which of the available conditions matches it.
 */
function ConditionDialog({
    catalog,
    draft,
    position,
    onCancel,
    onSave,
}: {
    catalog: ConditionOption[]
    draft: DraftCondition
    position: number | null
    onCancel: () => void
    onSave: (condition: DraftCondition) => void
}) {
    const [working, setWorking] = useState<DraftCondition>(draft)
    // Re-opening a condition that already has a provider would start here
    // anyway, and changing the source throws the configured detail away, so
    // beginning at the detail is the honest place to begin.
    const [step, setStep] = useState<Step>(
        draft.provider === "" ? "source" : "configure"
    )

    const option = find(catalog, working)
    const group = option?.group

    const groups = GROUP_ORDER.map((candidate) => ({
        group: candidate,
        example: catalog.find((entry) => entry.group === candidate),
    })).filter((entry) => entry.example !== undefined)

    const incomplete = (option?.fields ?? []).filter(
        (field) => field.required && !isFilled(working.params[field.name])
    )

    function chooseSource(chosen: string) {
        const first = catalog.find((candidate) => candidate.group === chosen)
        if (!first) return

        setWorking({
            ...working,
            provider: first.provider,
            method: first.method,
            params: {},
        })
        setStep("condition")
    }

    function chooseOption(chosen: ConditionOption) {
        setWorking({
            ...working,
            provider: chosen.provider,
            method: chosen.method,
            params: {},
        })
        setStep("configure")
    }

    const heading =
        step === "source"
            ? "Who should check this?"
            : step === "condition"
              ? "What has to be true?"
              : (option?.label ?? "Set the details")

    return (
        <Dialog open onOpenChange={(open) => (open ? undefined : onCancel())}>
            <DialogContent className="sm:max-w-lg">
                <DialogHeader>
                    <DialogTitle>
                        {position === null
                            ? "Add a condition"
                            : `Condition ${position}`}
                    </DialogTitle>
                    <DialogDescription>{heading}</DialogDescription>
                </DialogHeader>

                {step === "source" ? (
                    <div className="grid gap-2">
                        {groups.map(({ group: candidate, example }) => (
                            <button
                                key={candidate}
                                type="button"
                                onClick={() => chooseSource(candidate)}
                                className="rounded-lg border border-border px-4 py-3 text-left transition-colors hover:border-foreground/25"
                            >
                                <span className="block text-sm font-medium">
                                    {example?.group_label}
                                </span>
                                <span className="mt-0.5 block text-xs text-muted-foreground">
                                    {example?.group_help}
                                </span>
                            </button>
                        ))}
                    </div>
                ) : null}

                {step === "condition" ? (
                    <div className="space-y-3">
                        <ul className="space-y-1.5">
                            {catalog
                                .filter(
                                    (candidate) => candidate.group === group
                                )
                                .map((candidate) => (
                                    <li key={candidate.method}>
                                        <button
                                            type="button"
                                            onClick={() =>
                                                chooseOption(candidate)
                                            }
                                            className="w-full rounded-lg border border-border px-4 py-3 text-left transition-colors hover:border-foreground/25"
                                        >
                                            <span className="block text-sm font-medium">
                                                {candidate.label}
                                            </span>
                                            <span className="mt-0.5 block text-xs text-muted-foreground">
                                                {candidate.help}
                                            </span>
                                        </button>
                                    </li>
                                ))}
                        </ul>

                        <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            onClick={() => setStep("source")}
                        >
                            <ArrowLeft aria-hidden className="size-4" />
                            Back
                        </Button>
                    </div>
                ) : null}

                {step === "configure" && option ? (
                    <div className="space-y-4">
                        {option.fields.length > 0 ? (
                            <div className="grid gap-4">
                                {option.fields.map((field) => (
                                    <FieldControl
                                        key={field.name}
                                        field={field}
                                        value={working.params[field.name]}
                                        onChange={(value) =>
                                            setWorking({
                                                ...working,
                                                params: {
                                                    ...working.params,
                                                    [field.name]: value,
                                                },
                                            })
                                        }
                                    />
                                ))}
                            </div>
                        ) : (
                            <p className="text-sm text-muted-foreground">
                                This one needs no further detail.
                            </p>
                        )}

                        <PreviewLine condition={working} />

                        {option.fields.length > 0 ? (
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                onClick={() => setStep("condition")}
                            >
                                <ArrowLeft aria-hidden className="size-4" />
                                Back
                            </Button>
                        ) : null}
                    </div>
                ) : null}

                <DialogFooter>
                    <Button type="button" variant="ghost" onClick={onCancel}>
                        Cancel
                    </Button>

                    {step === "configure" ? (
                        <Button
                            type="button"
                            disabled={incomplete.length > 0}
                            onClick={() => onSave(working)}
                        >
                            <Check aria-hidden className="size-4" />
                            {position === null ? "Add condition" : "Save"}
                        </Button>
                    ) : null}
                </DialogFooter>
            </DialogContent>
        </Dialog>
    )
}

/**
 * The condition as a contributor will read it.
 *
 * Asked of the API while the creator types, so the sentence is the real one with
 * their own values in it: a post containing "@stackswars", not "the words you
 * set". The request is debounced, because a round trip per keystroke would be
 * wasteful, and the previous answer is held while the next is in flight so the
 * line does not flicker.
 */
function PreviewLine({ condition }: { condition: DraftCondition }) {
    const [settled, setSettled] = useState<DraftCondition>(condition)

    useEffect(() => {
        const timer = setTimeout(() => setSettled(condition), 250)
        return () => clearTimeout(timer)
    }, [condition])

    const { data } = useQuery({
        queryKey: [
            "verification",
            "preview",
            settled.provider,
            settled.method,
            settled.params,
        ],
        queryFn: () =>
            verification.preview([
                {
                    provider: settled.provider,
                    method: settled.method,
                    params: settled.params,
                },
            ]),
        enabled: settled.provider !== "" && settled.method !== "",
        retry: false,
    })

    const previewed = data?.data[0]

    if (!previewed) return null

    return (
        <div
            className={cn(
                "rounded-lg border px-4 py-3",
                previewed.valid
                    ? "border-border bg-muted/40"
                    : "border-destructive/30 bg-destructive/5"
            )}
        >
            <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                The contributor will be asked to
            </p>
            <p className="mt-1.5 text-sm leading-relaxed">
                {previewed.summary}
            </p>
            {previewed.problem ? (
                <p className="mt-2 text-xs text-destructive">
                    {previewed.problem}
                </p>
            ) : null}
        </div>
    )
}

function FieldControl({
    field,
    value,
    onChange,
}: {
    field: ConditionOption["fields"][number]
    value: unknown
    onChange: (value: unknown) => void
}) {
    const id = `condition-field-${field.name}`

    if (field.kind === "choice") {
        return (
            <div className="space-y-1.5">
                <Label htmlFor={id}>{field.label}</Label>
                <Select
                    value={typeof value === "string" ? value : ""}
                    onValueChange={(chosen) => onChange(chosen ?? "")}
                >
                    <SelectTrigger id={id} className="w-full">
                        <SelectValue placeholder="Choose one">
                            {(chosen) =>
                                field.choices.find((c) => c === chosen) ??
                                "Choose one"
                            }
                        </SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                        {field.choices.map((choice) => (
                            <SelectItem key={choice} value={choice}>
                                {choice}
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>
                <p className="text-xs text-muted-foreground">{field.help}</p>
            </div>
        )
    }

    return (
        <div className="space-y-1.5">
            <Label htmlFor={id}>
                {field.label}
                {!field.required ? (
                    <span className="font-normal text-muted-foreground">
                        {" "}
                        (optional)
                    </span>
                ) : null}
            </Label>

            <Input
                id={id}
                value={valueToText(value)}
                inputMode={field.kind === "hours" ? "numeric" : "text"}
                placeholder={placeholderFor(field)}
                onChange={(event) =>
                    onChange(
                        field.kind === "hours"
                            ? numberOrText(event.target.value)
                            : event.target.value
                    )
                }
            />

            <p className="text-xs text-muted-foreground">{field.help}</p>
        </div>
    )
}

function placeholderFor(field: ConditionOption["fields"][number]): string {
    if (field.kind === "reference") {
        return field.name === "repository" ? "owner/repo" : "https://…"
    }
    if (field.kind === "hours") return "24"
    if (field.kind === "words") return "@stackswars"
    if (field.name === "handle") return "yourhandle"
    return ""
}

function isFilled(value: unknown): boolean {
    if (typeof value === "string") return value.trim() !== ""
    if (typeof value === "number") return true
    if (Array.isArray(value)) return value.length > 0
    return false
}

/** Hours arrive as a number and are edited as text. */
function numberOrText(raw: string): unknown {
    const parsed = Number.parseInt(raw, 10)
    return Number.isNaN(parsed) ? raw : parsed
}

function valueToText(value: unknown): string {
    if (typeof value === "string") return value
    if (typeof value === "number") return String(value)
    // A word list comes back as an array from the API and is edited as text.
    if (Array.isArray(value)) return value.join(" ")
    return ""
}

function PolicyButton({
    active,
    onClick,
    title,
    body,
}: {
    active: boolean
    onClick: () => void
    title: string
    body: string
}) {
    return (
        <button
            type="button"
            onClick={onClick}
            aria-pressed={active}
            className={cn(
                "flex-1 rounded-lg border p-3 text-left transition-colors",
                active
                    ? "border-primary bg-primary/5"
                    : "border-border hover:border-foreground/25"
            )}
        >
            <span className="block text-sm font-medium">{title}</span>
            <span className="mt-0.5 block text-xs text-muted-foreground">
                {body}
            </span>
        </button>
    )
}

/**
 * One condition, in words.
 *
 * Used to list a condition in the form, before the Stryde exists and so before
 * the API has anything to summarise. It mirrors the API's wording for the fields
 * this form can set, and the moment the condition is saved the dialog has already
 * shown the API's own sentence, so the two are checked against each other as the
 * creator writes.
 */
function describe(option: ConditionOption, condition: DraftCondition): string {
    const text = (name: string) => {
        const value = condition.params[name]
        return typeof value === "string" && value.trim() !== ""
            ? value
            : undefined
    }

    switch (`${option.provider}/${option.method}`) {
        case "github/pr_merged": {
            const repo = text("repository") ?? "a repository"
            const branch = text("base_branch")
            return `Open a pull request in ${repo}${
                branch ? ` against ${branch}` : ""
            }, and have it merged.`
        }
        case "github/pr_opened":
            return `Open a pull request in ${text("repository") ?? "a repository"}.`
        case "github/issue_opened":
            return `Open an issue in ${text("repository") ?? "a repository"}.`
        case "github/pr_reviewed":
            return `Review a pull request in ${text("repository") ?? "a repository"}.`
        case "x/post_created": {
            const words = condition.params.must_contain
            const list =
                Array.isArray(words) && words.length > 0
                    ? words.map((word) => `"${String(word)}"`).join(" and ")
                    : "the words you set"
            const hours = condition.params.within_hours
            return `Publish a post containing ${list}${
                typeof hours === "number" ? ` within ${hours} hours` : ""
            }.`
        }
        case "x/account_interaction": {
            const verb =
                condition.params.interaction === "like"
                    ? "Like"
                    : condition.params.interaction === "repost"
                      ? "Repost"
                      : "Like or repost"
            return `${verb} ${text("post_url") ?? "the post you name"}.`
        }
        case "x/mentions_account":
            return `Publish a post mentioning @${text("handle") ?? "you"}.`
        case "human/manual_approval": {
            const expectation = text("expectation")
            return expectation
                ? `You check this yourself: ${expectation}`
                : "You check this yourself."
        }
        default:
            return option.label
    }
}

/** The requirement rows these conditions become. */
export function toRequirements(conditions: DraftCondition[]) {
    return conditions.map((condition) => ({
        provider: condition.provider,
        method: condition.method,
        params: condition.params,
        is_required: true,
        // A condition judged by a person is `manual`. The others are settled by
        // their provider and need no confirmation, which is what makes automatic
        // approval possible in a later phase.
        mode: condition.provider === "human" ? "manual" : "automatic",
    }))
}

/** The shape the API returns once the requirements exist. Unused at runtime. */
export type { RequirementView }
