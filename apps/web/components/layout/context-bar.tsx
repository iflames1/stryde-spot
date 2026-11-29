"use client"

import Link from "next/link"
import { usePathname } from "next/navigation"
import { useQuery } from "@tanstack/react-query"
import { ChevronRight } from "lucide-react"
import { projects } from "@/lib/api"
import { useOrganization } from "@/lib/queries/organizations"
import { useIsSignedIn } from "@/stores/auth-store"
import {
    isActive,
    organizationNavigation,
    organizationSegment,
    projectNavigation,
    projectSegment,
} from "@/lib/navigation"
import { OrganizationSwitcher } from "./organization-switcher"
import { cn } from "@/lib/utils"

/**
 * Where you are, and what else is here.
 *
 * Two levels of navigation, and this is the second one. The primary header is
 * the product — find work, projects, your work. This bar appears only inside an
 * organization, and it is about the place: which organization, which project, and
 * which of that place's own pages you can move to.
 *
 * The tabs follow the depth of the path. Inside an organization they are the
 * organization's pages; inside a project they are the project's. That is what
 * makes the path back up obvious: the breadcrumb names each level, and the tabs
 * always belong to the level named last.
 */
export function ContextBar() {
    const pathname = usePathname()
    const signedIn = useIsSignedIn()

    const segment = organizationSegment(pathname)
    const project = projectSegment(pathname)

    const organization = useOrganization(segment || undefined)

    // Shares the project page's query key and function, so the breadcrumb costs
    // no extra request and cannot disagree with the page underneath it.
    const projectQuery = useQuery({
        queryKey: ["project", segment, project],
        queryFn: () => projects.get({ organization: segment, project }),
        enabled: segment !== "" && project !== "",
    })

    if (!segment) return null

    const tabs = project
        ? projectNavigation(segment, project, signedIn)
        : organizationNavigation(segment, signedIn)

    // The slug until the name loads: a placeholder word would be shown to a
    // reader who is already looking at the organization they came for.
    const name = organization.data?.name ?? segment

    return (
        <div className="border-b border-border/70 bg-background/70">
            <div className="mx-auto flex max-w-6xl flex-wrap items-center gap-x-4 gap-y-1.5 px-4 py-2">
                <div className="flex min-w-0 items-center gap-1">
                    {/* A control, not a link: it opens the organization list.
                        The organization's own page is the first tab, so making
                        this a second link to the same place would be a
                        duplicate destination. */}
                    <OrganizationSwitcher fallbackName={name} />

                    {project ? (
                        <>
                            <ChevronRight
                                aria-hidden
                                className="size-3.5 shrink-0 text-muted-foreground"
                            />
                            <span
                                aria-current="page"
                                className="min-w-0 truncate text-sm font-medium text-foreground"
                            >
                                {projectQuery.data?.name ?? project}
                            </span>
                        </>
                    ) : null}
                </div>

                {tabs.length > 0 ? (
                    <nav
                        aria-label={project ? "Project" : "Organization"}
                        className="-mx-4 no-scrollbar flex w-full items-center gap-0.5 overflow-x-auto px-4 md:mx-0 md:ml-auto md:w-auto md:px-0"
                    >
                        {tabs.map((item) => {
                            const active = isActive(pathname, item)

                            return (
                                <Link
                                    key={item.href}
                                    href={item.href}
                                    aria-current={active ? "page" : undefined}
                                    className={cn(
                                        "shrink-0 rounded-md px-2 py-1 text-sm font-medium transition-colors",
                                        active
                                            ? "bg-secondary text-foreground"
                                            : "text-muted-foreground hover:text-foreground"
                                    )}
                                >
                                    {item.label}
                                </Link>
                            )
                        })}
                    </nav>
                ) : null}
            </div>
        </div>
    )
}
