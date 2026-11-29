"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { ArrowUpRight } from "lucide-react"
import { projects } from "@/lib/api"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"
import { OrgMark } from "@/components/organizations/org-mark"

/** The projects directory. */
export function ProjectsView() {
    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["projects", "public"],
        queryFn: () => projects.list({ limit: 50 }),
    })

    if (isPending) {
        return (
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                {Array.from({ length: 6 }).map((_, index) => (
                    <Skeleton key={index} className="h-[7.5rem] w-full" />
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
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {items.map((project) => (
                <Link
                    key={project.id}
                    href={`/o/${project.organization_slug}/${project.slug}`}
                    className="group flex flex-col gap-3 rounded-xl border border-border bg-card p-4 transition-colors hover:border-foreground/25 focus-visible:border-ring focus-visible:outline-none"
                >
                    <div className="flex items-center justify-between gap-3">
                        <div className="flex min-w-0 items-center gap-2">
                            <OrgMark
                                name={project.organization_name}
                                size="sm"
                            />
                            <span className="truncate text-xs font-medium text-muted-foreground">
                                {project.organization_name}
                            </span>
                        </div>

                        <ArrowUpRight
                            aria-hidden
                            className="size-4 shrink-0 text-muted-foreground transition-colors group-hover:text-foreground"
                        />
                    </div>

                    <div className="space-y-1">
                        <h2 className="text-[0.9375rem] font-medium">
                            {project.name}
                        </h2>
                        {project.summary ? (
                            <p className="line-clamp-2 text-sm text-muted-foreground">
                                {project.summary}
                            </p>
                        ) : null}
                    </div>
                </Link>
            ))}
        </div>
    )
}
