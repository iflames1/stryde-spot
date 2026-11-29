"use client"

import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, strydes, type StrydeView } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"

/**
 * A way out of a draft that cannot be published.
 *
 * A Stryde needs at least one requirement before it can be published, and an
 * unpublished Stryde cannot be funded, so a requirementless draft is a dead end
 * in every direction — including the escrow panel, which would only say
 * "publish it first".
 *
 * Drafts can legitimately be created before their conditions are settled, and
 * the API already accepts a requirement set on a draft. What was missing was a
 * way to send one without starting over. This is that way, for the one condition
 * every StrydeSpot flow needs: a person decides.
 */
export function StrydeDraftRequirements({
    stryde,
    requirementCount,
}: {
    stryde: StrydeView
    /**
     * Loaded separately; the Stryde view does not carry them. `undefined` while
     * the request is in flight, so a draft that has requirements does not flash
     * a panel telling its owner it has none.
     */
    requirementCount: number | undefined
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const add = useMutation({
        mutationFn: () =>
            strydes.update(
                stryde.id,
                {
                    requirements: [
                        {
                            provider: "human",
                            method: "manual_approval",
                            params: {},
                            is_required: true,
                            mode: "manual",
                        },
                    ],
                },
                token ?? ""
            ),
        onSuccess: async () => {
            toast.success("Requirement added. Publish when you are ready.")
            await queryClient.invalidateQueries({ queryKey: ["stryde"] })
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "That requirement could not be added."
            )
        },
    })

    if (
        stryde.status !== "draft" ||
        !stryde.viewer.can_edit ||
        requirementCount === undefined ||
        requirementCount > 0
    ) {
        return null
    }

    return (
        <section className="space-y-3 rounded-lg border border-dashed border-border p-4">
            <div className="space-y-1">
                <h2 className="text-base font-semibold tracking-[-0.01em]">
                    This draft cannot be published yet
                </h2>
                <p className="max-w-[65ch] text-sm text-muted-foreground">
                    A Stryde needs at least one requirement, so it is clear what
                    finishing it means. Without one it cannot be published, and
                    an unpublished Stryde cannot be funded.
                </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
                <Button
                    size="sm"
                    onClick={() => add.mutate()}
                    disabled={add.isPending}
                >
                    {add.isPending ? "Adding…" : "Add a review requirement"}
                </Button>
                <p className="text-xs text-muted-foreground">
                    A person reads the work and decides. You can add richer
                    conditions by starting a new draft.
                </p>
            </div>
        </section>
    )
}
