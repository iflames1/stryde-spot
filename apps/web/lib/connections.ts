/**
 * Small presentation helpers shared by the two surfaces that ask for a
 * connection: a requirement's own row, and the prerequisites of a submission.
 *
 * Permission identifiers are not mapped here. The API sends both the words a
 * person reads and the identifiers a provider expects, so there is one source
 * and no table to keep in step.
 */

/** The name a person recognises for a provider. */
export function providerName(provider: "github" | "x"): string {
    return provider === "github" ? "GitHub" : "X"
}

/** "a, b and c" — for a sentence rather than a list. */
export function joinWords(items: string[]): string {
    if (items.length <= 1) return items[0] ?? ""
    return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`
}
