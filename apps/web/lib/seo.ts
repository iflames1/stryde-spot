/**
 * Site metadata, kept in one place so the marketing copy and the metadata cannot
 * drift apart.
 */
export const SITE_NAME = "StrydeSpot"
export const SITE_DESCRIPTION =
    "Publish paid opportunities, find work worth doing, and get paid when it is approved."
export const SITE_TAGLINE =
    "Where opportunities get discovered, funded and completed."

/** The canonical origin, used for absolute URLs in metadata. */
export function siteOrigin(): string {
    return process.env.NEXT_PUBLIC_SITE_URL ?? "http://localhost:3000"
}
