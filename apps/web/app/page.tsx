import type { Metadata } from "next"
import { SITE_DESCRIPTION, SITE_NAME } from "@/lib/seo"
import { RecentWork } from "./_components/recent-work"
import { ButtonLink } from "@/components/ui/button-link"

export const metadata: Metadata = {
    title: `${SITE_NAME} — where ecosystem work gets done`,
    description: SITE_DESCRIPTION,
}

/**
 * The landing page.
 *
 * Its job is to explain what this is and get somebody into the work, so the
 * real listings are on it rather than a screenshot of them. Everything below is
 * readable without an account.
 */
export default function HomePage() {
    return (
        <div className="mx-auto max-w-6xl px-4">
            <section className="border-b border-border py-16 sm:py-24">
                <div className="max-w-2xl">
                    <h1 className="text-3xl font-semibold tracking-tight text-balance sm:text-4xl">
                        Where BOT Chain ecosystem work gets done.
                    </h1>

                    <p className="mt-4 text-base text-pretty text-muted-foreground">
                        StrydeSpot is where work is discovered, funded, built,
                        verified and paid. Every piece of work — a task, a
                        grant, a challenge, a milestone — is a{" "}
                        <span className="text-foreground">Stryde</span>, with
                        explicitly stated requirements so it is clear what
                        finishing it means.
                    </p>

                    <div className="mt-8 flex flex-wrap items-center gap-3">
                        <ButtonLink href="/strydes" size="lg">
                            Find work
                        </ButtonLink>
                        <ButtonLink
                            href="/auth/sign-up"
                            variant="outline"
                            size="lg"
                        >
                            Offer work
                        </ButtonLink>
                    </div>

                    <p className="mt-4 text-sm text-muted-foreground">
                        Browsing needs no account and no wallet.
                    </p>
                </div>
            </section>

            <HowItWorks />

            <section className="border-t border-border py-14">
                <div className="mb-6 flex items-end justify-between gap-4">
                    <div>
                        <h2 className="text-lg font-semibold tracking-tight">
                            Open work
                        </h2>
                        <p className="text-sm text-muted-foreground">
                            The most recent Strydes accepting contributors.
                        </p>
                    </div>

                    <ButtonLink href="/strydes" variant="ghost" size="sm">
                        See all
                    </ButtonLink>
                </div>

                <RecentWork />
            </section>
        </div>
    )
}

const STEPS = [
    {
        title: "Discover",
        body: "Browse open work across every project on the network, and read exactly what a Stryde requires before you take it on.",
    },
    {
        title: "Take it on",
        body: "Claim work directly, or apply when a project wants to choose. Your dashboard tracks every Stryde you hold.",
    },
    {
        title: "Deliver",
        body: "Submit work with evidence attached to each requirement, and revise in place if a reviewer asks for changes.",
    },
    {
        title: "Get paid",
        body: "Approved work moves to settlement on BOT Chain, with the whole history recorded and auditable.",
    },
]

function HowItWorks() {
    return (
        <section className="border-b border-border py-14">
            <h2 className="text-lg font-semibold tracking-tight">
                How it works
            </h2>
            <p className="mt-1 text-sm text-muted-foreground">
                From discovery to payment, with the state of the work visible at
                every step.
            </p>

            <ol className="mt-8 grid gap-6 sm:grid-cols-2 lg:grid-cols-4">
                {STEPS.map((step, index) => (
                    <li key={step.title} className="space-y-2">
                        <div className="flex items-center gap-2">
                            <span className="flex size-6 items-center justify-center rounded-full border border-border text-xs text-muted-foreground tabular-nums">
                                {index + 1}
                            </span>
                            <span className="text-sm font-medium">
                                {step.title}
                            </span>
                        </div>
                        <p className="text-sm text-muted-foreground">
                            {step.body}
                        </p>
                    </li>
                ))}
            </ol>
        </section>
    )
}
