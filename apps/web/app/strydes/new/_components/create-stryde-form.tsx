"use client"

import { useState } from "react"
import { useRouter, useSearchParams } from "next/navigation"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, projects, strydes, type CreateStrydeInput } from "@/lib/api"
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
import { EmptyState } from "@/components/states/empty"
import { ButtonLink } from "@/components/ui/button-link"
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
 * Publishing work.
 *
 * The reward fields appear only for the asset chosen, because the four assets
 * have different requirements and showing all of them at once invites a
 * combination the API will refuse. A Stryde is created as a draft, so nothing
 * here is a commitment until it is published.
 */
export function CreateStrydeForm() {
    const router = useRouter()
    const params = useSearchParams()
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const presetProject = params.get("project")

    const [projectId, setProjectId] = useState(presetProject ?? "")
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

    // Every project the viewer can administer, gathered from the organizations
    // they belong to.
    const { data: organizations } = useQuery({
        queryKey: ["organizations", "mine"],
        queryFn: async () => {
            const response = await (
                await import("@/lib/api")
            ).organizations.mine(token ?? "")
            return response.data
        },
        enabled: token !== null,
    })

    const { data: projectList } = useQuery({
        queryKey: ["projects", "for-create", organizations?.map((o) => o.id)],
        queryFn: async () => {
            const responses = await Promise.all(
                (organizations ?? []).map((organization) =>
                    projects.list({ organization: organization.id, limit: 50 })
                )
            )
            return responses.flatMap((response) => response.data)
        },
        enabled: token !== null && organizations !== undefined,
    })

    const create = useMutation({
        mutationFn: (input: CreateStrydeInput) =>
            strydes.create(projectId, input, token ?? ""),
        onSuccess: async (stryde) => {
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            toast.success("Draft created. Publish it when it is ready.")
            router.push(`/strydes/${stryde.id}`)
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

    if (organizations !== undefined && (projectList ?? []).length === 0) {
        return (
            <EmptyState
                title="No project yet"
                description="Work is published under a project. Create an organization and a project, then post work against it."
                action={
                    <ButtonLink href="/dashboard/organizations">
                        Create a project
                    </ButtonLink>
                }
            />
        )
    }

    return (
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
            <Field label="Project" error={errors.form}>
                <Select
                    value={projectId}
                    onValueChange={(value) => setProjectId(value ?? "")}
                >
                    <SelectTrigger className="w-full">
                        <SelectValue placeholder="Choose a project" />
                    </SelectTrigger>
                    <SelectContent>
                        {(projectList ?? []).map((project) => (
                            <SelectItem key={project.id} value={project.id}>
                                {project.organization_name} · {project.name}
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>
            </Field>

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
                    disabled={create.isPending || projectId === ""}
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
