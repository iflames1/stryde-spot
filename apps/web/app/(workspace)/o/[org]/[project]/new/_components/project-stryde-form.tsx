"use client"

import { useState } from "react"
import Link from "next/link"
import { useRouter } from "next/navigation"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, projects, strydes, type CreateStrydeInput } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import {
    readStrydeDraft,
    useStrydeActions,
    useStrydeField,
} from "@/stores/stryde-form-store"
import { useOrganization } from "@/lib/queries/organizations"
import { SUPPORTED_CHAINS } from "@/lib/chains"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from "@/components/ui/select"
import {
    APPLICATION_MODES,
    REWARD_ASSETS,
    STRYDE_KINDS,
    labelFor,
} from "@/lib/vocabulary"
import { VerificationComposer, toRequirements } from "./verification-composer"

/**
 * Publishing a Stryde into a known project.
 *
 * The project comes from the path rather than from a picker. There is nothing to
 * choose, so there is no way to publish into the wrong project, no list of every
 * project across every organization to page through, and no project identifier in
 * the form at all.
 *
 * The reward fields appear only for the asset chosen, because the four assets have
 * different requirements and showing all of them at once invites a combination the
 * API will refuse. A Stryde is created as a draft, so nothing here is a
 * commitment until it is published.
 */
export function ProjectStrydeForm({
    organizationSlug,
    projectSlug,
}: {
    organizationSlug: string
    projectSlug: string
}) {
    const router = useRouter()
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const { reset } = useStrydeActions()

    // The one draft value this component reads, because it decides whether the
    // reward fields exist at all. The rest is read at submit, so a keystroke in a
    // field re-renders that field and not the form around it.
    const rewardAsset = useStrydeField("rewardAsset")

    const [errors, setErrors] = useState<Record<string, string>>({})

    // Read for the heading, so the creator can see which project they are
    // publishing into without being able to change it by accident.
    const organization = useOrganization(organizationSlug)

    const project = useQuery({
        queryKey: ["project", organizationSlug, projectSlug],
        queryFn: () =>
            projects.get({
                organization: organizationSlug,
                project: projectSlug,
            }),
    })

    const create = useMutation({
        mutationFn: (input: CreateStrydeInput) =>
            strydes.create(
                { organization: organizationSlug, project: projectSlug },
                input,
                token ?? ""
            ),
        onSuccess: async (stryde) => {
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            await queryClient.invalidateQueries({ queryKey: ["project"] })
            // The draft is a Stryde now. Leaving it in the store would open the
            // next one holding a copy of the last.
            reset()
            toast.success("Draft created. Publish it when it is ready.")
            router.push(`/strydes/${stryde.path}`)
        },
        onError: (error) => {
            if (error instanceof ApiError) {
                setErrors(error.fieldErrors())
                if (error.fields.length === 0)
                    setErrors({ form: error.message })
                return
            }
            setErrors({ form: "Could not create the draft." })
        },
    })

    return (
        <div className="space-y-8">
            <header className="space-y-2">
                <p className="text-sm text-muted-foreground">
                    <Link
                        href={`/o/${organizationSlug}`}
                        className="hover:text-foreground"
                    >
                        {organization.data?.name ?? "Organization"}
                    </Link>
                    {" / "}
                    <Link
                        href={`/o/${organizationSlug}/${projectSlug}`}
                        className="hover:text-foreground"
                    >
                        {project.data?.name ?? "Project"}
                    </Link>
                </p>

                <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                    Post a Stryde
                </h1>
                <p className="max-w-[65ch] text-sm text-muted-foreground">
                    It starts as a draft. Publish it when the requirements read
                    the way you want.
                </p>
            </header>

            <form
                className="space-y-6"
                onSubmit={(event) => {
                    event.preventDefault()
                    setErrors({})

                    const draft = readStrydeDraft()

                    const input: CreateStrydeInput = {
                        title: draft.title,
                        summary: draft.summary.trim() || undefined,
                        description: draft.description.trim() || undefined,
                        kind: draft.kind,
                        application_mode: draft.applicationMode,
                        capacity: draft.capacity,
                        reward_asset: draft.rewardAsset,
                    }

                    if (draft.rewardAsset !== "none") {
                        input.reward_amount = draft.rewardAmount
                        if (draft.rewardAsset === "fiat") {
                            input.reward_currency = draft.rewardCurrency
                        } else {
                            input.reward_chain_id = Number(draft.rewardChainId)
                        }
                    }

                    // Whatever the composer assembled. The API validates it
                    // against the same catalog the form was built from, so a
                    // misconfigured condition is refused while creating the Stryde
                    // rather than at submission, when somebody has already done the
                    // work.
                    input.requirements = toRequirements(draft.conditions)
                    input.requirement_policy = draft.policy

                    create.mutate(input)
                }}
            >
                <DraftText
                    name="title"
                    label="Title"
                    hint="The title contributors see."
                    error={errors.title}
                    placeholder="Add wallet connect to the app"
                    required
                />

                <DraftText
                    name="summary"
                    label="Summary"
                    hint="One sentence."
                    error={errors.summary}
                    placeholder="Wire up the standard wallet connection flow"
                />

                <DraftText
                    name="description"
                    label="Description"
                    hint="Context, expectations, anything a contributor should know."
                    error={errors.description}
                    rows={6}
                />

                <div className="grid gap-4 sm:grid-cols-2">
                    <DraftSelect
                        name="kind"
                        label="Type"
                        error={errors.kind}
                        options={STRYDE_KINDS}
                        fallback="task"
                        triggerClassName="w-full"
                        valueLabel={(value) =>
                            labelFor(STRYDE_KINDS, value as never)
                        }
                    />

                    <DraftSelect
                        name="applicationMode"
                        label="How contributors join"
                        error={errors.application_mode}
                        options={APPLICATION_MODES}
                        fallback="open"
                        triggerClassName="w-full"
                        valueLabel={(value) =>
                            labelFor(APPLICATION_MODES, value as never)
                        }
                    />
                </div>

                <DraftNumber
                    name="capacity"
                    label="Places"
                    hint="How many people can hold this at once."
                    error={errors.capacity}
                    min={1}
                    max={1000}
                    className="w-32"
                />

                <fieldset className="space-y-4">
                    <legend className="text-sm font-medium">Reward</legend>

                    <DraftSelect
                        name="rewardAsset"
                        label="What it pays"
                        error={errors.reward_asset}
                        options={REWARD_ASSETS}
                        fallback="none"
                        triggerClassName="w-full sm:w-64"
                        valueLabel={(value) =>
                            labelFor(REWARD_ASSETS, value as never)
                        }
                    />

                    {rewardAsset !== "none" ? (
                        <>
                            <DraftText
                                name="rewardAmount"
                                label="Amount"
                                hint="A whole number, in the smallest unit. No decimal point."
                                error={errors.reward_amount}
                                placeholder="500"
                                inputMode="numeric"
                                required
                                className="w-40"
                            />

                            {rewardAsset === "fiat" ? (
                                <DraftText
                                    name="rewardCurrency"
                                    label="Currency"
                                    hint="A three-letter code."
                                    error={errors.reward_currency}
                                    maxLength={3}
                                    className="w-24"
                                    transform={(value) => value.toUpperCase()}
                                />
                            ) : (
                                <DraftSelect
                                    name="rewardChainId"
                                    label="Network"
                                    error={errors.reward_chain_id}
                                    options={SUPPORTED_CHAINS.map((chain) => ({
                                        value: String(chain.chainId),
                                        label: chain.name,
                                    }))}
                                    triggerClassName="w-full sm:w-64"
                                />
                            )}
                        </>
                    ) : null}
                </fieldset>

                <VerificationComposer errors={errors} />

                {errors.form ? (
                    <p className="text-sm text-destructive" role="alert">
                        {errors.form}
                    </p>
                ) : null}

                <div className="flex gap-2">
                    <Button type="submit" disabled={create.isPending}>
                        {create.isPending ? "Creating…" : "Create draft"}
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        onClick={() => router.back()}
                    >
                        Cancel
                    </Button>
                </div>
            </form>
        </div>
    )
}

