"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { projects } from "@/lib/api"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"

/** The projects directory. */
export function ProjectsView() {
    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["projects", "public"],
        queryFn: () => projects.list({ limit: 50 }),
    })

    if (isPending) {
        return (
            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                {Array.from({ length: 6 }).map((_, index) => (
                    <Skeleton key={index} className="h-28 w-full" />
                ))}
            </div>
        )
    }

    if (error)
        return <ErrorState error={error} onRetry={() => void refetch()} />

    const items = data?.data ?? []

    if (items.length === 0) {
        return (
            <EmptyState
                title="No projects yet"
                description="Projects appear here when an organization publishes work."
            />
        )
    }

    return (
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
            {items.map((project) => (
                <Link
                    key={project.id}
                    href={`/o/${project.organization_slug}/${project.slug}`}
                    className="flex flex-col gap-2 rounded-lg border border-border p-4 transition-colors hover:border-foreground/25"
                >
                    <p className="text-xs text-muted-foreground">
                        {project.organization_name}
                    </p>
                    <h2 className="text-sm font-medium">{project.name}</h2>
                    {project.summary ? (
                        <p className="line-clamp-2 text-sm text-muted-foreground">
                            {project.summary}
                        </p>
                    ) : null}
                </Link>
            ))}
        </div>
    )
}
