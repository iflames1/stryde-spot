import type { ActivityEntry } from "@/lib/api"
import { relativeTime } from "@/lib/format"

/**
 * What has happened so far.
 *
 * The API filters this to what the viewer may see, so the private half of a
 * Stryde's life — who applied, who was declined — never reaches a stranger's
 * browser at all.
 */
export function StrydeTimeline({ entries }: { entries: ActivityEntry[] }) {
    if (entries.length === 0) {
        return null
    }

    return (
        <section className="space-y-3">
            <h2 className="text-base font-semibold tracking-[-0.01em]">
                History
            </h2>

            <ol className="space-y-3">
                {entries.map((entry) => (
                    <li key={entry.id} className="flex gap-3">
                        <span
                            aria-hidden
                            className="mt-1.5 size-1.5 shrink-0 rounded-full bg-muted-foreground/50"
                        />

                        <div className="min-w-0 space-y-0.5">
                            <p className="text-sm">
                                {entry.summary}
                                {entry.actor_handle ? (
                                    <span className="text-muted-foreground">
                                        {" "}
                                        by{" "}
                                        <span className="text-foreground">
                                            @{entry.actor_handle}
                                        </span>
                                    </span>
                                ) : null}
                            </p>
                            <p className="text-xs text-muted-foreground">
                                {relativeTime(entry.created_at)}
                            </p>
                        </div>
                    </li>
                ))}
            </ol>
        </section>
    )
}
