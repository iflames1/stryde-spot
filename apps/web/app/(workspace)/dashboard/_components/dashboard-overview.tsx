"use client"

/**
 * The signed-in home.
 *
 * Five questions, in the order a person asks them: what is waiting on me, what am
 * I waiting to hear about, what am I responsible for, what have I earned, and what
 * is happening where I belong. Each block names its own count, so an empty block
 * is a statement rather than a blank space.
 *
 * Nothing here is computed in the browser. The API projects these from the same
 * rows the rest of the product writes, which is what stops a badge from
 * disagreeing with the list under it.
 */

import { useEffect } from "react"
import Link from "next/link"
import { useRouter } from "next/navigation"
import { useQuery } from "@tanstack/react-query"
import { ArrowUpRight } from "lucide-react"
import { dashboard, type Dashboard, type HeldWork } from "@/lib/api"
import { useAuthToken, useAuthUser } from "@/stores/auth-store"
import { Skeleton } from "@/components/ui/skeleton"
import { EmptyState } from "@/components/states/empty"
import { ErrorState } from "@/components/states/error-state"
import { StatusBadge } from "@/components/strydes/status-badge"
import { ButtonLink } from "@/components/ui/button-link"
import { PageHeader } from "@/components/layout/page-header"
import { PageContainer } from "@/components/layout/page-container"
import { OrgMark } from "@/components/organizations/org-mark"
import { GettingStarted } from "@/components/onboarding/getting-started"
import { useAccountActivity, useWelcomeSeen } from "@/lib/onboarding"
import { relativeTime } from "@/lib/format"
import { cn } from "@/lib/utils"

export function DashboardOverview() {
    const user = useAuthUser()
    const token = useAuthToken()
    const router = useRouter()
    const activity = useAccountActivity()
    const welcomeSeen = useWelcomeSeen()

    // A brand-new account is asked what it is here for before being handed a
    // screen of empty lists. `useWelcomeSeen` is `true` on the server, so a server
    // render never makes that decision.
    useEffect(() => {
        if (activity.isFresh && !welcomeSeen) {
            router.replace("/welcome")
        }
    }, [activity.isFresh, welcomeSeen, router])

    const overview = useQuery({
        queryKey: ["dashboard"],
        queryFn: () => dashboard.get(token ?? ""),
        enabled: token !== null,
    })

    if (overview.isPending) {
        return (
            <PageContainer className="space-y-8 py-10">
                <Skeleton className="h-16 w-full max-w-md" />
                <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                    {Array.from({ length: 4 }).map((_, index) => (
                        <Skeleton key={index} className="h-24 w-full" />
                    ))}
                </div>
                <Skeleton className="h-64 w-full" />
            </PageContainer>
        )
    }

    if (overview.error) {
        return (
            <PageContainer className="space-y-8 py-10">
                <PageHeader title="Dashboard" />
                <ErrorState
                    error={overview.error}
                    onRetry={() => void overview.refetch()}
                />
            </PageContainer>
        )
    }

    const data = overview.data

    return (
        <PageContainer className="space-y-10 py-10">
            <PageHeader
                title={
                    user ? `Welcome back, ${user.display_name}` : "Dashboard"
                }
                description="What needs you, what you are holding, and what has moved."
                actions={
                    <ButtonLink href="/strydes" variant="outline" size="sm">
                        Find Strydes
                    </ButtonLink>
                }
            />

            <GettingStarted />

            <Summary data={data} />

            <Reviews data={data} />

            <div className="grid gap-8 lg:grid-cols-2">
                <Assignments data={data} />
                <Applications data={data} />
            </div>

            <Earnings data={data} />

            <Activity data={data} />
        </PageContainer>
    )
}

/** The four numbers, each a link to the thing it counts. */
function Summary({ data }: { data: Dashboard }) {
    const items = [
        {
            label: "Applications",
            value: data.applications.total,
            note:
                data.applications.awaiting_decision > 0
                    ? `${data.applications.awaiting_decision} awaiting a decision`
                    : "none awaiting a decision",
            href: "/me?tab=applications",
            emphasis: data.applications.awaiting_decision > 0,
        },
        {
            label: "Assignments",
            value: data.assignments.active,
            note: "work in hand",
            href: "/me",
            emphasis: false,
        },
        {
            label: "Submissions",
            value: data.reviews.pending,
            note:
                data.reviews.pending > 0
                    ? "waiting on your review"
                    : "nothing to review",
            href: "#reviews",
            emphasis: data.reviews.pending > 0,
        },
        {
            label: "Earnings",
            value: data.earnings.paid_display,
            note:
                data.earnings.pending_display !== "$0"
                    ? `${data.earnings.pending_display} pending`
                    : "settled to your wallet",
            href: "/me/settings",
            emphasis: false,
        },
    ]

    return (
        <section
            aria-label="At a glance"
            className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4"
        >
            {items.map((item) => (
                <Link
                    key={item.label}
                    href={item.href}
                    className="group flex flex-col justify-between gap-3 rounded-xl border border-border bg-card p-4 transition-colors hover:border-foreground/25 focus-visible:border-ring focus-visible:outline-none"
                >
                    <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                            {item.label}
                        </span>
                        <ArrowUpRight
                            aria-hidden
                            className="size-3.5 text-muted-foreground/60 transition-colors group-hover:text-foreground"
                        />
                    </div>
                    <div className="space-y-1">
                        <p className="text-2xl font-semibold tracking-[-0.02em] tabular-nums">
                            {item.value}
                        </p>
                        <p
                            className={cn(
                                "text-xs",
                                item.emphasis
                                    ? "text-tone-attention"
                                    : "text-muted-foreground"
                            )}
                        >
                            {item.note}
                        </p>
                    </div>
                </Link>
            ))}
        </section>
    )
}

