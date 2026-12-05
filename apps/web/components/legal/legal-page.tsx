import Link from "next/link"
import { cn } from "@/lib/utils"

/**
 * One heading in a legal document's table of contents and in the page.
 */
export interface LegalSection {
    /** Anchor id, also used as the `href` target. */
    id: string
    /** Heading text shown in the table of contents and above the section. */
    title: string
    /** Optional short summary shown under the title. */
    lede?: string
}

/**
 * The frame for a legal page (Privacy Policy, Terms of Service).
 *
 * A narrow prose column with a sticky table of contents on wide screens and a
 * plain list on mobile, matching the product's typography tokens rather than
 * pulling in a document-styling dependency. The table of contents links by
 * anchor id, so heading text is never duplicated between the two places.
 */
export function LegalPage({
    title,
    updatedLabel,
    sections,
    children,
}: {
    title: string
    /** The last-updated line shown under the title. */
    updatedLabel: string
    sections: LegalSection[]
    children: React.ReactNode
}) {
    return (
        <div className="mx-auto w-full max-w-6xl px-4 py-10 sm:py-14">
            <header className="max-w-3xl">
                <h1 className="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-balance sm:text-3xl">
                    {title}
                </h1>
                <p className="mt-2 text-sm text-muted-foreground">
                    {updatedLabel}
                </p>
            </header>

            <div className="mt-8 grid gap-10 lg:grid-cols-[minmax(0,14rem)_minmax(0,1fr)] lg:gap-16">
                {/* Table of contents: a plain list on mobile, sticky rail on
                    desktop. Anchors are one level deep, so a flat list is the
                    whole document rather than an outline of it. */}
                <nav
                    aria-label={`${title} contents`}
                    className="lg:sticky lg:top-24 lg:max-h-[calc(100svh-7rem)] lg:self-start lg:overflow-y-auto"
                >
                    <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                        On this page
                    </p>
                    <ul className="mt-3 space-y-1 border-l border-border pl-4 text-sm">
                        {sections.map((section, index) => (
                            <li key={section.id}>
                                <Link
                                    href={`#${section.id}`}
                                    className="text-muted-foreground transition-colors hover:text-foreground"
                                >
                                    <span className="mr-2 text-xs text-muted-foreground/60 tabular-nums">
                                        {index + 1}.
                                    </span>
                                    {section.title}
                                </Link>
                            </li>
                        ))}
                    </ul>
                </nav>

                {/* The document itself. A comfortable measure for prose; the
                    sections are rendered by the page so headings can carry
                    anchor ids without a rehype plugin. */}
                <div className="max-w-3xl min-w-0">{children}</div>
            </div>
        </div>
    )
}

/**
 * A single section of a legal document.
 *
 * Renders the heading with the anchor id the table of contents links to, and
 * keeps the prose measure consistent across sections.
 */
export function LegalSection({
    section,
    children,
}: {
    section: LegalSection
    children: React.ReactNode
}) {
    return (
        <section aria-labelledby={section.id} className="scroll-mt-24">
            <h2
                id={section.id}
                className={cn(
                    "text-lg leading-snug font-semibold tracking-[-0.01em]",
                    "border-b border-border pb-2"
                )}
            >
                {section.title}
            </h2>
            {section.lede ? (
                <p className="mt-2 text-sm text-pretty text-muted-foreground">
                    {section.lede}
                </p>
            ) : null}
            <div className="mt-4 space-y-4 text-[0.9375rem] leading-relaxed text-foreground/90">
                {children}
            </div>
        </section>
    )
}
