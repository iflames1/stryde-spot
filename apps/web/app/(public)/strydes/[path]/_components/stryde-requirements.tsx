"use client"

import { useQuery } from "@tanstack/react-query"
import {
    connections,
    type ConnectionProvider,
    type ConnectionView,
    type RequirementView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { EmptyState } from "@/components/states/empty"
import { cn } from "@/lib/utils"
import { ConnectAccountButton } from "@/components/connections/connect-account"
import { joinWords } from "@/lib/connections"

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
 * Signed out, it explains which account is needed without showing a connect
 * action. A visitor deciding whether the work is for them should not be sent
 * into an OAuth flow before they have an account to attach it to.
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

    const { data: connectionsData, isError: connectionsError } = useQuery({
        queryKey: ["connections"],
        queryFn: () => connections.list(token ?? ""),
        enabled: Boolean(token) && needsAccount,
    })
    const availableProviders = new Set(
        (connectionsData?.available ?? []).map((item) => item.provider)
    )
    const connectionState: "signed_out" | "checking" | "error" | "ready" =
        !token
            ? "signed_out"
            : connectionsData
              ? "ready"
              : connectionsError
                ? "error"
                : "checking"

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
                        : `All ${required.length} requirements have to be met.`}
                </p>
            </div>

            <ol className="space-y-3">
                {required.map((requirement, index) => (
                    <RequirementRow
                        key={requirement.id}
                        requirement={requirement}
                        position={index + 1}
                        connections={connectionsData?.data ?? []}
                        available={availableProviders}
                        connectionState={connectionState}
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
                                available={availableProviders}
                                connectionState={connectionState}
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
    available,
    connectionState,
    optional = false,
}: {
    requirement: RequirementView
    position: number
    connections: ConnectionView[]
    available: Set<ConnectionProvider>
    connectionState: "signed_out" | "checking" | "error" | "ready"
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
                            scopes={requirement.required_scopes}
                            signedIn={connectionState !== "signed_out"}
                            canConnect={available.has(connection)}
                            connectionState={connectionState}
                        />
                    ) : null}

                    {/* What to submit. Only shown where there is something to
                        submit; a check that reads the provider directly has no
                        evidence for the contributor to gather, and a person reads
                        the submission itself. Saying "nothing" four times would
                        be noise. */}
                    {requirement.requires_evidence ? (
                        <p className="text-xs text-muted-foreground">
                            Submit the link when you deliver. Without one the
                            check searches your recent activity.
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
    scopes,
    signedIn,
    canConnect,
    connectionState,
}: {
    provider: "github" | "x"
    existing: ConnectionView | undefined
    access: string[]
    scopes: string[]
    signedIn: boolean
    canConnect: boolean
    connectionState: "signed_out" | "checking" | "error" | "ready"
}) {
    const name = provider === "github" ? "GitHub" : "X"

    if (
        existing?.status === "active" &&
        scopes.every((scope) => existing.scopes.includes(scope))
    ) {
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

    if (existing?.status === "active") {
        return (
            <div className="flex flex-wrap items-center gap-2 text-xs">
                <span className="text-tone-warn">
                    Connected, but this check needs access to{" "}
                    {joinWords(access)}
                    {!canConnect
                        ? "; reconnecting is unavailable right now."
                        : "."}
                </span>
                {canConnect ? (
                    <ConnectAccountButton
                        provider={provider}
                        scopes={scopes}
                        label={`Update ${name} access`}
                        variant="outline"
                        size="sm"
                    />
                ) : null}
            </div>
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
                    {!canConnect
                        ? ". Reconnecting is unavailable right now."
                        : "."}
                </span>
                {canConnect ? (
                    <ConnectAccountButton
                        provider={provider}
                        scopes={scopes}
                        label={`Reconnect ${name}`}
                        variant="outline"
                        size="sm"
                    />
                ) : null}
            </div>
        )
    }

    if (!signedIn) {
        return (
            <p className="text-xs text-muted-foreground">
                Connect {name}
                {access.length > 0 ? ` to read ${joinWords(access)}` : ""}.
            </p>
        )
    }

    if (connectionState === "checking") {
        return (
            <p className="text-xs text-muted-foreground">
                Checking whether {name} can be connected…
            </p>
        )
    }

    if (connectionState === "error") {
        return (
            <p className="text-xs text-tone-warn">
                Could not check whether {name} can be connected. You can try
                again from the submission form.
            </p>
        )
    }

    if (!canConnect) {
        return (
            <p className="text-xs text-muted-foreground">
                {name} is not available on this deployment. The check will need
                to be reviewed by a person.
            </p>
        )
    }

    return (
        <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="text-muted-foreground">
                Connect {name}
                {access.length > 0 ? ` to read ${joinWords(access)}` : ""}
            </span>
            <ConnectAccountButton
                provider={provider}
                scopes={scopes}
                label={`Connect ${name}`}
                variant="outline"
                size="sm"
            />
        </div>
    )
}
