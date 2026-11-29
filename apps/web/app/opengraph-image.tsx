import { ImageResponse } from "next/og"
import { SITE_NAME, SITE_TAGLINE } from "@/lib/seo"

export const alt = `${SITE_NAME} — ${SITE_TAGLINE}`
export const contentType = "image/png"
export const size = { width: 1200, height: 630 }

/**
 * The link preview.
 *
 * Generated rather than a static file so the copy lives with the rest of the
 * site's copy and cannot fall out of step with it.
 */
export default function OpengraphImage() {
    return new ImageResponse(
        <div
            style={{
                height: "100%",
                width: "100%",
                display: "flex",
                flexDirection: "column",
                justifyContent: "space-between",
                background: "#0a0a0a",
                color: "#fafafa",
                padding: 80,
                fontFamily: "sans-serif",
            }}
        >
            <div style={{ fontSize: 32, letterSpacing: -0.5 }}>{SITE_NAME}</div>

            <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
                <div
                    style={{
                        fontSize: 64,
                        lineHeight: 1.1,
                        letterSpacing: -1.5,
                    }}
                >
                    Where opportunities get discovered, funded and completed.
                </div>
                <div style={{ fontSize: 28, color: "#a1a1aa" }}>
                    Post a Stryde. Deliver it. Get paid when it is approved.
                </div>
            </div>
        </div>,
        size
    )
}
