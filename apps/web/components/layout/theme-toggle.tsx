"use client"

import { useSyncExternalStore } from "react"
import { useTheme } from "next-themes"
import { Monitor, Moon, Sun } from "lucide-react"
import { cn } from "@/lib/utils"

const OPTIONS = [
    { value: "light", label: "Light", Icon: Sun },
    { value: "dark", label: "Dark", Icon: Moon },
    { value: "system", label: "System", Icon: Monitor },
] as const

/**
 * Light, dark, or whatever the system says.
 *
 * Three states rather than a switch, because "follow my system" is a real
 * preference and a two-state toggle silently discards it the first time somebody
 * uses it.
 *
 * Whether the client has taken over. The selected theme lives in localStorage,
 * which the server cannot read, so rendering a selection on the first pass would
 * render the wrong one and then correct itself. This is the hydration-safe way to
 * ask: the server snapshot is `false` and the client snapshot is `true`, with
 * nothing to subscribe to.
 */
const subscribe = () => () => {}

export function ThemeToggle({ className }: { className?: string }) {
    const { theme, setTheme } = useTheme()
    const mounted = useSyncExternalStore(
        subscribe,
        () => true,
        () => false
    )

    return (
        <div
            role="radiogroup"
            aria-label="Colour theme"
            className={cn(
                "inline-flex items-center gap-0.5 rounded-full border border-border bg-secondary/60 p-0.5",
                className
            )}
        >
            {OPTIONS.map(({ value, label, Icon }) => {
                const selected = mounted && theme === value

                return (
                    <button
                        key={value}
                        type="button"
                        role="radio"
                        aria-checked={selected}
                        aria-label={label}
                        title={label}
                        onClick={() => setTheme(value)}
                        className={cn(
                            "flex size-6 items-center justify-center rounded-full transition-colors",
                            selected
                                ? "bg-background text-foreground shadow-sm"
                                : "text-muted-foreground hover:text-foreground"
                        )}
                    >
                        <Icon aria-hidden className="size-3.5" />
                    </button>
                )
            })}
        </div>
    )
}
