"use client"

import Link from "next/link"
import { useState } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, organizations, projects } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Skeleton } from "@/components/ui/skeleton"
import { Separator } from "@/components/ui/separator"
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from "@/components/ui/dialog"
import type { OrganizationView } from "@/lib/api"
import { useMyOrganizations } from "@/lib/queries/organizations"

/**
 * Organizations the viewer belongs to, and their projects.
 *
 * This is where publishing starts: a Stryde belongs to a project, and a project
 * belongs to an organization, so nothing can be published until both exist. With
 * no organization yet, the page is the explanation and the form rather than an
 * empty list with a form above it.
 */
export function OrganizationsView() {
    const { data: organizations, isPending } = useMyOrganizations()
    const [creating, setCreating] = useState(false)

    if (isPending) {
        return (
            <div className="mx-auto max-w-3xl space-y-6 px-4 py-10">
                <Skeleton className="h-8 w-48" />
                <Skeleton className="h-40 w-full" />
            </div>
        )
    }

    const items = organizations ?? []

    if (items.length === 0) {
        return (
            <div className="mx-auto max-w-xl px-4 py-16">
                <h1 className="text-2xl font-semibold tracking-tight">
                    Create your first organization
                </h1>

                <p className="mt-3 max-w-prose text-sm leading-relaxed text-muted-foreground">
                    Organizations are who publishes Strydes. Each one holds
                    projects, and every Stryde is posted against a project,
                    which is what lets work be tracked and rewards funded per
                    team.
                </p>

                <div className="mt-8">
                    <OrganizationForm
                        submitLabel="Create organization"
                        onCreated={() => undefined}
                    />
                </div>
            </div>
        )
    }

    return (
        <div className="mx-auto max-w-3xl space-y-8 px-4 py-10">
            <header className="flex flex-wrap items-center justify-between gap-4">
                <h1 className="text-2xl font-semibold tracking-tight">
                    Organizations
                </h1>

                <Button variant="outline" onClick={() => setCreating(true)}>
                    New organization
                </Button>
            </header>

            <div className="space-y-4">
                {items.map((organization) => (
                    <OrganizationCard
                        key={organization.id}
                        organization={organization}
                    />
                ))}
            </div>

            <Dialog open={creating} onOpenChange={setCreating}>
                <DialogContent className="sm:max-w-md">
                    <DialogHeader>
                        <DialogTitle>New organization</DialogTitle>
                        <DialogDescription>
                            Projects and Strydes you publish will belong to it.
                        </DialogDescription>
                    </DialogHeader>

                    <OrganizationForm
                        submitLabel="Create organization"
                        onCreated={() => setCreating(false)}
                    />
                </DialogContent>
            </Dialog>
        </div>
    )
}

function OrganizationForm({
    submitLabel,
    onCreated,
}: {
    submitLabel: string
    onCreated: () => void
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const [name, setName] = useState("")

    const create = useMutation({
        mutationFn: () =>
            organizations.create({ name: name.trim() }, token ?? ""),
        onSuccess: async () => {
            setName("")
            await queryClient.invalidateQueries({ queryKey: ["organizations"] })
            toast.success("Organization created.")
            onCreated()
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not create it."
            )
        },
    })

    return (
        <form
            className="space-y-2"
            onSubmit={(event) => {
                event.preventDefault()
                create.mutate()
            }}
        >
            <Label htmlFor="organization-name">Organization name</Label>

            <Input
                id="organization-name"
                value={name}
                onChange={(event) => setName(event.target.value)}
                autoComplete="organization"
                required
                minLength={2}
            />

            <Button
                type="submit"
                className="mt-2 w-full sm:w-auto"
                disabled={create.isPending || name.trim().length < 2}
            >
                {create.isPending ? "Creating…" : submitLabel}
            </Button>
        </form>
    )
}

function OrganizationCard({
    organization,
}: {
    organization: OrganizationView
}) {
    const token = useAuthToken()

    const { data } = useQuery({
        queryKey: ["organization", organization.slug, "projects", "mine"],
        queryFn: () =>
            projects.list({ organization: organization.id, limit: 50 }),
        enabled: token !== null,
    })

    const canAdminister =
        organization.viewer_role === "owner" ||
        organization.viewer_role === "admin"

    return (
        <section className="space-y-4 rounded-lg border border-border p-4">
            <div className="flex items-start justify-between gap-4">
                <div>
                    <h2 className="text-sm font-medium">{organization.name}</h2>
                    <p className="text-xs text-muted-foreground">
                        {organization.viewer_role ?? "member"} ·{" "}
                        <Link
                            href={`/o/${organization.slug}`}
                            className="hover:underline"
                        >
                            public page
                        </Link>
                    </p>
                </div>
            </div>

            <Separator />

            <div className="space-y-2">
                <p className="text-xs tracking-wide text-muted-foreground uppercase">
                    Projects
                </p>

                {data?.data.length === 0 ? (
                    <p className="text-sm text-muted-foreground">
                        A project groups the Strydes one team is running. None
                        yet.
                    </p>
                ) : (
                    <ul className="space-y-1.5">
                        {data?.data.map((project) => (
                            <li
                                key={project.id}
                                className="flex items-center justify-between gap-4"
                            >
                                <Link
                                    href={`/projects/${project.id}`}
                                    className="text-sm hover:underline"
                                >
                                    {project.name}
                                </Link>

                                {canAdminister ? (
                                    <Button
                                        render={
                                            <Link
                                                href={`/strydes/new?project=${project.id}`}
                                            />
                                        }
                                        variant="ghost"
                                        size="sm"
                                    >
                                        New Stryde
                                    </Button>
                                ) : null}
                            </li>
                        ))}
                    </ul>
                )}
            </div>

            {canAdminister ? (
                <CreateProject organizationReference={organization.slug} />
            ) : null}
        </section>
    )
}

function CreateProject({
    organizationReference,
}: {
    organizationReference: string
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const [name, setName] = useState("")

    const create = useMutation({
        mutationFn: () =>
            projects.create(organizationReference, { name }, token ?? ""),
        onSuccess: async () => {
            setName("")
            await queryClient.invalidateQueries({ queryKey: ["organization"] })
            toast.success("Project created.")
        },
        onError: (error) => {
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not create it."
            )
        },
    })

    return (
        <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(event) => {
                event.preventDefault()
                create.mutate()
            }}
        >
            <div className="min-w-40 flex-1 space-y-1.5">
                <Label htmlFor={`project-${organizationReference}`}>
                    Project name
                </Label>
                <Input
                    id={`project-${organizationReference}`}
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    required
                    minLength={2}
                />
            </div>

            <Button
                type="submit"
                variant="outline"
                disabled={create.isPending || name.trim().length < 2}
            >
                {create.isPending ? "Creating…" : "Add project"}
            </Button>
        </form>
    )
}
