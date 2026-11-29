"use client"

import Link from "next/link"
import { Check, ArrowRight } from "lucide-react"
import { useAccountActivity, useStoredIntent } from "@/lib/onboarding"
import { useAuthUser } from "@/stores/auth-store"
import { openDialog } from "@/stores/dialog-store"
import { useMyOrganizations } from "@/lib/queries/organizations"
import { ButtonLink } from "@/components/ui/button-link"
import { cn } from "@/lib/utils"

type Step = {
    title: string
    body: string
    done: boolean
    action: { label: string; href?: string; onClick?: () => void }
}

/**
 * What to do next, for an account that has not done it yet.
 *
 * Two paths, and only one is shown: the intent chosen at `/welcome` decides which,
 * and a contributor is never told to create an organization. Each step says why
 * it exists, not just what to click, because a checklist that only lists verbs
 * teaches nothing about the product.
 *
 * Progress is read from real data — organizations, applications, held work — so a
 * step done in another tab is done here, and nothing can be marked complete that
 * is not.
 */
export function GettingStarted() {
    const user = useAuthUser()
    const activity = useAccountActivity()
    const organizations = useMyOrganizations()
    const intent = useStoredIntent()

    if (activity.isPending) return null

    // Once anything has been started, the dashboard itself is the better guide.
    if (!activity.isFresh) return null

    const firstOrganization = organizations.data?.[0]

    const publishSteps: Step[] = [
        {
            title: "Create an organization",
            body: "An organization is who publishes. It holds projects and gets its own public page.",
            done: activity.organizationCount > 0,
            action: {
                label: "Create one",
                onClick: () => openDialog({ kind: "create-organization" }),
            },
        },
        {
            title: "Open a project",
            body: "Every Stryde is posted against a project, so work stays grouped and rewards stay per team.",
            done: false,
            action: firstOrganization
                ? {
                      label: "Open a project",
                      onClick: () =>
                          openDialog({
                              kind: "create-project",
                              organizationSlug: firstOrganization.slug,
                              organizationName: firstOrganization.name,
                          }),
                  }
                : {
                      label: "Start with an organization",
                      onClick: () =>
                          openDialog({ kind: "create-organization" }),
                  },
        },
        {
            title: "Post your first Stryde",
            body: "Write the work, say what finishing looks like, and set a reward. It stays a draft until you publish.",
            done: false,
            action: { label: "How posting works", href: "/strydes/new" },
        },
    ]

    const contributorSteps: Step[] = [
        {
            title: "Browse open Strydes",
            body: "Every Stryde shows what it pays, what it requires, and who is offering it.",
            // Applying proves they browsed: leaving this open would keep
            // "Browse" as the next step for somebody who is already further on.
            done: activity.applicationCount > 0 || activity.workCount > 0,
            action: { label: "Find Strydes", href: "/strydes" },
        },
        {
            title: "Apply to one",
            body: "Some work can be taken directly; some asks for an application. Either way you can see where it stands.",
            done: activity.applicationCount > 0,
            action: { label: "Browse and apply", href: "/strydes" },
        },
        {
            title: "Deliver and get paid",
            body: "Submit the work with evidence against each requirement. Payment is released when it is approved.",
            done: activity.workCount > 0,
            action: { label: "How it works", href: "/#how-it-works" },
        },
    ]

    const steps = intent === "publish" ? publishSteps : contributorSteps
    const next = steps.find((step) => !step.done) ?? steps[steps.length - 1]

    return (
        <section className="rounded-xl border border-border bg-card p-5 sm:p-6">
            <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="max-w-[52ch] space-y-1">
                    <h2 className="text-base font-semibold tracking-[-0.01em]">
                        {user
                            ? `Welcome, ${user.display_name.split(" ")[0]}`
                            : "Welcome"}
                    </h2>
                    <p className="text-sm text-muted-foreground">
                        {intent === "publish"
                            ? "Three steps to your first paid Stryde."
                            : "Three steps from browsing to your first payment."}
                    </p>
                </div>

                <Link
                    href="/welcome"
                    className="text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
                >
                    {intent === "publish"
                        ? "I came to find work"
                        : "I came to publish"}
                </Link>
            </div>

            <ol className="mt-5 space-y-1">
                {steps.map((step, index) => (
                    <li
                        key={step.title}
                        className={cn(
                            "flex flex-wrap items-start gap-x-3 gap-y-2 rounded-lg px-2 py-3",
                            step === next && "bg-secondary/50"
                        )}
                    >
                        <span
                            aria-hidden
                            className={cn(
                                "mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full border text-[0.625rem] font-medium",
                                step.done
                                    ? "border-tone-good/40 bg-tone-good/15 text-tone-good"
                                    : "border-border text-muted-foreground"
                            )}
                        >
                            {step.done ? (
                                <Check className="size-3" />
                            ) : (
                                index + 1
                            )}
                        </span>

                        <div className="min-w-0 flex-1 space-y-0.5">
                            <p
                                className={cn(
                                    "text-sm font-medium",
                                    step.done &&
                                        "text-muted-foreground line-through decoration-border"
                                )}
                            >
                                {step.title}
                            </p>
                            <p className="text-xs text-pretty text-muted-foreground">
                                {step.body}
                            </p>
                        </div>

                        {!step.done && step === next ? (
                            step.action.href ? (
                                <ButtonLink
                                    href={step.action.href}
                                    size="sm"
                                    variant="outline"
                                >
                                    {step.action.label}
                                    <ArrowRight
                                        aria-hidden
                                        className="size-3.5"
                                    />
                                </ButtonLink>
                            ) : (
                                <button
                                    type="button"
                                    onClick={step.action.onClick}
                                    className="inline-flex h-7 items-center gap-1 rounded-md border border-border px-2.5 text-[0.8rem] font-medium transition-colors hover:bg-muted"
                                >
                                    {step.action.label}
                                    <ArrowRight
                                        aria-hidden
                                        className="size-3.5"
                                    />
                                </button>
                            )
                        ) : null}
                    </li>
                ))}
            </ol>
        </section>
    )
}
