"use client"

import Link from "next/link"
import { useRouter } from "next/navigation"
import { Plus } from "lucide-react"
import { useMyOrganizations } from "@/lib/queries/organizations"
import { openDialog } from "@/stores/dialog-store"
import { OrganizationForm } from "@/components/organizations/organization-form"
import { Button } from "@/components/ui/button"
import { Skeleton } from "@/components/ui/skeleton"
import { PageHeader } from "@/components/layout/page-header"
import { PageContainer } from "@/components/layout/page-container"
import { OrgMark } from "@/components/organizations/org-mark"

/**
 * Where an organization is created.
 *
 * With none yet, this is the whole page: what an organization is, why a Stryde
 * needs one, and the form. That is the first thing anybody who wants to publish
 * meets, so it explains itself rather than showing an empty list above a button.
 *
 * With one or more, the page is a directory and the creating happens in a dialog,
 * because by then the reader knows what they are doing and does not need the
 * explanation again.
 */
export function OrganizationsView() {
    const router = useRouter()
    const { data, isPending } = useMyOrganizations()

    if (isPending) {
        return (
            <PageContainer className="space-y-6 py-10">
                <Skeleton className="h-8 w-48" />
                <Skeleton className="h-40 w-full" />
            </PageContainer>
        )
    }

    const items = data ?? []

    if (items.length === 0) {
        return (
            <PageContainer width="form" className="py-12">
                <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    Getting started
                </p>

                <h1 className="mt-2 text-2xl font-semibold tracking-[-0.02em]">
                    Create your first organization
                </h1>

                <p className="mt-3 max-w-[65ch] text-sm leading-relaxed text-muted-foreground">
                    An organization is who publishes Strydes. It holds projects,
                    and every Stryde is posted against a project, which is what
                    lets work be tracked and rewards funded per team. It also
                    gets a public page where contributors can see what you are
                    building.
                </p>

                <div className="mt-8 rounded-xl border border-border p-6">
                    <OrganizationForm
                        onCreated={(organization) =>
                            router.push(`/o/${organization.slug}`)
                        }
                    />
                </div>
            </PageContainer>
        )
    }

    return (
        <PageContainer className="py-10">
            <PageHeader
                title="Organizations"
                description="Everything you publish belongs to one of these."
                actions={
                    <Button
                        onClick={() =>
                            openDialog({ kind: "create-organization" })
                        }
                    >
                        <Plus aria-hidden className="size-4" />
                        New organization
                    </Button>
                }
            />

            <ul className="mt-8 space-y-2">
                {items.map((organization) => (
                    <li key={organization.id}>
                        <Link
                            href={`/o/${organization.slug}`}
                            className="flex items-center justify-between gap-4 rounded-xl border border-border bg-card p-4 transition-colors hover:border-foreground/25 focus-visible:border-ring focus-visible:outline-none"
                        >
                            <div className="flex min-w-0 items-center gap-3">
                                <OrgMark name={organization.name} size="lg" />
                                <div className="min-w-0">
                                    <p className="text-sm font-medium">
                                        {organization.name}
                                    </p>
                                    {organization.description ? (
                                        <p className="mt-0.5 line-clamp-1 text-sm text-muted-foreground">
                                            {organization.description}
                                        </p>
                                    ) : (
                                        <p className="mt-0.5 text-sm text-muted-foreground">
                                            /{organization.slug}
                                        </p>
                                    )}
                                </div>
                            </div>

                            <span className="shrink-0 text-xs text-muted-foreground capitalize">
                                {organization.viewer_role ?? "member"}
                            </span>
                        </Link>
                    </li>
                ))}
            </ul>
        </PageContainer>
    )
}
