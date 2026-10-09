"use client"

import { useEffect, useRef, useState, type ReactNode } from "react"

/**
 * Fade a block in the first time it is scrolled into view.
 *
 * Written by hand rather than pulled from an animation library: this is the only
 * motion the product needs beyond hover transitions, and it is forty lines. The
 * animation itself lives in `globals.css` behind `prefers-reduced-motion:
 * no-preference`, so a reader who has asked for less motion gets the content with
 * no animation and no JavaScript involvement in that decision.
 *
 * The observer disconnects after the first intersection, so nothing keeps
 * watching as the page scrolls.
 */
export function Reveal({
    children,
    delay = 0,
    className,
}: {
    children: ReactNode
    /** Milliseconds. Use for a short cascade, not for anything longer than 300. */
    delay?: number
    className?: string
}) {
    const ref = useRef<HTMLDivElement>(null)

    // Resolved once, at mount, rather than inside the effect: a browser without
    // IntersectionObserver must not be left with an invisible page, and setting
    // that in an effect would be a render for something already known.
    const [shown, setShown] = useState(
        () => typeof IntersectionObserver === "undefined"
    )

    useEffect(() => {
        const element = ref.current
        if (!element || shown) return

        const observer = new IntersectionObserver(
            (entries) => {
                if (entries.some((entry) => entry.isIntersecting)) {
                    setShown(true)
                    observer.disconnect()
                }
            },
            { rootMargin: "0px 0px -10% 0px" }
        )

        observer.observe(element)
        return () => observer.disconnect()
    }, [shown])

    return (
        <div
            ref={ref}
            className={className}
            {...(shown
                ? {
                      "data-reveal": "",
                      style: {
                          "--reveal-delay": `${delay}ms`,
                      } as React.CSSProperties,
                  }
                : { style: { opacity: 0 } })}
        >
            {children}
        </div>
    )
}
