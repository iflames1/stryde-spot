"use client"

import { useQuery, useQueryClient } from "@tanstack/react-query"
import {
    useAccount,
    useChainId,
    useConnect,
    useSignMessage,
    useSwitchChain,
} from "wagmi"
import { auth, type WalletView } from "@/lib/api"
import { AEVUM_TESTNET } from "@/lib/chains"
import { useAuthToken } from "@/stores/auth-store"
import {
    completeSignature,
    normaliseAddress,
    requestChallenge,
} from "@/lib/wallet/siwe"

/**
 * The wallets linked to the signed-in account.
 *
 * One query for the whole product, so a wallet linked in a dialog is linked
 * everywhere the moment it lands: the cache key is the contract between the
 * places that read it and the place that writes it.
 */
export function useWallets() {
    const token = useAuthToken()

    return useQuery({
        queryKey: ["wallets"],
        queryFn: () => auth.wallets(token ?? ""),
        enabled: token !== null,
    })
}

/**
 * Turn "the account has a wallet" into "the account has this wallet", doing
 * whatever the browser still has to do.
 *
 * Connecting is not linking: a wallet is only a payout or funding address once
 * the account has signed for it. Every flow that spends or receives money needs
 * that proof, so the steps live here rather than in each caller:
 *
 * 1. connect a wallet if the browser has none connected,
 * 2. move it to the settlement network,
 * 3. sign the link challenge if this address is not linked yet,
 * 4. make it primary, so the next flow does not ask again.
 *
 * `ensureLinkedWallet` returns the address, so a caller never has to ask, do half
 * the steps, and remember which wallet it ended up with.
 */
export function useWalletLink() {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const wallets = useWallets()

    const { address, isConnected } = useAccount()
    const chainId = useChainId()
    const { connectors, connectAsync } = useConnect()
    const { switchChainAsync } = useSwitchChain()
    const { signMessageAsync } = useSignMessage()

    const linked: WalletView[] = wallets.data ?? []

    const isLinked = (candidate: string | undefined): boolean =>
        candidate !== undefined &&
        linked.some(
            (wallet) => wallet.address.toLowerCase() === candidate.toLowerCase()
        )

    /** The linked wallet that should fund or receive by default. */
    const primaryWallet =
        linked.find((wallet) => wallet.is_primary) ?? linked[0] ?? null

    /** The connected wallet, when the account has already linked it. */
    const connectedLinked =
        isConnected && address
            ? (linked.find(
                  (wallet) =>
                      wallet.address.toLowerCase() === address.toLowerCase()
              ) ?? null)
            : null

    async function ensureLinkedWallet(): Promise<string> {
        if (!token) throw new Error("Sign in to continue.")

        let wallet = address
        let walletChain = chainId

        if (!isConnected || !wallet) {
            const connector =
                connectors.find((candidate) => candidate.id === "injected") ??
                connectors[0]

            if (!connector) throw new Error("No browser wallet was found.")

            const connection = await connectAsync({ connector })
            wallet = connection.accounts[0]
            walletChain = connection.chainId
        }

        if (!wallet) throw new Error("Connect a wallet to continue.")

        if (walletChain !== AEVUM_TESTNET.chainId) {
            await switchChainAsync({ chainId: AEVUM_TESTNET.chainId })
        }

        if (!isLinked(wallet)) {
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
        }

        // Read back rather than assume: the link can fail after a signature the
        // wallet reported as successful, and the caller needs the row, not a
        // promise that there is one.
        const refreshed = await auth.wallets(token)
        const entry = refreshed.find(
            (candidate) =>
                candidate.address.toLowerCase() === wallet.toLowerCase()
        )

        if (!entry) throw new Error("That wallet could not be linked.")

        if (!entry.is_primary) {
            await auth.setPrimaryWallet(token, entry.id)
        }

        await queryClient.invalidateQueries({ queryKey: ["wallets"] })

        return entry.address
    }

    return {
        wallets,
        linked,
        isLinked,
        primaryWallet,
        connectedLinked,
        ensureLinkedWallet,
    }
}
