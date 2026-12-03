"use client"

import { useEffect, useMemo, useState } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { Check, Loader2, Wallet } from "lucide-react"
import {
    ApiError,
    connections,
    submissions,
    type ConnectionProvider,
    type ConnectionView,
    type EvidenceInput,
    type RequirementView,
} from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { useWalletLink } from "@/lib/wallet/use-wallet-link"
import { joinWords, providerName } from "@/lib/connections"
import { ConnectAccountButton } from "@/components/connections/connect-account"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from "@/components/ui/dialog"
import { MarkdownEditor } from "@/components/markdown/markdown-editor"
import { cn } from "@/lib/utils"

/** Where the written part of a submission waits between visits. */
function draftKey(strydeId: string): string {
    return `stryde-submission-draft:${strydeId}`
}

function readDraft(key: string): { summary: string; content: string } | null {
    if (typeof window === "undefined") return null

    try {
        const raw = window.sessionStorage.getItem(key)
        if (!raw) return null

        const value = JSON.parse(raw) as unknown
        if (typeof value !== "object" || value === null) return null

        const { summary, content } = value as Record<string, unknown>
        if (typeof summary !== "string" || typeof content !== "string") {
            return null
        }

        return { summary, content }
    } catch {
        return null
    }
}

function writeDraft(key: string, draft: { summary: string; content: string }) {
    if (typeof window === "undefined") return

    try {
        window.sessionStorage.setItem(key, JSON.stringify(draft))
    } catch {
        // A full or disabled store is not a reason to lose the submission.
    }
}

function removeDraft(key: string) {
    if (typeof window === "undefined") return

    try {
        window.sessionStorage.removeItem(key)
    } catch {
        // The draft simply outlives this dialog.
    }
}

/**
 * Deliver work.
 *
 * Two things have to be true before the work can be handed over: the account can
 * receive the reward, and every condition checked against a link has one. Both
 * are shown at the top as prerequisites, where they can be fixed in place, rather
 * than as a banner telling somebody to leave the form and come back.
 *
 * The prerequisites list is built from data, not from layout, so a future
 * requirement that needs a connected account appears there without the form
 * growing another branch.
 */
export function SubmitWorkDialog({
    strydeId,
    requirements,
    open,
    onOpenChange,
}: {
    strydeId: string
    requirements: RequirementView[]
    open: boolean
    onOpenChange: (open: boolean) => void
}) {
    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-2xl">
                {open ? (
                    <SubmitWorkForm
                        key={strydeId}
                        strydeId={strydeId}
                        requirements={requirements}
                        onClose={() => onOpenChange(false)}
                    />
                ) : null}
            </DialogContent>
        </Dialog>
    )
}

