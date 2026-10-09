/**
 * Site metadata, kept in one place so the marketing copy and the metadata cannot
 * drift apart.
 */
export const SITE_NAME = "StrydeSpot"
export const SITE_DESCRIPTION =
    "Where BOT Chain ecosystem work is discovered, funded, built, verified and paid."
export const SITE_TAGLINE = "The place where ecosystem work gets done."

/** The canonical origin, used for absolute URLs in metadata. */
export function siteOrigin(): string {
    return process.env.NEXT_PUBLIC_SITE_URL ?? "http://localhost:3000"
}
