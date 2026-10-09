import type { MetadataRoute } from "next"
import { siteOrigin } from "@/lib/seo"

/**
 * Indexing rules.
 *
 * Everything public is allowed. The account area is not, because those pages
 * render only for a signed-in person and an indexed copy would be a stale one.
 */
export default function robots(): MetadataRoute.Robots {
    const origin = siteOrigin()

    return {
        rules: {
            userAgent: "*",
            allow: "/",
            disallow: ["/dashboard", "/auth/", "/settings"],
        },
        sitemap: `${origin}/sitemap.xml`,
    }
}
