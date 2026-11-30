"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { dashboard } from "@/lib/api"
import { useAuthToken, useAuthUser } from "@/stores/auth-store"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Skeleton } from "@/components/ui/skeleton"
import { EmptyState } from "@/components/states/empty"
import { submissionStatusLabel, relativeTime } from "@/lib/format"
import { ButtonLink } from "@/components/ui/button-link"
import { PageHeader } from "@/components/layout/page-header"
import { PageContainer } from "@/components/layout/page-container"
import { GettingStarted } from "@/components/onboarding/getting-started"

/**
 * Everything you have delivered, and everything waiting on your decision.
 *
 * Delivery is the only unit now: a Stryde can be submitted to by several people,
 * and what a contributor tracks is their own submission, not a claim on a job.
 */
export function DashboardView() {
    const user = useAuthUser()
    const token = useAuthToken()

    const { data, isPending } = useQuery({
        queryKey: ["dashboard", token],
        queryFn: () => dashboard.overview(token ?? ""),
        enabled: token !== null,
    })

    return (
        <PageContainer className="space-y-8 py-10">
            <PageHeader
                title={user ? `Hello, ${user.display_name}` : "Your Strydes"}
                description="What you have delivered, and what is waiting on you."
                actions={
                    <>
                        <ButtonLink href="/dashboard" variant="ghost" size="sm">
                            Dashboard
                        </ButtonLink>
                        <ButtonLink href="/strydes" variant="outline" size="sm">
                            Find Strydes
                        </ButtonLink>
                    </>
                }
            />

            <GettingStarted />

            <Tabs defaultValue="mine">
                <TabsList>
                    <TabsTrigger value="mine">Your submissions</TabsTrigger>
                    <TabsTrigger value="review">Waiting on you</TabsTrigger>
                </TabsList>

                <TabsContent value="mine" className="space-y-3 pt-6">
                    {isPending ? <Skeleton className="h-24 w-full" /> : null}

                    {!isPending &&
                    (data?.submissions.recent.length ?? 0) === 0 ? (
                        <EmptyState
                            title="Nothing delivered yet"
                            description="Find an open Stryde and submit work. Your reward is paid to your linked wallet."
                            action={
                                <ButtonLink href="/strydes" size="sm">
                                    Browse Strydes
                                </ButtonLink>
                            }
                        />
                    ) : null}

                    {data?.submissions.recent.map((item) => (
                        <Link
                            key={item.id}
                            href={`/strydes/${item.stryde_path}`}
                            className="block rounded-lg border border-border p-4 transition-colors hover:border-foreground/25"
                        >
                            <div className="flex flex-wrap items-baseline justify-between gap-2">
                                <p className="text-sm font-medium">
                                    {item.title}
                                </p>
                                <span className="text-xs text-muted-foreground">
                                    {item.reward_display ?? ""}
                                </span>
                            </div>
                            <p className="mt-1 text-xs text-muted-foreground">
                                {item.organization_name} · Revision{" "}
                                {item.revision} ·{" "}
                                {submissionStatusLabel(item.status)} ·{" "}
                                {relativeTime(item.created_at)}
                            </p>
                        </Link>
                    ))}
                </TabsContent>

                <TabsContent value="review" className="space-y-3 pt-6">
                    {isPending ? <Skeleton className="h-24 w-full" /> : null}

                    {!isPending && (data?.reviews.recent.length ?? 0) === 0 ? (
                        <EmptyState
                            title="Nothing waiting"
                            description="Submissions to your organization appear here."
                        />
                    ) : null}

                    {data?.reviews.recent.map((item) => (
                        <Link
                            key={item.submission_id}
                            href={`/strydes/${item.stryde_path}`}
                            className="block rounded-lg border border-border p-4 transition-colors hover:border-foreground/25"
                        >
                            <div className="flex flex-wrap items-baseline justify-between gap-2">
                                <p className="text-sm font-medium">
                                    {item.title}
                                </p>
                                <span className="text-xs text-muted-foreground">
                                    Revision {item.revision}
                                </span>
                            </div>
                            <p className="mt-1 text-xs text-muted-foreground">
                                {item.contributor_name} ·{" "}
                                {item.organization_name} ·{" "}
                                {relativeTime(item.submitted_at)}
                            </p>
                        </Link>
                    ))}
                </TabsContent>
            </Tabs>
        </PageContainer>
    )
}
