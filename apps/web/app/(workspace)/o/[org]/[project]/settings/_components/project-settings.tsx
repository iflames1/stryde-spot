"use client"

import { useState } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import Link from "next/link"
import { toast } from "sonner"
import { ApiError, projects } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"

/**
 * A project's settings.
 *
 * The name is shown and not editable, for the same reason an organization's is:
 * it is the address, so a change would break every link to it.
 */
export function ProjectSettings({
    organizationSlug,
    projectSlug,
}: {
    organizationSlug: string
    projectSlug: string
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const [summary, setSummary] = useState<string | null>(null)
    const [description, setDescription] = useState<string | null>(null)
    const [errors, setErrors] = useState<Record<string, string>>({})

    const project = useQuery({
        queryKey: ["project", organizationSlug, projectSlug],
        queryFn: () =>
            projects.get({
                organization: organizationSlug,
                project: projectSlug,
            }),
    })

    const save = useMutation({
        mutationFn: (input: { summary: string; description: string }) =>
            projects.update(
                { organization: organizationSlug, project: projectSlug },
                input,
                token ?? ""
            ),
        onSuccess: async () => {
            setSummary(null)
            setDescription(null)
            await queryClient.invalidateQueries({ queryKey: ["project"] })
            toast.success("Saved.")
        },
        onError: (error) => {
            if (error instanceof ApiError) {
                setErrors(error.fieldErrors())
                if (error.fields.length === 0) toast.error(error.message)
                return
            }

            toast.error("Could not save.")
        },
    })

    if (project.isPending) {
        return (
            <div className="space-y-4">
                <Skeleton className="h-8 w-40" />
                <Skeleton className="h-32 w-full" />
            </div>
        )
    }

    if (project.error) {
        return (
            <ErrorState
                error={project.error}
                onRetry={() => void project.refetch()}
            />
        )
    }

    const data = project.data
    const summaryValue = summary ?? data.summary ?? ""
    const descriptionValue = description ?? data.description ?? ""
    const dirty = summary !== null || description !== null

    return (
        <div className="space-y-8">
            <header className="space-y-2">
                <p className="text-sm text-muted-foreground">
                    <Link
                        href={`/o/${organizationSlug}`}
                        className="hover:text-foreground"
                    >
                        {data.organization_name}
                    </Link>
                    {" / "}
                    <Link
                        href={`/o/${organizationSlug}/${projectSlug}`}
                        className="hover:text-foreground"
                    >
                        {data.name}
                    </Link>
                </p>
                <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                    Settings
                </h1>
            </header>

            <div className="space-y-1.5">
                <Label htmlFor="project-name">Name</Label>
                <Input
                    id="project-name"
                    value={data.name}
                    readOnly
                    disabled
                    aria-describedby="project-name-note"
                />
                <p
                    id="project-name-note"
                    className="text-xs text-muted-foreground"
                >
                    Part of the address, /o/{data.organization_slug}/
                    {data.slug}. Renaming would break every link to it, so it
                    cannot be changed yet.
                </p>
            </div>

            <form
                className="space-y-5"
                onSubmit={(event) => {
                    event.preventDefault()
                    setErrors({})
                    save.mutate({
                        summary: summaryValue.trim(),
                        description: descriptionValue.trim(),
                    })
                }}
            >
                <div className="space-y-1.5">
                    <Label htmlFor="project-summary">
                        One line about it
                    </Label>
                    <Textarea
                        id="project-summary"
                        value={summaryValue}
                        onChange={(event) => setSummary(event.target.value)}
                        rows={2}
                        maxLength={280}
                    />
                    {errors.summary ? (
                        <p className="text-xs text-destructive">
                            {errors.summary}
                        </p>
                    ) : null}
                </div>

                <div className="space-y-1.5">
                    <Label htmlFor="project-description">
                        Description
                    </Label>
                    <Textarea
                        id="project-description"
                        value={descriptionValue}
                        onChange={(event) =>
                            setDescription(event.target.value)
                        }
                        rows={6}
                        maxLength={20000}
                    />
                    {errors.description ? (
                        <p className="text-xs text-destructive">
                            {errors.description}
                        </p>
                    ) : null}
                </div>

                <Button type="submit" disabled={save.isPending || !dirty}>
                    {save.isPending ? "Saving…" : "Save"}
                </Button>
            </form>
        </div>
    )
}
