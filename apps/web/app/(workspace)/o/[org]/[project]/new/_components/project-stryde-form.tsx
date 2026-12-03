"use client"

import { useState } from "react"
import { Minus, Plus } from "lucide-react"
import Link from "next/link"
import { useRouter } from "next/navigation"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { usePublicClient, useWriteContract } from "wagmi"
import { erc20Abi, type Address, type Hex } from "viem"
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
import { strydeEscrowAbi } from "@/lib/escrow/abi"
import { useWalletLink } from "@/lib/wallet/use-wallet-link"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"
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
import { STRYDE_KINDS, labelFor } from "@/lib/vocabulary"
import { VerificationComposer, toRequirements } from "./verification-composer"

/**
 * Posting a Stryde into a known project.
 *
 * The reward is decided here and locked here. There is no separate funding step:
 * the form creates the draft, asks the wallet to fund every place, and the API
 * opens the Stryde only after that transaction is verified. A Stryde that is not
 * funded does not exist as an offer.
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
    const { reset, set } = useStrydeActions()
    const applicationMode = useStrydeField("applicationMode")

    const [errors, setErrors] = useState<Record<string, string>>({})
    const [busy, setBusy] = useState<string | null>(null)

    const organization = useOrganization(organizationSlug)

    const project = useQuery({
        queryKey: ["project", organizationSlug, projectSlug],
        queryFn: () =>
            projects.get({
                organization: organizationSlug,
                project: projectSlug,
            }),
    })

    // ─── Wallet ──────────────────────────────────────────────────────────────

    const { writeContractAsync } = useWriteContract()
    const publicClient = usePublicClient({ chainId: AEVUM_TESTNET.chainId })

    // Any linked wallet will do: the hook links the connected one if it is not
    // already linked, and the API only accepts a funder the account owns.
    const { linked, primaryWallet, connectedLinked, ensureLinkedWallet } =
        useWalletLink()

    const hasLinkedWallet = linked.length > 0

    const rewardAmount = useStrydeField("rewardAmount")
    const capacity = useStrydeField("capacity")

    const parsedReward = rewardAmount.trim()
        ? dollarsToMinorUnits(rewardAmount, TUSD8_DECIMALS)
        : null

    const totalDisplay =
        parsedReward !== null && Number.isFinite(capacity)
            ? `$${((Number(parsedReward) / 10 ** TUSD8_DECIMALS) * capacity).toLocaleString(undefined, { minimumFractionDigits: 0, maximumFractionDigits: 2 })}`
            : null

    // ─── Create and fund ─────────────────────────────────────────────────────

    const create = useMutation({
        mutationFn: async (
            input: Omit<CreateStrydeInput, "funder_address">
        ) => {
            if (!publicClient) {
                throw new Error("The QDay Aevum network is unavailable.")
            }

            setBusy("wallet")
            const funderAddress = await ensureLinkedWallet()

            setBusy("create")

            const created = await strydes.create(
                { organization: organizationSlug, project: projectSlug },
                { ...input, funder_address: funderAddress },
                token ?? ""
            )

            const task = created.escrow.escrow
            if (!task) {
                throw new Error("The escrow task was not prepared.")
            }

            setBusy("approve")

            const total = BigInt(task.amount_per_slot) * BigInt(task.slots)
            const contract = task.contract_address as Address
            const tokenAddress = task.token_address as Address

            const allowance = await publicClient.readContract({
                address: tokenAddress,
                abi: erc20Abi,
                functionName: "allowance",
                args: [funderAddress as Address, contract],
            })

            if (allowance < total) {
                const approval = await writeContractAsync({
                    address: tokenAddress,
                    abi: erc20Abi,
                    functionName: "approve",
                    args: [contract, total],
                    chainId: AEVUM_TESTNET.chainId,
                })
                await publicClient.waitForTransactionReceipt({ hash: approval })
            }

            setBusy("fund")

            const hash = await writeContractAsync({
                address: contract,
                abi: strydeEscrowAbi,
                functionName: "fundTask",
                args: [
                    task.task_key as Hex,
                    BigInt(task.amount_per_slot),
                    task.slots,
                    task.operator_may_pay,
                ],
                chainId: AEVUM_TESTNET.chainId,
            })

            const receipt = await publicClient.waitForTransactionReceipt({
                hash,
            })
            if (receipt.status !== "success") {
                throw new Error("The funding transaction reverted on-chain.")
            }

            setBusy("confirm")

            for (let attempt = 0; attempt < 4; attempt += 1) {
                try {
                    await (
                        await import("@/lib/api")
                    ).escrow.confirmFunding(
                        created.stryde.id,
                        hash,
                        token ?? ""
                    )
                    break
                } catch (error) {
                    if (!(error instanceof ApiError) || error.status !== 503) {
                        throw error
                    }
                    await new Promise((resolve) =>
                        setTimeout(resolve, 1500 * (attempt + 1))
                    )
                }
            }

            return created.stryde
        },
        onSuccess: async (stryde) => {
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            await queryClient.invalidateQueries({ queryKey: ["project"] })
            reset()
            toast.success("Funded and open. Contributors can submit now.")
            router.push(`/strydes/${stryde.path}`)
        },
        onError: (error) => {
            setBusy(null)
            if (error instanceof ApiError) {
                setErrors(error.fieldErrors())
                if (error.fields.length === 0)
                    setErrors({ form: error.message })
                return
            }
            setErrors({ form: describe(error) })
        },
        onSettled: () => setBusy(null),
    })

    function submit() {
        setErrors({})

        const draft = readStrydeDraft()

        const reward = draft.rewardAmount.trim()
        const rewardAmount =
            reward === "" ? null : dollarsToMinorUnits(reward, TUSD8_DECIMALS)

        if (rewardAmount === null) {
            setErrors({
                reward_amount:
                    "Enter an amount like 500 or 500.00, with up to two decimal places.",
            })
            return
        }

        if (rewardAmount === "0") {
            setErrors({
                reward_amount: "A reward has to be greater than zero.",
            })
            return
        }

        if (draft.conditions.length === 0) {
            setErrors({
                requirements:
                    "Add at least one requirement, so it is clear what finishing this means.",
            })
            return
        }

        if (!draft.applicationMode) {
            setErrors({
                form: "Choose who can participate in this Stryde.",
            })
            return
        }

        create.mutate({
            title: draft.title,
            summary: draft.summary.trim() || undefined,
            description: draft.description.trim() || undefined,
            kind: draft.kind,
            application_mode: draft.applicationMode as
                "open" | "approval_required" | "invited",
            capacity: draft.capacity,
            reward_amount: rewardAmount,
            reward_chain_id: AEVUM_TESTNET.chainId,
            reward_token_address: TUSD8_ADDRESS,
            requirement_policy: draft.policy,
            requirements: toRequirements(draft.conditions),
        })
    }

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
                    The reward is locked when you post. Contributors can start
                    submitting as soon as the funding confirms.
                </p>
            </header>

            <form
                className="space-y-6"
                onSubmit={(event) => {
                    event.preventDefault()
                    submit()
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

                <DraftSelect
                    name="kind"
                    label="Type"
                    error={errors.kind}
                    options={STRYDE_KINDS}
                    fallback="task"
                    triggerClassName="w-full sm:w-56"
                    valueLabel={(value) =>
                        labelFor(STRYDE_KINDS, value as never)
                    }
                />

                <fieldset className="space-y-3">
                    <legend className="text-sm font-medium">
                        Who can participate
                    </legend>
                    <p className="text-xs text-muted-foreground">
                        Choose how contributors enter this Stryde.
                    </p>
                    <div className="grid gap-2 sm:grid-cols-2">
                        {[
                            {
                                value: "open",
                                title: "Open",
                                description:
                                    "Anyone can submit work immediately.",
                            },
                            {
                                value: "approval_required",
                                title: "Approval required",
                                description:
                                    "Contributors request to participate before submitting.",
                            },
                            {
                                value: "invited",
                                title: "Invite only",
                                description: "Coming soon.",
                                disabled: true,
                            },
                        ].map((option) => (
                            <label
                                key={option.value}
                                className={`flex items-start gap-3 rounded-lg border p-3 ${
                                    option.disabled
                                        ? "cursor-not-allowed opacity-60"
                                        : "cursor-pointer"
                                }`}
                            >
                                <input
                                    type="radio"
                                    name="applicationMode"
                                    value={option.value}
                                    checked={applicationMode === option.value}
                                    disabled={option.disabled}
                                    onChange={() =>
                                        set(
                                            "applicationMode",
                                            option.value as
                                                | "open"
                                                | "approval_required"
                                                | "invited"
                                        )
                                    }
                                    className="mt-0.5"
                                />
                                <span>
                                    <span className="block text-sm font-medium">
                                        {option.title}
                                    </span>
                                    <span className="mt-0.5 block text-xs text-muted-foreground">
                                        {option.description}
                                    </span>
                                </span>
                            </label>
                        ))}
                    </div>
                </fieldset>

                <RewardField totalDisplay={totalDisplay} errors={errors} />

                <VerificationComposer errors={errors} />

                {errors.form ? (
                    <p className="text-sm text-destructive" role="alert">
                        {errors.form}
                    </p>
                ) : null}

                <div className="space-y-2">
                    <div className="flex flex-wrap gap-2">
                        <Button type="submit" disabled={create.isPending}>
                            {busy === "wallet"
                                ? hasLinkedWallet
                                    ? "Connecting wallet…"
                                    : "Linking wallet…"
                                : busy === "create"
                                  ? "Creating…"
                                  : busy === "approve"
                                    ? "Approving payment…"
                                    : busy === "fund"
                                      ? "Locking reward…"
                                      : busy === "confirm"
                                        ? "Confirming…"
                                        : hasLinkedWallet
                                          ? "Create Stryde"
                                          : "Link wallet for payment and create Stryde"}
                        </Button>
                        <Button
                            type="button"
                            variant="ghost"
                            onClick={() => router.back()}
                        >
                            Cancel
                        </Button>
                    </div>

                    <p className="text-xs text-muted-foreground">
                        {connectedLinked
                            ? `Paying from ${connectedLinked.short_address}. A refund goes back there.`
                            : primaryWallet
                              ? `Connect ${primaryWallet.short_address} to pay. Connecting a different wallet links it instead.`
                              : "You will connect and sign once. That wallet pays the reward and receives any refund."}
                    </p>
                </div>
            </form>
        </div>
    )
}

/**
 * A message for a failure that is not the API's.
 *
 * A rejected wallet prompt is the most common one, and it is not an error the
 * person needs to debug: it is a decision they made and can make differently.
 */
