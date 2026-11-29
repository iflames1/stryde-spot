"use client"

import Link from "next/link"
import { ArrowRight, Check } from "lucide-react"
import { useQuery } from "@tanstack/react-query"
import { strydes } from "@/lib/api"
import { useOrganizationProjects } from "@/lib/queries/organizations"
import { openDialog } from "@/stores/dialog-store"
import { cn } from "@/lib/utils"

/**
 * The next two minutes, for a new organization.
 *
 * Shown only while the organization has no work of its own. A project alone does
 * not produce anything a contributor can see, so an organization that stops after
 * step one looks finished and is not; this names the missing step and links to it.
 *
 * The Strydes query shares the key the "Open Strydes" tab uses, so this costs no
 * request of its own and cannot report a different number than the tab.
 */
export function OrganizationSetup({
    organizationId,
    organizationSlug,
    canAdminister,
}: {
    organizationId: string
    organizationSlug: string
    canAdminister: boolean
}) {
    const projects = useOrganizationProjects(organizationId)

    const work = useQuery({
        queryKey: ["organization", organizationId, "strydes"],
        queryFn: () =>
            strydes.search({ organization_id: organizationId, limit: 30 }),
    })

    // A visitor, or an organization that has already published something, does
    // not need to be taught the next step.
    if (!canAdminister) return null
    if (projects.isPending || work.isPending) return null

    const projectCount = projects.data?.length ?? 0
    const workCount = work.data?.data.length ?? 0

    if (workCount > 0) return null

    const firstProject = projects.data?.[0]

    type Action =
        | { kind: "link"; href: string; label: string }
        | { kind: "button"; onClick: () => void; label: string }

    type SetupStep = { title: string; done: boolean; action?: Action }

    const steps: SetupStep[] = [
        { title: "Create a project", done: projectCount > 0 },
        {
            title: "Post a Stryde",
            done: false,
            action: firstProject
                ? {
                      kind: "link",
                      href: `/o/${organizationSlug}/${firstProject.slug}/new`,
                      label: "Post a Stryde",
                  }
                : {
                      kind: "button",
                      label: "Create a project first",
                      onClick: () =>
                          openDialog({
                              kind: "create-project",
                              organizationSlug,
                              organizationName: organizationSlug,
                          }),
                  },
        },
        { title: "Fund it, then assign a contributor", done: false },
    ]

    const current = steps.findIndex((step) => !step.done)

    return (
        <section className="rounded-xl border border-border bg-card p-4">
            <p className="text-sm font-medium">
                Set up your first piece of work
            </p>
            <p className="mt-1 max-w-[60ch] text-xs text-muted-foreground">
                Nothing here is visible to contributors until a Stryde is
                published, and it cannot be assigned until the reward is funded.
            </p>

            <ol className="mt-3 flex flex-wrap items-center gap-x-2 gap-y-1.5 text-sm">
                {steps.map((step, index) => (
                    <li key={step.title} className="flex items-center gap-2">
                        <span
                            className={cn(
                                "flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs",
                                step.done
                                    ? "border-tone-good/40 bg-tone-good/10 text-tone-good"
                                    : index === current
                                      ? "border-border bg-secondary font-medium text-foreground"
                                      : "border-border text-muted-foreground"
                            )}
                        >
                            {step.done ? (
                                <Check aria-hidden className="size-3" />
                            ) : (
                                <span aria-hidden data-numeric>
                                    {index + 1}
                                </span>
                            )}
                            {step.title}
                        </span>

                        {index === current && step.action ? (
                            step.action.kind === "link" ? (
                                <Link
                                    href={step.action.href}
                                    className="inline-flex items-center gap-1 text-xs font-medium text-foreground underline underline-offset-4"
                                >
                                    {step.action.label}
                                    <ArrowRight
                                        aria-hidden
                                        className="size-3"
                                    />
                                </Link>
                            ) : (
                                <button
                                    type="button"
                                    onClick={step.action.onClick}
                                    className="inline-flex items-center gap-1 text-xs font-medium text-foreground underline underline-offset-4"
                                >
                                    {step.action.label}
                                    <ArrowRight
                                        aria-hidden
                                        className="size-3"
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
