"use client"

import { useState } from "react"
import Link from "next/link"
import { useRouter } from "next/navigation"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, projects, strydes, type CreateStrydeInput } from "@/lib/api"
import { dollarsToMinorUnits } from "@/lib/format"
import { useAuthToken } from "@/stores/auth-store"
import {
    readStrydeDraft,
    useStrydeActions,
    useStrydeField,
} from "@/stores/stryde-form-store"
import { useOrganization } from "@/lib/queries/organizations"
import { AEVUM_TESTNET, TUSD8_ADDRESS, TUSD8_DECIMALS } from "@/lib/chains"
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
import { APPLICATION_MODES, STRYDE_KINDS, labelFor } from "@/lib/vocabulary"
import { VerificationComposer, toRequirements } from "./verification-composer"

/**
 * Publishing a Stryde into a known project.
 *
 * The project comes from the path rather than from a picker. There is nothing to
 * choose, so there is no way to publish into the wrong project, no list of every
 * project across every organization to page through, and no project identifier in
 * the form at all.
 *
 * The reward is a single dollar amount, and an empty amount means the
 * opportunity is unpaid. Settlement happens in a stablecoin, but that is an
 * implementation detail: asking a creator to choose a network and paste a token
 * address would describe our plumbing, not their opportunity.
 *
 * A Stryde is created as a draft, so nothing here is a commitment until it is
 * published.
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

    // Every field reads its own draft key, so a keystroke re-renders the field
    // it was typed in and not the form around it. The form reads the whole draft
    // once, at submit.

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

                    // Empty means unpaid. Anything else has to be an amount we
                    // can represent exactly, so a malformed value is refused
                    // here rather than turned into a guessed one.
                    const reward = draft.rewardAmount.trim()
                    const rewardAmount =
                        reward === ""
                            ? null
                            : dollarsToMinorUnits(reward, TUSD8_DECIMALS)

                    if (reward !== "" && rewardAmount === null) {
                        setErrors({
                            reward_amount:
                                "Enter an amount like 500 or 500.00, with up to two decimal places.",
                        })
                        return
                    }

                    if (rewardAmount === "0") {
                        setErrors({
                            reward_amount:
                                "Enter an amount greater than zero, or leave it blank for unpaid work.",
                        })
                        return
                    }

                    const input: CreateStrydeInput = {
                        title: draft.title,
                        summary: draft.summary.trim() || undefined,
                        description: draft.description.trim() || undefined,
                        kind: draft.kind,
                        application_mode: draft.applicationMode,
                        capacity: draft.capacity,
                        reward_asset: rewardAmount === null ? "none" : "erc20",
                    }

                    if (rewardAmount !== null) {
                        input.reward_amount = rewardAmount
                        input.reward_chain_id = AEVUM_TESTNET.chainId
                        input.reward_token_address = TUSD8_ADDRESS
                    }

                    // Whatever the composer assembled. The API validates it
                    // against the same catalog the form was built from, so a
                    // misconfigured condition is refused while creating the Stryde
                    // rather than at submission, when somebody has already done the
                    // work.
                    // A draft with no requirements cannot be published, and
                    // there is no editor on the draft page. Refusing here is the
                    // difference between a message and a dead end.
                    if (draft.conditions.length === 0) {
                        setErrors({
                            requirements:
                                "Add at least one requirement. A Stryde cannot be published without one, and an unpublished Stryde cannot be funded.",
                        })
                        return
                    }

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

                <fieldset className="space-y-2">
                    <legend className="text-sm font-medium">Reward</legend>

                    <DraftText
                        name="rewardAmount"
                        label="Amount"
                        hint="Leave blank if this opportunity is unpaid. Rewards are released when you approve the work."
                        error={errors.reward_amount}
                        placeholder="500"
                        inputMode="decimal"
                        prefix="$"
                        className="w-40"
                    />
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
    prefix,
    className,
    transform,
}: {
    name: "title" | "summary" | "description" | "rewardAmount"
    label: string
    hint?: string
    error?: string
    placeholder?: string
    rows?: number
    required?: boolean
    inputMode?: "numeric" | "decimal"
    maxLength?: number
    /** A symbol shown before the input, for money. */
    prefix?: string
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
            ) : prefix ? (
                <div className="flex items-center gap-2">
                    <span aria-hidden className="text-sm text-muted-foreground">
                        {prefix}
                    </span>
                    <Input
                        value={value}
                        onChange={(event) => change(event.target.value)}
                        placeholder={placeholder}
                        inputMode={inputMode}
                        maxLength={maxLength}
                        required={required}
                        className={className}
                    />
                </div>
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
    name: "kind" | "applicationMode"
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
