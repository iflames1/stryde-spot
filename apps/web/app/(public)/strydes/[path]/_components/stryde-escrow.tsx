"use client"

/**
 * Stryde Escrow, on the page where the work lives.
 *
 * The interface never shows "paid" because a request returned 200. Every step is
 * a wallet transaction followed by the API verifying the receipt and the
 * contract; the state rendered here is the state the API last observed on-chain.
 *
 * The wallet boundaries are visible on purpose: which address is expected, which
 * network the transaction is on, and what happens if they are not the ones this
 * escrow was opened with.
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
import { formatDate, relativeTime } from "@/lib/format"
import { Button } from "@/components/ui/button"
import { Separator } from "@/components/ui/separator"

const EXPLORER = AEVUM_TESTNET.explorerUrl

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
            stryde.version,
            token ? "signed-in" : "anonymous",
        ],
        queryFn: () => escrowApi.get(stryde.id, { token }),
    })

    // Every escrow write names the wallet it expects, and the API refuses a
    // wallet that is not linked to the account. Asking here is what turns
    // "connect a wallet" into a control that can actually fund, instead of a
    // connected wallet and a `403`.
    const wallets = useQuery({
        queryKey: ["wallets"],
        queryFn: () => auth.wallets(token ?? ""),
        enabled: token !== null,
    })

    const view = data?.escrow ?? null
    const config = data?.config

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
     * Confirm a transaction, tolerating the seconds between a wallet reporting
     * success and the API's node seeing the receipt.
     *
     * Only `503` is retried: it means "not confirmed yet". A `422` is a real
     * mismatch and retrying would not change it. Re-sending the transaction is
     * never the fallback — the contract would reject a second funding or
     * settlement. The reconcile button is the recovery path if every retry is
     * exhausted.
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
        toast.error(describe(error))
    }

    // An existing row names the contract it was funded on. If a deployment has
    // since changed, the row's contract is the one that holds the money.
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

    /**
     * Prove ownership of the connected wallet.
     *
     * The API accepts an escrow write only from a wallet linked to the account
     * that is acting, so connecting without linking leaves every button in this
     * panel refusing with a `403`. Linking here keeps that step where the need
     * for it appears.
     */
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
            await wallets.refetch()
            toast.success("Wallet linked to your account.")
        })
    }

    /** Prepare (if needed), fund, and have the API verify the receipt. */
    async function fund() {
        await run("fund", async () => {
            const wallet = await ensureWallet()

            let current: EscrowResponse =
                data ?? (await escrowApi.get(stryde.id, { token }))

            // Prepare when nothing exists yet, and also when what exists was
            // prepared against a contract this deployment has since replaced.
            // An `awaiting_funding` row has no on-chain counterpart, so the API
            // rebinds it; sending to the old address would revert with nothing
            // to explain why.
            const stale =
                current.escrow !== null &&
                current.escrow.state === "awaiting_funding" &&
                config?.contract_address !== null &&
                config?.contract_address !== undefined &&
                current.escrow.contract_address.toLowerCase() !==
                    config.contract_address.toLowerCase()

            if (!current.escrow || stale) {
                current = await escrowApi.prepare(
                    stryde.id,
                    wallet,
                    token ?? ""
                )
                queryClient.setQueryData(
                    [
                        "stryde",
                        stryde.id,
                        "escrow",
                        stryde.version,
                        token ? "signed-in" : "anonymous",
                    ],
                    current
                )
            }

            const task = current.escrow
            if (!task) throw new Error("The escrow could not be prepared.")

            const amount = BigInt(task.amount)
            const tokenAddress = task.token_address as Address

            // The contract pulls the tokens itself, so it needs an allowance.
            // Checking first means a wallet that is already approved does not
            // see a pointless second prompt.
            if (!publicClient) {
                throw new Error("The QDay Aevum network is unavailable.")
            }

            const balance = await publicClient.readContract({
                address: tokenAddress,
                abi: erc20Abi,
                functionName: "balanceOf",
                args: [wallet],
            })

            if (balance < amount) {
                throw new Error(
                    `This wallet holds ${formatToken(balance, task.token_decimals)} ${task.token_symbol}, but the reward is ${task.amount_display}. Add funds from the QDay faucet first.`
                )
            }

            const allowance = await publicClient.readContract({
                address: tokenAddress,
                abi: erc20Abi,
                functionName: "allowance",
                args: [wallet, contract],
            })

            if (allowance < amount) {
                setBusy("approve")
                const approval = await writeContractAsync({
                    address: tokenAddress,
                    abi: erc20Abi,
                    functionName: "approve",
                    args: [contract, amount],
                    chainId: AEVUM_TESTNET.chainId,
                })
                await wait(approval)
                setBusy("fund")
            }

            const hash = await writeContractAsync({
                address: contract,
                abi: strydeEscrowAbi,
                functionName: "fundTask",
                args: [task.task_key as Hex, amount],
                chainId: AEVUM_TESTNET.chainId,
            })

            await wait(hash)
            await confirmWithRetry(() =>
                escrowApi.confirmFunding(stryde.id, hash, token ?? "")
            )

            toast.success("Reward locked in escrow.")
            invalidate()
        })
    }

    async function assign() {
        await run("assign", async () => {
            const current = view
            if (!current) throw new Error("There is no escrow to assign.")
            const contributor = current.assignee?.wallet_address
            if (!contributor)
                throw new Error("The contributor has no payout wallet.")

            await ensureWallet()

            const hash = await writeContractAsync({
                address: contract,
                abi: strydeEscrowAbi,
                functionName: "assignContributor",
                args: [current.task_key as Hex, contributor as Address],
                chainId: AEVUM_TESTNET.chainId,
            })

            await wait(hash)
            await confirmWithRetry(() =>
                escrowApi.confirmAssignment(stryde.id, hash, token ?? "")
            )

            toast.success("Contributor assigned in the contract.")
            invalidate()
        })
    }

    async function anchorEvidence() {
        await run("evidence", async () => {
            const current = view
            if (!current) throw new Error("There is no escrow to evidence.")
            const hash = current.pending_submission?.evidence_hash
            if (!hash)
                throw new Error("There is no pending submission to anchor.")

            await ensureWallet()

            const tx = await writeContractAsync({
                address: contract,
                abi: strydeEscrowAbi,
                functionName: "submitEvidence",
                args: [current.task_key as Hex, hash as Hex],
                chainId: AEVUM_TESTNET.chainId,
            })

            await wait(tx)
            await confirmWithRetry(() =>
                escrowApi.confirmEvidence(stryde.id, tx, token ?? "")
            )

            toast.success("Evidence hash anchored on-chain.")
            invalidate()
        })
    }

    async function settle() {
        await run("settle", async () => {
            const current = view
            if (!current) throw new Error("There is no escrow to settle.")

            const evidence = current.settlement_evidence_hash
            if (!evidence) {
                throw new Error(
                    "The approved revision's evidence is not anchored yet."
                )
            }

            await ensureWallet()

            // The contract checks this hash against the anchored one, so the
            // transaction cannot pay for a revision the organization did not
            // approve.
            const tx = await writeContractAsync({
                address: contract,
                abi: strydeEscrowAbi,
                functionName: "settle",
                args: [current.task_key as Hex, evidence as Hex],
                chainId: AEVUM_TESTNET.chainId,
            })

            await wait(tx)
            await confirmWithRetry(() =>
                escrowApi.confirmSettlement(stryde.id, tx, token ?? "")
            )

            toast.success("Payment released to the contributor.")
            invalidate()
        })
    }

    /**
     * Review and pay, in one press.
     *
     * The approval is recorded first, in its own request, so a declined wallet
     * prompt leaves the work approved and retryable rather than a decision that
     * was half-applied. Then the settlement transaction names the commitment the
     * API just confirmed it approved.
     */
    async function approveAndPay() {
        await run("approve", async () => {
            const current = view
            if (!current) throw new Error("There is no escrow to pay.")

            const approved = await escrowApi.approve(stryde.id, token ?? "")

            const payable = approved.escrow
            const evidence = payable?.settlement_evidence_hash

            if (!payable || !evidence) {
                throw new Error(
                    "The approval was recorded, but the evidence is not anchored for this revision. Reload and check the escrow panel."
                )
            }

            await ensureWallet()
            setBusy("settle")

            const tx = await writeContractAsync({
                address: payable.contract_address as Address,
                abi: strydeEscrowAbi,
                functionName: "settle",
                args: [payable.task_key as Hex, evidence as Hex],
                chainId: AEVUM_TESTNET.chainId,
            })

            await wait(tx)
            await confirmWithRetry(() =>
                escrowApi.confirmSettlement(stryde.id, tx, token ?? "")
            )

            toast.success(
                "Approved and paid. The reward is with the contributor."
            )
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
                functionName: "refund",
                args: [current.task_key as Hex],
                chainId: AEVUM_TESTNET.chainId,
            })

            await wait(tx)
            await confirmWithRetry(() =>
                escrowApi.confirmRefund(stryde.id, tx, token ?? "")
            )

            toast.success("Escrow refunded to the organization.")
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

    // A failed read is reported in place rather than replacing the page: the
    // work, the applications and the review panel are still readable.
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

    // A rail that is off, and a Stryde with nothing in it, is not something to
    // put in front of anybody. The reason is only useful once there is escrow.
    if (!view && data && !data.config.enabled) {
        return null
    }

    // Without an escrow, the panel only belongs on a Stryde that could have one.
    // A native or fiat reward is a different payment story, and showing an
    // ineligibility notice on every one of them would be noise.
    if (!view && data) {
        const candidate =
            stryde.reward.asset === "erc20" &&
            stryde.reward.chain_id === data.config.chain_id &&
            stryde.reward.token_address?.toLowerCase() ===
                data.config.token_address.toLowerCase()

        if (!candidate) return null
    }

    if (!view && !data?.eligible) {
        if (data?.viewer.is_organization_admin && data.ineligible_reason) {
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

    const expectedWallet = view?.actions.can_confirm_evidence
        ? view.contributor_address
        : view &&
            (view.actions.can_fund ||
                view.actions.can_confirm_assignment ||
                view.actions.can_settle ||
                view.actions.can_refund)
          ? view.funder_address
          : null

    const walletMismatch =
        isConnected &&
        address !== undefined &&
        expectedWallet !== null &&
        expectedWallet !== undefined &&
        address.toLowerCase() !== expectedWallet.toLowerCase()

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

    const actionHint = (() => {
        if (linkRequired) {
            return "Link the connected wallet to your account, then fund this Stryde."
        }
        if (!view) return "Fund this Stryde to open it to contributors."
        switch (view.state) {
            case "awaiting_funding":
                return "The task is prepared. Sign the funding transaction to lock the reward."
            case "funded":
                if (!view.assignee) {
                    return "Choose a contributor in StrydeSpot first."
                }
                if (!view.assignee.wallet_address) {
                    return "The contributor must link a payout wallet before they can be assigned on-chain."
                }
                return "Choose the contributor on-chain so they can anchor evidence."
            case "assigned":
                if (data?.viewer.is_contributor) {
                    if (
                        stryde.status === "submitted" ||
                        stryde.status === "validating"
                    ) {
                        return view.actions.can_confirm_evidence
                            ? "Submit is waiting on review. Anchor its evidence hash now so approval can pay straight away."
                            : "Waiting for the organization to review your submission."
                    }
                    if (stryde.status === "changes_requested") {
                        return "Send a revision; the new revision needs its own evidence hash."
                    }
                    return "Submit your work, then anchor its evidence hash. Approval pays out from there."
                }
                if (stryde.status === "submitted") {
                    return view.actions.can_approve_and_pay
                        ? "The evidence is anchored. Approve and pay in one step."
                        : "Review the submission. The contributor still has to anchor its evidence hash before it can be paid."
                }
                if (
                    data?.viewer.is_organization_admin &&
                    !view.actions.can_refund &&
                    view.assigned_at &&
                    config
                ) {
                    const available = new Date(
                        new Date(view.assigned_at).getTime() +
                            config.refund_delay_seconds * 1000
                    )
                    return `Waiting for evidence. If none arrives, a refund becomes available on ${formatDate(available.toISOString())}.`
                }
                return "Waiting for the contributor to anchor evidence."
            case "evidence_submitted":
                if (stryde.status === "cancelled") {
                    return "Evidence was anchored before this Stryde was cancelled. The organization can still release the existing escrow."
                }
                if (view.actions.can_settle) {
                    return "Approved. Release the funds to the contributor."
                }
                if (
                    data?.viewer.is_contributor &&
                    view.actions.can_confirm_evidence
                ) {
                    return "Your revision needs its evidence hash anchored before it can be paid."
                }
                return "Evidence is anchored. Approving the work pays the contributor."
            case "settled":
                return "The reward has been paid to the contributor."
            case "refunded":
                return "The reward was returned to the organization."
        }
    })()

    return (
        <section className="space-y-4 rounded-lg border border-border p-4">
            <div className="flex flex-wrap items-start justify-between gap-3">
                <div>
                    <h2 className="text-base font-semibold tracking-[-0.01em]">
                        Reward escrow
                    </h2>
                    <p className="mt-1 max-w-[65ch] text-sm text-muted-foreground">
                        {actionHint}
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

            {walletMismatch ? (
                <div className="rounded-md border border-border bg-muted/40 p-3 text-sm">
                    This escrow expects{" "}
                    <span className="font-mono">
                        {shortAddress(expectedWallet ?? "")}
                    </span>
                    . Connect that wallet to act on it.{" "}
                    <Link href="/me/settings" className="underline">
                        Manage wallets
                    </Link>
                </div>
            ) : null}

            {view ? (
                <>
                    <dl className="grid gap-3 text-sm sm:grid-cols-2">
                        <Fact label="Amount">{view.amount_display}</Fact>
                        <Fact label="Funder">
                            <span className="font-mono">
                                {shortAddress(view.funder_address)}
                            </span>
                        </Fact>
                        <Fact label="Contributor">
                            {view.contributor_address ? (
                                <span className="font-mono">
                                    {shortAddress(view.contributor_address)}
                                </span>
                            ) : (
                                <span className="text-muted-foreground">
                                    Not assigned
                                </span>
                            )}
                        </Fact>
                        <Fact label="Task key">
                            <span className="font-mono">
                                {shortAddress(view.task_key)}
                            </span>
                        </Fact>
                        {view.funded_at ? (
                            <Fact label="Funded">
                                {relativeTime(view.funded_at)}
                            </Fact>
                        ) : null}
                        {view.last_synced_at ? (
                            <Fact label="Observed on-chain">
                                {relativeTime(view.last_synced_at)}
                            </Fact>
                        ) : null}
                    </dl>

                    {view.pending_submission &&
                    data?.viewer.is_contributor &&
                    view.state === "assigned" ? (
                        <div className="rounded-md border border-border bg-muted/40 p-3 text-sm">
                            <p className="font-medium">
                                Evidence hash for revision{" "}
                                {view.pending_submission.revision}
                            </p>
                            <p className="mt-1 font-mono text-xs break-all text-muted-foreground">
                                {view.pending_submission.evidence_hash}
                            </p>
                            <p className="mt-1 text-xs text-muted-foreground">
                                Signing this commits the evidence you submitted
                                to the contract. It cannot be changed
                                afterwards.
                            </p>
                        </div>
                    ) : null}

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
                                    ? "Linking wallet…"
                                    : "Link this wallet"}
                            </Button>
                        ) : null}

                        {view.actions.can_fund ? (
                            <Button
                                size="sm"
                                onClick={() => void fund()}
                                disabled={
                                    busy !== null ||
                                    !isConnected ||
                                    walletMismatch ||
                                    linkRequired
                                }
                            >
                                {busy === "approve"
                                    ? "Approving payment…"
                                    : busy === "fund"
                                      ? "Locking reward…"
                                      : `Fund ${view.amount_display}`}
                            </Button>
                        ) : null}

                        {view.actions.can_confirm_assignment ? (
                            <Button
                                size="sm"
                                onClick={() => void assign()}
                                disabled={
                                    busy !== null ||
                                    !isConnected ||
                                    walletMismatch ||
                                    linkRequired
                                }
                            >
                                {busy === "assign"
                                    ? "Assigning…"
                                    : `Assign ${view.assignee?.display_name ?? "contributor"}`}
                            </Button>
                        ) : null}

                        {view.actions.can_confirm_evidence ? (
                            <Button
                                size="sm"
                                onClick={() => void anchorEvidence()}
                                disabled={
                                    busy !== null ||
                                    !isConnected ||
                                    walletMismatch ||
                                    linkRequired
                                }
                            >
                                {busy === "evidence"
                                    ? "Anchoring…"
                                    : "Anchor evidence on-chain"}
                            </Button>
                        ) : null}

                        {view.actions.can_approve_and_pay ? (
                            <Button
                                size="sm"
                                onClick={() => void approveAndPay()}
                                disabled={
                                    busy !== null ||
                                    !isConnected ||
                                    walletMismatch ||
                                    linkRequired
                                }
                            >
                                {busy === "approve"
                                    ? "Approving…"
                                    : busy === "settle"
                                      ? "Paying…"
                                      : `Approve and pay ${view.amount_display}`}
                            </Button>
                        ) : null}

                        {view.actions.can_settle ? (
                            <Button
                                size="sm"
                                onClick={() => void settle()}
                                disabled={
                                    busy !== null ||
                                    !isConnected ||
                                    walletMismatch ||
                                    linkRequired
                                }
                            >
                                {busy === "settle"
                                    ? "Releasing…"
                                    : `Release ${view.amount_display}`}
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
                                    walletMismatch ||
                                    linkRequired
                                }
                            >
                                {busy === "refund" ? "Refunding…" : "Refund"}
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

                    {view.transactions.length > 0 ? (
                        <div className="space-y-2">
                            <Separator />
                            <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                                On-chain history
                            </p>
                            <ul className="space-y-1.5 text-sm">
                                {view.transactions.map((entry) => (
                                    <li
                                        key={`${entry.kind}-${entry.tx_hash}`}
                                        className="flex flex-wrap items-baseline justify-between gap-2"
                                    >
                                        <span className="capitalize">
                                            {entry.kind}
                                        </span>
                                        <a
                                            href={
                                                entry.explorer_url ||
                                                `${EXPLORER}/tx/${entry.tx_hash}`
                                            }
                                            target="_blank"
                                            rel="noreferrer"
                                            className="font-mono text-xs text-muted-foreground hover:text-foreground"
                                        >
                                            {shortHash(entry.tx_hash)}
                                        </a>
                                        <span className="text-xs text-muted-foreground">
                                            {formatDate(entry.created_at)}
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
                // Nothing is prepared yet. The wallet is what the funding will be
                // bound to, so it is offered here rather than leaving a disabled
                // Fund button with no way to become enabled.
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
                                    ? "Linking wallet…"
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
                            {busy === "approve"
                                ? "Approving payment…"
                                : busy === "fund"
                                  ? "Opening escrow…"
                                  : `Fund ${stryde.reward.display ?? "this Stryde"}`}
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

function Fact({
    label,
    children,
}: {
    label: string
    children: React.ReactNode
}) {
    return (
        <div className="flex items-baseline justify-between gap-3">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="text-right">{children}</dd>
        </div>
    )
}

const STATE_LABELS: Record<EscrowState, string> = {
    awaiting_funding: "Awaiting funding",
    funded: "Funded",
    assigned: "Contributor assigned",
    evidence_submitted: "Evidence anchored",
    settled: "Settled",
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

/** Render a smallest-unit amount, for the insufficient-balance message. */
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

function shortHash(value: string): string {
    return `${value.slice(0, 10)}…${value.slice(-6)}`
}

function describe(error: unknown): string {
    if (error instanceof ApiError) return error.message

    if (error instanceof Error) {
        if (
            /user rejected|user denied|denied transaction/i.test(error.message)
        ) {
            return "Transaction declined."
        }
        if (/insufficient funds/i.test(error.message)) {
            return "This wallet has no tQDAY for gas. Use the QDay faucet."
        }
        return error.message
    }

    return "That did not work."
}
