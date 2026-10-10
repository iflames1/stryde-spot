"use client"

import { useRouter } from "next/navigation"
import { useQueryClient } from "@tanstack/react-query"
import { useDialogActions, useOpenDialog } from "@/stores/dialog-store"
import { OrganizationForm } from "@/components/organizations/organization-form"
import { ProjectForm } from "@/components/organizations/project-form"
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from "@/components/ui/dialog"

/**
 * The dialogs that can be opened from more than one place.
 *
 * Mounted once at the root, because the same two forms are offered from the
 * switcher, from an organization's page, and from the create-Stryde form's "you
 * have no project yet" state. Anything used from one screen stays on that screen;
 * this is only the set where a single owner is the whole point.
 */
export function DialogHost() {
    const request = useOpenDialog()
    const { close } = useDialogActions()
    const router = useRouter()
    const queryClient = useQueryClient()

    return (
        <>
            <Dialog
                open={request?.kind === "create-organization"}
                onOpenChange={(open) => (open ? undefined : close())}
            >
                <DialogContent className="sm:max-w-md">
                    <DialogHeader>
                        <DialogTitle>New organization</DialogTitle>
                        <DialogDescription>
                            Projects and Strydes you publish will belong to it.
                        </DialogDescription>
                    </DialogHeader>

                    <OrganizationForm
                        onCreated={(organization) => {
                            close()
                            void queryClient.invalidateQueries({
                                queryKey: ["organization"],
                            })
                            router.push(`/o/${organization.slug}`)
                        }}
                    />
                </DialogContent>
            </Dialog>

            <Dialog
                open={request?.kind === "create-project"}
                onOpenChange={(open) => (open ? undefined : close())}
            >
                <DialogContent className="sm:max-w-md">
                    <DialogHeader>
                        <DialogTitle>New project</DialogTitle>
                        <DialogDescription>
                            {request?.kind === "create-project"
                                ? `A project groups the Strydes ${request.organizationName} is running.`
                                : null}
                        </DialogDescription>
                    </DialogHeader>

                    {request?.kind === "create-project" ? (
                        <ProjectForm
                            organizationSlug={request.organizationSlug}
                            onCreated={() => close()}
                        />
                    ) : null}
                </DialogContent>
            </Dialog>
        </>
    )
}
