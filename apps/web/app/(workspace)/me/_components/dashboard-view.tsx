"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { applications, myWork } from "@/lib/api"
import { useAuthToken, useAuthUser } from "@/stores/auth-store"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Skeleton } from "@/components/ui/skeleton"
import { EmptyState } from "@/components/states/empty"
import { StatusBadge } from "@/components/strydes/status-badge"
import { relativeTime } from "@/lib/format"
import { labelFor, APPLICATION_STATUSES } from "@/lib/vocabulary"
import type { ApplicationStatus } from "@/lib/api"
import { ButtonLink } from "@/components/ui/button-link"

/**
 * A contributor's home.
 *
 * Two questions, kept apart: what am I responsible for, and what am I waiting to
 * hear about. Mixing them into one list would make the first question harder to
 * answer, which is the one that matters.
 */
export function DashboardView() {
    const user = useAuthUser()
    const token = useAuthToken()

    return (
        <div className="mx-auto max-w-6xl px-4 py-10">
            <header className="mb-8 space-y-1.5">
                <h1 className="text-2xl font-semibold tracking-tight">
                    {user ? `Hello, ${user.display_name}` : "Your Strydes"}
                </h1>
                <p className="text-sm text-muted-foreground">
                    The Strydes you hold, and the applications you are waiting on.
                </p>
            </header>

            <Tabs defaultValue="work">
                <TabsList>
                    <TabsTrigger value="work">Your Strydes</TabsTrigger>
                    <TabsTrigger value="applications">Applications</TabsTrigger>
                </TabsList>

                <TabsContent value="work" className="pt-6">
                    <HeldWork token={token} />
                </TabsContent>

                <TabsContent value="applications" className="pt-6">
                    <YourApplications token={token} />
                </TabsContent>
            </Tabs>
        </div>
    )
}

function HeldWork({ token }: { token: string | null }) {
    const { data, isPending, error } = useQuery({
        queryKey: ["work", "mine"],
        queryFn: () => myWork(token ?? ""),
        enabled: token !== null,
    })

    if (isPending) {
        return (
            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                {Array.from({ length: 3 }).map((_, index) => (
                    <Skeleton key={index} className="h-32 w-full" />
                ))}
            </div>
        )
    }

    if (error) {
        return <EmptyState title="Could not load your Strydes" />
    }

    const items = data?.data ?? []

    if (items.length === 0) {
        return (
            <EmptyState
                title="You are not holding any Strydes"
                description="Find something to take on, and it will appear here."
                action={<ButtonLink href="/strydes">Find Strydes</ButtonLink>}
            />
        )
    }

    return (
        <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
            {items.map((item) => (
                <Link
                    key={item.stryde_id}
                    href={`/strydes/${item.stryde_id}`}
                    className="flex flex-col gap-3 rounded-lg border border-border p-4 transition-colors hover:border-foreground/25"
                >
                    <div className="flex items-center justify-between gap-2">
                        <StatusBadge status={item.status} />
                        <span className="text-xs text-muted-foreground">
                            {item.assignment_status === "active"
                                ? "Yours"
                                : item.assignment_status}
                        </span>
                    </div>

                    <div className="space-y-1">
                        <h3 className="text-sm font-medium text-balance">
                            {item.title}
                        </h3>
                        <p className="text-xs text-muted-foreground">
                            {item.organization_name}
                        </p>
                    </div>

                    <p className="mt-auto text-xs text-muted-foreground">
                        taken on {relativeTime(item.created_at)}
                    </p>
                </Link>
            ))}
        </div>
    )
}

function YourApplications({ token }: { token: string | null }) {
    const { data, isPending, error } = useQuery({
        queryKey: ["applications", "mine"],
        queryFn: () => applications.mine(token ?? ""),
        enabled: token !== null,
    })

    if (isPending) {
        return (
            <div className="space-y-3">
                {Array.from({ length: 3 }).map((_, index) => (
                    <Skeleton key={index} className="h-16 w-full" />
                ))}
            </div>
        )
    }

    if (error) return <EmptyState title="Could not load your applications" />

    const items = data?.data ?? []

    if (items.length === 0) {
        return (
            <EmptyState
                title="No applications"
                description="When you apply for work that needs a decision, it will be tracked here."
            />
        )
    }

    return (
        <ul className="divide-y divide-border rounded-lg border border-border">
            {items.map((application) => (
                <li
                    key={application.id}
                    className="flex items-center justify-between gap-4 px-4 py-3"
                >
                    <div className="min-w-0">
                        <Link
                            href={`/strydes/${application.stryde_id}`}
                            className="text-sm font-medium hover:underline"
                        >
                            {labelFor(
                                APPLICATION_STATUSES,
                                application.status as ApplicationStatus
                            )}
                        </Link>
                        <p className="text-xs text-muted-foreground">
                            applied {relativeTime(application.created_at)}
                        </p>
                    </div>

                    <span className="shrink-0 text-xs text-muted-foreground">
                        {application.status}
                    </span>
                </li>
            ))}
        </ul>
    )
}
