"use client"

import Link from "next/link"
import { usePathname, useSearchParams } from "next/navigation"
import { useQueryClient } from "@tanstack/react-query"
import { Building2, Check, ChevronsUpDown, Plus } from "lucide-react"
import { useMyOrganizations } from "@/lib/queries/organizations"
import { openDialog } from "@/stores/dialog-store"
import { Button } from "@/components/ui/button"
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuGroup,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { cn } from "@/lib/utils"

/**
 * Which organization you are looking at, and how to change it.
 *
 * The product is organized around organizations: a project belongs to one, and
 * every Stryde belongs to a project. So "which organization am I in" is not a
 * preference, it is the thing that decides what the rest of the interface shows,
 * and it needs to be visible and changeable from anywhere rather than buried in
 * settings.
 *
 * Switching navigates to that organization's page instead of swapping content
 * underneath a shared layout. The URL is then the record of which one you are
 * looking at, a link to it means the same thing for everybody, and the browser's
 * back button does what it should.
 */
export function OrganizationSwitcher() {
    const pathname = usePathname()
    const params = useSearchParams()
    const queryClient = useQueryClient()

    const { data } = useMyOrganizations()
    const organizations = data ?? []

    // The organization the current page is about, when the URL says. Falling back
    // to reading it from the path covers the public organization page, which is
    // addressed by slug rather than by a query parameter.
    const fromQuery = params.get("org")
    const fromPath = pathname.startsWith("/o/")
        ? pathname.slice("/o/".length).split("/")[0]
        : null
    const activeSlug = fromQuery ?? fromPath

    const active = organizations.find(
        (organization) => organization.slug === activeSlug
    )

    // Nothing to switch between and nowhere to go yet. The dashboard offers
    // creating the first one properly; a switcher with a single entry and no
    // organizations is noise in the header.
    if (organizations.length === 0) return null

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={<Button variant="outline" size="sm" className="gap-2" />}
            >
                <Building2 aria-hidden className="size-4 text-muted-foreground" />
                <span className="max-w-[10rem] truncate">
                    {active ? active.name : "All organizations"}
                </span>
                <ChevronsUpDown
                    aria-hidden
                    className="size-3.5 text-muted-foreground"
                />
            </DropdownMenuTrigger>

            <DropdownMenuContent align="start" className="w-64">
                <DropdownMenuGroup>
                    <DropdownMenuLabel className="font-normal">
                        <p className="text-xs text-muted-foreground">
                            Your organizations
                        </p>
                    </DropdownMenuLabel>

                    {organizations.map((organization) => {
                        const current = organization.slug === activeSlug

                        return (
                            <DropdownMenuItem
                                key={organization.id}
                                onClick={() =>
                                    queryClient.invalidateQueries({
                                        queryKey: ["organization"],
                                    })
                                }
                                render={
                                    <Link
                                        href={`/o/${organization.slug}`}
                                        className="gap-2"
                                    />
                                }
                            >
                                <span
                                    className={cn(
                                        "flex size-4 shrink-0 items-center justify-center",
                                        !current && "opacity-0"
                                    )}
                                >
                                    <Check
                                        aria-hidden
                                        className="size-3.5"
                                    />
                                </span>
                                <span className="min-w-0 flex-1 truncate">
                                    {organization.name}
                                </span>
                                <span className="shrink-0 text-xs text-muted-foreground capitalize">
                                    {organization.viewer_role ?? "member"}
                                </span>
                            </DropdownMenuItem>
                        )
                    })}
                </DropdownMenuGroup>

                <DropdownMenuSeparator />

                <DropdownMenuItem
                    onClick={() => openDialog({ kind: "create-organization" })}
                >
                    <Plus aria-hidden className="size-4" />
                    New organization
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    )
}
