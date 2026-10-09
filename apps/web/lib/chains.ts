/**
 * The networks StrydeSpot serves.
 *
 * Mirrors `apps/api/src/http/chains.rs`. Kept in step by a test rather than by
 * hope: a reward quoted on a network the API does not pay on would be a promise
 * the platform cannot keep.
 */

export type Chain = {
    chainId: number
    name: string
    shortName: string
    rpcUrl: string
    explorerUrl: string
    nativeCurrency: { name: string; symbol: string; decimals: number }
    faucetUrl: string | null
    testnet: boolean
}

export const BOT_MAINNET: Chain = {
    chainId: 677,
    name: "BOT Chain",
    shortName: "bot",
    rpcUrl: "https://rpc.botchain.ai",
    explorerUrl: "https://scan.botchain.ai",
    nativeCurrency: { name: "BOT", symbol: "BOT", decimals: 18 },
    faucetUrl: null,
    testnet: false,
}

export const BOT_TESTNET: Chain = {
    chainId: 968,
    name: "BOT Chain Testnet",
    shortName: "bot-testnet",
    rpcUrl: "https://rpc.bohr.life",
    explorerUrl: "https://scan.bohr.life",
    nativeCurrency: { name: "tBOT", symbol: "tBOT", decimals: 18 },
    faucetUrl: "https://faucet.botchain.ai/basic",
    testnet: true,
}

export const SUPPORTED_CHAINS: Chain[] = [BOT_MAINNET, BOT_TESTNET]

/** The network a local development wallet should be pointed at. */
export const DEFAULT_CHAIN = BOT_TESTNET

export function chainById(chainId: number): Chain | undefined {
    return SUPPORTED_CHAINS.find((chain) => chain.chainId === chainId)
}

export function isSupportedChain(chainId: number): boolean {
    return chainById(chainId) !== undefined
}

/** A block explorer link for a transaction or address. */
export function explorerUrl(
    chainId: number,
    kind: "tx" | "address",
    value: string
): string | null {
    const chain = chainById(chainId)
    if (!chain) return null
    return `${chain.explorerUrl}/${kind}/${value}`
}
