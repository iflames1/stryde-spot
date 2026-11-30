"use client"

/**
 * Stryde Escrow, on the page where the work lives.
 *
 * The interface never shows "paid" because a request returned 200. Every step is
 * a wallet transaction followed by the API verifying the receipt and the
 * contract; the state rendered here is the state the API last observed on-chain.
 */

import { useState } from "react"
import Link from "next/link"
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
    escrow as escrowApi,
    type EscrowResponse,
    type EscrowState,
    type StrydeView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { AEVUM_TESTNET } from "@/lib/chains"
import { strydeEscrowAbi } from "@/lib/escrow/abi"
import { openWalletModal } from "@/lib/wallet/config"
import {
    completeSignature,
    normaliseAddress,
    requestChallenge,
} from "@/lib/wallet/siwe"
import { relativeTime } from "@/lib/format"
import { Button } from "@/components/ui/button"
import { Separator } from "@/components/ui/separator"

export function StrydeEscrow({ stryde }: { stryde: StrydeView }) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const { address, isConnected } = useAccount()
    const chainId = useChainId()
    const { connectors, connect } = useConnect()
    const { switchChainAsync } = useSwitchChain()
    const { writeContractAsync } = useWriteContract()
    const { signMessageAsync } = useSignMessage()
    const publicClient = usePublicClient({ chainId: AEVUM_TESTNET.chainId })

    const [busy, setBusy] = useState<string | null>(null)

    const { data, isPending, error, refetch } = useQuery({
        queryKey: [
            "stryde",
            stryde.id,
            "escrow",
            token ? "signed-in" : "anonymous",
        ],
        queryFn: () => escrowApi.get(stryde.id, { token }),
    })

    const wallets = useQuery({
        queryKey: ["wallets"],
        queryFn: () => auth.wallets(token ?? ""),
        enabled: token !== null,
    })

    const view = data?.escrow ?? null
    const config = data?.config

    // Connecting is not linking: every escrow write requires a wallet the
    // account has proved it owns.
    const linkRequired =
        isConnected &&
        token !== null &&
        wallets.data !== undefined &&
        !wallets.data.some(
            (wallet) =>
                address !== undefined &&
                wallet.address.toLowerCase() === address.toLowerCase()
        )

    function invalidate() {
        void queryClient.invalidateQueries({
            queryKey: ["stryde", stryde.id, "escrow"],
        })
        void queryClient.invalidateQueries({ queryKey: ["stryde"] })
        void queryClient.invalidateQueries({ queryKey: ["strydes"] })
    }

    async function ensureWallet(): Promise<Address> {
        if (!isConnected || !address) {
            throw new Error("Connect the wallet for this escrow first.")
        }

        if (chainId !== AEVUM_TESTNET.chainId) {
            await switchChainAsync({ chainId: AEVUM_TESTNET.chainId })
        }

        if (!(view?.contract_address ?? config?.contract_address)) {
            throw new Error("Escrow is not configured on this deployment.")
        }

        if (!publicClient) {
            throw new Error(
                "The QDay Aevum network is not configured in this wallet."
            )
        }

        return address
    }

    async function wait(hash: Hex) {
        if (!publicClient)
            throw new Error("The QDay Aevum network is unavailable.")
        const receipt = await publicClient.waitForTransactionReceipt({ hash })

        if (receipt.status !== "success") {
            throw new Error("The transaction reverted on-chain.")
        }

        return hash
    }

    /**
     * Confirm a transaction, tolerating the gap between a wallet reporting
     * success and the API's node seeing the receipt.
     */
    async function confirmWithRetry<T>(work: () => Promise<T>): Promise<T> {
        let last: unknown

        for (let attempt = 0; attempt < 4; attempt += 1) {
            try {
                return await work()
            } catch (error) {
                last = error
                if (!(error instanceof ApiError) || error.status !== 503) {
                    throw error
                }
                await new Promise((resolve) =>
                    setTimeout(resolve, 1500 * (attempt + 1))
                )
            }
        }

        throw last
    }

    function report(error: unknown) {
        toast.error(error instanceof ApiError ? error.message : String(error))
    }

    const contract = (view?.contract_address ??
        config?.contract_address ??
        "") as Address

    async function run(label: string, work: () => Promise<void>) {
        setBusy(label)
        try {
            await work()
        } catch (cause) {
            report(cause)
        } finally {
            setBusy(null)
        }
    }

    /** Prove ownership of the connected wallet, and prefer it for payouts. */
    async function linkWallet() {
        await run("link", async () => {
            if (!token) throw new Error("Sign in to link a wallet.")
            const wallet = await ensureWallet()

            const challenge = await requestChallenge(
                normaliseAddress(wallet),
                AEVUM_TESTNET.chainId,
                "link_wallet",
                token
            )
            const signature = await signMessageAsync({
                message: challenge.message,
            })
            await completeSignature(challenge, signature, "link_wallet", token)

            const refreshed = await auth.wallets(token)
            const linked = refreshed.find(
                (entry) => entry.address.toLowerCase() === wallet.toLowerCase()
            )

            if (linked && !linked.is_primary) {
                await auth.setPrimaryWallet(token, linked.id)
            }

            await wallets.refetch()
            toast.success("Wallet linked. Rewards are paid here.")
        })
    }

    /** Prepare (if needed), fund, and have the API verify the receipt. */
    async function fund() {
        await run("fund", async () => {
            const wallet = await ensureWallet()

            let current: EscrowResponse =
                data ?? (await escrowApi.get(stryde.id, { token }))

            if (!current.escrow) {
                current = await escrowApi.prepare(
                    stryde.id,
                    wallet,
                    token ?? ""
                )
            }

            const task = current.escrow
            if (!task) throw new Error("The escrow could not be prepared.")
            if (!publicClient)
                throw new Error("The QDay Aevum network is unavailable.")

            const perSlot = BigInt(task.amount_per_slot)
            const total = perSlot * BigInt(task.slots)
            const tokenAddress = task.token_address as Address

            const balance = await publicClient.readContract({
                address: tokenAddress,
                abi: erc20Abi,
                functionName: "balanceOf",
                args: [wallet],
            })

            if (balance < total) {
                throw new Error(
                    `This wallet holds ${formatToken(balance, task.token_decimals)} ${task.token_symbol}, but the reward is ${task.total_display}. Add funds from the QDay faucet first.`
                )
            }

            const allowance = await publicClient.readContract({
                address: tokenAddress,
                abi: erc20Abi,
                functionName: "allowance",
                args: [wallet, contract],
            })

            if (allowance < total) {
                setBusy("approve")
                const approval = await writeContractAsync({
                    address: tokenAddress,
                    abi: erc20Abi,
                    functionName: "approve",
                    args: [contract, total],
                    chainId: AEVUM_TESTNET.chainId,
                })
                await wait(approval)
                setBusy("fund")
            }

            const hash = await writeContractAsync({
                address: contract,
                abi: strydeEscrowAbi,
                functionName: "fundTask",
                args: [
                    task.task_key as Hex,
                    perSlot,
                    task.slots,
                    task.operator_may_pay,
                ],
                chainId: AEVUM_TESTNET.chainId,
            })

            await wait(hash)
            await confirmWithRetry(() =>
                escrowApi.confirmFunding(stryde.id, hash, token ?? "")
            )

            toast.success("Reward locked. The Stryde is open to submissions.")
            invalidate()
        })
    }

    async function refund() {
        await run("refund", async () => {
            const current = view
            if (!current) throw new Error("There is no escrow to refund.")

            await ensureWallet()

            const tx = await writeContractAsync({
                address: contract,
                abi: strydeEscrowAbi,
                functionName: "refundTask",
                args: [current.task_key as Hex],
                chainId: AEVUM_TESTNET.chainId,
            })

            await wait(tx)
            await confirmWithRetry(() =>
                escrowApi.confirmRefund(stryde.id, tx, token ?? "")
            )

            toast.success("Refunded. The Stryde is cancelled.")
            invalidate()
        })
    }

    const reconcile = useMutation({
        mutationFn: () => escrowApi.reconcile(stryde.id, token ?? ""),
        onSuccess: () => {
            toast.success("Escrow state refreshed from the chain.")
            invalidate()
        },
        onError: report,
    })

    if (isPending) {
        return (
            <div className="rounded-lg border border-border p-4">
                <p className="text-sm text-muted-foreground">
                    Checking escrow…
                </p>
            </div>
        )
    }

    if (error) {
        return (
            <div className="rounded-lg border border-border p-4">
                <p className="text-sm text-muted-foreground">
                    Escrow state could not be read.
                </p>
                <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => void refetch()}
                >
                    Try again
                </Button>
            </div>
        )
    }

    if (!view && data && !data.config.enabled) {
        return null
    }

    if (!view && data && !data.eligible) {
        if (data.viewer.is_organization_admin && data.ineligible_reason) {
            return (
                <section className="rounded-lg border border-dashed border-border p-4">
                    <h2 className="text-base font-semibold tracking-[-0.01em]">
                        Reward escrow
                    </h2>
                    <p className="mt-1 text-sm text-muted-foreground">
                        {data.ineligible_reason}
                    </p>
                </section>
            )
        }

        return null
    }

    const onWrongNetwork = isConnected && chainId !== AEVUM_TESTNET.chainId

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

    const canFund =
        view?.state === "awaiting_funding" && data?.viewer.is_organization_admin

    return (
        <section className="space-y-4 rounded-lg border border-border p-4">
            <div className="flex flex-wrap items-start justify-between gap-3">
                <div>
                    <h2 className="text-base font-semibold tracking-[-0.01em]">
                        Reward escrow
                    </h2>
                    <p className="mt-1 max-w-[65ch] text-sm text-muted-foreground">
                        {hint(view, stryde)}
                    </p>
                </div>
                <EscrowStateBadge state={view?.state ?? "awaiting_funding"} />
            </div>

            {onWrongNetwork ? (
                <div className="flex flex-wrap items-center gap-2 rounded-md border border-border bg-muted/40 p-3 text-sm">
                    <span className="mr-auto">
                        Your wallet is on another network. Escrow settles on
                        QDay Aevum.
                    </span>
                    <Button
                        size="sm"
                        onClick={() =>
                            void switchChainAsync({
                                chainId: AEVUM_TESTNET.chainId,
                            })
                        }
                    >
                        Switch network
                    </Button>
                </div>
            ) : null}

            {view ? (
                <>
                    <dl className="grid gap-3 text-sm sm:grid-cols-2">
                        <Fact label="Reward per place">
                            {view.amount_per_slot_display}
                        </Fact>
                        <Fact label="Locked">{view.total_display}</Fact>
                        <Fact label="Places paid">
                            {view.paid_slots} of {view.slots}
                        </Fact>
                        <Fact label="Funder">
                            <span className="font-mono">
                                {shortAddress(view.funder_address)}
                            </span>
                        </Fact>
                        <Fact label="Automatic payouts">
                            {view.operator_may_pay ? "On" : "Off"}
                        </Fact>
                        {view.funded_at ? (
                            <Fact label="Funded">
                                {relativeTime(view.funded_at)}
                            </Fact>
                        ) : null}
                    </dl>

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

                        {canFund ? (
                            <Button
                                size="sm"
                                onClick={() => void fund()}
                                disabled={
                                    busy !== null ||
                                    !isConnected ||
                                    linkRequired
                                }
                            >
                                {busy === "approve"
                                    ? "Approving…"
                                    : busy === "fund"
                                      ? "Locking reward…"
                                      : `Fund ${view.total_display}`}
                            </Button>
                        ) : null}

                        {view.actions.can_refund ? (
                            <Button
                                size="sm"
                                variant="outline"
                                onClick={() => void refund()}
                                disabled={
                                    busy !== null ||
                                    !isConnected ||
                                    linkRequired
                                }
                            >
                                {busy === "refund"
                                    ? "Refunding…"
                                    : "Cancel and refund"}
                            </Button>
                        ) : null}

                        {view.actions.can_reconcile ? (
                            <Button
                                size="sm"
                                variant="ghost"
                                onClick={() => reconcile.mutate()}
                                disabled={reconcile.isPending}
                            >
                                {reconcile.isPending
                                    ? "Reconciling…"
                                    : "Refresh from chain"}
                            </Button>
                        ) : null}
                    </div>

                    {view.slots_paid.length > 0 ? (
                        <div className="space-y-2">
                            <Separator />
                            <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                                Places
                            </p>
                            <ul className="space-y-1.5 text-sm">
                                {view.slots_paid.map((slot) => (
                                    <li
                                        key={slot.slot_index}
                                        className="flex flex-wrap items-baseline justify-between gap-2"
                                    >
                                        <span>Place {slot.slot_index + 1}</span>
                                        <span className="font-mono text-xs text-muted-foreground">
                                            {shortAddress(
                                                slot.contributor_address
                                            )}
                                        </span>
                                        <span className="text-xs text-muted-foreground">
                                            {slot.state === "paid"
                                                ? "paid"
                                                : "paying"}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        </div>
                    ) : null}

                    <p className="text-xs text-muted-foreground">
                        Escrow contract{" "}
                        {view.explorer.contract_url ? (
                            <a
                                href={view.explorer.contract_url}
                                target="_blank"
                                rel="noreferrer"
                                className="font-mono underline"
                            >
                                {shortAddress(view.contract_address)}
                            </a>
                        ) : (
                            <span className="font-mono">
                                {shortAddress(view.contract_address)}
                            </span>
                        )}
                        . Settlement is authoritative on QDay Aevum Testnet.
                    </p>
                </>
            ) : (
                <div className="space-y-2">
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

                        <Button
                            size="sm"
                            onClick={() => void fund()}
                            disabled={
                                busy !== null || !isConnected || linkRequired
                            }
                        >
                            {busy === "fund"
                                ? "Opening escrow…"
                                : "Fund this Stryde"}
                        </Button>
                    </div>

                    <p className="text-xs text-muted-foreground">
                        The wallet you fund from has to be linked to your
                        account.{" "}
                        <Link href="/me/settings" className="underline">
                            Manage wallets
                        </Link>
                    </p>
                </div>
            )}
        </section>
    )
}

function hint(
    view: NonNullable<EscrowResponse["escrow"]> | null,
    stryde: StrydeView
) {
    if (!view) {
        return "Fund the reward to open this Stryde to submissions."
    }

    switch (view.state) {
        case "awaiting_funding":
            return "The task is prepared. Sign the funding transaction to lock every place."
        case "funded":
            return stryde.status === "paused"
                ? "Submissions are paused. The reward stays locked."
                : "The reward is locked. Anyone with a linked wallet can submit until every place is paid."
        case "settled":
            return "Every place has been paid. The Stryde is complete."
        case "refunded":
            return "The unspent reward was returned to the organization."
    }
}

function Fact({
    label,
    children,
}: {
    label: string
    children: React.ReactNode
}) {
    return (
        <div>
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="mt-0.5">{children}</dd>
        </div>
    )
}

const STATE_LABELS: Record<EscrowState, string> = {
    awaiting_funding: "Awaiting funding",
    funded: "Funded",
    settled: "Paid out",
    refunded: "Refunded",
}

function EscrowStateBadge({ state }: { state: EscrowState }) {
    const tone =
        state === "settled"
            ? "border-emerald-600/30 bg-emerald-600/10 text-emerald-700 dark:text-emerald-400"
            : state === "refunded"
              ? "border-border bg-muted text-muted-foreground"
              : "border-border bg-muted/50 text-foreground"

    return (
        <span
            className={`rounded-full border px-2.5 py-1 text-xs font-medium ${tone}`}
        >
            {STATE_LABELS[state]}
        </span>
    )
}

function formatToken(amount: bigint, decimals: number): string {
    if (decimals === 0) return amount.toString()

    const padded = amount.toString().padStart(decimals + 1, "0")
    const whole = padded.slice(0, padded.length - decimals)
    const fraction = padded.slice(padded.length - decimals).replace(/0+$/, "")

    return fraction ? `${whole}.${fraction}` : whole
}

function shortAddress(value: string | null | undefined): string {
    if (!value) return "—"
    if (value.length <= 12) return value
    return `${value.slice(0, 6)}…${value.slice(-4)}`
}
