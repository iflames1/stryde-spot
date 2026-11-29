/**
 * Telling the other tabs what happened in this one.
 *
 * Two moments need it. Confirming an address usually happens in a tab opened
 * from a mail client, while the tab that asked the person to go and check their
 * mail is still sitting in the background showing the wrong thing. Signing out is
 * the same shape: leaving a second tab holding a session that no longer exists
 * looks like a bug until something refreshes it.
 *
 * `BroadcastChannel` is the direct way and reaches every tab in the same
 * browser profile. The `storage` fallback covers browsers that do not have it,
 * and also fires in the tabs that were already listening, which is the case that
 * matters. Neither reaches a different browser on the same machine, so callers
 * still need to work when no signal arrives: a signal is an upgrade, never the
 * only way for the interface to become correct.
 */

export type SessionEvent =
    { kind: "email-verified"; email: string } | { kind: "signed-out" }

const CHANNEL = "stryde:session"
const STORAGE_KEY = "stryde:session-event"

/** The event, wrapped with an id so both transports can be de-duplicated. */
type Envelope = { id: string; event: SessionEvent }

function stamp(): string {
    return `${Date.now()}-${Math.random().toString(36).slice(2)}`
}

/** Announce an event to the other tabs. Safe to call when nothing is listening. */
export function announceSessionEvent(event: SessionEvent): void {
    if (typeof window === "undefined") return

    const envelope: Envelope = { id: stamp(), event }

    try {
        window.localStorage.setItem(STORAGE_KEY, JSON.stringify(envelope))
    } catch {
        // A browser with storage disabled still has BroadcastChannel, and a
        // browser with neither simply does not get the cross-tab upgrade.
    }

    try {
        new BroadcastChannel(CHANNEL).postMessage(envelope)
    } catch {
        // Not every browser has it, and the storage write above already covers
        // the common case.
    }
}

/**
 * Listen for events from the other tabs.
 *
 * Returns an unsubscribe function. Duplicates are filtered by the envelope's id,
 * because both transports deliver the same event and reacting twice would mean
 * two toasts or two redirects.
 */
export function onSessionEvent(
    listener: (event: SessionEvent) => void
): () => void {
    if (typeof window === "undefined") return () => undefined

    let lastSeen: string | null = null

    function deliver(envelope: Envelope) {
        if (!envelope || typeof envelope.id !== "string") return
        if (envelope.id === lastSeen) return
        lastSeen = envelope.id

        listener(envelope.event)
    }

    function onStorage(event: StorageEvent) {
        if (event.key !== STORAGE_KEY || !event.newValue) return

        try {
            deliver(JSON.parse(event.newValue) as Envelope)
        } catch {
            // A value another script wrote under our key. Ignore it.
        }
    }

    let channel: BroadcastChannel | null = null

    try {
        channel = new BroadcastChannel(CHANNEL)
        channel.onmessage = (message) => deliver(message.data as Envelope)
    } catch {
        channel = null
    }

    window.addEventListener("storage", onStorage)

    return () => {
        window.removeEventListener("storage", onStorage)
        channel?.close()
    }
}
