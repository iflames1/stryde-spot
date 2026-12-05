import type { Metadata } from "next"
import { SITE_DESCRIPTION, SITE_NAME } from "@/lib/seo"
import { PageContainer } from "@/components/layout/page-container"
import { ButtonLink } from "@/components/ui/button-link"
import { HeroBoard } from "./_components/hero-board"
import { RecentWork } from "./_components/recent-work"
import { VerificationPreview } from "./_components/verification-preview"
//import { GuestPrompt } from "./_components/guest-prompt"

export const metadata: Metadata = {
    title: `${SITE_NAME} — where opportunities get discovered, funded and completed`,
    description: SITE_DESCRIPTION,
}

/**
 * The landing page.
 *
 * The first thing read is a claim, the second is the claim being true: the board
 * beside the headline is real listings from the API, not a picture of them.
 *
 * The page is organized around the two people who use the product. An
 * organization wants to know that publishing leads to delivered work; a
 * contributor wants to know that delivered work leads to being paid. Neither is
 * asked to understand how settlement works to follow the page.
 */
export default function HomePage() {
    return (
        <PageContainer>
            <section className="grid gap-12 pt-14 pb-16 sm:pt-16 lg:grid-cols-[1.3fr_1fr] lg:items-center lg:gap-14">
                <div data-enter>
                    <h1 className="text-[2.5rem] leading-[1.05] font-semibold text-balance sm:text-5xl lg:text-[2.75rem] xl:text-[3.25rem]">
                        Where opportunities meet execution.
                    </h1>

                    <p className="mt-5 max-w-[46ch] text-base text-pretty text-muted-foreground sm:text-lg">
                        StrydeSpot is where organizations publish paid
                        opportunities and contributors turn them into completed
                        work. Rewards are agreed upfront and released once the
                        work is approved.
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

                    {/*<GuestPrompt />*/}
                </div>

                <div
                    data-enter
                    style={{ "--enter-delay": "80ms" } as React.CSSProperties}
                >
                    <HeroBoard />
                </div>
            </section>

            <TwoSides />

            <Lifecycle />

            <section className="border-t border-border py-14">
                <div className="mb-7 flex flex-wrap items-end justify-between gap-4">
                    <div>
                        <h2 className="text-2xl font-semibold">
                            Recently published
                        </h2>
                        <p className="mt-2 max-w-[55ch] text-sm text-muted-foreground">
                            Live Strydes from organizations on StrydeSpot.
                        </p>
                    </div>

                    <ButtonLink href="/strydes" variant="ghost" size="sm">
                        See all
                    </ButtonLink>
                </div>

                <RecentWork />
            </section>

            <VerificationPreview />

            <Closing />
        </PageContainer>
    )
}

/**
 * The two audiences, side by side.
 *
 * A visitor belongs to one of them, and each column answers that person's
 * question with concrete steps rather than a promise. The same four verbs are
 * used on both sides because they describe the same work moving through the same
 * platform.
 */
const SIDES = [
    {
        audience: "For organizations",
        lead: "Describe the work, fund the reward, and choose who does it.",
        steps: [
            "Create an organization and a project.",
            "Publish a Stryde with clear requirements and a reward.",
            "Review applications and assign a contributor.",
            "Approve the delivered work and release the payment.",
        ],
        action: { href: "/organizations", label: "Start an organization" },
    },
    {
        audience: "For contributors",
        lead: "Find a Stryde you can do, apply once, and see exactly where it stands.",
        steps: [
            "Browse Strydes by project, reward and skills.",
            "Apply with the track record you already have.",
            "Deliver the work for review.",
            "Get paid when it is approved.",
        ],
        action: { href: "/strydes", label: "Browse Strydes" },
    },
]

function TwoSides() {
    return (
        <section className="border-t border-border py-14">
            <div className="grid gap-10 sm:grid-cols-2 sm:gap-14">
                {SIDES.map((side) => (
                    <div key={side.audience} className="max-w-[46ch]">
                        <h2 className="text-lg font-semibold">
                            {side.audience}
                        </h2>
                        <p className="mt-2 text-sm text-muted-foreground">
                            {side.lead}
                        </p>

                        <ol className="mt-6 space-y-3">
                            {side.steps.map((step, index) => (
                                <li key={step} className="flex gap-3 text-sm">
                                    <span
                                        aria-hidden
                                        data-numeric
                                        className="mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full border border-border text-xs text-muted-foreground"
                                    >
                                        {index + 1}
                                    </span>
                                    <span>{step}</span>
                                </li>
                            ))}
                        </ol>

                        <ButtonLink
                            href={side.action.href}
                            variant="outline"
                            size="sm"
                            className="mt-6"
                        >
                            {side.action.label}
                        </ButtonLink>
                    </div>
                ))}
            </div>
        </section>
    )
}

/**
 * The pipeline.
 *
 * A sequence, so it is drawn as one, with a connector that runs between the steps
 * and stops at the last. Four equal boxes side by side would flatten a sequence
 * into a set.
 *
 * The last step is where the product has to be believed, so it says what actually
 * happens to the money rather than naming any technology.
 */
const PIPELINE = [
    {
        name: "Published",
        body: "A Stryde is written against a project, with requirements contributors can read before applying.",
    },
    {
        name: "Funded",
        body: "The reward is committed when the Stryde is published, before anyone is asked to do the work.",
    },
    {
        name: "Delivered",
        body: "The contributor submits the work with whatever links its checks need.",
    },
    {
        name: "Reviewed",
        body: "Checks run automatically where they can; everything else is decided by the organization, with a reason recorded.",
    },
    {
        name: "Paid",
        body: "Approval releases the reward to the contributor. The payment is verified, not assumed.",
    },
]

function Lifecycle() {
    return (
        <section
            id="how-it-works"
            className="scroll-mt-28 border-t border-border py-14"
        >
            <h2 className="text-2xl font-semibold">What happens to a Stryde</h2>
            <p className="mt-2 max-w-[60ch] text-sm text-muted-foreground">
                Every step is visible to both sides, so nobody has to ask what
                happened next.
            </p>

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

/** The last call to action, stated in the terms of the two journeys. */
function Closing() {
    return (
        <section className="border-t border-border py-16">
            <div className="max-w-[52ch]">
                <h2 className="text-2xl font-semibold">
                    Start with one piece of work
                </h2>
                <p className="mt-3 text-sm text-muted-foreground">
                    Post a single Stryde, or take one on. Everything else —
                    projects, applications, submissions, payments — follows from
                    there.
                </p>

                <div className="mt-6 flex flex-wrap gap-3">
                    <ButtonLink href="/strydes" size="lg">
                        Find Strydes
                    </ButtonLink>
                    <ButtonLink
                        href="/auth/sign-up"
                        variant="outline"
                        size="lg"
                    >
                        Create an account
                    </ButtonLink>
                </div>
            </div>
        </section>
    )
}
