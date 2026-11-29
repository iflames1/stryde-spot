import { SiteHeader } from "@/components/layout/site-header"
import { SiteFooter } from "@/components/layout/site-footer"
import { BottomNav } from "@/components/layout/bottom-nav"

/**
 * The workspace shell.
 *
 * Pages that belong to an organization, and the personal pages beside them.
 *
 * The header is the product's one header; the organization's name and pages are
 * added beneath it by the context bar when the path is inside one, so "which
 * organization is this" is answered where the organization is rather than in the
 * global navigation.
 *
 * The same shell serves a visitor, because an organization's page is public and
 * should be linkable to anyone. The switcher simply has nothing to show them, and
 * the management actions are decided per page by what the API returns.
 */
export default function WorkspaceLayout({
    children,
}: {
    children: React.ReactNode
}) {
    return (
        <div className="flex min-h-svh flex-col overflow-x-clip pb-14 md:pb-0">
            <SiteHeader />
            <main className="flex-1">{children}</main>
            <SiteFooter />
            <BottomNav />
        </div>
    )
}
