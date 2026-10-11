import type { Metadata } from "next"
import { SITE_DESCRIPTION, SITE_NAME } from "@/lib/seo"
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
 * The first thing read is a claim, the second is the claim being true: the board
 * beside the headline is real listings from the API, not a picture of them. Every
 * section below states a fact or shows the product. None of them explain the
 * interface to the reader, which is what the previous pass got wrong.
 */
export default function HomePage() {
    return (
        <div className="mx-auto max-w-6xl px-4">
            <section className="grid gap-12 pt-14 pb-16 sm:pt-16 lg:grid-cols-[1.3fr_1fr] lg:items-center lg:gap-14">
                <div data-enter>
                    <h1 className="text-[2.5rem] leading-[1.05] font-semibold text-balance sm:text-5xl lg:text-[2.75rem] xl:text-[3.25rem]">
                        Ecosystem work, from open call to paid.
                    </h1>

                    <p className="mt-5 max-w-[46ch] text-base text-pretty text-muted-foreground sm:text-lg">
                        The place BOT Chain work gets posted, claimed, verified
                        and paid.
                    </p>

                    <div className="mt-8 flex flex-wrap items-center gap-3">
                        <ButtonLink href="/strydes" size="lg">
                            Find Strydes
                        </ButtonLink>
                        <ButtonLink
                            href="/strydes/new"
                            variant="outline"
                            size="lg"
                        >
                            Post a Stryde
                        </ButtonLink>
                    </div>
                </div>

                <div
                    data-enter
                    style={{ "--enter-delay": "80ms" } as React.CSSProperties}
                >
                    <HeroBoard />
                </div>
            </section>

            <Lifecycle />

            <section className="border-t border-border py-14">
                <div className="mb-7 flex flex-wrap items-end justify-between gap-4">
                    <h2 className="text-2xl font-semibold">Recent Strydes</h2>

                    <ButtonLink href="/strydes" variant="ghost" size="sm">
                        See all
                    </ButtonLink>
                </div>

                <RecentWork />
            </section>

            <VerificationPreview />
        </div>
    )
}

/**
 * The pipeline.
 *
 * A sequence, so it is drawn as one, with a connector that runs between the steps
 * and stops at the last. Four equal boxes side by side would flatten a sequence
 * into a set, which is what the previous version did.
 */
const PIPELINE = [
    {
        name: "Discovered",
        body: "Published against a project, with a reward and requirements anyone can read.",
    },
    {
        name: "Claimed",
        body: "Taken directly, or applied for and chosen by the project.",
    },
    {
        name: "Built",
        body: "Delivered with evidence against each requirement.",
    },
    {
        name: "Verified",
        body: "Checked automatically where a provider can see it, by a person where one has to decide.",
    },
    {
        name: "Paid",
        body: "Settled on BOT Chain, every step recorded.",
    },
]

function Lifecycle() {
    return (
        <section className="border-t border-border py-14">
            <h2 className="text-2xl font-semibold">What happens to a Stryde</h2>

            <ol className="mt-10 space-y-0">
                {PIPELINE.map((step, index) => (
                    <li
                        key={step.name}
                        className="relative grid gap-1 pb-9 pl-10 last:pb-0 sm:grid-cols-[9rem_1fr] sm:gap-6"
                    >
                        {index < PIPELINE.length - 1 ? (
                            <span
                                aria-hidden
                                className="absolute top-7 bottom-0 left-[0.6875rem] w-px bg-border"
                            />
                        ) : null}

                        <span
                            aria-hidden
                            data-numeric
                            className="absolute top-0 left-0 flex size-6 items-center justify-center rounded-full border border-border bg-background text-xs font-medium text-muted-foreground"
                        >
                            {index + 1}
                        </span>

                        <span className="font-medium sm:pt-0.5">
                            {step.name}
                        </span>
                        <span className="max-w-[62ch] text-sm text-muted-foreground">
                            {step.body}
                        </span>
                    </li>
                ))}
            </ol>
        </section>
    )
}
