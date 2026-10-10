"use client"

import { useState } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, organizations } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"

/**
 * The form for a new organization, with no dialog around it.
 *
 * The same fields serve the onboarding page and the dialog, so the two cannot
 * drift into asking for different things. Whatever is around it decides what to do
 * next; this only reports what was created.
 */
export function OrganizationForm({
    submitLabel = "Create organization",
    onCreated,
}: {
    submitLabel?: string
    onCreated?: (organization: { slug: string; name: string }) => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const [name, setName] = useState("")
    const [description, setDescription] = useState("")
    const [errors, setErrors] = useState<Record<string, string>>({})

    const create = useMutation({
        mutationFn: () =>
            organizations.create(
                {
                    name: name.trim(),
                    description: description.trim() || undefined,
                },
                token ?? ""
            ),
        onSuccess: async (organization) => {
            await queryClient.invalidateQueries({ queryKey: ["organizations"] })
            toast.success(`${organization.name} is ready.`)
            onCreated?.(organization)
        },
        onError: (error) => {
            if (error instanceof ApiError) {
                setErrors(error.fieldErrors())
                if (error.fields.length === 0) {
                    setErrors({ name: error.message })
                }
                return
            }

            setErrors({ name: "Could not create it just now." })
        },
    })

    return (
        <form
            className="space-y-4"
            onSubmit={(event) => {
                event.preventDefault()
                setErrors({})
                create.mutate()
            }}
        >
            <div className="space-y-1.5">
                <Label htmlFor="organization-name">Name</Label>
                <Input
                    id="organization-name"
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    autoComplete="organization"
                    autoFocus
                    required
                    minLength={2}
                    maxLength={80}
                    placeholder="Stacks Wars"
                />
                {errors.name ? (
                    <p className="text-xs text-destructive">{errors.name}</p>
                ) : (
                    <p className="text-xs text-muted-foreground">
                        The name on the Strydes you publish.
                    </p>
                )}
            </div>

            <div className="space-y-1.5">
                <Label htmlFor="organization-description">
                    What it does
                    <span className="font-normal text-muted-foreground">
                        {" "}
                        (optional)
                    </span>
                </Label>
                <Textarea
                    id="organization-description"
                    value={description}
                    onChange={(event) => setDescription(event.target.value)}
                    rows={3}
                    maxLength={1000}
                    placeholder="One or two lines. This is what contributors read first."
                />
                {errors.description ? (
                    <p className="text-xs text-destructive">
                        {errors.description}
                    </p>
                ) : null}
            </div>

            <Button
                type="submit"
                className="w-full"
                disabled={create.isPending || name.trim().length < 2}
            >
                {create.isPending ? "Creating…" : submitLabel}
            </Button>
        </form>
    )
}
