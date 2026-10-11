"use client"

import { useCallback, useEffect, useRef, useState } from "react"
import { useRouter } from "next/navigation"
import {
    useAccount,
    useChainId,
    useConnect,
    useDisconnect,
    useSignMessage,
    useSwitchChain,
} from "wagmi"
import { toast } from "sonner"
import { ApiError } from "@/lib/api"
import { useAuthActions, useAuthToken } from "@/stores/auth-store"
import {
    completeSignature,
    normaliseAddress,
    requestChallenge,
    type SignaturePurpose,
} from "@/lib/wallet/siwe"
import { closeWalletModal, openWalletModal } from "@/lib/wallet/config"
import { DEFAULT_CHAIN, isSupportedChain } from "@/lib/chains"
import { Button } from "@/components/ui/button"
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from "@/components/ui/dialog"

/**
 * Sign in with a wallet.
 *
 * Choosing a wallet is the only decision here. Signing is the consequence of
 * that decision, so the signature is requested the moment a wallet connects
 * rather than behind a second confirmation, and what the person sees between
 * choosing and being signed in is their own wallet asking them to approve.
 *
 * Wallet selection is WalletConnect's, through Reown's AppKit modal, which is
 * the one surface containing installed extensions, the WalletConnect QR and
 * mobile wallets alike. When no project id is configured the injected
 * connectors are listed in a plain dialog instead: a smaller experience, but an
 * honest one.
 */
