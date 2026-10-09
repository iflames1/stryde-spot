import type { Metadata, Viewport } from "next"
import { Geist, Geist_Mono } from "next/font/google"
import { SITE_DESCRIPTION, SITE_NAME, siteOrigin } from "@/lib/seo"
import { APP_BACKGROUND, APP_BACKGROUND_DARK } from "@/lib/theme"
import { Providers } from "./providers"
import { SiteHeader } from "@/components/layout/site-header"
import { SiteFooter } from "@/components/layout/site-footer"
import "./globals.css"

const sans = Geist({ subsets: ["latin"], variable: "--font-sans" })
const mono = Geist_Mono({ subsets: ["latin"], variable: "--font-mono" })

export const metadata: Metadata = {
    metadataBase: new URL(siteOrigin()),
    title: {
        default: `${SITE_NAME} — where ecosystem work gets done`,
        template: `%s · ${SITE_NAME}`,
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
        <html lang="en" suppressHydrationWarning>
            <body className={`${sans.variable} ${mono.variable} antialiased`}>
                <Providers>
                    <div className="flex min-h-svh flex-col">
                        <SiteHeader />
                        <main className="flex-1">{children}</main>
                        <SiteFooter />
                    </div>
                </Providers>
            </body>
        </html>
    )
}
