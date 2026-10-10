"use client"

/**
 * Wallet connection.
 *
 * WalletConnect provides the wallet-selection experience, so there is no
 * per-wallet connection UI to maintain. The SIWE flow behind it is the one the
 * API already implements — this module only supplies a connected address and a
 * way to sign a message.
 */

import { WagmiAdapter } from "@reown/appkit-adapter-wagmi"
import { createAppKit } from "@reown/appkit/react"
import { mainnet } from "wagmi/chains"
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
 * Wallet connection goes through Reown AppKit, which is WalletConnect's own
 * wallet-selection experience.
 *
 * The previous version listed whatever wagmi could find and drew its own buttons,
 * which meant an injected-wallet list with no QR, no mobile wallets, and no way to
 * connect a wallet that is not installed in this browser. AppKit provides one
 * modal containing all of it: installed extensions, the WalletConnect QR, and the
 * mobile ecosystem behind it.
 *
 * It is initialized only when a project id is configured. AppKit's modal is
 * served from Reown, so without a project id it would open an empty frame; the
 * interface offers the injected connectors directly in that case instead, and the
 * account sheet says which mode it is in.
 */
const metadata = {
    name: "StrydeSpot",
    description: "Where BOT Chain ecosystem work gets done.",
    url:
        typeof window !== "undefined"
            ? window.location.origin
            : "https://strydespot.io",
    icons: [],
}

const adapter = new WagmiAdapter({
    networks: [...walletChains],
    projectId: projectId ?? "",
    ssr: true,
})

export const wagmiConfig = adapter.wagmiConfig

let appKit: ReturnType<typeof createAppKit> | undefined

if (projectId !== undefined && typeof window !== "undefined") {
    appKit = createAppKit({
        adapters: [adapter],
        networks: [...walletChains],
        projectId,
        metadata,
        // The modal is the whole point of using it; the rest of Reown's feature
        // set is a product we are not selling.
        features: { analytics: false, email: false, socials: false },
        // Base Account is aliased away in `next.config.ts`, so the connector is
        // disabled here rather than left in a state where it would fail on use.
        enableBaseAccount: false,
        themeMode: currentThemeMode(),
        themeVariables: { "--w3m-border-radius-master": "4px" },
    })
}

/**
 * Whether the AppKit modal is usable on this deployment.
 *
 * False on the server and false without a project id, in both of which cases
 * there is no modal to open and the interface falls back to the injected
 * connectors.
 */
export function appKitAvailable(): boolean {
    return appKit !== undefined
}

/** Opens WalletConnect's wallet-selection modal. Returns false if unavailable. */
export function openWalletModal(): boolean {
    if (!appKit) return false

    void appKit.open()
    return true
}

/**
 * Closes WalletConnect's modal.
 *
 * Called once a wallet is connected and the signature is under way: the choice
 * has been made, and leaving the chooser open over the page while the wallet
 * asks for approval reads as two competing prompts.
 */
export function closeWalletModal(): void {
    void appKit?.close()
}

/** Matches the wallet modal to the app's theme. */
export function setWalletTheme(mode: "light" | "dark"): void {
    appKit?.setThemeMode(mode)
}

/** Whether WalletConnect can be offered at all on this deployment. */
export const hasWalletConnect = walletConnectEnabled()

/**
 * The app's current theme, as AppKit wants it.
 *
 * next-themes writes the theme onto `<html>` before hydration, so by the time
 * this module runs the class is already there. Reading it keeps the wallet modal
 * on the same side of light and dark as the page it opened over.
 */
function currentThemeMode(): "light" | "dark" {
    if (typeof document === "undefined") return "light"

    return document.documentElement.classList.contains("dark")
        ? "dark"
        : "light"
}
