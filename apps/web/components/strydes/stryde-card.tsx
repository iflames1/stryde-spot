import Link from "next/link"
import type { StrydeSummary } from "@/lib/api"
import { StatusBadge } from "./status-badge"
import { Reward } from "./reward"
import { OrgMark } from "@/components/organizations/org-mark"
import { deadlineLabel, humanise, relativeTime } from "@/lib/format"
import { cn } from "@/lib/utils"
import { LockKeyhole } from "lucide-react"

/**
 * A Stryde in a list.
 *
 * The shape answers the questions a person scanning has, in order: who is
 * offering it, what it is, what it pays, and whether they can take it on now.
 * The reward is the second-largest thing on the card because for most readers it
 * is the second thing they look for.
 *
 * One border, one surface, one hover. The previous version lifted the card on
 * hover and drew an accent hairline down open ones; both were decoration that
 * competed with the content.
 */
export function StrydeCard({
    stryde,
    className,
}: {
    stryde: StrydeSummary
    className?: string
}) {
    const deadline = deadlineLabel(stryde.deadline_at)
    const open = stryde.status === "open"
    const when = deadline ?? relativeTime(stryde.published_at ?? "")

    return (
        <Link
            href={`/strydes/${stryde.path}`}
            className={cn(
                "group flex flex-col gap-3 rounded-xl border border-border bg-card p-4",
                "transition-colors duration-150 outline-none",
                "hover:border-foreground/25 focus-visible:border-ring",
                className
            )}
        >
            <div className="flex items-start justify-between gap-3">
                <div className="flex min-w-0 items-center gap-2">
                    <OrgMark name={stryde.organization_name} size="sm" />
                    <span className="truncate text-xs font-medium text-muted-foreground">
                        {stryde.organization_name}
                    </span>
                </div>

                <div className="shrink-0 text-right">
                    <p className="text-[0.6875rem] leading-none text-muted-foreground">
                        {stryde.capacity > 1 ? "Per place" : "Reward"}
                    </p>
                    <Reward
                        reward={stryde.reward}
                        className="mt-1 block text-[0.9375rem] leading-tight font-semibold"
                    />
                </div>
            </div>

            <div className="space-y-1">
                <h3 className="line-clamp-2 text-[0.9375rem] leading-snug font-medium text-balance text-foreground group-hover:underline group-hover:decoration-border group-hover:underline-offset-4">
                    {stryde.title}
                </h3>
                {stryde.summary ? (
                    <p className="line-clamp-2 text-sm text-muted-foreground">
                        {stryde.summary}
                    </p>
                ) : null}
            </div>

            <div className="mt-auto flex flex-wrap items-center gap-x-2.5 gap-y-1.5 border-t border-border/70 pt-3 text-xs text-muted-foreground">
                {open ? (
                    <span className="inline-flex items-center gap-1.5 font-medium text-foreground">
                        <span
                            aria-hidden
                            data-live
                            className="size-1.5 rounded-full bg-tone-live"
                        />
                        Open
                    </span>
                ) : (
                    <StatusBadge status={stryde.status} />
                )}

                <Dot />
                <span className="truncate capitalize">
                    {humanise(stryde.kind)}
                </span>

                {stryde.application_mode !== "open" ? (
                    <>
                        <Dot />
                        <span
                            className="inline-flex items-center gap-1 truncate"
                            title={
                                stryde.application_mode === "invited"
                                    ? "Invite only"
                                    : "Approval required"
                            }
                        >
                            <LockKeyhole
                                aria-hidden="true"
                                className="size-3"
                            />
                            {stryde.application_mode === "invited"
                                ? "Invite only"
                                : "Approval required"}
                        </span>
                    </>
                ) : null}

                {stryde.capacity > 1 ? (
                    <>
                        <Dot />
                        <span className="truncate">
                            {stryde.capacity} places
                        </span>
                    </>
                ) : null}

                {when ? (
                    <>
                        <Dot />
                        <span className="truncate">{when}</span>
                    </>
                ) : null}
            </div>
        </Link>
    )
}

function Dot() {
    return (
        <span aria-hidden className="text-border">
            ·
        </span>
    )
}
