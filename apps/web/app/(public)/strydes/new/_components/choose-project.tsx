"use client"

import { useRouter } from "next/navigation"
import { useQueries } from "@tanstack/react-query"
import { projects } from "@/lib/api"
import { useMyOrganizations } from "@/lib/queries/organizations"
import { openDialog } from "@/stores/dialog-store"
import { Button } from "@/components/ui/button"
import { Card } from "@/components/ui/card"
import { Skeleton } from "@/components/ui/skeleton"
import { EmptyState } from "@/components/states/empty"

/**
 * Which project to publish into.
 *
 * Reached only from the global "Post a Stryde" action, when the creator did not
 * start from a project. It lists the projects they can administer, grouped by
 * organization, and forwards to that project's own form once one is chosen.
 *
 * The organization is shown on each row because that is what makes two projects
 * called "Wallet" tellable apart, and only a member's own organizations are
 * queried, so nothing here is a directory of everyone's work.
 */
export function ChooseProject() {
    const router = useRouter()
    const { data: organizations, isPending: loadingOrganizations } =
        useMyOrganizations()

    const lists = useQueries({
        queries: (organizations ?? []).map((organization) => ({
            queryKey: ["organization", organization.id, "projects"],
            queryFn: () =>
                projects.list({ organization: organization.id, limit: 50 }),
        })),
    })

    const loading =
        loadingOrganizations || lists.some((list) => list.isPending)

    if (loading) {
        return (
            <div className="space-y-4">
                <Skeleton className="h-8 w-56" />
                <Skeleton className="h-24 w-full" />
                <Skeleton className="h-24 w-full" />
            </div>
        )
    }

    const sections = (organizations ?? [])
        .map((organization, index) => ({
            organization,
            projects: lists[index]?.data?.data ?? [],
        }))
        .filter((section) => section.projects.length > 0)

    if ((organizations ?? []).length === 0) {
        return (
            <EmptyState
                title="Create an organization first"
                description="An organization holds projects, and a project holds Strydes. It takes a moment, and then there is somewhere to put your work."
                action={
                    <Button
                        onClick={() =>
                            openDialog({ kind: "create-organization" })
                        }
                    >
                        Create an organization
                    </Button>
                }
            />
        )
    }

    if (sections.length === 0) {
        return (
            <EmptyState
                title="No project yet"
                description="A Stryde is published against a project. Make one, and this page will have somewhere to put it."
                action={
                    <Button
                        onClick={() =>
                            openDialog({
                                kind: "create-project",
                                organizationSlug: organizations![0].slug,
                                organizationName: organizations![0].name,
                            })
                        }
                    >
                        Create a project
                    </Button>
                }
            />
        )
    }

    return (
        <div className="space-y-8">
            <header className="space-y-2">
                <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                    Post a Stryde
                </h1>
                <p className="max-w-[65ch] text-sm text-muted-foreground">
                    A Stryde is published against a project. Choose which one.
                </p>
            </header>

            {sections.map(({ organization, projects: items }) => (
                <section key={organization.id} className="space-y-3">
                    <h2 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                        {organization.name}
                    </h2>

                    <div className="space-y-2">
                        {items.map((project) => (
                            <Card key={project.id} className="p-0">
                                <button
                                    type="button"
                                    onClick={() =>
                                        router.push(
                                            `/o/${organization.slug}/${project.slug}/new`
                                        )
                                    }
                                    className="flex w-full items-center justify-between gap-4 rounded-xl px-4 py-3 text-left transition-colors hover:bg-secondary"
                                >
                                    <span className="min-w-0">
                                        <span className="block text-sm font-medium">
                                            {project.name}
                                        </span>
                                        {project.summary ? (
                                            <span className="mt-0.5 block truncate text-sm text-muted-foreground">
                                                {project.summary}
                                            </span>
                                        ) : null}
                                    </span>

                                    <span className="shrink-0 text-sm text-muted-foreground">
                                        Post here
                                    </span>
                                </button>
                            </Card>
                        ))}
                    </div>
                </section>
            ))}
        </div>
    )
}
