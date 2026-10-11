"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { Plus } from "lucide-react"
import { organizations, strydes } from "@/lib/api"
import { useOrganizationProjects } from "@/lib/queries/organizations"
import { useAuthToken } from "@/stores/auth-store"
import { openDialog } from "@/stores/dialog-store"
import { StrydeCard } from "@/components/strydes/stryde-card"
import { Button } from "@/components/ui/button"
import { ButtonLink } from "@/components/ui/button-link"
import { Badge } from "@/components/ui/badge"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"

/**
 * An organization.
 *
 * The unit the product is organized around: it holds projects, projects hold
 * Strydes, and the projects shown here are only this organization's. That is the
 * difference between a list of everything on the platform and a workspace.
 *
 * The header is the organization's face. Somebody arriving from a Stryde wants to
 * know who is offering the work before they read the work, so the name, what the
 * organization does, and a link to its public page come first, and the projects
 * follow.
 */
export function OrganizationView({ slug }: { slug: string }) {
    const token = useAuthToken()

    const organization = useQuery({
        queryKey: ["organization", slug],
        queryFn: () => organizations.get(slug, { token }),
    })

    if (organization.isPending) {
        return (
            <div className="space-y-8">
                <Skeleton className="h-24 w-full" />
                <Skeleton className="h-40 w-full" />
            </div>
        )
    }

    if (organization.error) {
        return (
            <ErrorState
                error={organization.error}
                onRetry={() => void organization.refetch()}
            />
        )
    }

    const data = organization.data
    const canAdminister =
        data.viewer_role === "owner" || data.viewer_role === "admin"

    return (
        <div className="space-y-10">
            <header className="space-y-5 border-b border-border pb-8">
                <div className="flex flex-wrap items-start justify-between gap-4">
                    <div className="min-w-0 space-y-2">
                        <div className="flex flex-wrap items-center gap-2.5">
                            <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                                {data.name}
                            </h1>
                            {data.viewer_role ? (
                                <Badge variant="secondary" className="capitalize">
                                    {data.viewer_role}
                                </Badge>
                            ) : null}
                        </div>

                        {data.description ? (
                            <p className="max-w-[65ch] text-sm leading-relaxed text-muted-foreground">
                                {data.description}
                            </p>
                        ) : canAdminister ? (
                            <p className="max-w-[65ch] text-sm text-muted-foreground">
                                No description yet.{" "}
                                <Link
                                    href={`/o/${data.slug}/settings`}
                                    className="text-foreground underline-offset-4 hover:underline"
                                >
                                    Add one
                                </Link>{" "}
                                so contributors know what you are building.
                            </p>
                        ) : null}
                    </div>

                    <div className="flex shrink-0 items-center gap-2">
                        <ButtonLink
                            href={`/o/${data.slug}`}
                            variant="outline"
                            size="sm"
                        >
                            Public page
                        </ButtonLink>

                        {canAdminister ? (
                            <Button
                                size="sm"
                                onClick={() =>
                                    openDialog({
                                        kind: "create-project",
                                        organizationSlug: data.slug,
                                        organizationName: data.name,
                                    })
                                }
                            >
                                <Plus aria-hidden className="size-4" />
                                New project
                            </Button>
                        ) : null}
                    </div>
                </div>
            </header>

            <Tabs defaultValue="projects">
                <TabsList>
                    <TabsTrigger value="projects">Projects</TabsTrigger>
                    <TabsTrigger value="strydes">Open Strydes</TabsTrigger>
                </TabsList>

                <TabsContent value="projects" className="pt-6">
                    <Projects
                        organizationId={data.id}
                        organizationSlug={data.slug}
                        organizationName={data.name}
                        canAdminister={canAdminister}
                    />
                </TabsContent>

                <TabsContent value="strydes" className="pt-6">
                    <OpenStrydes organizationId={data.id} />
                </TabsContent>
            </Tabs>
        </div>
    )
}

/**
 * This organization's projects.
 *
 * An empty state that explains what a project is and offers the one action that
 * changes it, rather than a blank panel: an organization with no projects yet is
 * the ordinary first state, not an error.
 */
