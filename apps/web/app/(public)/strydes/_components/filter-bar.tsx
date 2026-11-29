"use client"

import { useEffect, useState } from "react"
import { Search } from "lucide-react"
import { useDiscoveryFilters, useFilterActions } from "@/stores/filters-store"
import { Input } from "@/components/ui/input"
import { Button } from "@/components/ui/button"
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from "@/components/ui/select"
import {
    STRYDE_KINDS,
    BROWSABLE_STATUSES,
    APPLICATION_MODES,
    labelFor,
} from "@/lib/vocabulary"
import { cn } from "@/lib/utils"

/** Anything means no filter. A select cannot carry an empty value. */
const ANY = "any"

/**
 * Narrowing the list.
 *
 * One search field, one order, one paid toggle, and the type as chips, because
 * type is the choice people actually make before reading anything and chips show
 * the options instead of hiding them behind a menu.
 *
 * The search box is debounced because every keystroke would otherwise be a
 * request; everything else applies immediately because choosing it is deliberate.
 */
export function FilterBar() {
    const filters = useDiscoveryFilters()
    const { set, reset } = useFilterActions()

    const [term, setTerm] = useState(filters.q)

    useEffect(() => {
        const timer = setTimeout(() => {
            if (term !== filters.q) set("q", term)
        }, 300)

        return () => clearTimeout(timer)
    }, [term, filters.q, set])

    const narrowed =
        filters.q !== "" ||
        filters.kind !== "" ||
        filters.status !== "open" ||
        filters.applicationMode !== "" ||
        filters.hasReward ||
        filters.sort !== "newest"

    return (
        <div className="space-y-3 border-b border-border pb-4">
            <div className="flex flex-wrap items-center gap-2">
                <div className="relative w-full sm:w-64">
                    <Search
                        aria-hidden
                        className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground"
                    />
                    <Input
                        value={term}
                        onChange={(event) => setTerm(event.target.value)}
                        placeholder="Search Strydes"
                        className="h-9 pl-8"
                        aria-label="Search Strydes"
                    />
                </div>

                <Select
                    value={filters.status || ANY}
                    onValueChange={(value) =>
                        set("status", !value || value === ANY ? "" : value)
                    }
                >
                    <SelectTrigger
                        size="sm"
                        className="h-9 w-[9.5rem]"
                        aria-label="State"
                    >
                        <SelectValue>
                            {(value) =>
                                !value || value === ANY
                                    ? "Open only"
                                    : labelFor(
                                          BROWSABLE_STATUSES,
                                          value as never
                                      )
                            }
                        </SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                        <SelectItem value={ANY}>All states</SelectItem>
                        {BROWSABLE_STATUSES.map((status) => (
                            <SelectItem key={status.value} value={status.value}>
                                {status.label}
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>

                <Select
                    value={filters.applicationMode || ANY}
                    onValueChange={(value) =>
                        set(
                            "applicationMode",
                            !value || value === ANY ? "" : value
                        )
                    }
                >
                    <SelectTrigger
                        size="sm"
                        className="h-9 w-[10.5rem]"
                        aria-label="How to join"
                    >
                        <SelectValue>
                            {(value) =>
                                !value || value === ANY
                                    ? "Any way to join"
                                    : labelFor(
                                          APPLICATION_MODES,
                                          value as never
                                      )
                            }
                        </SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                        <SelectItem value={ANY}>Any way to join</SelectItem>
                        {APPLICATION_MODES.map((mode) => (
                            <SelectItem key={mode.value} value={mode.value}>
                                {mode.label}
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>

                <Select
                    value={filters.sort}
                    onValueChange={(value) =>
                        set(
                            "sort",
                            (value ?? "newest") as "newest" | "deadline"
                        )
                    }
                >
                    <SelectTrigger
                        size="sm"
                        className="h-9 w-[8.5rem]"
                        aria-label="Order"
                    >
                        <SelectValue>
                            {(value) =>
                                value === "deadline"
                                    ? "Soonest due"
                                    : "Newest first"
                            }
                        </SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                        <SelectItem value="newest">Newest first</SelectItem>
                        <SelectItem value="deadline">Soonest due</SelectItem>
                    </SelectContent>
                </Select>

                <Button
                    variant={filters.hasReward ? "secondary" : "ghost"}
                    size="sm"
                    className="h-9"
                    onClick={() => set("hasReward", !filters.hasReward)}
                    aria-pressed={filters.hasReward}
                >
                    Paid only
                </Button>

                {narrowed ? (
                    <Button
                        variant="ghost"
                        size="sm"
                        className="h-9"
                        onClick={() => {
                            setTerm("")
                            reset()
                        }}
                    >
                        Reset
                    </Button>
                ) : null}
            </div>

            {/* Type is a decision made before reading, so the options are
                visible rather than inside a menu. On a narrow screen the row
                scrolls instead of wrapping into four lines. */}
            <div
                role="group"
                aria-label="Type of work"
                className="-mx-4 no-scrollbar flex gap-1.5 overflow-x-auto px-4 pb-0.5 sm:mx-0 sm:flex-wrap sm:px-0"
            >
                <TypeChip
                    active={filters.kind === ""}
                    onClick={() => set("kind", "")}
                >
                    All types
                </TypeChip>

                {STRYDE_KINDS.map((kind) => (
                    <TypeChip
                        key={kind.value}
                        active={filters.kind === kind.value}
                        onClick={() =>
                            set(
                                "kind",
                                filters.kind === kind.value ? "" : kind.value
                            )
                        }
                    >
                        {kind.label}
                    </TypeChip>
                ))}
            </div>
        </div>
    )
}

function TypeChip({
    active,
    onClick,
    children,
}: {
    active: boolean
    onClick: () => void
    children: React.ReactNode
}) {
    return (
        <button
            type="button"
            aria-pressed={active}
            onClick={onClick}
            className={cn(
                "shrink-0 rounded-full border px-3 py-1 text-xs font-medium whitespace-nowrap transition-colors",
                active
                    ? "border-foreground/20 bg-secondary text-foreground"
                    : "border-border text-muted-foreground hover:border-foreground/20 hover:text-foreground"
            )}
        >
            {children}
        </button>
    )
}
