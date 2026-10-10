import type { Metadata, Viewport } from "next"
import { Geist_Mono, Manrope, Space_Grotesk } from "next/font/google"
import { SITE_DESCRIPTION, SITE_NAME, siteOrigin } from "@/lib/seo"
import { APP_BACKGROUND, APP_BACKGROUND_DARK } from "@/lib/theme"
import { Providers } from "./providers"
import { SiteHeader } from "@/components/layout/site-header"
import { DialogHost } from "@/components/dialogs/dialog-host"
import { SiteFooter } from "@/components/layout/site-footer"
import "./globals.css"

/**
 * Type.
 *
 * Space Grotesk for display and Manrope for everything else. Two families with
 * different DNA: Space Grotesk descends from a monospace, so it reads as
 * mechanical, which suits a product about work moving through a pipeline.
 * Manrope is geometric-humanist and holds up at the sizes interface text is
 * actually set at.
 *
 * The variable names are deliberately not `--font-sans` and `--font-heading`.
 * Naming one of them exactly what the Tailwind theme token is called produced a
 * self-referential `--font-sans: var(--font-sans)`, which is invalid, so the
 * whole product rendered in the browser's default serif for its entire life.
 */
const display = Space_Grotesk({
    subsets: ["latin"],
    variable: "--font-display",
    display: "swap",
})

const body = Manrope({
    subsets: ["latin"],
    variable: "--font-body",
    display: "swap",
})

// Monospace is for identifiers and amounts, not for prose or for atmosphere.
const mono = Geist_Mono({
    subsets: ["latin"],
    variable: "--font-mono",
    display: "swap",
})

export const metadata: Metadata = {
    metadataBase: new URL(siteOrigin()),
    title: {
        default: `${SITE_NAME} - where ecosystem work gets done`,
        template: `%s | ${SITE_NAME}`,
    },
    description: SITE_DESCRIPTION,
    openGraph: {
        type: "website",
        siteName: SITE_NAME,
        title: SITE_NAME,
        description: SITE_DESCRIPTION,
    },
    twitter: {
        card: "summary_large_image",
        title: SITE_NAME,
        description: SITE_DESCRIPTION,
    },
}

export const viewport: Viewport = {
    themeColor: [
        { media: "(prefers-color-scheme: light)", color: APP_BACKGROUND },
        { media: "(prefers-color-scheme: dark)", color: APP_BACKGROUND_DARK },
    ],
}

export default function RootLayout({
    children,
}: {
    children: React.ReactNode
}) {
    return (
        <html
            lang="en"
            data-scroll-behavior="smooth"
            suppressHydrationWarning
            className={`${body.variable} ${display.variable} ${mono.variable}`}
        >
            <body>
                <Providers>
                    {/* `overflow-x: clip` rather than `hidden`: clip does not
                        create a scroll container, so the sticky header keeps
                        working. This is what stops a decorative element that
                        deliberately bleeds past its bounds from scrolling the
                        whole page sideways. */}
                    <div className="flex min-h-svh flex-col overflow-x-clip">
                        <SiteHeader />
                        <main className="flex-1">{children}</main>
                        <SiteFooter />
                        {/* The two dialogs that several screens open. Mounted
                            once, so a surface that wants them needs no callback
                            threaded through it. */}
                        <DialogHost />
                    </div>
                </Providers>
            </body>
        </html>
    )
}