function Field({
    label,
    hint,
    error,
    children,
}: {
    label: string
    hint?: string
    error?: string
    children: React.ReactNode
}) {
    return (
        <div className="space-y-1.5">
            <Label>{label}</Label>
            {children}
            {error ? (
                <p className="text-xs text-destructive">{error}</p>
            ) : hint ? (
                <p className="text-xs text-muted-foreground">{hint}</p>
            ) : null}
        </div>
    )
}

/**
 * A text field bound to one key of the draft.
 *
 * Each field reads and writes its own key rather than being handed a value, so a
 * keystroke re-renders the field it was typed in and nothing else. `required` and
 * `rows` choose between an input and a textarea, because title, summary and
 * amount want one and the description wants the other.
 */
function DraftText({
    name,
    label,
    hint,
    error,
    placeholder,
    rows,
    required,
    inputMode,
    maxLength,
    className,
    transform,
}: {
    name:
        "title" | "summary" | "description" | "rewardAmount" | "rewardCurrency"
    label: string
    hint?: string
    error?: string
    placeholder?: string
    rows?: number
    required?: boolean
    inputMode?: "numeric"
    maxLength?: number
    className?: string
    /** Applied to what was typed, before it reaches the draft. */
    transform?: (value: string) => string
}) {
    const value = useStrydeField(name)
    const { set } = useStrydeActions()

    function change(raw: string) {
        set(name, transform ? transform(raw) : raw)
    }

    return (
        <Field label={label} hint={hint} error={error}>
            {rows ? (
                <Textarea
                    value={value}
                    onChange={(event) => change(event.target.value)}
                    rows={rows}
                />
            ) : (
                <Input
                    value={value}
                    onChange={(event) => change(event.target.value)}
                    placeholder={placeholder}
                    inputMode={inputMode}
                    maxLength={maxLength}
                    required={required}
                    className={className}
                />
            )}
        </Field>
    )
}

