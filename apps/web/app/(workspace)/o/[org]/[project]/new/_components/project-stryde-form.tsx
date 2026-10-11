"use client"

import { useState } from "react"
import Link from "next/link"
import { useRouter } from "next/navigation"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, organizations, projects, strydes, type CreateStrydeInput } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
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
import {
    VerificationComposer,
    toRequirements,
    type DraftCondition,
    type Policy,
} from "./verification-composer"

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

    const [title, setTitle] = useState("")
    const [summary, setSummary] = useState("")
    const [description, setDescription] = useState("")
    const [kind, setKind] = useState("task")
    const [applicationMode, setApplicationMode] = useState("open")
    const [capacity, setCapacity] = useState(1)
    const [rewardAsset, setRewardAsset] = useState("none")
    const [rewardAmount, setRewardAmount] = useState("")
    const [rewardChainId, setRewardChainId] = useState(
        String(SUPPORTED_CHAINS[0].chainId)
    )
    const [rewardCurrency, setRewardCurrency] = useState("USD")
    const [errors, setErrors] = useState<Record<string, string>>({})

    // Verification is its own step, because it is what a creator is most likely
    // to get wrong and what a contributor is most affected by.
    const [conditions, setConditions] = useState<DraftCondition[]>([])
    const [policy, setPolicy] = useState<Policy>("all")

    // Read for the heading, so the creator can see which project they are
    // publishing into without being able to change it by accident.
    const organization = useQuery({
        queryKey: ["organization", organizationSlug],
        queryFn: () => organizations.get(organizationSlug, { token }),
    })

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

                const input: CreateStrydeInput = {
                    title,
                    summary: summary.trim() || undefined,
                    description: description.trim() || undefined,
                    kind,
                    application_mode: applicationMode,
                    capacity,
                    reward_asset: rewardAsset,
                }

                if (rewardAsset !== "none") {
                    input.reward_amount = rewardAmount
                    if (rewardAsset === "fiat") {
                        input.reward_currency = rewardCurrency
                    } else {
                        input.reward_chain_id = Number(rewardChainId)
                    }
                }

                // Whatever the composer assembled. The API validates it
                // against the same catalog the form was built from, so a
                // misconfigured condition is refused while creating the Stryde
                // rather than at submission, when somebody has already done the
                // work.
                input.requirements = toRequirements(conditions)
                input.requirement_policy = policy

                create.mutate(input)
            }}
        >
            <Field
                label="Title"
                error={errors.title}
                hint="The title contributors see."
            >
                <Input
                    value={title}
                    onChange={(event) => setTitle(event.target.value)}
                    placeholder="Add wallet connect to the app"
                    required
                />
            </Field>

            <Field label="Summary" error={errors.summary} hint="One sentence.">
                <Input
                    value={summary}
                    onChange={(event) => setSummary(event.target.value)}
                    placeholder="Wire up the standard wallet connection flow"
                />
            </Field>

            <Field
                label="Description"
                error={errors.description}
                hint="Context, expectations, anything a contributor should know."
            >
                <Textarea
                    value={description}
                    onChange={(event) => setDescription(event.target.value)}
                    rows={6}
                />
            </Field>

            <div className="grid gap-4 sm:grid-cols-2">
                <Field label="Type" error={errors.kind}>
                    <Select
                        value={kind}
                        onValueChange={(value) => setKind(value ?? "task")}
                    >
                        <SelectTrigger className="w-full">
                            <SelectValue>
                                {(value) =>
                                    labelFor(STRYDE_KINDS, value as never)
                                }
                            </SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                            {STRYDE_KINDS.map((option) => (
                                <SelectItem
                                    key={option.value}
                                    value={option.value}
                                >
                                    {option.label}
                                </SelectItem>
                            ))}
                        </SelectContent>
                    </Select>
                </Field>

                <Field
                    label="How contributors join"
                    error={errors.application_mode}
                >
                    <Select
                        value={applicationMode}
                        onValueChange={(value) =>
                            setApplicationMode(value ?? "open")
                        }
                    >
                        <SelectTrigger className="w-full">
                            <SelectValue>
                                {(value) =>
                                    labelFor(APPLICATION_MODES, value as never)
                                }
                            </SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                            {APPLICATION_MODES.map((option) => (
                                <SelectItem
                                    key={option.value}
                                    value={option.value}
                                >
                                    {option.label}
                                </SelectItem>
                            ))}
                        </SelectContent>
                    </Select>
                </Field>
            </div>

            <Field
                label="Places"
                error={errors.capacity}
                hint="How many people can hold this at once."
            >
                <Input
                    type="number"
                    min={1}
                    max={1000}
                    value={capacity}
                    onChange={(event) =>
                        setCapacity(Number(event.target.value))
                    }
                    className="w-32"
                />
            </Field>

            <fieldset className="space-y-4">
                <legend className="text-sm font-medium">Reward</legend>

                <Field label="What it pays" error={errors.reward_asset}>
                    <Select
                        value={rewardAsset}
                        onValueChange={(value) =>
                            setRewardAsset(value ?? "none")
                        }
                    >
                        <SelectTrigger className="w-full sm:w-64">
                            <SelectValue>
                                {(value) =>
                                    labelFor(REWARD_ASSETS, value as never)
                                }
                            </SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                            {REWARD_ASSETS.map((option) => (
                                <SelectItem
                                    key={option.value}
                                    value={option.value}
                                >
                                    {option.label}
                                </SelectItem>
                            ))}
                        </SelectContent>
                    </Select>
                </Field>

                {rewardAsset !== "none" ? (
                    <>
                        <Field
                            label="Amount"
                            error={errors.reward_amount}
                            hint="A whole number, in the smallest unit. No decimal point."
                        >
                            <Input
                                value={rewardAmount}
                                onChange={(event) =>
                                    setRewardAmount(event.target.value)
                                }
                                inputMode="numeric"
                                placeholder="500"
                                required
                                className="w-40"
                            />
                        </Field>

                        {rewardAsset === "fiat" ? (
                            <Field
                                label="Currency"
                                error={errors.reward_currency}
                                hint="A three-letter code."
                            >
                                <Input
                                    value={rewardCurrency}
                                    onChange={(event) =>
                                        setRewardCurrency(
                                            event.target.value.toUpperCase()
                                        )
                                    }
                                    maxLength={3}
                                    className="w-24"
                                />
                            </Field>
                        ) : (
                            <Field
                                label="Network"
                                error={errors.reward_chain_id}
                            >
                                <Select
                                    value={rewardChainId}
                                    onValueChange={(value) =>
                                        setRewardChainId(value ?? rewardChainId)
                                    }
                                >
                                    <SelectTrigger className="w-full sm:w-64">
                                        <SelectValue />
                                    </SelectTrigger>
                                    <SelectContent>
                                        {SUPPORTED_CHAINS.map((chain) => (
                                            <SelectItem
                                                key={chain.chainId}
                                                value={String(chain.chainId)}
                                            >
                                                {chain.name}
                                            </SelectItem>
                                        ))}
                                    </SelectContent>
                                </Select>
                            </Field>
                        )}
                    </>
                ) : null}
            </fieldset>

            <VerificationComposer
                conditions={conditions}
                policy={policy}
                onConditionsChange={setConditions}
                onPolicyChange={setPolicy}
                errors={errors}
            />

            {errors.form ? (
                <p className="text-sm text-destructive" role="alert">
                    {errors.form}
                </p>
            ) : null}

            <div className="flex gap-2">
                <Button
                    type="submit"
                    disabled={create.isPending}
                >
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
