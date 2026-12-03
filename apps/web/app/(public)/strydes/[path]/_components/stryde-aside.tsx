import Link from "next/link"
import type { StrydeView } from "@/lib/api"
import { Reward } from "@/components/strydes/reward"
import { cn } from "@/lib/utils"
import { formatDate, hasReward } from "@/lib/format"
import { Separator } from "@/components/ui/separator"
import { REVIEW_MODES, labelFor } from "@/lib/vocabulary"

/**
 * The facts column.
 *
 * Everything somebody decides on, without having to read the description: what
 * it pays, where, by when, how many places, and how to join.
 */
export function StrydeAside({
    stryde,
    className,
}: {
    stryde: StrydeView
    className?: string
}) {
    return (
        <aside className={cn("space-y-4", className)}>
            <div className="space-y-4 rounded-lg border border-border p-4">
                {hasReward(stryde.reward) ? (
                    <>
                        <div className="space-y-1">
                            <p className="text-xs text-muted-foreground">
                                Reward
                            </p>
                            <Reward reward={stryde.reward} emphasis />
                            <p className="text-xs text-muted-foreground">
                                Released when the work is approved
                            </p>
                        </div>

                        <Separator />
                    </>
                ) : null}

                <dl className="space-y-3 text-sm">
                    {!hasReward(stryde.reward) ? (
                        <Fact label="Reward">None</Fact>
                    ) : null}

                    <Fact label="Deadline">
                        {stryde.deadline_at
                            ? formatDate(stryde.deadline_at)
                            : "Not set"}
                    </Fact>

                    <Fact label="Places">
                        {stryde.slots_remaining > 0
                            ? `${stryde.slots_remaining} of ${stryde.capacity} left`
                            : "All taken"}
                    </Fact>

                    <Fact label="Decision">
                        {labelFor(REVIEW_MODES, stryde.review_mode)}
                    </Fact>

                    <Fact label="Participation">
                        {stryde.application_mode === "open"
                            ? "Open"
                            : stryde.application_mode === "invited"
                              ? "Invite only · Coming soon"
                              : "Approval required"}
                    </Fact>

                    <Fact label="Project">
                        <Link
                            href={`/o/${stryde.organization_slug}/${stryde.project_slug}`}
                            className="text-foreground hover:underline"
                        >
                            {stryde.project_name}
                        </Link>
                    </Fact>

                    <Fact label="Offered by">
                        <Link
                            href={`/o/${stryde.organization_slug}`}
                            className="text-foreground hover:underline"
                        >
                            {stryde.organization_name}
                        </Link>
                    </Fact>
                </dl>
            </div>
        </aside>
    )
}

function Fact({
    label,
    children,
}: {
    label: string
    children: React.ReactNode
}) {
    return (
        <div className="flex items-baseline justify-between gap-3">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="text-right text-foreground">{children}</dd>
        </div>
    )
}
