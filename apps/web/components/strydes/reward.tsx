import { cn } from "@/lib/utils"
import type { RewardView } from "@/lib/api"
import { hasReward, rewardLabel } from "@/lib/format"

/**
 * A Stryde's reward.
 *
 * A Stryde without one is still work: grants, community tasks and reputation
 * building are all valid, so the absence is stated plainly rather than dressed
 * up as a zero.
 */
export function Reward({
    reward,
    className,
    emphasis = false,
}: {
    reward: RewardView
    className?: string
    emphasis?: boolean
}) {
    if (!hasReward(reward)) {
        return (
            <span className={cn("text-sm text-muted-foreground", className)}>
                No reward
            </span>
        )
    }

    return (
        <span
            className={cn(
                "tabular-nums",
                emphasis
                    ? "text-base font-semibold text-foreground"
                    : "text-sm font-medium text-foreground",
                className
            )}
        >
            {rewardLabel(reward)}
        </span>
    )
}
