"use client"

import { useQuery } from "@tanstack/react-query"
import { useOrganization } from "@/lib/queries/organizations"
import { useAuthToken } from "@/stores/auth-store"
import { Plus } from "lucide-react"
import { projects } from "@/lib/api"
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
    const organization = useOrganization(organizationSlug)
    const token = useAuthToken()

    const project = useQuery({
        queryKey: ["project", organizationSlug, projectSlug],
        queryFn: () =>
            projects.get({
                organization: organizationSlug,
                project: projectSlug,
            }),
    })

    const strydes = useQuery({
        queryKey: [
            "project",
            organizationSlug,
            projectSlug,
            "strydes",
            token ? "member" : "visitor",
        ],
        queryFn: () =>
            projects.strydes(
                {
                    organization: organizationSlug,
                    project: projectSlug,
                },
                { token }
            ),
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

    // A member sees the drafts and the Strydes waiting to be funded too, so the
    // heading promises what the list actually holds.
    const heading = canAdminister ? "Strydes" : "Open Strydes"

    return (
        <div className="space-y-10">
            <header className="space-y-5 border-b border-border pb-8">
                <div className="flex flex-wrap items-start justify-between gap-4">
                    <div className="min-w-0 space-y-3">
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
                        <ButtonLink
                            href={`/o/${data.organization_slug}/${data.slug}/new`}
                            size="sm"
                        >
                            <Plus aria-hidden className="size-4" />
                            New Stryde
                        </ButtonLink>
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
                <div className="flex items-baseline gap-2">
                    <h2 className="text-base font-semibold tracking-[-0.01em]">
                        {heading}
                    </h2>
                    {open.length > 0 ? (
                        <span
                            data-numeric
                            className="text-sm text-muted-foreground"
                        >
                            {open.length}
                        </span>
                    ) : null}
                </div>

                {strydes.isPending ? (
                    <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                        {Array.from({ length: 3 }).map((_, index) => (
                            <Skeleton key={index} className="h-40 w-full" />
                        ))}
                    </div>
                ) : open.length === 0 ? (
                    <EmptyState
                        title="Nothing open right now"
                        description={
                            canAdminister
                                ? "Post a Stryde and it will appear here. A rewarded one opens to contributors once its reward is funded."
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
                    <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                        {open.map((stryde) => (
                            <StrydeCard key={stryde.id} stryde={stryde} />
                        ))}
                    </div>
                )}
            </section>
        </div>
    )
}
