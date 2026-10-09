"use client"

/**
 * The discovery filters.
 *
 * In a store rather than in the URL alone, because the filter panel and the
 * results list are siblings: threading every change through a parent would make
 * the whole list re-render on each keystroke. The page keeps the URL in step for
 * shareability.
 */

import { create } from "zustand"

export type DiscoveryFilters = {
    q: string
    kind: string
    status: string
    applicationMode: string
    hasReward: boolean
    sort: "newest" | "deadline"
}

export const EMPTY_FILTERS: DiscoveryFilters = {
    q: "",
    kind: "",
    status: "",
    applicationMode: "",
    hasReward: false,
    sort: "newest",
}

type FiltersState = {
    filters: DiscoveryFilters
    actions: {
        set: <K extends keyof DiscoveryFilters>(
            key: K,
            value: DiscoveryFilters[K]
        ) => void
        reset: () => void
    }
}

export const useFiltersStore = create<FiltersState>((set) => ({
    filters: EMPTY_FILTERS,
    actions: {
        set: (key, value) =>
            set((state) => ({ filters: { ...state.filters, [key]: value } })),
        reset: () => set({ filters: EMPTY_FILTERS }),
    },
}))

export const useDiscoveryFilters = () => useFiltersStore((s) => s.filters)
export const useFilterActions = () => useFiltersStore((s) => s.actions)

/** Whether anything is narrowing the results, for an empty state. */
export function hasActiveFilters(filters: DiscoveryFilters): boolean {
    return (
        filters.q !== "" ||
        filters.kind !== "" ||
        filters.status !== "" ||
        filters.applicationMode !== "" ||
        filters.hasReward ||
        filters.sort !== "newest"
    )
}
