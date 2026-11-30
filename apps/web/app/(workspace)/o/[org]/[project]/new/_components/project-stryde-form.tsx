"use client"

import { useState } from "react"
import Link from "next/link"
import { useRouter } from "next/navigation"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import {
    useAccount,
    useChainId,
    useConnect,
    usePublicClient,
    useSignMessage,
    useSwitchChain,
    useWriteContract,
} from "wagmi"
import { erc20Abi, type Address, type Hex } from "viem"
import {
    ApiError,
    auth,
    projects,
    strydes,
    type CreateStrydeInput,
} from "@/lib/api"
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
import { openWalletModal } from "@/lib/wallet/config"
import {
    completeSignature,
    normaliseAddress,
    requestChallenge,
} from "@/lib/wallet/siwe"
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
import { REVIEW_MODES, STRYDE_KINDS, labelFor } from "@/lib/vocabulary"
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
    const { reset } = useStrydeActions()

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

    const { address, isConnected } = useAccount()
    const chainId = useChainId()
    const { connectors, connect } = useConnect()
    const { switchChainAsync } = useSwitchChain()
    const { writeContractAsync } = useWriteContract()
    const { signMessageAsync } = useSignMessage()
    const publicClient = usePublicClient({ chainId: AEVUM_TESTNET.chainId })

    const wallets = useQuery({
        queryKey: ["wallets"],
        queryFn: () => auth.wallets(token ?? ""),
        enabled: token !== null,
    })

    const linked = wallets.data ?? []

    const linkRequired =
        isConnected &&
        token !== null &&
        wallets.data !== undefined &&
        !linked.some(
            (wallet) =>
                address !== undefined &&
                wallet.address.toLowerCase() === address.toLowerCase()
        )

    const funder =
        linked.find((wallet) => wallet.is_primary) ?? linked[0] ?? null

    const rewardAmount = useStrydeField("rewardAmount")
    const capacity = useStrydeField("capacity")

    const parsedReward = rewardAmount.trim()
        ? dollarsToMinorUnits(rewardAmount, TUSD8_DECIMALS)
        : null

    const totalDisplay =
        parsedReward !== null && Number.isFinite(capacity)
            ? `$${((Number(parsedReward) / 10 ** TUSD8_DECIMALS) * capacity).toLocaleString(undefined, { minimumFractionDigits: 0, maximumFractionDigits: 2 })}`
            : null

    function connectWallet() {
        if (openWalletModal()) return

        const injected =
            connectors.find((connector) => connector.id === "injected") ??
            connectors[0]

        if (injected) {
            connect({ connector: injected })
        } else {
            toast.error("No browser wallet was found.")
        }
    }

    async function linkWallet() {
        setBusy("link")
        try {
            if (!token) throw new Error("Sign in to link a wallet.")
            if (!isConnected || !address) {
                throw new Error("Connect the wallet you want to fund from.")
            }

            if (chainId !== AEVUM_TESTNET.chainId) {
                await switchChainAsync({ chainId: AEVUM_TESTNET.chainId })
            }

            const challenge = await requestChallenge(
                normaliseAddress(address),
                AEVUM_TESTNET.chainId,
                "link_wallet",
                token
            )
            const signature = await signMessageAsync({
                message: challenge.message,
            })
            await completeSignature(challenge, signature, "link_wallet", token)

            const refreshed = await auth.wallets(token)
            const entry = refreshed.find(
                (wallet) =>
                    wallet.address.toLowerCase() === address.toLowerCase()
            )

            if (entry && !entry.is_primary) {
                await auth.setPrimaryWallet(token, entry.id)
            }

            await wallets.refetch()
            toast.success(
                "Wallet linked. It is now your funding and payout wallet."
            )
        } catch (error) {
            toast.error(
                error instanceof ApiError ? error.message : String(error)
            )
        } finally {
            setBusy(null)
        }
    }

    // ─── Create and fund ─────────────────────────────────────────────────────

    const create = useMutation({
        mutationFn: async (input: CreateStrydeInput) => {
            if (!funder) {
                throw new Error("Link the wallet you want to fund from first.")
            }
            if (!publicClient) {
                throw new Error("The QDay Aevum network is unavailable.")
            }

            const created = await strydes.create(
                { organization: organizationSlug, project: projectSlug },
                { ...input, funder_address: funder.address },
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
                args: [funder.address as Address, contract],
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
            setErrors({ form: String(error) })
        },
        onSettled: () => setBusy(null),
    })

    function submit() {
        setErrors({})

        const draft = readStrydeDraft()

        if (!funder) {
            setErrors({
                form: "Link a wallet before posting. The reward is locked from it.",
            })
            return
        }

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

        create.mutate({
            title: draft.title,
            summary: draft.summary.trim() || undefined,
            description: draft.description.trim() || undefined,
            kind: draft.kind,
            review_mode:
                draft.reviewMode === "automatic" ? "automatic" : "manual",
            capacity: draft.capacity,
            reward_amount: rewardAmount,
            reward_chain_id: AEVUM_TESTNET.chainId,
            reward_token_address: TUSD8_ADDRESS,
            funder_address: funder.address,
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

            <section className="space-y-3 rounded-lg border border-border p-4">
                <div className="flex flex-wrap items-start justify-between gap-3">
                    <div>
                        <h2 className="text-sm font-semibold">
                            Funding wallet
                        </h2>
                        <p className="mt-1 text-xs text-muted-foreground">
                            {funder
                                ? `Funding from ${funder.short_address}. The reward is paid back here if you cancel.`
                                : "Link the wallet the reward will be locked from."}
                        </p>
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                        {!isConnected ? (
                            <Button size="sm" onClick={connectWallet}>
                                Connect wallet
                            </Button>
                        ) : null}

                        {linkRequired ? (
                            <Button
                                size="sm"
                                onClick={() => void linkWallet()}
                                disabled={busy !== null}
                            >
                                {busy === "link"
                                    ? "Linking…"
                                    : "Link this wallet"}
                            </Button>
                        ) : null}
                    </div>
                </div>

                {funder ? (
                    <p className="font-mono text-xs text-muted-foreground">
                        {funder.address}
                    </p>
                ) : null}
            </section>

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
                        name="reviewMode"
                        label="How submissions are decided"
                        error={errors.review_mode}
                        options={REVIEW_MODES}
                        fallback="manual"
                        triggerClassName="w-full"
                        valueLabel={(value) =>
                            labelFor(REVIEW_MODES, value as never)
                        }
                    />
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    <DraftNumber
                        name="capacity"
                        label="Places"
                        hint="How many people are paid."
                        error={errors.capacity}
                        min={1}
                        max={32}
                        className="w-32"
                    />

                    <fieldset className="space-y-2">
                        <legend className="text-sm font-medium">
                            Reward per place
                        </legend>

                        <DraftText
                            name="rewardAmount"
                            label=""
                            hint=""
                            error={errors.reward_amount}
                            placeholder="500"
                            inputMode="decimal"
                            prefix="$"
                            className="w-40"
                        />
                    </fieldset>
                </div>

                {totalDisplay ? (
                    <p className="rounded-md border border-border bg-muted/40 px-3 py-2 text-sm">
                        <span className="font-medium">{totalDisplay}</span>{" "}
                        <span className="text-muted-foreground">
                            will be locked in escrow ({capacity}{" "}
                            {capacity === 1 ? "place" : "places"} ×{" "}
                            {rewardAmount.trim()
                                ? `$${rewardAmount.trim()}`
                                : ""}
                            ).
                        </span>
                    </p>
                ) : null}

                <VerificationComposer errors={errors} />

                {errors.form ? (
                    <p className="text-sm text-destructive" role="alert">
                        {errors.form}
                    </p>
                ) : null}

                <div className="flex flex-wrap gap-2">
                    <Button
                        type="submit"
                        disabled={create.isPending || !funder}
                    >
                        {busy === "approve"
                            ? "Approving payment…"
                            : busy === "fund"
                              ? "Locking reward…"
                              : busy === "confirm"
                                ? "Confirming…"
                                : totalDisplay
                                  ? `Post and lock ${totalDisplay}`
                                  : "Post and lock reward"}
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

function DraftSelect({
    name,
    label,
    error,
    options,
    fallback,
    triggerClassName,
    valueLabel,
}: {
    name: "kind" | "reviewMode"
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