function describe(error: unknown): string {
    if (error instanceof Error) {
        if (/user rejected|denied|rejected the request/i.test(error.message)) {
            return "The wallet request was declined. Nothing was created."
        }

        return error.message
    }

    return String(error)
}

/**
 * The reward, as one decision.
 *
 * Two numbers, not four: how many people are rewarded, and what each of them is
 * paid. The total is the product, shown underneath so the amount that will leave
 * the wallet is never something the creator has to work out.
 *
 * Presets exist because most amounts are round and tapping one is faster than
 * typing it. The field stays editable, so a precise amount is no harder.
 */
const PRESETS = [50, 100, 250, 500]

function RewardField({
    totalDisplay,
    errors,
}: {
    totalDisplay: string | null
    errors: Record<string, string>
}) {
    const people = useStrydeField("capacity")
    const amount = useStrydeField("rewardAmount")
    const { set } = useStrydeActions()

    const count = Number.isFinite(people) && people > 0 ? people : 1

    function setPeople(next: number) {
        set("capacity", Math.min(32, Math.max(1, next)))
    }

    return (
        <fieldset className="space-y-5 rounded-xl border border-border bg-muted/20 p-5">
            <legend className="px-1 text-sm font-medium">Reward</legend>

            <div className="grid gap-5 sm:grid-cols-[minmax(0,14rem)_minmax(0,1fr)]">
                <div className="space-y-2">
                    <Label htmlFor="people-rewarded">People rewarded</Label>

                    <div className="flex items-center gap-1.5">
                        <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            aria-label="One fewer person"
                            disabled={count <= 1}
                            onClick={() => setPeople(count - 1)}
                        >
                            <Minus aria-hidden className="size-4" />
                        </Button>

                        <Input
                            id="people-rewarded"
                            type="number"
                            min={1}
                            max={32}
                            value={people}
                            onChange={(event) =>
                                setPeople(Number(event.target.value) || 1)
                            }
                            className="h-9 w-16 text-center text-base tabular-nums"
                        />

                        <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            aria-label="One more person"
                            disabled={count >= 32}
                            onClick={() => setPeople(count + 1)}
                        >
                            <Plus aria-hidden className="size-4" />
                        </Button>
                    </div>

                    <p className="text-xs text-muted-foreground">
                        How many people are rewarded for this task.
                    </p>
                    {errors.capacity ? (
                        <p className="text-xs text-destructive">
                            {errors.capacity}
                        </p>
                    ) : null}
                </div>

                <div className="space-y-2">
                    <Label htmlFor="reward-amount">Reward per person</Label>

                    <div
                        className={cn(
                            "flex h-12 items-center rounded-lg border border-input bg-background pl-3 transition-colors",
                            "focus-within:border-ring focus-within:ring-3 focus-within:ring-ring/50",
                            errors.reward_amount
                                ? "border-destructive focus-within:ring-destructive/20"
                                : null
                        )}
                    >
                        <span
                            aria-hidden
                            className="text-lg text-muted-foreground"
                        >
                            $
                        </span>
                        <input
                            id="reward-amount"
                            inputMode="decimal"
                            value={amount}
                            onChange={(event) =>
                                set("rewardAmount", event.target.value)
                            }
                            placeholder="500"
                            aria-invalid={Boolean(errors.reward_amount)}
                            className="h-full w-full min-w-0 bg-transparent px-2 text-lg tabular-nums outline-none placeholder:text-muted-foreground/60"
                        />
                        <span className="pr-3 text-xs whitespace-nowrap text-muted-foreground">
                            per person
                        </span>
                    </div>

                    <div className="flex flex-wrap gap-1.5">
                        {PRESETS.map((preset) => (
                            <Button
                                key={preset}
                                type="button"
                                size="xs"
                                variant={
                                    amount === String(preset)
                                        ? "secondary"
                                        : "ghost"
                                }
                                onClick={() =>
                                    set("rewardAmount", String(preset))
                                }
                            >
                                ${preset.toLocaleString()}
                            </Button>
                        ))}
                    </div>

                    {errors.reward_amount ? (
                        <p className="text-xs text-destructive">
                            {errors.reward_amount}
                        </p>
                    ) : null}
                </div>
            </div>

            <p className="border-t border-border pt-4 text-sm">
                {totalDisplay ? (
                    <>
                        <span className="font-medium">{totalDisplay}</span>{" "}
                        <span className="text-muted-foreground">
                            is locked in escrow: {count}{" "}
                            {count === 1 ? "person" : "people"} × $
                            {amount || "0"}.
                        </span>
                    </>
                ) : (
                    <span className="text-muted-foreground">
                        The total is that amount times the number of people. It
                        is locked when you create the Stryde.
                    </span>
                )}
            </p>
        </fieldset>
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
            {label ? <Label>{label}</Label> : null}
            {children}
            {error ? (
                <p className="text-xs text-destructive">{error}</p>
            ) : hint ? (
                <p className="text-xs text-muted-foreground">{hint}</p>
            ) : null}
        </div>
    )
}

