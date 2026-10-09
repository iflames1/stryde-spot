import type { MetadataRoute } from "next"
import { SITE_DESCRIPTION, SITE_NAME } from "@/lib/seo"
import { APP_BACKGROUND, APP_BACKGROUND_DARK } from "@/lib/theme"

/** The web app manifest, so StrydeSpot installs like an application. */
export default function manifest(): MetadataRoute.Manifest {
    return {
        name: SITE_NAME,
        short_name: SITE_NAME,
        description: SITE_DESCRIPTION,
        start_url: "/",
        display: "standalone",
        // The splash is the app's own surface, so it matches whichever mode the
        // reader is in. The theme colour is the dark one, because the browser
        // chrome sits above a page that is usually dark-mode first for this
        // audience.
        background_color: APP_BACKGROUND,
        theme_color: APP_BACKGROUND_DARK,
        icons: [
            { src: "/favicon-16x16.png", sizes: "16x16", type: "image/png" },
            { src: "/favicon-32x32.png", sizes: "32x32", type: "image/png" },
            {
                src: "/android-chrome-192x192.png",
                sizes: "192x192",
                type: "image/png",
            },
            {
                src: "/android-chrome-512x512.png",
                sizes: "512x512",
                type: "image/png",
            },
            {
                src: "/apple-touch-icon.png",
                sizes: "180x180",
                type: "image/png",
            },
        ],
    }
}
