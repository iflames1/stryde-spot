"use client"

/**
 * Who is signed in.
 *
 * State and actions are separated and exported as distinct hooks, so a component
 * that only reads the profile does not re-render when an action identity is
 * recreated.
 *
 * The access token lives in memory and nowhere else. It is short-lived and
 * refreshed from an `httpOnly` cookie, so persisting it to `localStorage` would
 * hand a script-injected page a credential it does not need to have.
 */

import { create } from "zustand"
import type { OwnProfile } from "@/lib/api"

type AuthState = {
    /** The signed-in account, or null. */
    user: OwnProfile | null
    /** The short-lived access token. Never persisted. */
    token: string | null
    /** True until the first refresh attempt has resolved. */
    initialising: boolean
    actions: {
        setSession: (token: string, user: OwnProfile) => void
        setUser: (user: OwnProfile) => void
        clear: () => void
        setInitialising: (initialising: boolean) => void
    }
}

export const useAuthStore = create<AuthState>((set) => ({
    user: null,
    token: null,
    initialising: true,
    actions: {
        setSession: (token, user) => set({ token, user, initialising: false }),
        setUser: (user) => set({ user }),
        clear: () => set({ token: null, user: null, initialising: false }),
        setInitialising: (initialising) => set({ initialising }),
    },
}))

export const useAuthUser = () => useAuthStore((s) => s.user)
export const useAuthToken = () => useAuthStore((s) => s.token)
export const useAuthInitialising = () => useAuthStore((s) => s.initialising)
export const useIsSignedIn = () => useAuthStore((s) => s.user !== null)
export const useAuthActions = () => useAuthStore((s) => s.actions)