function DraftText({
    name,
    label,
    hint,
    error,
    placeholder,
    rows,
    required,
    inputMode,
    prefix,
    className,
}: {
    name: "title" | "summary" | "description" | "rewardAmount"
    label: string
    hint?: string
    error?: string
    placeholder?: string
    rows?: number
    required?: boolean
    inputMode?: "numeric" | "decimal"
    prefix?: string
    className?: string
}) {
    const value = useStrydeField(name)
    const { set } = useStrydeActions()

    return (
        <Field label={label} hint={hint} error={error}>
            {rows ? (
                <Textarea
                    value={value}
                    onChange={(event) => set(name, event.target.value)}
                    rows={rows}
                />
            ) : prefix ? (
                <div className="flex items-center gap-2">
                    <span aria-hidden className="text-sm text-muted-foreground">
                        {prefix}
                    </span>
                    <Input
                        value={value}
                        onChange={(event) => set(name, event.target.value)}
                        placeholder={placeholder}
                        inputMode={inputMode}
                        required={required}
                        className={className}
                    />
                </div>
            ) : (
                <Input
                    value={value}
                    onChange={(event) => set(name, event.target.value)}
                    placeholder={placeholder}
                    inputMode={inputMode}
                    required={required}
                    className={className}
                />
            )}
        </Field>
    )
}

function DraftSelect({
    name,
    label,
    error,
    options,
    fallback,
    triggerClassName,
    valueLabel,
}: {
    name: "kind"
    label: string
    error?: string
    options: { value: string; label: string }[]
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
