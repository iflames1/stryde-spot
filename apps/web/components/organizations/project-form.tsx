"use client"

import { useState } from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, projects } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"

/**
 * The form for a new project, with no dialog around it.
 *
 * Used by the onboarding page and by the dialog, so both ask for the same things.
 * The name is unique within its organization, and the API says so in a field
 * error, which is where the person is looking when they need to know.
 */
export function ProjectForm({
    organizationSlug,
    submitLabel = "Create project",
    onCreated,
}: {
    organizationSlug: string
    submitLabel?: string
    onCreated?: (project: { slug: string }) => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()

    const [name, setName] = useState("")
    const [summary, setSummary] = useState("")
    const [errors, setErrors] = useState<Record<string, string>>({})

    const create = useMutation({
        mutationFn: () =>
            projects.create(
                organizationSlug,
                { name: name.trim(), summary: summary.trim() || undefined },
                token ?? ""
            ),
        onSuccess: async (project) => {
            await queryClient.invalidateQueries({ queryKey: ["organization"] })
            await queryClient.invalidateQueries({ queryKey: ["projects"] })
            toast.success(`${project.name} is ready.`)
            onCreated?.(project)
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
                <Label htmlFor="project-name">Name</Label>
                <Input
                    id="project-name"
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    autoFocus
                    required
                    minLength={2}
                    maxLength={120}
                    placeholder="Wallet"
                />
                {errors.name ? (
                    <p className="text-xs text-destructive">{errors.name}</p>
                ) : (
                    <p className="text-xs text-muted-foreground">
                        Unique within the organization.
                    </p>
                )}
            </div>

            <div className="space-y-1.5">
                <Label htmlFor="project-summary">
                    One line about it
                    <span className="font-normal text-muted-foreground">
                        {" "}
                        (optional)
                    </span>
                </Label>
                <Textarea
                    id="project-summary"
                    value={summary}
                    onChange={(event) => setSummary(event.target.value)}
                    rows={2}
                    maxLength={280}
                    placeholder="Wallet connection and account linking."
                />
                {errors.summary ? (
                    <p className="text-xs text-destructive">
                        {errors.summary}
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
