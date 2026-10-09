/**
 * The words the interface uses for the API's closed sets.
 *
 * One place, so a status is called the same thing on a card, a filter and a
 * detail page — and so a value the API adds is one entry here rather than a hunt
 * through components.
 */

import type {
    ApplicationMode,
    ApplicationStatus,
    OrgRole,
    RewardAsset,
    StrydeKind,
    StrydeStatus,
} from "@/lib/api"

export type Labelled<T extends string> = { value: T; label: string }

export const STRYDE_KINDS: Labelled<StrydeKind>[] = [
    { value: "task", label: "Task" },
    { value: "bounty", label: "Bounty" },
    { value: "grant", label: "Grant" },
    { value: "challenge", label: "Challenge" },
    { value: "milestone", label: "Milestone" },
    { value: "content", label: "Content" },
    { value: "research", label: "Research" },
    { value: "community", label: "Community" },
    { value: "other", label: "Other" },
]

/**
 * The states worth filtering by.
 *
 * A draft is left out deliberately: it is nobody's business but its author's, so
 * offering it as a filter would suggest the platform will show it.
 */
export const BROWSABLE_STATUSES: Labelled<StrydeStatus>[] = [
    { value: "open", label: "Open" },
    { value: "paused", label: "Paused" },
    { value: "assigned", label: "Assigned" },
    { value: "in_progress", label: "In progress" },
    { value: "submitted", label: "Submitted" },
    { value: "validating", label: "In review" },
    { value: "changes_requested", label: "Changes requested" },
    { value: "completed", label: "Completed" },
]

export const APPLICATION_MODES: Labelled<ApplicationMode>[] = [
    { value: "open", label: "Anyone can claim" },
    { value: "approval_required", label: "Apply to be chosen" },
    { value: "invited", label: "Invitation only" },
]

export const APPLICATION_STATUSES: Labelled<ApplicationStatus>[] = [
    { value: "pending", label: "Awaiting a decision" },
    { value: "accepted", label: "Accepted" },
    { value: "rejected", label: "Not chosen" },
    { value: "withdrawn", label: "Withdrawn" },
]

export const REWARD_ASSETS: Labelled<RewardAsset>[] = [
    { value: "none", label: "No reward" },
    { value: "native", label: "BOT" },
    { value: "erc20", label: "Token" },
    { value: "fiat", label: "Currency" },
]

export const ORG_ROLES: Labelled<OrgRole>[] = [
    { value: "owner", label: "Owner" },
    { value: "admin", label: "Admin" },
    { value: "member", label: "Member" },
]

/** The label for a value, falling back to the value itself. */
export function labelFor<T extends string>(
    options: Labelled<T>[],
    value: T
): string {
    return options.find((option) => option.value === value)?.label ?? value
}