/** A number field bound to one key of the draft. */
function DraftNumber({
    name,
    label,
    hint,
    error,
    min,
    max,
    className,
}: {
    name: "capacity"
    label: string
    hint?: string
    error?: string
    min?: number
    max?: number
    className?: string
}) {
    const value = useStrydeField(name)
    const { set } = useStrydeActions()

    return (
        <Field label={label} hint={hint} error={error}>
            <Input
                type="number"
                min={min}
                max={max}
                value={value}
                onChange={(event) => set(name, Number(event.target.value))}
                className={className}
            />
        </Field>
    )
}

/** A select bound to one key of the draft. */
function DraftSelect({
    name,
    label,
    error,
    options,
    fallback,
    triggerClassName,
    valueLabel,
}: {
    name: "kind" | "applicationMode" | "rewardAsset" | "rewardChainId"
    label: string
    error?: string
    options: { value: string; label: string }[]
    /** Used when the select reports no value. The draft's own is kept without one. */
    fallback?: string
    triggerClassName?: string
    valueLabel?: (value: string) => React.ReactNode
}) {
    const value = useStrydeField(name)
    const { set } = useStrydeActions()

    return (
        <Field label={label} error={error}>
            <Select
                value={value}
                onValueChange={(chosen) =>
                    set(name, chosen ?? fallback ?? value)
                }
            >
                <SelectTrigger className={triggerClassName}>
                    {valueLabel ? (
                        <SelectValue>
                            {(chosen) => valueLabel(chosen as string)}
                        </SelectValue>
                    ) : (
                        <SelectValue />
                    )}
                </SelectTrigger>
                <SelectContent>
                    {options.map((option) => (
                        <SelectItem key={option.value} value={option.value}>
                            {option.label}
                        </SelectItem>
                    ))}
                </SelectContent>
            </Select>
        </Field>
    )
}