export function WalletSignIn({
    purpose,
    onLinked,
}: {
    purpose: SignaturePurpose
    onLinked?: () => void
}) {
    const router = useRouter()
    const token = useAuthToken()
    const { setSession } = useAuthActions()

    const { address, isConnected } = useAccount()
    const chainId = useChainId()
    const { connectors, connect } = useConnect()
    const { disconnect } = useDisconnect()
    const { switchChainAsync } = useSwitchChain()
    const { signMessageAsync } = useSignMessage()

    // Set when a wallet has been asked for and cleared once it has answered, so
    // that arriving on the page already connected does not sign anything by
    // itself.
    const [intent, setIntent] = useState(false)
    const [open, setOpen] = useState(false)
    const [signing, setSigning] = useState(false)

    // Which (address, chain) pair has already been put to the wallet. Wallets
    // emit connection events more than once for a single connection, and a
    // re-render must not turn into a second signature prompt.
    const attempted = useRef<string | null>(null)

    const wrongNetwork = isConnected && !isSupportedChain(chainId)

    const proveOwnership = useCallback(async () => {
        if (!address) return

        setSigning(true)
        setOpen(true)
        closeWalletModal()

        try {
            const challenge = await requestChallenge(
                normaliseAddress(address),
                chainId,
                purpose,
                token
            )

            // The wallet displays the API's own text, so what the person reads
            // is exactly what they are signing.
            const signature = await signMessageAsync({
                message: challenge.message,
            })
            const result = await completeSignature(
                challenge,
                signature,
                purpose,
                token
            )

            if (purpose === "link_wallet") {
                toast.success("Wallet linked.")
                setIntent(false)
                setOpen(false)
                onLinked?.()
                router.refresh()
                return
            }

            const session = result as {
                access_token: string
                user: import("@/lib/api").OwnProfile
            }

            setSession(session.access_token, session.user)
            setIntent(false)
            setOpen(false)
            toast.success("Signed in with your wallet.")
            router.push("/dashboard")
        } catch (error) {
            // Let the same wallet be tried again without reconnecting it.
            attempted.current = null
            setIntent(false)

            if (isUserRejection(error)) {
                toast.error("Signature declined.")
            } else if (error instanceof ApiError) {
                toast.error(error.message)
            } else {
                toast.error("Could not complete wallet sign-in.")
            }
        }
    }, [
        address,
        chainId,
        purpose,
        token,
        signMessageAsync,
        setSession,
        router,
        onLinked,
    ])

    // Everything that happens between choosing a wallet and being signed in.
    // The effect itself sets no state: what is on screen is derived from the
    // wallet's own state, so there is nothing to keep in step.
    useEffect(() => {
        if (!intent || !isConnected || !address || wrongNetwork) return

        const key = `${address.toLowerCase()}:${chainId}`

        if (attempted.current === key) return

        attempted.current = key
        void proveOwnership()
    }, [intent, isConnected, address, chainId, wrongNetwork, proveOwnership])

    async function switchToSupportedNetwork() {
        try {
            await switchChainAsync({ chainId: DEFAULT_CHAIN.chainId })
        } catch (error) {
            if (isUserRejection(error)) return
            toast.error("Could not switch networks.")
        }
    }

    function start() {
        setIntent(true)
        attempted.current = null
        setOpen(true)

        // A wallet this browser already has connected is the whole answer, and
        // the effect above will sign with it. A chooser over a decision that is
        // already made is the extra step this flow exists to remove.
        if (isConnected && address) return

        // AppKit draws its own modal; ours is the fallback and the signing
        // prompt, and it should not sit behind the wallet chooser.
        if (openWalletModal()) setOpen(false)
    }

    function chooseWallet(connectorId: string) {
        const connector = connectors.find(
            (candidate) => candidate.id === connectorId
        )
        if (!connector) return

        connect(
            { connector },
            {
                onError: (error) => {
                    if (isUserRejection(error)) return
                    toast.error(error.message)
                },
            }
        )
    }

    function abandon() {
        setIntent(false)
        attempted.current = null

        // A wallet chosen and then dismissed would otherwise stay connected, and
        // the next attempt would sign with it before the person could pick
        // again.
        if (isConnected && !signing) disconnect()
    }

    const connectedLabel = address
        ? `${address.slice(0, 6)}…${address.slice(-4)}`
        : ""

    return (
        <>
            <Button
                type="button"
                variant="outline"
                className="w-full"
                onClick={start}
            >
                {purpose === "link_wallet"
                    ? "Link a wallet"
                    : "Continue with a wallet"}
            </Button>

            <Dialog
                open={open}
                onOpenChange={(next) => {
                    setOpen(next)
                    if (!next) abandon()
                }}
            >
                <DialogContent className="sm:max-w-sm">
                    {wrongNetwork ? (
                        <>
                            <DialogHeader>
                                <DialogTitle>Switch network</DialogTitle>
                                <DialogDescription>
                                    Signing in happens on {DEFAULT_CHAIN.name}.
                                    Your wallet is on a different network.
                                </DialogDescription>
                            </DialogHeader>

                            <div className="flex items-center gap-3 rounded-lg border border-border p-3">
                                <p className="min-w-0 flex-1 truncate text-sm">
                                    {connectedLabel}
                                </p>
                                <Button
                                    size="sm"
                                    onClick={() =>
                                        void switchToSupportedNetwork()
                                    }
                                >
                                    Switch
                                </Button>
                            </div>
                        </>
                    ) : signing ? (
                        <>
                            <DialogHeader>
                                <DialogTitle>
                                    Confirm in your wallet
                                </DialogTitle>
                                <DialogDescription>
                                    Approve the signature to finish. It is free
                                    and sends no transaction.
                                </DialogDescription>
                            </DialogHeader>

                            <div className="flex items-center gap-3 rounded-lg border border-border p-3">
                                <p className="min-w-0 flex-1 truncate text-sm">
                                    {connectedLabel}
                                </p>
                                <Button
                                    variant="ghost"
                                    size="sm"
                                    onClick={() => void proveOwnership()}
                                >
                                    Retry
                                </Button>
                            </div>
                        </>
                    ) : (
                        <>
                            <DialogHeader>
                                <DialogTitle>Choose a wallet</DialogTitle>
                                <DialogDescription>
                                    Pick the wallet you want to use.
                                </DialogDescription>
                            </DialogHeader>

                            <div className="grid gap-2">
                                {connectors.map((connector) => (
                                    <Button
                                        key={connector.uid}
                                        type="button"
                                        variant="outline"
                                        className="w-full justify-start"
                                        onClick={() =>
                                            chooseWallet(connector.id)
                                        }
                                    >
                                        {connector.name}
                                    </Button>
                                ))}

                                {connectors.length === 0 ? (
                                    <p className="text-sm text-muted-foreground">
                                        No wallet found in this browser. Open
                                        the page in your wallet&rsquo;s own
                                        browser, or install a browser wallet.
                                    </p>
                                ) : null}
                            </div>
                        </>
                    )}
                </DialogContent>
            </Dialog>
        </>
    )
}

/**
 * Whether the wallet refused.
 *
 * Wallets report a declined signature in several shapes, as a numeric code, a
 * name, or free text. They all mean the same thing to the person, so they are
 * collapsed into one message instead of being shown raw.
 */
function isUserRejection(error: unknown): boolean {
    if (typeof error !== "object" || error === null) return false

    const candidate = error as {
        code?: number
        name?: string
        message?: string
    }

    if (candidate.code === 4001) return true
    if (candidate.name === "UserRejectedRequestError") return true

    return /rejected|denied|cancell?ed/i.test(candidate.message ?? "")
}
