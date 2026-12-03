/** Authentication and account endpoints. */

import { api } from "./client"
import type {
    IdentitySummary,
    OwnProfile,
    RegisterResponse,
    SessionResponse,
    SessionSummary,
    WalletChallengeResponse,
    WalletView,
} from "./types"

export type RegisterInput = {
    email: string
    password: string
    display_name: string
    handle?: string
}

export const auth = {
    register: (input: RegisterInput) =>
        api.post<RegisterResponse>("/api/v1/auth/register", input),

    verifyEmail: (token: string) =>
        api.post<OwnProfile>("/api/v1/auth/verify-email", { token }),

    /** Ask for another confirmation link. Always accepted. */
    resendVerification: (email: string) =>
        api.post<void>("/api/v1/auth/verify-email/resend", { email }),

    login: (email: string, password: string) =>
        api.post<SessionResponse>("/api/v1/auth/login", { email, password }),

    /** Exchanges the refresh cookie for a fresh session. */
    refresh: () => api.post<SessionResponse>("/api/v1/auth/refresh"),

    logout: () => api.post<void>("/api/v1/auth/logout"),

    forgotPassword: (email: string) =>
        api.post<void>("/api/v1/auth/password/forgot", { email }),

    resetPassword: (token: string, password: string) =>
        api.post<void>("/api/v1/auth/password/reset", { token, password }),

    /** Ask for the message a wallet should sign. */
    walletChallenge: (address: string, chainId: number) =>
        api.post<WalletChallengeResponse>("/api/v1/auth/wallet/challenge", {
            address,
            chain_id: chainId,
        }),

    /** Sign in or create an account with a signature. */
    walletVerify: (message: string, signature: string) =>
        api.post<SessionResponse>("/api/v1/auth/wallet/verify", {
            message,
            signature,
        }),

    googleStart: (returnTo?: string) =>
        api.get<{ authorization_url: string }>(
            `/api/v1/auth/google/start${returnTo ? `?return_to=${encodeURIComponent(returnTo)}` : ""}`
        ),

    me: (token: string) => api.get<OwnProfile>("/api/v1/me", { token }),

    updateMe: (
        token: string,
        input: {
            display_name?: string
            bio?: string
            avatar_url?: string | null
            website_url?: string | null
            github_url?: string | null
            x_url?: string | null
            other_links?: { label: string; url: string }[]
            skills?: string[]
        }
    ) => api.patch<OwnProfile>("/api/v1/me", input, { token }),

    sessions: (token: string) =>
        api.get<SessionSummary[]>("/api/v1/me/sessions", { token }),

    revokeSession: (token: string, id: string) =>
        api.delete<void>(`/api/v1/me/sessions/${id}`, { token }),

    revokeAllSessions: (token: string) =>
        api.delete<void>("/api/v1/me/sessions", { token }),

    identities: (token: string) =>
        api.get<IdentitySummary[]>("/api/v1/me/identities", { token }),

    unlinkIdentity: (token: string, id: string) =>
        api.delete<void>(`/api/v1/me/identities/${id}`, { token }),

    setPassword: (
        token: string,
        input: { current_password?: string; new_password: string }
    ) => api.post<void>("/api/v1/me/password", input, { token }),

    wallets: (token: string) =>
        api.get<WalletView[]>("/api/v1/me/wallets", { token }),

    /** Ask for the message to sign in order to link a wallet. */
    linkWalletChallenge: (address: string, chainId: number, token: string) =>
        api.post<WalletChallengeResponse>(
            "/api/v1/me/wallets/link/challenge",
            { address, chain_id: chainId },
            { token }
        ),

    linkWalletVerify: (message: string, signature: string, token: string) =>
        api.post<OwnProfile>(
            "/api/v1/me/wallets/link/verify",
            { message, signature },
            { token }
        ),

    setPrimaryWallet: (token: string, id: string) =>
        api.post<WalletView>(`/api/v1/me/wallets/${id}/primary`, {}, { token }),

    removeWallet: (token: string, id: string) =>
        api.delete<void>(`/api/v1/me/wallets/${id}`, { token }),
}
