import type { Metadata } from "next"
import Link from "next/link"
import { SITE_DESCRIPTION, SITE_NAME } from "@/lib/seo"
import { Reveal } from "@/components/reveal"
import { ButtonLink } from "@/components/ui/button-link"
import { HeroBoard } from "./_components/hero-board"
import { RecentWork } from "./_components/recent-work"
import { VerificationPreview } from "./_components/verification-preview"

export const metadata: Metadata = {
    title: `${SITE_NAME} - where ecosystem work gets done`,
    description: SITE_DESCRIPTION,
}

/**
 * The landing page.
 *
 * Asymmetric rather than centred: the headline takes the left two thirds and the
 * live board takes the right, so the first thing a visitor reads is a claim and
 * the second thing they see is the claim being true. The board is real listings
 * from the API, which is the only kind of visual this page needs.
 */
export default function HomePage() {
    return (
        <div className="mx-auto max-w-6xl px-4">
            <section className="grid gap-12 pt-16 pb-20 lg:grid-cols-[1.15fr_1fr] lg:items-center lg:gap-16 lg:pt-20">
                <div>
                    <h1 className="text-4xl font-semibold tracking-[-0.03em] text-balance sm:text-5xl lg:text-[3.5rem] lg:leading-[1.05]">
                        Ecosystem work, from open call to paid.
                    </h1>

                    <p className="mt-6 max-w-[52ch] text-base text-pretty text-muted-foreground sm:text-lg">
                        Every piece of work on StrydeSpot is a Stryde: a reward,
                        and requirements that state exactly what finishing it
                        means.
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
                            Post work
                        </ButtonLink>
                    </div>

                    <p className="mt-5 text-sm text-muted-foreground">
                        Browsing needs no account and no wallet.
                    </p>
                </div>

                <Reveal delay={80}>
                    <HeroBoard />
                </Reveal>
            </section>

            <Lifecycle />

            <section className="border-t border-border py-16">
                <div className="mb-8 flex flex-wrap items-end justify-between gap-4">
                    <div>
                        <h2 className="text-2xl font-semibold tracking-[-0.02em]">
                            Open work
                        </h2>
                        <p className="mt-1.5 text-sm text-muted-foreground">
                            The most recent Strydes accepting contributors.
                        </p>
                    </div>

                    <ButtonLink href="/strydes" variant="ghost" size="sm">
                        See all
                    </ButtonLink>
                </div>

                <Reveal>
                    <RecentWork />
                </Reveal>
            </section>

            <VerificationPreview />
        </div>
    )
}

/**
 * The pipeline, as a sequence rather than a row of cards.
 *
 * A four-across grid of equal boxes is the layout every product reaches for and
 * it flattens a sequence into a set. This is a sequence: each step is ready only
 * after the one above it, and the connector line is the argument.
 */
const PIPELINE = [
    {
        name: "Discovered",
        body: "Work is published against a project, with a reward and requirements anybody can read before committing to it.",
    },
    {
        name: "Claimed",
        body: "A contributor takes it on directly, or applies and is chosen. Responsibility moves from the project to a person.",
    },
    {
        name: "Built",
        body: "Work is delivered with evidence attached to the requirements it is meant to satisfy, and can be revised.",
    },
    {
        name: "Verified",
        body: "Each requirement is checked: automatically where a provider can see it, by a person where one has to decide.",
    },
    {
        name: "Paid",
        body: "Approved work is settled on BOT Chain, with the whole history recorded and auditable.",
    },
]

function Lifecycle() {
    return (
        <section className="border-t border-border py-16">
            <h2 className="text-2xl font-semibold tracking-[-0.02em]">
                What happens to a Stryde
            </h2>
            <p className="mt-1.5 max-w-[60ch] text-sm text-muted-foreground">
                The state of the work is visible the whole way down, so a
                contributor always knows what is happening and what is expected
                next.
            </p>

            <ol className="mt-10 space-y-0">
                {PIPELINE.map((step, index) => (
                    <li
                        key={step.name}
                        className="relative grid gap-1 pb-8 pl-10 last:pb-0 sm:grid-cols-[10rem_1fr] sm:gap-6"
                    >
                        {/* The connector runs to the next step and stops at the
                            last one, because nothing follows it. */}
                        {index < PIPELINE.length - 1 ? (
                            <span
                                aria-hidden
                                className="absolute top-6 bottom-0 left-[0.6875rem] w-px bg-border"
                            />
                        ) : null}

                        <span
                            aria-hidden
                            data-numeric
                            className="absolute top-0 left-0 flex size-6 items-center justify-center rounded-full border border-border bg-background text-xs font-medium text-muted-foreground"
                        >
                            {index + 1}
                        </span>

                        <span className="text-sm font-medium sm:pt-0.5">
                            {step.name}
                        </span>
                        <span className="max-w-[65ch] text-sm text-muted-foreground">
                            {step.body}
                        </span>
                    </li>
                ))}
            </ol>

            <p className="mt-8 text-sm text-muted-foreground">
                Already building something on BOT Chain?{" "}
                <Link
                    href="/auth/sign-up"
                    className="font-medium text-foreground underline decoration-border underline-offset-4 transition-colors hover:decoration-foreground"
                >
                    Post work
                </Link>
                .
            </p>
        </section>
    )
}
