import Link from "next/link"
import type { StrydeView } from "@/lib/api"
import { Reward } from "@/components/strydes/reward"
import { formatDate, hasReward } from "@/lib/format"
import { chainById } from "@/lib/chains"
import { Separator } from "@/components/ui/separator"
import { APPLICATION_MODES, labelFor } from "@/lib/vocabulary"

/**
 * The facts column.
 *
 * Everything somebody decides on, without having to read the description: what
 * it pays, where, by when, how many places, and how to join.
 */
export function StrydeAside({ stryde }: { stryde: StrydeView }) {
    const chain = stryde.reward.chain_id
        ? chainById(stryde.reward.chain_id)
        : undefined

    return (
        <aside className="space-y-4">
            <div className="space-y-4 rounded-lg border border-border p-4">
                <div className="space-y-1">
                    <p className="text-xs tracking-wide text-muted-foreground uppercase">
                        Reward
                    </p>
                    <Reward reward={stryde.reward} emphasis />
                    {chain ? (
                        <p className="text-xs text-muted-foreground">
                            Paid on {chain.name}
                        </p>
                    ) : null}
                </div>

                <Separator />

                <dl className="space-y-3 text-sm">
                    <Fact label="Deadline">
                        {stryde.deadline_at
                            ? formatDate(stryde.deadline_at)
                            : "None set"}
                    </Fact>

                    <Fact label="Places">
                        {stryde.slots_remaining > 0
                            ? `${stryde.slots_remaining} of ${stryde.capacity} left`
                            : "All taken"}
                    </Fact>

                    <Fact label="How to join">
                        {labelFor(APPLICATION_MODES, stryde.application_mode)}
                    </Fact>

                    <Fact label="Project">
                        <Link
                            href={`/projects/${stryde.project_id}`}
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

            {hasReward(stryde.reward) ? (
                <p className="px-1 text-xs text-muted-foreground">
                    Settlement happens after the work is verified. Nothing is
                    paid before that.
                </p>
            ) : null}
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
