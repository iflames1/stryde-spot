import { SiteHeader } from "@/components/layout/site-header"
import { SiteFooter } from "@/components/layout/site-footer"
import { BottomNav } from "@/components/layout/bottom-nav"

/**
 * The public shell.
 *
 * Everything a visitor can reach without an account: discovery, a Stryde, a
 * public profile, and the sign-in pages themselves. The header here is the plain
 * one, so nothing about browsing is framed as though an account were expected.
 */
export default function PublicLayout({
    children,
}: {
    children: React.ReactNode
}) {
    return (
        // `overflow-x: clip` rather than `hidden`: clip does not create a scroll
        // container, so the sticky header keeps working. It is what stops a
        // decorative element that deliberately bleeds past its bounds from
        // scrolling the whole page sideways.
        <div className="flex min-h-svh flex-col overflow-x-clip pb-14 md:pb-0">
            <SiteHeader />
            <main className="flex-1">{children}</main>
            <SiteFooter />
            <BottomNav />
        </div>
    )
}
