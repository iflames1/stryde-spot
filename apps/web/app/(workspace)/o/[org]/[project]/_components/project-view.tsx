"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { Building2, Plus, Settings } from "lucide-react"
import { organizations, projects } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { StrydeCard } from "@/components/strydes/stryde-card"
import { ButtonLink } from "@/components/ui/button-link"
import { Badge } from "@/components/ui/badge"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"

/**
 * A project.
 *
 * What it is, who runs it, and what is open, in that order: somebody arriving
 * from a shared link is deciding whether the project is worth their time before
 * they read any single Stryde.
 *
 * A member gets the controls they are entitled to on the same page, decided by
 * the role the API reports rather than by a second URL. That is the fix for the
 * create action having been unreachable: the page describing the project is also
 * the page you act on it from.
 */
export function ProjectView({
    organizationSlug,
    projectSlug,
}: {
    organizationSlug: string
    projectSlug: string
}) {
    const token = useAuthToken()

    const organization = useQuery({
        queryKey: ["organization", organizationSlug],
        queryFn: () => organizations.get(organizationSlug, { token }),
    })

    const project = useQuery({
        queryKey: ["project", organizationSlug, projectSlug],
        queryFn: () =>
            projects.get({
                organization: organizationSlug,
                project: projectSlug,
            }),
    })

    const strydes = useQuery({
        queryKey: ["project", organizationSlug, projectSlug, "strydes"],
        queryFn: () =>
            projects.strydes({
                organization: organizationSlug,
                project: projectSlug,
            }),
        enabled: project.isSuccess,
    })

    if (project.isPending) {
        return (
            <div className="space-y-6">
                <Skeleton className="h-8 w-64" />
                <Skeleton className="h-20 w-full" />
                <Skeleton className="h-40 w-full" />
            </div>
        )
    }

    if (project.error) {
        return (
            <ErrorState
                error={project.error}
                onRetry={() => void project.refetch()}
            />
        )
    }

    const data = project.data
    const canAdminister =
        organization.data?.viewer_role === "owner" ||
        organization.data?.viewer_role === "admin"

    const open = strydes.data?.data ?? []

    return (
        <div className="space-y-10">
            <header className="space-y-5 border-b border-border pb-8">
                <div className="flex flex-wrap items-start justify-between gap-4">
                    <div className="min-w-0 space-y-3">
                        <p className="flex items-center gap-1.5 text-sm text-muted-foreground">
                            <Building2 aria-hidden className="size-3.5" />
                            <Link
                                href={`/o/${data.organization_slug}`}
                                className="text-foreground underline-offset-4 hover:underline"
                            >
                                {data.organization_name}
                            </Link>
                        </p>

                        <div className="flex flex-wrap items-center gap-2.5">
                            <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                                {data.name}
                            </h1>
                            {data.status === "archived" ? (
                                <Badge variant="secondary">Archived</Badge>
                            ) : null}
                        </div>

                        {data.summary ? (
                            <p className="max-w-[65ch] text-sm leading-relaxed text-muted-foreground">
                                {data.summary}
                            </p>
                        ) : null}
                    </div>

                    {canAdminister ? (
                        <div className="flex shrink-0 items-center gap-2">
                            <ButtonLink
                                href={`/o/${data.organization_slug}/${data.slug}/settings`}
                                variant="outline"
                                size="sm"
                            >
                                <Settings aria-hidden className="size-4" />
                                Settings
                            </ButtonLink>

                            <ButtonLink
                                href={`/o/${data.organization_slug}/${data.slug}/new`}
                                size="sm"
                            >
                                <Plus aria-hidden className="size-4" />
                                New Stryde
                            </ButtonLink>
                        </div>
                    ) : null}
                </div>
            </header>

            {data.description ? (
                <section className="max-w-[65ch] space-y-2">
                    <h2 className="text-base font-semibold tracking-[-0.01em]">
                        About
                    </h2>
                    <div className="text-sm leading-relaxed whitespace-pre-wrap text-muted-foreground">
                        {data.description}
                    </div>
                </section>
            ) : null}

            <section className="space-y-4">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    Open Strydes
                    {open.length > 0 ? (
                        <span className="ml-2 font-normal text-muted-foreground">
                            {open.length}
                        </span>
                    ) : null}
                </h2>

                {strydes.isPending ? (
                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        {Array.from({ length: 3 }).map((_, index) => (
                            <Skeleton key={index} className="h-40 w-full" />
                        ))}
                    </div>
                ) : open.length === 0 ? (
                    <EmptyState
                        title="Nothing open right now"
                        description={
                            canAdminister
                                ? "Publish a Stryde and it will appear here for contributors to find."
                                : "This project has no Strydes accepting contributors at the moment."
                        }
                        action={
                            canAdminister ? (
                                <ButtonLink
                                    href={`/o/${data.organization_slug}/${data.slug}/new`}
                                >
                                    Post a Stryde
                                </ButtonLink>
                            ) : undefined
                        }
                    />
                ) : (
                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        {open.map((stryde) => (
                            <StrydeCard key={stryde.id} stryde={stryde} />
                        ))}
                    </div>
                )}
            </section>
        </div>
    )
}
