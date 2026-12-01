/**
 * Turning the permissions the API describes into the ones a provider expects.
 *
 * The API sends permissions as words, because that is what a person has to read
 * before authorising something. Requesting an incremental permission needs the
 * identifiers, and mapping words back is the price of not sending both.
 *
 * Kept here rather than in one component because two surfaces ask for the same
 * connection — a requirement's own row, and the prerequisites of a submission —
 * and a second copy of this table would drift from the first.
 */
const SCOPES_BY_WORDS: Record<string, string> = {
    "your GitHub profile": "read:user",
    "your public repositories": "public_repo",
    "your private repositories": "repo",
    "posts on your timeline": "tweet.read",
    "your X profile": "users.read",
    "the posts you have liked": "like.read",
    "keeping this connection alive without signing in again": "offline.access",
}

export function scopesFor(access: string[]): string[] {
    return access
        .map((words) => SCOPES_BY_WORDS[words])
        .filter((scope): scope is string => Boolean(scope))
}

/** The name a person recognises for a provider. */
export function providerName(provider: "github" | "x"): string {
    return provider === "github" ? "GitHub" : "X"
}

/** "a, b and c" — for a sentence rather than a list. */
export function joinWords(items: string[]): string {
    if (items.length <= 1) return items[0] ?? ""
    return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`
}
