"use client"

/**
 * Wallet connection.
 *
 * WalletConnect provides the wallet-selection experience, so there is no
 * per-wallet connection UI to maintain. The SIWE flow behind it is the one the
 * API already implements — this module only supplies a connected address and a
 * way to sign a message.
 */

import { createConfig, http } from "wagmi"
import { mainnet } from "wagmi/chains"
import { walletConnect, injected } from "wagmi/connectors"
import { BOT_MAINNET, BOT_TESTNET } from "@/lib/chains"
import { walletConnectEnabled, walletConnectProjectId } from "@/lib/config"

/**
 * BOT Chain as wagmi sees it.
 *
 * Declared here rather than imported from a registry: the chain is new enough
 * that a registry entry would be a dependency to keep in step, and these values
 * are already published by the API.
 */
const botMainnet = {
    id: BOT_MAINNET.chainId,
    name: BOT_MAINNET.name,
    nativeCurrency: BOT_MAINNET.nativeCurrency,
    rpcUrls: {
        default: { http: [BOT_MAINNET.rpcUrl] },
    },
    blockExplorers: {
        default: { name: "BOTScan", url: BOT_MAINNET.explorerUrl },
    },
    testnet: BOT_MAINNET.testnet,
} as const

const botTestnet = {
    id: BOT_TESTNET.chainId,
    name: BOT_TESTNET.name,
    nativeCurrency: BOT_TESTNET.nativeCurrency,
    rpcUrls: {
        default: { http: [BOT_TESTNET.rpcUrl] },
    },
    blockExplorers: {
        default: { name: "BOTScan", url: BOT_TESTNET.explorerUrl },
    },
    testnet: BOT_TESTNET.testnet,
} as const

/**
 * The chains offered to a wallet.
 *
 * Ethereum mainnet is included so that a wallet the user already has connected
 * elsewhere does not have to be disconnected before they can sign in — signing a
 * message costs nothing and proves the same thing on any network. A reward still
 * has to be on a network the platform pays on, which the reward form enforces.
 */
export const walletChains = [botTestnet, botMainnet, mainnet] as const

const projectId = walletConnectProjectId()

/**
 * Connectors, most specific first.
 *
 * WalletConnect is only offered when a project id is configured. A connector
 * that appears in the list and then fails is worse than one that is absent, so
 * the absence is what tells the wallet sheet to explain itself.
 */
const connectors = [
    injected({ shimDisconnect: true }),
    ...(projectId !== undefined
        ? [
              walletConnect({
                  projectId,
                  showQrModal: true,
                  metadata: {
                      name: "StrydeSpot",
                      description: "Where ecosystem work gets done.",
                      url:
                          typeof window !== "undefined"
                              ? window.location.origin
                              : "https://strydespot.io",
                      icons: [],
                  },
              }),
          ]
        : []),
]

export const wagmiConfig = createConfig({
    chains: walletChains,
    connectors,
    transports: {
        [botTestnet.id]: http(BOT_TESTNET.rpcUrl),
        [botMainnet.id]: http(BOT_MAINNET.rpcUrl),
        [mainnet.id]: http(),
    },
    ssr: true,
})

/** Whether WalletConnect can be offered at all on this deployment. */
export const hasWalletConnect = walletConnectEnabled()
