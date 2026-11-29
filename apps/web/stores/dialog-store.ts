"use client"

/**
 * Which dialog is open, and what it is about.
 *
 * Creating an organization is offered from the switcher, from an empty
 * dashboard, and from the create-Stryde form's "you have no project yet" state.
 * Creating a project is offered from the organization header and from that same
 * state. Passing callbacks down to all of those would thread the same two dialogs
 * through four unrelated screens, and each screen would end up owning a copy of
 * the form.
 *
 * This is the narrow case where app-wide state is the right answer and local
 * state is not: the value is genuinely global, it is not derivable from the URL,
 * and it is set from places that have no common ancestor short of the root. The
 * rule applied throughout the product is the opposite for everything else: the
 * step a form is on, which option is selected, whether a field has been touched
 * all live in the component that owns them and disappear with it.
 */

import { create } from "zustand"

export type DialogRequest =
    | { kind: "create-organization" }
    | {
          kind: "create-project"
          organizationSlug: string
          organizationName: string
      }

type DialogState = {
    request: DialogRequest | null
    actions: {
        open: (request: DialogRequest) => void
        close: () => void
    }
}

const useDialogStore = create<DialogState>((set) => ({
    request: null,
    actions: {
        open: (request) => set({ request }),
        close: () => set({ request: null }),
    },
}))

export const useOpenDialog = () => useDialogStore((s) => s.request)
export const useDialogActions = () => useDialogStore((s) => s.actions)

/** Open a dialog from anywhere, without threading a callback there. */
export function openDialog(request: DialogRequest): void {
    useDialogStore.getState().actions.open(request)
}

export function closeDialog(): void {
    useDialogStore.getState().actions.close()
}