function Projects({
    organizationId,
    organizationSlug,
    organizationName,
    canAdminister,
}: {
    organizationId: string
    organizationSlug: string
    organizationName: string
    canAdminister: boolean
}) {
    const { data, isPending, error, refetch } =
        useOrganizationProjects(organizationId)

    if (isPending) {
        return (
            <div className="grid gap-4 sm:grid-cols-2">
                {Array.from({ length: 2 }).map((_, index) => (
                    <Skeleton key={index} className="h-32 w-full" />
                ))}
            </div>
        )
    }

    if (error) {
        return (
            <ErrorState error={error} onRetry={() => void refetch()} />
        )
    }

    const items = data ?? []

    if (items.length === 0) {
        return (
            <div className="mx-auto max-w-lg py-6">
                <EmptyState
                    title={
                        canAdminister
                            ? "Start with a project"
                            : "No projects yet"
                    }
                    description={
                        canAdminister
                            ? `A project groups the Strydes ${organizationName} is running. Every Stryde is published against one, so this is the first thing to make.`
                            : `${organizationName} has not published a project yet. Strydes appear here once they do.`
                    }
                    action={
                        canAdminister ? (
                            <Button
                                onClick={() =>
                                    openDialog({
                                        kind: "create-project",
                                        organizationSlug,
                                        organizationName,
                                    })
                                }
                            >
                                Create a project
                            </Button>
                        ) : undefined
                    }
                />
            </div>
        )
    }

    return (
        <div className="grid gap-4 sm:grid-cols-2">
            {items.map((project) => (
                <div
                    key={project.id}
                    className="flex flex-col gap-3 rounded-xl border border-border p-5"
                >
                    {/* The card is not one big link any more, because it holds
                        its own actions. Nesting a button inside an anchor is
                        invalid, and it also made the whole card look clickable
                        when only part of it was. */}
                    <div className="min-w-0 space-y-1.5">
                        <h3 className="text-sm font-medium">
                            <Link
                                href={`/o/${organizationSlug}/${project.slug}`}
                                className="underline-offset-4 hover:underline"
                            >
                                {project.name}
                            </Link>
                        </h3>

                        {project.summary ? (
                            <p className="line-clamp-2 text-sm leading-relaxed text-muted-foreground">
                                {project.summary}
                            </p>
                        ) : (
                            <p className="text-sm text-muted-foreground">
                                No description yet.
                            </p>
                        )}
                    </div>

                    <div className="mt-auto flex flex-wrap items-center gap-2 pt-1">
                        {canAdminister ? (
                            <ButtonLink
                                href={`/o/${organizationSlug}/${project.slug}/new`}
                                size="sm"
                                variant="outline"
                            >
                                <Plus aria-hidden className="size-4" />
                                New Stryde
                            </ButtonLink>
                        ) : null}

                        <ButtonLink
                            href={`/o/${organizationSlug}/${project.slug}`}
                            size="sm"
                            variant="ghost"
                        >
                            View
                        </ButtonLink>
                    </div>
                </div>
            ))}
        </div>
    )
}

/** Everything this organization currently has open, across its projects. */
function OpenStrydes({ organizationId }: { organizationId: string }) {
    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["organization", organizationId, "strydes"],
        queryFn: () =>
            strydes.search({ organization_id: organizationId, limit: 30 }),
    })

    if (isPending) {
        return (
            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                {Array.from({ length: 3 }).map((_, index) => (
                    <Skeleton key={index} className="h-40 w-full" />
                ))}
            </div>
        )
    }

    if (error) {
        return <ErrorState error={error} onRetry={() => void refetch()} />
    }

    const open = data?.data ?? []

    if (open.length === 0) {
        return (
            <EmptyState
                title="Nothing open right now"
                description="Strydes accepting contributors will appear here."
            />
        )
    }

    return (
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
            {open.map((stryde) => (
                <StrydeCard key={stryde.id} stryde={stryde} />
            ))}
        </div>
    )
}
