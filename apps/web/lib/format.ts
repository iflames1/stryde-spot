/**
 * Presentation helpers.
 *
 * Amounts arrive as decimal strings and stay strings: a token amount is an
 * integer in the smallest unit, and `Number` would lose precision on a value
 * worth more than 2^53.
 */

import type {
    EvidenceKind,
    RewardView,
    ReviewDecision,
    StrydeStatus,
    SubmissionStatus,
} from "@/lib/api"

/** A reward, phrased for a person. */
export function rewardLabel(reward: RewardView): string {
    if (reward.asset === "none" || !reward.amount) return "Unpaid"
    return reward.display ?? reward.amount
}

/** Whether a reward is worth showing prominently. */
export function hasReward(reward: RewardView): boolean {
    return reward.asset !== "none" && reward.amount !== null
}

/**
 * Dollars, typed by a person, as whole minor units.
 *
 * A token amount is an integer in the smallest unit, and going through `Number`
 * would round a large value. This parses the decimal string directly. `null`
 * means the input is not an amount this product can represent, so the form can
 * refuse it instead of sending a guessed value.
 *
 * A comma is accepted only as a thousands separator in a grouping position. In
 * much of the world `500,00` means five hundred, and stripping the comma would
 * turn it into fifty thousand — a wrong price sent without complaint. Refusing
 * it costs one corrected keystroke; guessing costs money.
 */
export function dollarsToMinorUnits(
    input: string,
    decimals: number,
    maxFractionDigits = 2
): string | null {
    const raw = input.trim().replace(/^\$/, "")

    const cleaned = raw.includes(",")
        ? /^\d{1,3}(,\d{3})+(\.\d+)?$/.test(raw)
            ? raw.replace(/,/g, "")
            : null
        : raw

    if (cleaned === null || !/^\d+(\.\d+)?$/.test(cleaned)) return null

    const [whole, fraction = ""] = cleaned.split(".")

    // Trailing zeroes carry no value, so "1.500" is one dollar fifty and
    // "1.0000001" is not a price this product can charge.
    const significant = fraction.replace(/0+$/, "")
    if (significant.length > maxFractionDigits) return null
    if (significant.length > decimals) return null

    const scaled = `${whole}${significant.padEnd(decimals, "0")}`
    return scaled.replace(/^0+(?=\d)/, "")
}

/** The wording a status should carry for a contributor. */
export function statusLabel(status: StrydeStatus): string {
    switch (status) {
        case "draft":
            return "Draft"
        case "pending_funding":
            return "Awaiting funding"
        case "open":
            return "Open"
        case "paused":
            return "Paused"
        case "assigned":
            return "Assigned"
        case "in_progress":
            return "In progress"
        case "submitted":
            return "Submitted"
        case "validating":
            return "In review"
        case "changes_requested":
            return "Changes requested"
        case "approved":
            return "Approved"
        case "rejected":
            return "Not accepted"
        case "payment_pending":
            return "Payment pending"
        case "completed":
            return "Completed"
        case "cancelled":
            return "Cancelled"
        case "expired":
            return "Expired"
        case "disputed":
            return "In dispute"
    }
}

/**
 * Whether a status means a contributor is needed.
 *
 * Used to decide what a card emphasises: work that can be taken on should look
 * actionable, and work already in hand should not.
 */
export function isOpenForContributors(status: StrydeStatus): boolean {
    return status === "open"
}

/** Whether the work is finished, one way or another. */
export function isFinished(status: StrydeStatus): boolean {
    return (
        status === "completed" || status === "cancelled" || status === "expired"
    )
}

/** A relative time, coarse enough not to need a timer. */
export function relativeTime(iso: string): string {
    const then = new Date(iso).getTime()
    if (Number.isNaN(then)) return ""

    const seconds = Math.round((Date.now() - then) / 1000)
    const past = seconds >= 0
    const magnitude = Math.abs(seconds)

    const units: [number, string][] = [
        [60, "second"],
        [60, "minute"],
        [24, "hour"],
        [7, "day"],
        [4.35, "week"],
        [12, "month"],
    ]

    let value = magnitude
    let unit = "second"

    for (const [size, name] of units) {
        if (value < size) {
            unit = name
            break
        }
        value /= size
        unit = name
    }

    const rounded = Math.max(1, Math.floor(value))
    const plural = rounded === 1 ? "" : "s"
    return past
        ? `${rounded} ${unit}${plural} ago`
        : `in ${rounded} ${unit}${plural}`
}

/** An absolute date, in the reader's locale. */
export function formatDate(iso: string): string {
    const date = new Date(iso)
    if (Number.isNaN(date.getTime())) return ""

    return date.toLocaleDateString(undefined, {
        year: "numeric",
        month: "short",
        day: "numeric",
    })
}

/** How long until a deadline, or that it has passed. */
export function deadlineLabel(iso: string | null): string | null {
    if (!iso) return null

    const deadline = new Date(iso).getTime()
    if (Number.isNaN(deadline)) return null

    if (deadline < Date.now()) return "Deadline passed"
    return `Due ${relativeTime(iso).replace("in ", "in ")}`
}

/**
 * The state of one delivered revision.
 *
 * Separate from a Stryde's status because they answer different questions: a
 * Stryde is `submitted` while a particular revision is `approved`, and a
 * contributor tracking their own work cares about the revision.
 */
export function submissionStatusLabel(status: SubmissionStatus): string {
    switch (status) {
        case "submitted":
            return "Waiting on a decision"
        case "changes_requested":
            return "Changes requested"
        case "approved":
            return "Approved"
        case "rejected":
            return "Not accepted"
        case "superseded":
            return "Withdrawn"
    }
}

/** A reviewer's decision, phrased as the action taken. */
export function reviewDecisionLabel(decision: ReviewDecision): string {
    switch (decision) {
        case "approved":
            return "Approved"
        case "rejected":
            return "Rejected"
        case "changes_requested":
            return "Changes requested"
    }
}

/** What shape a piece of evidence is, phrased for a reader. */
export function evidenceKindLabel(kind: EvidenceKind): string {
    switch (kind) {
        case "text":
            return "Description"
        case "url":
            return "Link"
        case "file":
            return "File"
        case "onchain_tx":
            return "Transaction"
        case "api_response":
            return "API response"
        case "github_pr":
            return "Pull request"
    }
}

/** A Stryde or project slug, made readable without changing its identity. */
export function humanise(value: string): string {
    return value.replace(/[-_]/g, " ")
}
