"use client"

import Link from "next/link"
import { usePathname } from "next/navigation"
import { useQueryClient } from "@tanstack/react-query"
import { Building2, Check, ChevronsUpDown, Plus } from "lucide-react"
import { useMyOrganizations } from "@/lib/queries/organizations"
import { openDialog } from "@/stores/dialog-store"
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuGroup,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { OrgMark } from "@/components/organizations/org-mark"
import { cn } from "@/lib/utils"
import { organizationSegment } from "@/lib/navigation"

/**
 * Which organization you are in, and how to reach another.
 *
 * A control rather than a link, because the organization's own page is a tab
 * beside it: two ways to the same destination would be a duplicate, and the one
 * that looks like a menu should behave like one.
 *
 * Switching navigates to that organization's page rather than swapping content
 * under a shared layout, so the URL is the record of which one you are looking
 * at and the back button does what it should.
 */
export function OrganizationSwitcher({
    fallbackName,
}: {
    fallbackName: string
}) {
    const pathname = usePathname()
    const queryClient = useQueryClient()
    const { data } = useMyOrganizations()
    const organizations = data ?? []

    const activeSlug = organizationSegment(pathname)
    const active = organizations.find(
        (organization) => organization.slug === activeSlug
    )

    const label = active?.name ?? fallbackName

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                className={cn(
                    "flex min-w-0 items-center gap-1.5 rounded-md px-1.5 py-1 text-sm font-medium",
                    "text-foreground transition-colors hover:bg-secondary",
                    "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                )}
            >
                <OrgMark name={label} size="sm" />
                <span className="truncate">{label}</span>
                <ChevronsUpDown
                    aria-hidden
                    className="size-3.5 shrink-0 text-muted-foreground"
                />
            </DropdownMenuTrigger>

            <DropdownMenuContent align="start" className="w-64">
                <DropdownMenuGroup>
                    <DropdownMenuLabel className="font-normal">
                        <p className="text-xs text-muted-foreground">
                            Switch organization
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
                                    <Check aria-hidden className="size-3.5" />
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

                <DropdownMenuItem render={<Link href="/organizations" />}>
                    <Building2 aria-hidden className="size-4" />
                    All organizations
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    )
}
