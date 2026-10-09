import type { RequirementView } from "@/lib/api"
import { EmptyState } from "@/components/states/empty"

/**
 * What finishing this means.
 *
 * Shown as the checks that will actually be applied rather than as prose,
 * because that is what the verification engine will evaluate and what a
 * contributor is agreeing to. A requirement the platform cannot evaluate yet is
 * labelled as such rather than hidden.
 */
export function StrydeRequirements({
    requirements,
}: {
    requirements: RequirementView[]
}) {
    if (requirements.length === 0) {
        return (
            <section className="space-y-2">
                <h2 className="text-sm font-medium">What is required</h2>
                <EmptyState title="No requirements recorded" />
            </section>
        )
    }

    return (
        <section className="space-y-3">
            <h2 className="text-sm font-medium">What is required</h2>

            <ul className="divide-y divide-border rounded-lg border border-border">
                {requirements.map((requirement) => (
                    <li
                        key={requirement.id}
                        className="flex items-start justify-between gap-4 px-4 py-3"
                    >
                        <div className="min-w-0 space-y-0.5">
                            <p className="text-sm">
                                {describe(requirement.method)}
                            </p>
                            <p className="text-xs text-muted-foreground">
                                {describeProvider(requirement.provider)}
                                {requirement.is_required
                                    ? " · required"
                                    : " · optional"}
                            </p>
                        </div>

                        <span className="shrink-0 text-xs text-muted-foreground">
                            {howChecked(requirement)}
                        </span>
                    </li>
                ))}
            </ul>
        </section>
    )
}

/**
 * How this requirement will be checked.
 *
 * A human requirement is reviewed by a person whatever its mode says: the mode
 * describes whether a provider check runs alongside the review, not who has the
 * final word. Reading only the mode would describe a person's decision as a
 * machine's.
 */
function howChecked(requirement: RequirementView): string {
    if (requirement.provider === "human") {
        return requirement.mode === "hybrid"
            ? "Checked, then confirmed by a person"
            : "Confirmed by a person"
    }

    if (requirement.provider === "ai") {
        return requirement.mode === "manual"
            ? "Assessed, then confirmed by a person"
            : "Assessed automatically"
    }

    switch (requirement.mode) {
        case "automatic":
            return "Checked automatically"
        case "hybrid":
            return "Checked, then confirmed by a person"
        default:
            return "Reviewed by a person"
    }
}

/** A method identifier, made readable without inventing a claim about it. */
function describe(method: string): string {
    return method
        .split("_")
        .map((word, index) => (index === 0 ? capitalise(word) : word))
        .join(" ")
}

function capitalise(word: string): string {
    return word.charAt(0).toUpperCase() + word.slice(1)
}

function describeProvider(provider: string): string {
    switch (provider) {
        case "human":
            return "Confirmed by a reviewer"
        case "github":
            return "From GitHub"
        case "x":
            return "From X"
        case "botchain":
            return "From BOT Chain"
        case "url":
            return "From a link"
        case "api":
            return "From an API"
        case "file":
            return "From a file"
        case "ai":
            return "Assessed automatically"
        default:
            return provider
    }
}
