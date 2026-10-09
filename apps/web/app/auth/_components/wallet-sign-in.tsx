"use client"

import { useState } from "react"
import { useRouter } from "next/navigation"
import {
    useAccount,
    useChainId,
    useConnect,
    useDisconnect,
    useSignMessage,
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
import { hasWalletConnect } from "@/lib/wallet/config"
import { isSupportedChain } from "@/lib/chains"
import { Button } from "@/components/ui/button"

/**
 * Sign in with a wallet.
 *
 * Two steps, and the message is built by the API: this asks for a challenge,
 * hands the text to the wallet, and passes the signature back. Nothing about the
 * signed content is decided here, which is what stops this screen from asking a
 * person to sign something other than what it appears to say.
 *
 * Connecting a wallet is not authentication. It supplies an address to prove
 * ownership of; the session only exists once the signature comes back verified.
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
    const { connectors, connect, isPending: connecting } = useConnect()
    const { disconnect } = useDisconnect()
    const { signMessageAsync } = useSignMessage()

    const [working, setWorking] = useState(false)
    const [showConnectors, setShowConnectors] = useState(false)

    async function proveOwnership() {
        if (!address) return

        setWorking(true)

        try {
            const challenge = await requestChallenge(
                normaliseAddress(address),
                chainId,
                purpose,
                token
            )

            // The wallet shows the API's own text, so what the person reads is
            // what they are signing.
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
                onLinked?.()
                router.refresh()
                return
            }

            const session = result as {
                access_token: string
                user: import("@/lib/api").OwnProfile
            }

            setSession(session.access_token, session.user)
            toast.success("Signed in with your wallet.")
            router.push("/dashboard")
        } catch (error) {
            if (error instanceof ApiError) {
                toast.error(error.message)
            } else if (isUserRejection(error)) {
                toast.error("Signature declined.")
            } else {
                toast.error("Could not complete wallet sign-in.")
            }
        } finally {
            setWorking(false)
        }
    }

    if (!isConnected || !address) {
        if (!showConnectors) {
            return (
                <div className="space-y-2">
                    <Button
                        type="button"
                        variant="outline"
                        className="w-full"
                        onClick={() => setShowConnectors(true)}
                    >
                        Continue with a wallet
                    </Button>
                    <p className="text-center text-xs text-muted-foreground">
                        You will be asked to sign a message. It costs nothing
                        and sends no transaction.
                    </p>
                </div>
            )
        }

        return (
            <div className="space-y-2 rounded-lg border border-border p-3">
                <p className="text-sm font-medium">Choose a wallet</p>

                <div className="space-y-1.5">
                    {connectors.map((connector) => (
                        <Button
                            key={connector.uid}
                            type="button"
                            variant="ghost"
                            className="w-full justify-start"
                            disabled={connecting}
                            onClick={() =>
                                connect(
                                    { connector },
                                    {
                                        onError: (error) =>
                                            toast.error(error.message),
                                    }
                                )
                            }
                        >
                            {connector.name}
                        </Button>
                    ))}
                </div>

                {!hasWalletConnect ? (
                    <p className="text-xs text-muted-foreground">
                        WalletConnect is not configured on this deployment, so
                        only wallets installed in this browser are listed.
                    </p>
                ) : null}
            </div>
        )
    }

    const unsupported = !isSupportedChain(chainId)

    return (
        <div className="space-y-3 rounded-lg border border-border p-3">
            <div className="flex items-center justify-between gap-3">
                <div className="min-w-0">
                    <p className="truncate text-sm font-medium">
                        {address.slice(0, 6)}…{address.slice(-4)}
                    </p>
                    <p className="text-xs text-muted-foreground">
                        {unsupported
                            ? "Unrecognised network"
                            : "Ready to prove ownership"}
                    </p>
                </div>

                <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => disconnect()}
                >
                    Change
                </Button>
            </div>

            <Button
                type="button"
                className="w-full"
                onClick={() => void proveOwnership()}
                disabled={working}
            >
                {working
                    ? "Waiting for your wallet…"
                    : "Sign the message to continue"}
            </Button>
        </div>
    )
}

/**
 * Whether the wallet refused.
 *
 * Wallets signal a declined signature in several shapes — a numeric code, a
 * name, or a message. All of them mean the same thing to the person, so they
 * are collapsed to one message rather than shown raw.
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
