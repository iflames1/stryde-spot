/**
 * One place where a state becomes a tone.
 *
 * Twenty-odd states across three vocabularies is too many colours to be
 * meaningful, so they resolve to six tones that answer the only question a reader
 * actually has: is this done, is it waiting on me, is it waiting on somebody
 * else, or is it over. A state with its own colour would be a state nobody can
 * read at a glance.
 *
 * The tone names are CSS custom properties (`--tone-*`), so light and dark each
 * pick their own value and the mapping stays one table.
 */

import type {
    ApplicationStatus,
    ConnectionStatus,
    ReviewDecision,
    StrydeStatus,
    SubmissionStatus,
    VerificationStatus,
} from "@/lib/api"

export type Tone = "live" | "attention" | "good" | "warn" | "bad" | "neutral"

/** The class string for a tone: a tinted surface, a readable foreground, a border. */
export function toneClasses(tone: Tone): string {
    switch (tone) {
        case "live":
            return "border-transparent bg-tone-live/12 text-tone-live"
        case "attention":
            return "border-transparent bg-tone-attention/12 text-tone-attention"
        case "good":
            return "border-transparent bg-tone-good/12 text-tone-good"
        case "warn":
            return "border-transparent bg-tone-warn/15 text-tone-warn"
        case "bad":
            return "border-transparent bg-tone-bad/12 text-tone-bad"
        case "neutral":
            return "border-border bg-transparent text-muted-foreground"
    }
}

/** The dot that sits inside a badge. Same hue, full strength. */
export function toneDot(tone: Tone): string {
    switch (tone) {
        case "live":
            return "bg-tone-live"
        case "attention":
            return "bg-tone-attention"
        case "good":
            return "bg-tone-good"
        case "warn":
            return "bg-tone-warn"
        case "bad":
            return "bg-tone-bad"
        case "neutral":
            return "bg-muted-foreground/60"
    }
}

/**
 * What a Stryde's status means to a reader.
 *
 * `live` means it is open and somebody could take it on. `attention` means it is
 * in flight and waiting on a person. `warn` means it needs somebody to act.
 * `good` means it worked out. `neutral` means it is over, one way or another.
 */
export function strydeTone(status: StrydeStatus): Tone {
    switch (status) {
        case "open":
            return "live"
        case "assigned":
        case "in_progress":
            return "attention"
        case "submitted":
        case "validating":
            return "attention"
        case "changes_requested":
        case "pending_funding":
            return "warn"
        case "approved":
        case "payment_pending":
        case "completed":
            return "good"
        case "rejected":
        case "disputed":
            return "bad"
        case "paused":
        case "draft":
        case "cancelled":
        case "expired":
            return "neutral"
    }
}

/** Whether a status is one where a contributor is actively needed. */
export function strydeIsLive(status: StrydeStatus): boolean {
    return status === "open"
}

export function submissionTone(status: SubmissionStatus): Tone {
    switch (status) {
        case "submitted":
            return "attention"
        case "changes_requested":
            return "warn"
        case "approved":
            return "good"
        case "rejected":
            return "bad"
        case "superseded":
            return "neutral"
    }
}

/**
 * A verification result.
 *
 * `inconclusive` is `warn` rather than `bad` on purpose: it is the one state that
 * is not a judgement on the work, and colouring it like a failure would say the
 * opposite of what it means.
 */
export function verificationTone(status: VerificationStatus): Tone {
    switch (status) {
        case "passed":
            return "good"
        case "failed":
            return "bad"
        case "inconclusive":
            return "warn"
        case "pending":
            return "attention"
    }
}

export function applicationTone(status: ApplicationStatus): Tone {
    switch (status) {
        case "pending":
            return "attention"
        case "accepted":
            return "good"
        case "rejected":
            return "bad"
        case "withdrawn":
            return "neutral"
    }
}

export function connectionTone(status: ConnectionStatus): Tone {
    switch (status) {
        case "active":
            return "good"
        case "expired":
            return "warn"
        case "revoked":
            return "bad"
    }
}

export function decisionTone(decision: ReviewDecision): Tone {
    switch (decision) {
        case "approved":
            return "good"
        case "rejected":
            return "bad"
        case "changes_requested":
            return "warn"
    }
}
