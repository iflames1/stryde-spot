import { WorkspaceHeader } from "@/components/layout/workspace-header"
import { SiteFooter } from "@/components/layout/site-footer"

/**
 * The workspace shell.
 *
 * Pages that belong to an organization, and the personal pages beside them. The
 * header carries the organization switcher, so "which organization am I looking
 * at" is answerable from anywhere inside one rather than only on the page that
 * happens to list them.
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
        <div className="flex min-h-svh flex-col overflow-x-clip">
            <WorkspaceHeader />
            <main className="flex-1">{children}</main>
            <SiteFooter />
        </div>
    )
}
