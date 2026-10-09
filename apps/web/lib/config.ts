/**
 * Runtime configuration.
 *
 * Read through functions rather than constants so a missing value fails where it
 * is used, with a message naming the variable, rather than at import time with a
 * stack trace nobody can act on.
 */

function optional(name: string): string | undefined {
    const value = process.env[name]
    return value && value.trim() !== "" ? value.trim() : undefined
}

/** The API's base URL. */
export function apiUrl(): string {
    return optional("NEXT_PUBLIC_API_URL") ?? "http://localhost:8080"
}

/**
 * The WalletConnect project id.
 *
 * Optional on purpose. Without it, WalletConnect cannot be offered — but
 * browser-injected wallets still work, and the SIWE flow behind them is the same
 * one. Offering a connector that cannot connect would be worse than not offering
 * it, so the wallet sheet reports the limitation instead.
 */
export function walletConnectProjectId(): string | undefined {
    return optional("NEXT_PUBLIC_WALLETCONNECT_PROJECT_ID")
}

export function walletConnectEnabled(): boolean {
    return walletConnectProjectId() !== undefined
}
