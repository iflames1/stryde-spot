import Link from "next/link"
import type { StrydeView } from "@/lib/api"
import { StatusBadge } from "@/components/strydes/status-badge"
import { KindLabel } from "@/components/strydes/kind-label"
import { relativeTime } from "@/lib/format"

/** The title block: what this is, who is offering it, and where it stands. */
export function StrydeHeader({ stryde }: { stryde: StrydeView }) {
    return (
        <header className="space-y-3">
            <div className="flex flex-wrap items-center gap-2">
                <StatusBadge status={stryde.status} />
                <KindLabel kind={stryde.kind} />
                {stryde.visibility === "unlisted" ? (
                    <span className="text-xs text-muted-foreground">
                        Unlisted
                    </span>
                ) : null}
            </div>

            <h1 className="text-2xl font-semibold tracking-tight text-balance">
                {stryde.title}
            </h1>

            {stryde.summary ? (
                <p className="text-sm text-pretty text-muted-foreground">
                    {stryde.summary}
                </p>
            ) : null}

            <p className="text-sm text-muted-foreground">
                <Link
                    href={`/o/${stryde.organization_slug}/${stryde.project_slug}`}
                    className="text-foreground hover:underline"
                >
                    {stryde.project_name}
                </Link>{" "}
                ·{" "}
                <Link
                    href={`/o/${stryde.organization_slug}`}
                    className="hover:underline"
                >
                    {stryde.organization_name}
                </Link>{" "}
                · published{" "}
                {relativeTime(stryde.published_at ?? stryde.created_at)}
            </p>
        </header>
    )
}
