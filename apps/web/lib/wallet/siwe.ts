"use client"

/**
 * Sign-In With Ethereum, against the API's existing flow.
 *
 * The message is built by the server and never assembled here. Two reasons: the
 * server has to re-assert every field on the way back, which it cannot do
 * against a message the client invented; and a client that composed its own
 * message could ask a user to sign something different from what it claimed.
 *
 * This module therefore does exactly two things — ask for a challenge, and hand
 * the message to a wallet.
 */

import { auth } from "@/lib/api"

/** Why a signature is being requested. */
export type SignaturePurpose = "sign_in" | "link_wallet"

export type Challenge = {
    message: string
    nonce: string
    expires_at: string
    chain_id: number
}

/**
 * Request the message to sign.
 *
 * `purpose` selects the endpoint, which is what keeps a signing-in signature from
 * ever being usable for linking and vice versa: the server checks which it issued.
 */
export async function requestChallenge(
    address: string,
    chainId: number,
    purpose: SignaturePurpose,
    token?: string | null
): Promise<Challenge> {
    if (purpose === "link_wallet") {
        if (!token) throw new Error("Sign in before linking a wallet.")
        return auth.linkWalletChallenge(address, chainId, token)
    }

    return auth.walletChallenge(address, chainId)
}

/** Complete the flow with the signature the wallet produced. */
export async function completeSignature(
    challenge: Challenge,
    signature: string,
    purpose: SignaturePurpose,
    token?: string | null
) {
    if (purpose === "link_wallet") {
        if (!token) throw new Error("Sign in before linking a wallet.")
        return auth.linkWalletVerify(challenge.message, signature, token)
    }

    return auth.walletVerify(challenge.message, signature)
}

/**
 * The address as the API expects it.
 *
 * Lowercased, matching the storage rule: an address is one value regardless of
 * the case a wallet renders it in, and the server rejects a mixed-case form
 * rather than treating it as a second wallet.
 */
export function normaliseAddress(address: string): string {
    return address.toLowerCase()
}
