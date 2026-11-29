"use client"

import Link from "next/link"
import { useRouter } from "next/navigation"
import { ArrowRight, Compass, Plus } from "lucide-react"
import { writeIntent, type Intent } from "@/lib/onboarding"
import { cn } from "@/lib/utils"

/**
 * The one question worth asking a new account.
 *
 * Everything after it is shaped by the answer: a contributor is sent to the work
 * and never asked to create an organization, and an organization is sent to the
 * form that starts one. Asking here, once, removes the "why am I looking at an
 * organization form when I came to find work" moment that a shared dashboard
 * cannot avoid.
 *
 * The choice is stored because it is not derivable: until somebody acts, the data
 * cannot tell us which of the two they are.
 */
export function IntentPicker({ initial }: { initial?: Intent | null }) {
    const router = useRouter()

    function choose(intent: Intent) {
        writeIntent(intent)
        router.push(intent === "publish" ? "/organizations" : "/strydes")
    }

    return (
        <div className="space-y-3">
            <div className="grid gap-3 sm:grid-cols-2">
                <Option
                    selected={initial === "find-work"}
                    icon={<Compass aria-hidden className="size-5" />}
                    title="Find a Stryde"
                    description="Browse what organizations have published, apply for something, and get paid when it is approved."
                    detail="No organization needed."
                    onClick={() => choose("find-work")}
                />
                <Option
                    selected={initial === "publish"}
                    icon={<Plus aria-hidden className="size-5" />}
                    title="Post Strydes"
                    description="Create an organization, open a project, and post your first Stryde with a reward."
                    detail="Takes about two minutes."
                    onClick={() => choose("publish")}
                />
            </div>

            <p className="text-sm text-muted-foreground">
                You can do both —{" "}
                <Link
                    href="/strydes"
                    className="text-foreground underline underline-offset-4"
                    onClick={() => writeIntent("find-work")}
                >
                    browse what is open
                </Link>{" "}
                whenever you like, and start an organization later.
            </p>
        </div>
    )
}

function Option({
    selected,
    icon,
    title,
    description,
    detail,
    onClick,
}: {
    selected: boolean
    icon: React.ReactNode
    title: string
    description: string
    detail: string
    onClick: () => void
}) {
    return (
        <button
            type="button"
            onClick={onClick}
            className={cn(
                "group flex h-full flex-col gap-2 rounded-xl border p-5 text-left transition-colors",
                "hover:border-foreground/30 focus-visible:border-ring focus-visible:outline-none",
                selected
                    ? "border-foreground/25 bg-secondary/40"
                    : "border-border bg-card"
            )}
        >
            <span className="flex items-center justify-between">
                <span className="flex size-9 items-center justify-center rounded-lg bg-secondary text-foreground">
                    {icon}
                </span>
                <ArrowRight
                    aria-hidden
                    className="size-4 text-muted-foreground transition-transform group-hover:translate-x-0.5 group-hover:text-foreground"
                />
            </span>

            <span className="text-[0.9375rem] font-medium">{title}</span>
            <span className="text-sm text-pretty text-muted-foreground">
                {description}
            </span>
            <span className="mt-auto pt-1 text-xs text-muted-foreground">
                {detail}
            </span>
        </button>
    )
}