function SubmitWorkForm({
    strydeId,
    requirements,
    onClose,
}: {
    strydeId: string
    requirements: RequirementView[]
    onClose: () => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const key = draftKey(strydeId)
    const [initial] = useState(() => readDraft(key))

    const [summary, setSummary] = useState(initial?.summary ?? "")
    const [content, setContent] = useState(initial?.content ?? "")
    const [answers, setAnswers] = useState<Record<string, string>>({})
    const [restored, setRestored] = useState(initial !== null)

    const walletLink = useWalletLink()

    useEffect(() => {
        if (summary === "" && content === "") {
            removeDraft(key)
            return
        }

        writeDraft(key, { summary, content })
    }, [key, summary, content])

    const required = requirements.filter(
        (requirement) => requirement.is_required
    )

    // A person reads the submission itself, so only checks that look up a link
    // ask for one.
    const evidenceRequirements = required.filter(
        (requirement) => requirement.requires_evidence
    )

    const missing = evidenceRequirements.filter(
        (requirement) => (answers[requirement.id] ?? "").trim() === ""
    )

    // The API refuses a submission without a payout wallet, so the form must not
    // offer one. It is `undefined` while the wallets are still loading, which is
    // why the button also waits for that query rather than treating "no data yet"
    // as "no wallet".
    const walletReady = walletLink.wallets.isPending
        ? undefined
        : walletLink.linked.length > 0

    // A GitHub check cannot pass without the account it reads, so the account is
    // a prerequisite in the same sense as the wallet. The API decides the rule;
    // this reads its answer and shows the fix in place.
    const {
        data: connectionData,
        isPending: connectionsPending,
        isError: connectionsError,
        refetch: refetchConnections,
    } = useQuery({
        queryKey: ["connections"],
        queryFn: () => connections.list(token ?? ""),
        enabled: Boolean(token),
    })

    const connectionCheckFailed = connectionsError && !connectionData
    const connectionsReady = !connectionsPending && !connectionCheckFailed
    const connectionViews = useMemo(
        () => connectionData?.data ?? [],
        [connectionData]
    )
    const availableProviders = useMemo(
        () =>
            new Set(
                (connectionData?.available ?? []).map(
                    (provider) => provider.provider
                )
            ),
        [connectionData]
    )

    const accountNeeds = accountNeedsFor(required)

    // Blocking only where the deployment can actually connect the provider. An
    // unconfigured provider is a deployment gap, not something the contributor
    // can fix; the check routes to a person instead.
    const unmetAccounts = connectionsReady
        ? accountNeeds.filter(
              (need) =>
                  accountGap(need, connectionViews, availableProviders) !== null
          )
        : []

    const mutation = useMutation({
        mutationFn: () => {
            const evidence: EvidenceInput[] = evidenceRequirements.map(
                (requirement) => ({
                    requirement_id: requirement.id,
                    kind: "url",
                    label: requirement.summary,
                    uri: answers[requirement.id]?.trim() ?? "",
                    payload: {},
                })
            )

            return submissions.submit(
                strydeId,
                {
                    summary,
                    content: content.trim() || null,
                    evidence,
                },
                token ?? ""
            )
        },
        onSuccess: async () => {
            toast.success("Work submitted.")
            toast.info(
                "Your check is running. The result will appear here without a refresh."
            )
            setSummary("")
            setContent("")
            setAnswers({})
            setRestored(false)
            removeDraft(key)
            onClose()
            await queryClient.invalidateQueries({ queryKey: ["stryde"] })
            await queryClient.invalidateQueries({ queryKey: ["strydes"] })
            await queryClient.invalidateQueries({
                queryKey: ["submissions", strydeId],
            })
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError ? error.message : "That did not send."
            ),
    })

    const incomplete =
        summary.trim().length === 0 ||
        missing.length > 0 ||
        unmetAccounts.length > 0

    const prerequisitesPending = accountNeeds.length > 0 && !connectionsReady

    return (
        <>
            <DialogHeader>
                <DialogTitle>Submit your work</DialogTitle>
                <DialogDescription>
                    Show that every requirement is met. The organization pays
                    from the reward already in escrow.
                </DialogDescription>
            </DialogHeader>

            <form
                className="space-y-5"
                onSubmit={(event) => {
                    event.preventDefault()
                    if (!incomplete && !prerequisitesPending && walletReady) {
                        mutation.mutate()
                    }
                }}
            >
                <Prerequisites
                    needs={accountNeeds}
                    connections={connectionViews}
                    available={availableProviders}
                    ready={connectionsReady}
                    checkFailed={connectionCheckFailed}
                    retryConnections={() => void refetchConnections()}
                    walletLink={walletLink}
                />

                {restored ? (
                    <div className="flex items-center gap-2 rounded-md border border-border bg-muted/40 px-3 py-2 text-xs text-muted-foreground">
                        <span className="mr-auto">
                            Your last draft was restored.
                        </span>
                        <button
                            type="button"
                            onClick={() => {
                                setSummary("")
                                setContent("")
                                setRestored(false)
                                removeDraft(key)
                            }}
                            className="font-medium text-foreground underline underline-offset-2"
                        >
                            Start over
                        </button>
                    </div>
                ) : null}

                <div className="space-y-2">
                    <Label htmlFor="summary">What you did</Label>
                    <Textarea
                        id="summary"
                        value={summary}
                        onChange={(event) => setSummary(event.target.value)}
                        placeholder="The short version a reviewer reads first"
                        rows={2}
                    />
                </div>

                <div className="space-y-2">
                    <Label htmlFor="content">
                        Details{" "}
                        <span className="font-normal text-muted-foreground">
                            (optional)
                        </span>
                    </Label>
                    <MarkdownEditor
                        id="content"
                        value={content}
                        onChange={setContent}
                        placeholder="Explain what you built, the decisions you made, and anything worth knowing before reviewing."
                    />
                </div>

                {evidenceRequirements.length > 0 ? (
                    <div className="space-y-3">
                        <div>
                            <Label>Evidence</Label>
                            <p className="text-xs text-muted-foreground">
                                Add the full link for each GitHub pull request
                                or issue. We check that it is in the named
                                repository and belongs to your connected GitHub
                                account.
                            </p>
                        </div>

                        {evidenceRequirements.map((requirement) => (
                            <div key={requirement.id} className="space-y-1.5">
                                <Label
                                    htmlFor={`evidence-${requirement.id}`}
                                    className="text-xs font-medium"
                                >
                                    {requirement.summary}
                                </Label>
                                <Input
                                    id={`evidence-${requirement.id}`}
                                    value={answers[requirement.id] ?? ""}
                                    onChange={(event) =>
                                        setAnswers((current) => ({
                                            ...current,
                                            [requirement.id]:
                                                event.target.value,
                                        }))
                                    }
                                    placeholder={placeholderFor(requirement)}
                                />
                            </div>
                        ))}

                        {missing.length > 0 ? (
                            <p className="text-xs text-muted-foreground">
                                {missing.length === 1
                                    ? "1 requirement still needs a link."
                                    : `${missing.length} requirements still need a link.`}
                            </p>
                        ) : null}
                    </div>
                ) : null}

                <DialogFooter className="gap-2 sm:justify-between">
                    <Button
                        type="button"
                        variant="ghost"
                        onClick={() => {
                            setSummary("")
                            setContent("")
                            setAnswers({})
                            setRestored(false)
                            removeDraft(key)
                        }}
                        disabled={mutation.isPending}
                    >
                        Discard draft
                    </Button>

                    <div className="flex items-center gap-2">
                        {unmetAccounts.length > 0 ? (
                            <p className="text-xs text-muted-foreground">
                                Connect{" "}
                                {joinProviderNames(
                                    unmetAccounts.map((need) => need.provider)
                                )}{" "}
                                to submit.
                            </p>
                        ) : null}
                        <Button
                            type="button"
                            variant="ghost"
                            onClick={() => onClose()}
                        >
                            Close
                        </Button>
                        <Button
                            type="submit"
                            disabled={
                                mutation.isPending ||
                                incomplete ||
                                prerequisitesPending ||
                                walletReady !== true
                            }
                        >
                            {mutation.isPending
                                ? "Sending…"
                                : "Submit for review"}
                        </Button>
                    </div>
                </DialogFooter>
            </form>
        </>
    )
}

/**
 * What has to be true before this can be sent.
 *
 * Built from the requirements rather than written out, so a condition that needs
 * a GitHub account produces a row on its own. Why a row is unmet:
 *
 * - missing: no connection at all;
 * - unusable: the provider rejected or expired the credential;
 * - scopes: connected, but without the permission this check reads.
 *
 * Each of those has a fix in place. A provider the deployment cannot connect is
 * not shown as blocking, because there is nothing a contributor could do.
 */
function Prerequisites({
    needs,
    connections: connected,
    available,
    ready,
    checkFailed,
    retryConnections,
    walletLink,
}: {
    needs: AccountNeed[]
    connections: ConnectionView[]
    available: Set<ConnectionProvider>
    ready: boolean
    checkFailed: boolean
    retryConnections: () => void
    walletLink: ReturnType<typeof useWalletLink>
}) {
    const [linking, setLinking] = useState(false)

    const walletsKnown = !walletLink.wallets.isPending
    // Any linked wallet is enough to be paid: the account proved it owns one, so
    // the reward has somewhere to go. The connected wallet only matters later,
    // when the contributor acts on-chain.
    const payout = walletLink.primaryWallet
    const hasPayout = walletLink.linked.length > 0

    async function linkWallet() {
        setLinking(true)
        try {
            await walletLink.ensureLinkedWallet()
            toast.success("Wallet linked. The reward will be paid there.")
        } catch (error) {
            toast.error(describeWalletError(error))
        } finally {
            setLinking(false)
        }
    }

    const rows = needs.filter(
        (need) =>
            connected.some((item) => item.provider === need.provider) ||
            available.has(need.provider)
    )

    return (
        <section className="space-y-3 rounded-xl border border-border bg-muted/20 p-4">
            <div className="space-y-1">
                <h3 className="text-sm font-medium">Prerequisites</h3>
                <p className="text-xs text-muted-foreground">
                    Settled before the work is sent, so nothing is refused after
                    you have written it up.
                </p>
            </div>

            {checkFailed ? (
                <div
                    role="alert"
                    className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-tone-warn/30 bg-tone-warn/5 px-3 py-2"
                >
                    <p className="text-xs text-muted-foreground">
                        Couldn’t check your connected accounts. Retry before
                        submitting.
                    </p>
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={retryConnections}
                    >
                        Retry
                    </Button>
                </div>
            ) : null}

            <ul className="space-y-2">
                <PrerequisiteRow
                    icon={<Wallet aria-hidden className="size-4" />}
                    title="Payout wallet"
                    detail={
                        !walletsKnown
                            ? "Checking your wallets…"
                            : payout
                              ? `${payout.short_address} · the reward is paid here`
                              : "Where the reward is sent. Required."
                    }
                    done={walletsKnown ? hasPayout : null}
                    action={
                        walletsKnown && !hasPayout ? (
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                onClick={() => void linkWallet()}
                                disabled={linking}
                            >
                                {linking ? "Linking…" : "Link wallet"}
                            </Button>
                        ) : null
                    }
                />

                {rows.map((need) => {
                    const existing = connected.find(
                        (item) => item.provider === need.provider
                    )
                    const gap = accountGap(need, connected, available)
                    const name = providerName(need.provider)

                    return (
                        <PrerequisiteRow
                            key={need.provider}
                            title={name}
                            detail={
                                !ready
                                    ? `Checking your ${name} connection…`
                                    : gap === "scopes"
                                      ? `Connected as ${existing?.handle ?? "your account"}, but it does not allow ${joinWords(need.access)} yet.`
                                      : gap === "unusable"
                                        ? `Your ${name} connection is no longer working. Reconnect to check this work.`
                                        : gap === "missing"
                                          ? `Required for ${joinChecks(need.checks)}.`
                                          : `Connected${existing?.handle ? ` as ${existing.handle}` : ""}.`
                            }
                            done={ready ? gap === null : null}
                            action={
                                !ready || existing === undefined ? (
                                    <ConnectAccountButton
                                        provider={need.provider}
                                        scopes={need.scopes}
                                        label={`Connect ${name}`}
                                        variant="outline"
                                        size="sm"
                                    />
                                ) : gap !== null ? (
                                    <ConnectAccountButton
                                        provider={need.provider}
                                        scopes={need.scopes}
                                        label={`Reconnect ${name}`}
                                        variant="outline"
                                        size="sm"
                                    />
                                ) : null
                            }
                        />
                    )
                })}
            </ul>
        </section>
    )
}

function PrerequisiteRow({
    icon,
    title,
    detail,
    done,
    action,
}: {
    icon?: React.ReactNode
    title: string
    detail: string
    /** `null` while it is still being established. */
    done: boolean | null
    action?: React.ReactNode
}) {
    return (
        <li className="flex flex-wrap items-center gap-3 rounded-lg border border-border bg-background px-3 py-2.5">
            <span
                aria-hidden
                className={cn(
                    "flex size-6 shrink-0 items-center justify-center rounded-full",
                    done === true
                        ? "bg-tone-good/12 text-tone-good"
                        : "bg-muted text-muted-foreground"
                )}
            >
                {done === true ? (
                    <Check className="size-3.5" />
                ) : done === null ? (
                    <Loader2 className="size-3.5 animate-spin" />
                ) : (
                    (icon ?? (
                        <span className="size-1.5 rounded-full bg-current" />
                    ))
                )}
            </span>

            <div className="min-w-0 flex-1 basis-40">
                <p className="text-sm font-medium">{title}</p>
                <p className="text-xs [overflow-wrap:anywhere] break-words text-muted-foreground">
                    {detail}
                </p>
            </div>

            {action ? <div className="ml-auto shrink-0">{action}</div> : null}
        </li>
    )
}

/** One provider an account has to be connected for, and why. */
type AccountNeed = {
    provider: ConnectionProvider
    /** The identifiers the connector should request. */
    scopes: string[]
    /** The same permissions in words, for the explanation. */
    access: string[]
    checks: string[]
}

/** One need per provider, carrying every condition that depends on it. */
function accountNeedsFor(requirements: RequirementView[]): AccountNeed[] {
    const grouped = new Map<ConnectionProvider, AccountNeed>()

    for (const requirement of requirements) {
        const provider = requirement.connection_required
        if (!provider) continue

        const entry = grouped.get(provider) ?? {
            provider,
            scopes: [],
            access: [],
            checks: [],
        }

        for (const scope of requirement.required_scopes) {
            if (!entry.scopes.includes(scope)) entry.scopes.push(scope)
        }
        for (const words of requirement.required_access) {
            if (!entry.access.includes(words)) entry.access.push(words)
        }
        entry.checks.push(requirement.summary)

        grouped.set(provider, entry)
    }

    return [...grouped.values()]
}

/**
 * What is missing for this account, or `null` when nothing is.
 *
 * `null` also covers a provider this deployment cannot connect: that is a
 * deployment gap, and blocking the form would leave the contributor with no way
 * forward.
 */
function accountGap(
    need: AccountNeed,
    connections: ConnectionView[],
    available: Set<ConnectionProvider>
): "missing" | "unusable" | "scopes" | null {
    const connection = connections.find(
        (item) => item.provider === need.provider
    )

    if (!connection && !available.has(need.provider)) return null
    if (!connection) return "missing"
    if (connection.status !== "active") return "unusable"

    const missingScopes = need.scopes.some(
        (scope) => !connection.scopes.includes(scope)
    )

    return missingScopes ? "scopes" : null
}

/** "GitHub and X" — for a sentence rather than a list. */
function joinProviderNames(providers: ConnectionProvider[]): string {
    return joinWords([...new Set(providers)].map(providerName))
}

/** A placeholder that says what kind of link this check wants. */
function placeholderFor(requirement: RequirementView): string {
    switch (requirement.connection_required) {
        case "github": {
            const repository =
                typeof requirement.params.repository === "string"
                    ? requirement.params.repository
                    : "owner/repo"
            const path = requirement.method.startsWith("issue_")
                ? "issues"
                : "pull"
            return `https://github.com/${repository}/${path}/123`
        }
        case "x":
            return "https://x.com/…"
        default:
            return "https://…"
    }
}

/**
 * The checks this account is for, as a clause.
 *
 * The API writes each condition as a full sentence ending in a period; a clause
 * inside another sentence cannot keep it, or the detail reads "…and have it
 * merged.. You can still submit".
 */
function joinChecks(checks: string[]): string {
    const unique = [...new Set(checks)].map((check) =>
        check.trim().replace(/\.$/, "").toLowerCase()
    )

    if (unique.length === 1) return unique[0]
    if (unique.length === 2) return `${unique[0]} and ${unique[1]}`

    return `${unique[0]} and ${unique.length - 1} more checks`
}

/**
 * A declined wallet prompt is a decision, not a fault.
 */
function describeWalletError(error: unknown): string {
    if (error instanceof ApiError) return error.message

    if (error instanceof Error) {
        if (/user rejected|denied|rejected the request/i.test(error.message)) {
            return "The wallet request was declined. Nothing was linked."
        }

        return error.message
    }

    return String(error)
}
