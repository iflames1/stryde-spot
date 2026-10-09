"use client"

import { useQuery } from "@tanstack/react-query"
import {
    connections,
    type ConnectionView,
    type RequirementView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { EmptyState } from "@/components/states/empty"
import { cn } from "@/lib/utils"
import { ConnectAccountButton } from "@/components/connections/connect-account"

/**
 * What finishing this means, before anybody commits to it.
 *
 * This is the section the brief is most specific about: a contributor must know
 * what they have to do, which account they need, what evidence to submit and how
 * verification will work *before* applying, not after. Everything here is read
 * from the requirement rows the engine will actually evaluate against, and the
 * sentence describing each one is written by the same function that produces the
 * creator's preview, so the two cannot disagree.
 *
 * Signed out, it shows the requirements and no account prompts. A visitor
 * deciding whether the work is for them is served by knowing that; a connect
 * button is not actionable until there is an account to attach it to.
 */
export function StrydeRequirements({
    requirements,
}: {
    requirements: RequirementView[]
}) {
    const token = useAuthToken()

    // Only fetched when something needs an account, because a Stryde whose
    // requirements are all judged by a person has no connection to report on.
    const needsAccount = requirements.some(
        (requirement) => requirement.connection_required !== null
    )

    const { data: connectionsData } = useQuery({
        queryKey: ["connections"],
        queryFn: () => connections.list(token ?? ""),
        enabled: Boolean(token) && needsAccount,
    })

    if (requirements.length === 0) {
        return (
            <section className="space-y-3">
                <h2 className="text-lg font-semibold tracking-[-0.01em]">
                    How this is verified
                </h2>
                <EmptyState
                    title="No requirements recorded"
                    description="This Stryde has no stated requirements, so a reviewer will decide by hand."
                />
            </section>
        )
    }

    const required = requirements.filter((item) => item.is_required)
    const optional = requirements.filter((item) => !item.is_required)

    return (
        <section className="space-y-5" id="requirements">
            <div className="space-y-1.5">
                <h2 className="text-lg font-semibold tracking-[-0.01em]">
                    How this is verified
                </h2>
                <p className="max-w-[65ch] text-sm text-muted-foreground">
                    {required.length === 1
                        ? "One requirement has to be met."
                        : `All ${required.length} requirements have to be met.`}{" "}
                    Each one is checked the way its provider allows, and you are
                    told which passed and which did not.
                </p>
            </div>

            <ol className="space-y-3">
                {required.map((requirement, index) => (
                    <RequirementRow
                        key={requirement.id}
                        requirement={requirement}
                        position={index + 1}
                        connections={connectionsData?.data ?? []}
                    />
                ))}
            </ol>

            {optional.length > 0 ? (
                <div className="space-y-3">
                    <p className="text-sm font-medium">
                        Not required, but useful
                    </p>
                    <ol className="space-y-3">
                        {optional.map((requirement, index) => (
                            <RequirementRow
                                key={requirement.id}
                                requirement={requirement}
                                position={index + 1}
                                connections={connectionsData?.data ?? []}
                                optional
                            />
                        ))}
                    </ol>
                </div>
            ) : null}
        </section>
    )
}

/**
 * One requirement, told as an instruction.
 *
 * The order is deliberate and it is the order a person needs it in: what to do,
 * which account it needs and whether that account is connected, what to submit,
 * and how the check runs. Somebody reading only the bold line should still know
 * what is being asked of them.
 */
function RequirementRow({
    requirement,
    position,
    connections: connected,
    optional = false,
}: {
    requirement: RequirementView
    position: number
    connections: ConnectionView[]
    optional?: boolean
}) {
    const connection = requirement.connection_required
    const existing = connection
        ? connected.find((item) => item.provider === connection)
        : undefined

    return (
        <li className="rounded-xl border border-border bg-card p-5">
            <div className="flex items-start gap-4">
                <span
                    aria-hidden
                    data-numeric
                    className={cn(
                        "mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full text-xs font-medium",
                        requirement.automatic
                            ? "bg-primary/12 text-primary"
                            : "bg-muted text-muted-foreground"
                    )}
                >
                    {position}
                </span>

                <div className="min-w-0 flex-1 space-y-3">
                    <div className="space-y-1">
                        <p className="text-sm font-medium text-pretty">
                            {requirement.summary}
                        </p>
                        <p className="text-xs text-muted-foreground">
                            {requirement.automatic
                                ? "Checked automatically once you submit"
                                : "A person decides this one"}
                            {optional ? " / optional" : ""}
                        </p>
                    </div>

                    {connection ? (
                        <AccountLine
                            provider={connection}
                            existing={existing}
                            access={requirement.required_access}
                            signedIn={
                                Boolean(existing) || Boolean(connected.length)
                            }
                        />
                    ) : null}

                    {/* What to submit. Only shown where there is something to
                        submit; a check that reads the provider directly has no
                        evidence for the contributor to gather, and saying
                        "nothing" four times would be noise. */}
                    {requirement.automatic && requiresEvidence(requirement) ? (
                        <p className="text-xs text-muted-foreground">
                            Submit a link to it when you deliver, so the check
                            knows which one to look at. Without one it searches
                            your recent activity instead.
                        </p>
                    ) : null}
                </div>
            </div>
        </li>
    )
}

/**
 * Which account this needs, and whether it is already connected.
 *
 * The reuse promise the brief makes, made visible: a contributor who connected
 * GitHub for one Stryde is told so here rather than being asked again.
 */
function AccountLine({
    provider,
    existing,
    access,
    signedIn,
}: {
    provider: "github" | "x"
    existing: ConnectionView | undefined
    access: string[]
    signedIn: boolean
}) {
    const name = provider === "github" ? "GitHub" : "X"

    if (existing?.status === "active") {
        return (
            <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                <span
                    aria-hidden
                    className="size-1.5 rounded-full bg-tone-good"
                />
                <span>
                    Using your connected {name}
                    {existing.handle ? (
                        <>
                            {" as "}
                            <span className="font-medium text-foreground">
                                {existing.handle}
                            </span>
                        </>
                    ) : null}
                    .
                </span>
            </p>
        )
    }

    // Connected but no longer working: the honest thing is to say so and offer
    // the repair, not to hide the requirement's account line.
    if (existing) {
        return (
            <div className="flex flex-wrap items-center gap-2 text-xs">
                <span className="text-tone-warn">
                    Your {name} connection
                    {existing.status === "expired"
                        ? " has expired"
                        : " was revoked"}
                    .
                </span>
                <ConnectAccountButton
                    provider={provider}
                    scopes={scopesFor(access)}
                    label={`Reconnect ${name}`}
                    variant="outline"
                    size="sm"
                />
            </div>
        )
    }

    if (!signedIn) {
        return (
            <p className="text-xs text-muted-foreground">
                You will need to connect {name}
                {access.length > 0 ? ` to read ${joinWords(access)}` : ""}.
            </p>
        )
    }

    return (
        <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="text-muted-foreground">
                Connect {name}
                {access.length > 0 ? ` to read ${joinWords(access)}` : ""}.
            </span>
            <ConnectAccountButton
                provider={provider}
                scopes={scopesFor(access)}
                label={`Connect ${name}`}
                variant="outline"
                size="sm"
            />
        </div>
    )
}

/**
 * Turn a human phrase back into the scope it came from.
 *
 * The API sends the permissions as words because that is what a person needs to
 * read. Requesting an incremental permission needs the identifiers, and mapping
 * words back is the price of not sending both. It is a small, closed table.
 */
function scopesFor(access: string[]): string[] {
    const byWords: Record<string, string> = {
        "your GitHub profile": "read:user",
        "your public repositories": "public_repo",
        "your private repositories": "repo",
        "posts on your timeline": "tweet.read",
        "your X profile": "users.read",
        "the posts you have liked": "like.read",
        "keeping this connection alive without signing in again":
            "offline.access",
    }

    return access.map((words) => byWords[words]).filter(Boolean)
}

/** Whether this condition is checked against something the contributor links. */
function requiresEvidence(requirement: RequirementView): boolean {
    return (
        requirement.provider === "github" &&
        (requirement.method.startsWith("pr_") ||
            requirement.method.startsWith("issue_"))
    )
}

function joinWords(items: string[]): string {
    if (items.length <= 1) return items[0] ?? ""
    return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`
}
