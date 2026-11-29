"use client"

import { useEffect } from "react"
import Link from "next/link"
import { useRouter } from "next/navigation"
import { useQuery } from "@tanstack/react-query"
import { ArrowUpRight } from "lucide-react"
import { applications, myWork, type ApplicationStatus } from "@/lib/api"
import { useAuthToken, useAuthUser } from "@/stores/auth-store"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Skeleton } from "@/components/ui/skeleton"
import { EmptyState } from "@/components/states/empty"
import { StatusBadge } from "@/components/strydes/status-badge"
import { ButtonLink } from "@/components/ui/button-link"
import { PageHeader } from "@/components/layout/page-header"
import { OrgMark } from "@/components/organizations/org-mark"
import { GettingStarted } from "@/components/onboarding/getting-started"
import { useAccountActivity, useWelcomeSeen } from "@/lib/onboarding"
import { relativeTime } from "@/lib/format"
import { APPLICATION_STATUSES, labelFor } from "@/lib/vocabulary"

/**
 * A contributor's home.
 *
 * Two questions, kept apart: what am I responsible for, and what am I waiting to
 * hear about. Mixing them into one list would make the first question harder to
 * answer, which is the one that matters.
 *
 * A brand-new account is sent to the welcome screen first, because two people
 * arrive here for opposite reasons and this page cannot be right for both. The
 * redirect is client-side and only runs once the session and the activity are
 * known, so it never bounces somebody who is simply reloading.
 */
export function DashboardView() {
    const user = useAuthUser()
    const token = useAuthToken()
    const router = useRouter()
    const activity = useAccountActivity()

    // `true` until the client says otherwise, so a server render never decides to
    // redirect somebody who has already answered.
    const welcomeSeen = useWelcomeSeen()

    useEffect(() => {
        if (activity.isFresh && !welcomeSeen) {
            router.replace("/welcome")
        }
    }, [activity.isFresh, welcomeSeen, router])

    return (
        <div className="mx-auto max-w-6xl space-y-8 px-4 py-10">
            <PageHeader
                title={user ? `Hello, ${user.display_name}` : "Your Strydes"}
                description="The Strydes you hold, and the applications waiting on a decision."
                actions={
                    <ButtonLink href="/strydes" variant="outline" size="sm">
                        Find Strydes
                    </ButtonLink>
                }
            />

            <GettingStarted />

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
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                {Array.from({ length: 3 }).map((_, index) => (
                    <Skeleton key={index} className="h-[8.5rem] w-full" />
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
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {items.map((item) => (
                <Link
                    key={item.stryde_id}
                    href={`/strydes/${item.path}`}
                    className="group flex flex-col gap-3 rounded-xl border border-border bg-card p-4 transition-colors hover:border-foreground/25 focus-visible:border-ring focus-visible:outline-none"
                >
                    <div className="flex items-center justify-between gap-2">
                        <StatusBadge status={item.status} />
                        <ArrowUpRight
                            aria-hidden
                            className="size-4 text-muted-foreground transition-colors group-hover:text-foreground"
                        />
                    </div>

                    <div className="space-y-1">
                        <h3 className="line-clamp-2 text-[0.9375rem] font-medium text-balance">
                            {item.title}
                        </h3>
                        <div className="flex items-center gap-1.5">
                            <OrgMark name={item.organization_name} size="sm" />
                            <p className="truncate text-xs text-muted-foreground">
                                {item.organization_name}
                            </p>
                        </div>
                    </div>

                    <div className="mt-auto flex items-center justify-between gap-2 border-t border-border/70 pt-3 text-xs text-muted-foreground">
                        <span>taken on {relativeTime(item.created_at)}</span>
                        {item.reward_display ? (
                            <span className="font-medium text-foreground tabular-nums">
                                {item.reward_display}
                            </span>
                        ) : null}
                    </div>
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
        <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border">
            {items.map((application) => (
                <li
                    key={application.id}
                    className="flex items-center justify-between gap-4 px-4 py-3"
                >
                    <div className="min-w-0 space-y-1">
                        {application.stryde_path ? (
                            <Link
                                href={`/strydes/${application.stryde_path}`}
                                className="line-clamp-1 text-sm font-medium hover:underline"
                            >
                                {application.title ?? "Stryde"}
                            </Link>
                        ) : (
                            <p className="text-sm font-medium">
                                {application.title ?? "Stryde removed"}
                            </p>
                        )}

                        <p className="truncate text-xs text-muted-foreground">
                            {application.organization_name}
                            {application.organization_name ? " · " : null}
                            applied {relativeTime(application.created_at)}
                        </p>
                    </div>

                    <div className="flex shrink-0 items-center gap-3">
                        {application.reward_display ? (
                            <span className="text-sm font-medium tabular-nums">
                                {application.reward_display}
                            </span>
                        ) : null}
                        <span className="text-xs text-muted-foreground">
                            {labelFor(
                                APPLICATION_STATUSES,
                                application.status as ApplicationStatus
                            )}
                        </span>
                    </div>
                </li>
            ))}
        </ul>
    )
}
