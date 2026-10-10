"use client"

import * as React from "react"
import { ThemeProvider as NextThemesProvider, useTheme } from "next-themes"
import { setWalletTheme } from "@/lib/wallet/config"

function ThemeProvider({
    children,
    ...props
}: React.ComponentProps<typeof NextThemesProvider>) {
    return (
        <NextThemesProvider
            attribute="class"
            defaultTheme="system"
            enableSystem
            disableTransitionOnChange
            {...props}
        >
            <ThemeHotkey />
            <WalletTheme />
            {children}
        </NextThemesProvider>
    )
}

/**
 * Keeps the wallet modal on the same side of light and dark as the page.
 *
 * The modal is a separate surface rendered outside the app's tree, so it does
 * not inherit the theme class. Without this, toggling the theme would leave the
 * wallet modal looking like a window from a different product.
 */
function WalletTheme() {
    const { resolvedTheme } = useTheme()

    React.useEffect(() => {
        setWalletTheme(resolvedTheme === "dark" ? "dark" : "light")
    }, [resolvedTheme])

    return null
}

function isTypingTarget(target: EventTarget | null) {
    if (!(target instanceof HTMLElement)) {
        return false
    }

    return (
        target.isContentEditable ||
        target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.tagName === "SELECT"
    )
}

function ThemeHotkey() {
    const { resolvedTheme, setTheme } = useTheme()

    React.useEffect(() => {
        function onKeyDown(event: KeyboardEvent) {
            if (event.defaultPrevented || event.repeat) {
                return
            }

            if (event.metaKey || event.ctrlKey || event.altKey) {
                return
            }

            if (event.key.toLowerCase() !== "d") {
                return
            }

            if (isTypingTarget(event.target)) {
                return
            }

            setTheme(resolvedTheme === "dark" ? "light" : "dark")
        }

        window.addEventListener("keydown", onKeyDown)

        return () => {
            window.removeEventListener("keydown", onKeyDown)
        }
    }, [resolvedTheme, setTheme])

    return null
}

export { ThemeProvider }
