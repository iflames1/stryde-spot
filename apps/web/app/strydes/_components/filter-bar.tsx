"use client"

import { useEffect, useState } from "react"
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

/** Anything means no filter. Radix and base-ui both treat an empty value oddly, so it is named. */
const ANY = "any"

/**
 * The filters.
 *
 * The search box is debounced because every keystroke would otherwise be a
 * request; the selects apply immediately because choosing one is a deliberate
 * act.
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
        filters.status !== "" ||
        filters.applicationMode !== "" ||
        filters.hasReward

    return (
        <div className="flex flex-wrap items-center gap-2">
            <Input
                value={term}
                onChange={(event) => setTerm(event.target.value)}
                placeholder="Search Strydes…"
                className="h-8 w-full sm:max-w-xs"
                aria-label="Search Strydes"
            />

            <Select
                value={filters.kind || ANY}
                onValueChange={(value) =>
                    set("kind", !value || value === ANY ? "" : value)
                }
            >
                <SelectTrigger
                    size="sm"
                    className="w-[140px]"
                    aria-label="Stryde type"
                >
                    <SelectValue>
                        {(value) =>
                            !value || value === ANY
                                ? "Any type"
                                : labelFor(STRYDE_KINDS, value as never)
                        }
                    </SelectValue>
                </SelectTrigger>
                <SelectContent>
                    <SelectItem value={ANY}>Any type</SelectItem>
                    {STRYDE_KINDS.map((kind) => (
                        <SelectItem key={kind.value} value={kind.value}>
                            {kind.label}
                        </SelectItem>
                    ))}
                </SelectContent>
            </Select>

            <Select
                value={filters.status || ANY}
                onValueChange={(value) =>
                    set("status", !value || value === ANY ? "" : value)
                }
            >
                <SelectTrigger
                    size="sm"
                    className="w-[150px]"
                    aria-label="Stryde status"
                >
                    <SelectValue>
                        {(value) =>
                            !value || value === ANY
                                ? "Any state"
                                : labelFor(BROWSABLE_STATUSES, value as never)
                        }
                    </SelectValue>
                </SelectTrigger>
                <SelectContent>
                    <SelectItem value={ANY}>Any state</SelectItem>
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
                    set("applicationMode", !value || value === ANY ? "" : value)
                }
            >
                <SelectTrigger
                    size="sm"
                    className="w-[170px]"
                    aria-label="How to join"
                >
                    <SelectValue>
                        {(value) =>
                            !value || value === ANY
                                ? "Any way to join"
                                : labelFor(APPLICATION_MODES, value as never)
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
                    set("sort", (value ?? "newest") as "newest" | "deadline")
                }
            >
                <SelectTrigger
                    size="sm"
                    className="w-[130px]"
                    aria-label="Order"
                >
                    <SelectValue>
                        {(value) =>
                            value === "deadline" ? "Soonest deadline" : "Newest"
                        }
                    </SelectValue>
                </SelectTrigger>
                <SelectContent>
                    <SelectItem value="newest">Newest</SelectItem>
                    <SelectItem value="deadline">Soonest deadline</SelectItem>
                </SelectContent>
            </Select>

            <Button
                variant={filters.hasReward ? "secondary" : "ghost"}
                size="sm"
                onClick={() => set("hasReward", !filters.hasReward)}
                aria-pressed={filters.hasReward}
            >
                Paid only
            </Button>

            {narrowed ? (
                <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                        setTerm("")
                        reset()
                    }}
                >
                    Clear
                </Button>
            ) : null}
        </div>
    )
}