/** Submissions on the caller's organizations that nobody has decided yet. */
function Reviews({ data }: { data: Dashboard }) {
    return (
        <section id="reviews" className="scroll-mt-24 space-y-3">
            <SectionHeading
                title="Waiting on your review"
                count={data.reviews.pending}
                href={null}
            />

            {data.reviews.recent.length === 0 ? (
                <EmptyState
                    title="Nothing to review"
                    description="Submissions from your organizations will appear here as soon as they are delivered."
                />
            ) : (
                <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border">
                    {data.reviews.recent.map((review) => (
                        <li key={review.submission_id}>
                            <Link
                                href={`/strydes/${review.stryde_path}`}
                                className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-4 py-3 transition-colors hover:bg-muted/40 focus-visible:bg-muted/40 focus-visible:outline-none"
                            >
                                <div className="min-w-0 space-y-1">
                                    <p className="line-clamp-1 text-sm font-medium">
                                        {review.title}
                                    </p>
                                    <p className="truncate text-xs text-muted-foreground">
                                        Revision {review.revision} from{" "}
                                        {review.contributor_name} ·{" "}
                                        {review.organization_name}
                                    </p>
                                </div>
                                <span className="shrink-0 text-xs text-muted-foreground">
                                    submitted{" "}
                                    {relativeTime(review.submitted_at)}
                                </span>
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    )
}

/** Work the caller holds. */
function Assignments({ data }: { data: Dashboard }) {
    return (
        <section className="space-y-3">
            <SectionHeading
                title="Your work"
                count={data.assignments.active}
                href="/me"
                hrefLabel="All"
            />

            {data.assignments.recent.length === 0 ? (
                <p className="rounded-xl border border-dashed border-border px-4 py-8 text-center text-sm text-muted-foreground">
                    Nothing in hand. Take a Stryde on and it appears here.
                </p>
            ) : (
                <ul className="space-y-2">
                    {data.assignments.recent.map((item) => (
                        <HeldWorkRow key={item.stryde_id} item={item} />
                    ))}
                </ul>
            )}
        </section>
    )
}

function HeldWorkRow({ item }: { item: HeldWork }) {
    return (
        <li>
            <Link
                href={`/strydes/${item.path}`}
                className="group flex flex-col gap-2 rounded-xl border border-border bg-card p-4 transition-colors hover:border-foreground/25 focus-visible:border-ring focus-visible:outline-none"
            >
                <div className="flex items-start justify-between gap-3">
                    <h3 className="line-clamp-2 text-sm font-medium text-balance">
                        {item.title}
                    </h3>
                    <StatusBadge status={item.status} className="shrink-0" />
                </div>
                <div className="mt-auto flex items-center justify-between gap-2 text-xs text-muted-foreground">
                    <span className="flex min-w-0 items-center gap-1.5">
                        <OrgMark name={item.organization_name} size="sm" />
                        <span className="truncate">
                            {item.organization_name}
                        </span>
                    </span>
                    {item.reward_display ? (
                        <span className="shrink-0 font-medium text-foreground tabular-nums">
                            {item.reward_display}
                        </span>
                    ) : null}
                </div>
            </Link>
        </li>
    )
}

/** Applications the caller has made. */
function Applications({ data }: { data: Dashboard }) {
    return (
        <section className="space-y-3">
            <SectionHeading
                title="Your applications"
                count={data.applications.total}
                href="/me?tab=applications"
                hrefLabel="All"
            />

            {data.applications.recent.length === 0 ? (
                <p className="rounded-xl border border-dashed border-border px-4 py-8 text-center text-sm text-muted-foreground">
                    No applications. Work that needs a decision before you can
                    start shows up here.
                </p>
            ) : (
                <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border">
                    {data.applications.recent.map((application) => (
                        <li key={application.id}>
                            <Link
                                href={`/strydes/${application.stryde_path}`}
                                className="flex items-center justify-between gap-4 px-4 py-3 transition-colors hover:bg-muted/40 focus-visible:bg-muted/40 focus-visible:outline-none"
                            >
                                <div className="min-w-0 space-y-1">
                                    <p className="line-clamp-1 text-sm font-medium">
                                        {application.title}
                                    </p>
                                    <p className="truncate text-xs text-muted-foreground">
                                        {application.organization_name} ·
                                        applied{" "}
                                        {relativeTime(application.created_at)}
                                    </p>
                                </div>
                                <ApplicationStatusLabel
                                    status={application.status}
                                />
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    )
}

function ApplicationStatusLabel({
    status,
}: {
    status: Dashboard["applications"]["recent"][number]["status"]
}) {
    const label =
        status === "pending"
            ? "Awaiting a decision"
            : status === "accepted"
              ? "Accepted"
              : status === "rejected"
                ? "Not chosen"
                : "Withdrawn"

    return (
        <span className="shrink-0 text-xs text-muted-foreground">{label}</span>
    )
}

/** What the escrow has paid, and what it still holds. */
function Earnings({ data }: { data: Dashboard }) {
    const { paid_display, pending_display, recent } = data.earnings

    return (
        <section className="space-y-3">
            <SectionHeading title="Earnings" count={null} href={null} />

            <div className="grid gap-3 sm:grid-cols-2">
                <div className="rounded-xl border border-border bg-card p-4">
                    <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                        Paid
                    </p>
                    <p className="mt-1 text-2xl font-semibold tracking-[-0.02em] tabular-nums">
                        {paid_display}
                    </p>
                </div>
                <div className="rounded-xl border border-border bg-card p-4">
                    <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                        Held in escrow
                    </p>
                    <p className="mt-1 text-2xl font-semibold tracking-[-0.02em] tabular-nums">
                        {pending_display}
                    </p>
                </div>
            </div>

            {recent.length === 0 ? (
                <EmptyState
                    title="No earnings yet"
                    description="A funded Stryde pays out when its work is approved and the reward is released."
                />
            ) : (
                <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border">
                    {recent.map((entry) => (
                        <li key={`${entry.stryde_id}-${entry.at}`}>
                            <Link
                                href={`/strydes/${entry.stryde_path}`}
                                className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 px-4 py-3 transition-colors hover:bg-muted/40 focus-visible:bg-muted/40 focus-visible:outline-none"
                            >
                                <div className="min-w-0">
                                    <p className="line-clamp-1 text-sm font-medium">
                                        {entry.title}
                                    </p>
                                    <p className="truncate text-xs text-muted-foreground">
                                        {entry.organization_name} ·{" "}
                                        {earningsStateLabel(entry.state)} ·{" "}
                                        {relativeTime(entry.at)}
                                    </p>
                                </div>
                                <span className="shrink-0 text-sm font-medium tabular-nums">
                                    {entry.amount_display}
                                </span>
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    )
}

function earningsStateLabel(state: string): string {
    switch (state) {
        case "settled":
            return "paid"
        case "funded":
            return "funded, not started"
        case "assigned":
            return "in progress"
        case "evidence_submitted":
            return "awaiting approval"
        case "refunded":
            return "returned to the organization"
        default:
            return state.replaceAll("_", " ")
    }
}

/** What has changed across the caller's organizations. */
function Activity({ data }: { data: Dashboard }) {
    return (
        <section className="space-y-3">
            <SectionHeading
                title="Organization activity"
                count={null}
                href="/organizations"
                hrefLabel="Organizations"
            />

            {data.activity.length === 0 ? (
                <EmptyState
                    title="No activity yet"
                    description="Changes in the organizations you belong to are listed here."
                />
            ) : (
                <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border">
                    {data.activity.map((entry) => (
                        <li
                            key={`${entry.stryde_id}-${entry.created_at}-${entry.kind}`}
                            className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 px-4 py-2.5"
                        >
                            <p className="min-w-0 text-sm">
                                <span className="text-muted-foreground">
                                    {entry.organization_name}
                                </span>{" "}
                                <Link
                                    href={`/strydes/${entry.stryde_path}`}
                                    className="font-medium hover:underline"
                                >
                                    {entry.title}
                                </Link>
                            </p>
                            <span className="shrink-0 text-xs text-muted-foreground">
                                {entry.summary}
                                {entry.actor_handle
                                    ? ` · @${entry.actor_handle}`
                                    : ""}{" "}
                                · {relativeTime(entry.created_at)}
                            </span>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    )
}

function SectionHeading({
    title,
    count,
    href,
    hrefLabel,
}: {
    title: string
    count: number | null
    href: string | null
    hrefLabel?: string
}) {
    return (
        <div className="flex items-baseline justify-between gap-3">
            <div className="flex items-baseline gap-2">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    {title}
                </h2>
                {count !== null ? (
                    <span className="text-sm text-muted-foreground tabular-nums">
                        {count}
                    </span>
                ) : null}
            </div>
            {href ? (
                <Link
                    href={href}
                    className="text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
                >
                    {hrefLabel ?? "View all"}
                </Link>
            ) : null}
        </div>
    )
}
