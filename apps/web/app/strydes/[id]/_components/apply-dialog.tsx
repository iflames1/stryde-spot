"use client"

import { useState } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, strydes } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Textarea } from "@/components/ui/textarea"
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from "@/components/ui/dialog"

/**
 * Applying for work.
 *
 * A message is asked for because a project choosing between applicants needs
 * something to choose on — but it is optional, since requiring prose to express
 * interest would exclude people who would rather show their work.
 */
export function ApplyDialog({ strydeId }: { strydeId: string }) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const [open, setOpen] = useState(false)
    const [message, setMessage] = useState("")

    const mutation = useMutation({
        mutationFn: () =>
            strydes.apply(strydeId, message.trim() || undefined, token ?? ""),
        onSuccess: async () => {
            setOpen(false)
            setMessage("")
            await queryClient.invalidateQueries({
                queryKey: ["stryde", strydeId],
            })
            await queryClient.invalidateQueries({
                queryKey: ["applications", "mine"],
            })
            toast.success("Application sent.")
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not send the application."
            )
        },
    })

    return (
        <Dialog open={open} onOpenChange={setOpen}>
            <DialogTrigger render={<Button size="sm" variant="default" />}>
                Apply for this work
            </DialogTrigger>

            <DialogContent>
                <DialogHeader>
                    <DialogTitle>Apply for this work</DialogTitle>
                    <DialogDescription>
                        The project will decide who takes it on. You can
                        withdraw your application at any time before then.
                    </DialogDescription>
                </DialogHeader>

                <div className="space-y-2">
                    <label
                        htmlFor="application-message"
                        className="text-sm font-medium"
                    >
                        Why you{" "}
                        <span className="font-normal text-muted-foreground">
                            (optional)
                        </span>
                    </label>
                    <Textarea
                        id="application-message"
                        value={message}
                        onChange={(event) => setMessage(event.target.value)}
                        placeholder="What you would bring to this, or work you have done before"
                        rows={4}
                    />
                </div>

                <DialogFooter>
                    <Button variant="ghost" onClick={() => setOpen(false)}>
                        Cancel
                    </Button>
                    <Button
                        onClick={() => mutation.mutate()}
                        disabled={mutation.isPending}
                    >
                        {mutation.isPending ? "Sending…" : "Send application"}
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    )
}
