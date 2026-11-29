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

/**
 * QDay Aevum testnet, where rewards settle.
 *
 * Settlement infrastructure, not a product choice: the interface never asks a
 * user to pick a network, and the escrow contract address is deployment-specific
 * and comes from the API rather than being hard-coded here.
 */
export const AEVUM_TESTNET: Chain = {
    chainId: 44005,
    name: "QDay Aevum Testnet",
    shortName: "aevum",
    rpcUrl: "https://rpc-test.qday.info",
    explorerUrl: "https://explorer-test.qday.info",
    nativeCurrency: { name: "tQDAY", symbol: "tQDAY", decimals: 18 },
    faucetUrl: "https://faucet.qday.info/en",
    testnet: true,
}

/** The settlement stablecoin, six decimals. Internal configuration only. */
export const TUSD8_ADDRESS = "0x456569838f1d43009a91eba4263147afd7233483"
export const TUSD8_DECIMALS = 6

export const SUPPORTED_CHAINS: Chain[] = [AEVUM_TESTNET]

/** The chain a wallet must be on to sign in or pay. */
export const DEFAULT_CHAIN = AEVUM_TESTNET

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
