"use client"

import Link from "next/link"
import { useQuery } from "@tanstack/react-query"
import { dashboard, type DashboardActivity } from "@/lib/api"
import { useAuthToken, useAuthUser } from "@/stores/auth-store"
import { PageContainer } from "@/components/layout/page-container"
import { PageHeader } from "@/components/layout/page-header"
import { ButtonLink } from "@/components/ui/button-link"
import { Skeleton } from "@/components/ui/skeleton"
import { EmptyState } from "@/components/states/empty"
import { humanise, relativeTime, submissionStatusLabel } from "@/lib/format"

/**
 * The signed-in home.
 *
 * What is waiting on me, what have I delivered, what have I earned, and what is
 * happening in my organizations. Every number is derived server-side from the
 * same facts the rest of the product writes.
 */
export function DashboardOverview() {
    const user = useAuthUser()
    const token = useAuthToken()

    const { data, isPending } = useQuery({
        queryKey: ["dashboard", token],
        queryFn: () => dashboard.overview(token ?? ""),
        enabled: token !== null,
    })

    if (isPending || !data) {
        return (
            <PageContainer className="space-y-6 py-10">
                <Skeleton className="h-8 w-56" />
                <div className="grid gap-4 sm:grid-cols-3">
                    <Skeleton className="h-28" />
                    <Skeleton className="h-28" />
                    <Skeleton className="h-28" />
                </div>
                <Skeleton className="h-64" />
            </PageContainer>
        )
    }

    return (
        <PageContainer className="space-y-10 py-10">
            <PageHeader
                title={user ? `Hello, ${user.display_name}` : "Dashboard"}
                description="What is waiting on you, and what your work has earned."
                actions={
                    <>
                        <ButtonLink href="/strydes" variant="outline" size="sm">
                            Find Strydes
                        </ButtonLink>
                        <ButtonLink href="/me" variant="ghost" size="sm">
                            Your Strydes
                        </ButtonLink>
                    </>
                }
            />

            <div className="grid gap-4 sm:grid-cols-3">
                <Stat
                    label="Your submissions"
                    value={String(data.submissions.total)}
                    hint={`${data.submissions.open} waiting`}
                />
                <Stat
                    label="Waiting on your review"
                    value={String(data.reviews.pending)}
                    hint="Submissions to your organization"
                />
                <Stat
                    label="Earned"
                    value={data.earnings.paid_display}
                    hint={
                        data.earnings.pending_display !== "$0"
                            ? `${data.earnings.pending_display} on the way`
                            : "Paid to your wallet"
                    }
                />
            </div>

            <section className="space-y-3">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    Waiting on you
                </h2>

                {data.reviews.recent.length === 0 ? (
                    <EmptyState
                        title="Nothing waiting"
                        description="Submissions to your organization appear here."
                    />
                ) : (
                    <ul className="divide-y divide-border rounded-lg border border-border">
                        {data.reviews.recent.map((item) => (
                            <li key={item.submission_id}>
                                <Link
                                    href={`/strydes/${item.stryde_path}`}
                                    className="flex flex-wrap items-baseline justify-between gap-2 px-4 py-3 hover:bg-muted/40"
                                >
                                    <span className="text-sm font-medium">
                                        {item.title}
                                    </span>
                                    <span className="text-xs text-muted-foreground">
                                        {item.contributor_name} · Revision{" "}
                                        {item.revision} ·{" "}
                                        {relativeTime(item.submitted_at)}
                                    </span>
                                </Link>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="space-y-3">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    Your work
                </h2>

                {data.submissions.recent.length === 0 ? (
                    <EmptyState
                        title="Nothing delivered yet"
                        description="Find an open Stryde and submit work to get paid."
                        action={
                            <ButtonLink href="/strydes" size="sm">
                                Browse Strydes
                            </ButtonLink>
                        }
                    />
                ) : (
                    <ul className="divide-y divide-border rounded-lg border border-border">
                        {data.submissions.recent.map((item) => (
                            <li key={item.id}>
                                <Link
                                    href={`/strydes/${item.stryde_path}`}
                                    className="flex flex-wrap items-baseline justify-between gap-2 px-4 py-3 hover:bg-muted/40"
                                >
                                    <span className="text-sm font-medium">
                                        {item.title}
                                    </span>
                                    <span className="text-xs text-muted-foreground">
                                        {submissionStatusLabel(item.status)} ·{" "}
                                        {item.reward_display ?? ""}
                                    </span>
                                </Link>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="space-y-3">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    Earnings
                </h2>

                {data.earnings.recent.length === 0 ? (
                    <EmptyState
                        title="No earnings yet"
                        description="A reward appears here the moment a submission of yours is approved and paid."
                    />
                ) : (
                    <ul className="divide-y divide-border rounded-lg border border-border">
                        {data.earnings.recent.map((entry) => (
                            <li
                                key={`${entry.stryde_id}-${entry.at}`}
                                className="flex flex-wrap items-baseline justify-between gap-2 px-4 py-3"
                            >
                                <Link
                                    href={`/strydes/${entry.stryde_path}`}
                                    className="text-sm font-medium hover:underline"
                                >
                                    {entry.title}
                                </Link>
                                <span className="text-xs text-muted-foreground">
                                    {entry.amount_display} ·{" "}
                                    {earningsLabel(entry.state)} ·{" "}
                                    {relativeTime(entry.at)}
                                </span>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="space-y-3">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    Recently
                </h2>

                {data.activity.length === 0 ? (
                    <p className="text-sm text-muted-foreground">
                        Nothing has happened yet.
                    </p>
                ) : (
                    <ul className="space-y-2">
                        {data.activity.map((entry) => (
                            <ActivityRow
                                key={`${entry.stryde_id}-${entry.created_at}-${entry.summary}`}
                                entry={entry}
                            />
                        ))}
                    </ul>
                )}
            </section>
        </PageContainer>
    )
}

function Stat({
    label,
    value,
    hint,
}: {
    label: string
    value: string
    hint?: string
}) {
    return (
        <div className="rounded-lg border border-border p-4">
            <p className="text-xs text-muted-foreground">{label}</p>
            <p className="mt-1 text-2xl font-semibold tracking-[-0.02em]">
                {value}
            </p>
            {hint ? (
                <p className="mt-1 text-xs text-muted-foreground">{hint}</p>
            ) : null}
        </div>
    )
}

function ActivityRow({ entry }: { entry: DashboardActivity }) {
    return (
        <li className="flex flex-wrap items-baseline justify-between gap-2 rounded-lg border border-border px-4 py-3 text-sm">
            <span className="min-w-0">
                <span className="font-medium">{humanise(entry.kind)}</span>{" "}
                <Link
                    href={`/strydes/${entry.stryde_path}`}
                    className="hover:underline"
                >
                    {entry.title}
                </Link>
            </span>
            <span className="text-xs text-muted-foreground">
                {entry.organization_name} · {relativeTime(entry.created_at)}
            </span>
        </li>
    )
}

function earningsLabel(state: string): string {
    return state === "settled" ? "paid" : "on the way"
}
