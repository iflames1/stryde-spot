"use client"

import { create } from "zustand"
import { SUPPORTED_CHAINS } from "@/lib/chains"

/** A condition being configured, before it becomes a requirement. */
export type DraftCondition = {
    key: string
    provider: string
    method: string
    params: Record<string, unknown>
    /**
     * The sentence the API wrote for these values, captured when the condition
     * was saved.
     *
     * Held rather than re-derived. The API normalises what it is given, so
     * "a post containing #a #b" typed as one string becomes a list, and any
     * local reimplementation of that rule is a second definition of it. That is
     * not hypothetical: the row here used to rebuild the sentence itself, and
     * showed "the words you set" for a condition whose values were set, because
     * it only understood the normalised shape and not the typed one.
     */
    summary?: string
}

export type Policy = "all" | "any"

/** Everything the create form collects, in the shape its fields edit it. */
export type StrydeDraft = {
    title: string
    summary: string
    description: string
    kind: string
    applicationMode: string
    capacity: number
    rewardAsset: string
    rewardAmount: string
    rewardChainId: string
    rewardCurrency: string
    conditions: DraftCondition[]
    policy: Policy
}

/** A draft with nothing filled in, and the defaults the form opens on. */
function blankDraft(): StrydeDraft {
    return {
        title: "",
        summary: "",
        description: "",
        kind: "task",
        applicationMode: "open",
        capacity: 1,
        rewardAsset: "none",
        rewardAmount: "",
        rewardChainId: String(SUPPORTED_CHAINS[0].chainId),
        rewardCurrency: "USD",
        conditions: [],
        policy: "all",
    }
}

type StrydeFormState = {
    draft: StrydeDraft
    actions: {
        set: <K extends keyof StrydeDraft>(
            key: K,
            value: StrydeDraft[K]
        ) => void
        reset: () => void
    }
}

/**
 * The draft being written in the create-Stryde form.
 *
 * In a store rather than in the form for the same reason the discovery filters
 * are: the fields are siblings, so a draft held by their parent re-renders every
 * one of them on every keystroke, and a condition edited in the verification
 * dialog re-renders the form behind it. Holding the draft here lets a field
 * subscribe to its own key alone, lets the composer own the conditions it edits,
 * and lets a half-written draft survive a trip to the project page and back.
 *
 * Deliberately not persisted. A reload starts blank, and a successful create
 * clears it, so the form never opens holding an abandoned draft.
 */
export const useStrydeFormStore = create<StrydeFormState>((set) => ({
    draft: blankDraft(),
    actions: {
        set: (key, value) =>
            set((state) => ({ draft: { ...state.draft, [key]: value } })),
        reset: () => set({ draft: blankDraft() }),
    },
}))

/**
 * One key of the draft.
 *
 * Subscribing to a single key is what keeps the other fields out of the render
 * path, so a field must take its value through here rather than being handed it
 * by a component that already knows it.
 */
export const useStrydeField = <K extends keyof StrydeDraft>(key: K) =>
    useStrydeFormStore((s) => s.draft[key])

export const useStrydeActions = () => useStrydeFormStore((s) => s.actions)

/**
 * The draft as it stands, read at the moment it is sent.
 *
 * Submitting wants every field at once and wants none of them to bring the
 * button's component back onto the render path, so it reads rather than
 * subscribes.
 */
export function readStrydeDraft(): StrydeDraft {
    return useStrydeFormStore.getState().draft
}
