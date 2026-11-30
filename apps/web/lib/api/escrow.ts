/**
 * Stryde Escrow endpoints.
 *
 * Every write sends a transaction hash, not an amount. The API verifies the
 * receipt and the contract before it records anything, so the client cannot
 * decide that a payment happened.
 */

import { api } from "./client"
import type { EscrowConfig, EscrowResponse } from "./types"

export const escrow = {
    /** The rail's network, token and contract. Public. */
    config: () => api.get<EscrowConfig>("/api/v1/escrow/config"),

    get: (
        strydeId: string,
        options?: { token?: string | null; signal?: AbortSignal }
    ) => api.get<EscrowResponse>(`/api/v1/strydes/${strydeId}/escrow`, options),

    /** Create the deterministic task key and record the funder. */
    prepare: (strydeId: string, funderAddress: string, token: string) =>
        api.post<EscrowResponse>(
            `/api/v1/strydes/${strydeId}/escrow`,
            { funder_address: funderAddress },
            { token }
        ),

    confirmFunding: (strydeId: string, txHash: string, token: string) =>
        api.post<EscrowResponse>(
            `/api/v1/strydes/${strydeId}/escrow/funding`,
            { tx_hash: txHash },
            { token }
        ),

    /** Confirm the transaction that paid one place. */
    confirmPayout: (
        strydeId: string,
        submissionId: string,
        txHash: string,
        token: string
    ) =>
        api.post<EscrowResponse>(
            `/api/v1/strydes/${strydeId}/escrow/payout`,
            { submission_id: submissionId, tx_hash: txHash },
            { token }
        ),

    confirmRefund: (strydeId: string, txHash: string, token: string) =>
        api.post<EscrowResponse>(
            `/api/v1/strydes/${strydeId}/escrow/refund`,
            { tx_hash: txHash },
            { token }
        ),

    reconcile: (strydeId: string, token: string) =>
        api.post<EscrowResponse>(
            `/api/v1/strydes/${strydeId}/escrow/reconcile`,
            {},
            { token }
        ),
}
