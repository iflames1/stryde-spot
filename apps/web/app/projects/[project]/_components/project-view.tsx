"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { projects } from "@/lib/api"
import { StrydeCard } from "@/components/strydes/stryde-card"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"

/**
 * A project.
 *
 * What it does, who is behind it, and what Strydes are open, in that order:
 * somebody arriving here is deciding whether the project is worth their time
 * before they look at any single Stryde.
 *
 * Addressed by slug rather than id, so the URL says what it points at and can be
 * read, shared and remembered.
 */
export function ProjectView({ reference }: { reference: string }) {
    const project = useQuery({
        queryKey: ["project", reference],
        queryFn: () => projects.get(reference),
    })

    const strydes = useQuery({
        queryKey: ["project", reference, "strydes"],
        queryFn: () => projects.strydes(reference),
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
    const work = strydes.data?.data ?? []

    return (
        <div className="space-y-10">
            <header className="space-y-3">
                <p className="text-sm text-muted-foreground">
                    Run by{" "}
                    <Link
                        href={`/o/${data.organization_slug}`}
                        className="text-foreground underline-offset-4 hover:underline"
                    >
                        {data.organization_name}
                    </Link>
                </p>

                <h1 className="text-2xl font-semibold tracking-tight">
                    {data.name}
                </h1>

                {data.summary ? (
                    <p className="max-w-2xl text-sm text-muted-foreground">
                        {data.summary}
                    </p>
                ) : null}
            </header>

            {data.description ? (
                <section className="max-w-2xl space-y-2">
                    <h2 className="text-base font-semibold tracking-[-0.01em]">
                        About
                    </h2>
                    <div className="text-sm whitespace-pre-wrap text-muted-foreground">
                        {data.description}
                    </div>
                </section>
            ) : null}

            <section className="space-y-4">
                <div className="flex items-end justify-between gap-4">
                    <h2 className="text-base font-semibold tracking-[-0.01em]">
                        Open Strydes
                        {work.length > 0 ? (
                            <span className="ml-2 font-normal text-muted-foreground">
                                {work.length}
                            </span>
                        ) : null}
                    </h2>
                </div>

                {strydes.isPending ? (
                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        {Array.from({ length: 3 }).map((_, index) => (
                            <Skeleton key={index} className="h-40 w-full" />
                        ))}
                    </div>
                ) : work.length === 0 ? (
                    <EmptyState
                        title="Nothing open right now"
                        description="This project has no Strydes accepting contributors at the moment."
                    />
                ) : (
                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                        {work.map((stryde) => (
                            <StrydeCard key={stryde.id} stryde={stryde} />
                        ))}
                    </div>
                )}
            </section>
        </div>
    )
}
