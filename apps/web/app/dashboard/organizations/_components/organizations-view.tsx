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
import { EmptyState } from "@/components/states/empty"
import { Separator } from "@/components/ui/separator"
import type { OrganizationView } from "@/lib/api"

/**
 * Organizations the viewer belongs to, and their projects.
 *
 * This is where work starts: a Stryde belongs to a project, and a project
 * belongs to an organization, so nothing can be published until both exist.
 */
export function OrganizationsView() {
    const token = useAuthToken()

    const { data, isPending } = useQuery({
        queryKey: ["organizations", "mine"],
        queryFn: () => organizations.mine(token ?? ""),
        enabled: token !== null,
    })

    if (isPending) {
        return (
            <div className="mx-auto max-w-4xl space-y-6 px-4 py-10">
                <Skeleton className="h-8 w-48" />
                <Skeleton className="h-40 w-full" />
            </div>
        )
    }

    const items = data?.data ?? []

    return (
        <div className="mx-auto max-w-4xl space-y-8 px-4 py-10">
            <header className="space-y-1.5">
                <h1 className="text-2xl font-semibold tracking-tight">
                    Organizations
                </h1>
                <p className="text-sm text-muted-foreground">
                    Work is published by a project, and a project belongs to an
                    organization.
                </p>
            </header>

            <CreateOrganization />

            {items.length === 0 ? (
                <EmptyState
                    title="No organizations yet"
                    description="Create one to start publishing work."
                />
            ) : (
                <div className="space-y-4">
                    {items.map((organization) => (
                        <OrganizationCard
                            key={organization.id}
                            organization={organization}
                        />
                    ))}
                </div>
            )}
        </div>
    )
}

function CreateOrganization() {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const [name, setName] = useState("")

    const create = useMutation({
        mutationFn: () => organizations.create({ name }, token ?? ""),
        onSuccess: async () => {
            setName("")
            await queryClient.invalidateQueries({ queryKey: ["organizations"] })
            toast.success("Organization created.")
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
            className="flex flex-wrap items-end gap-2 rounded-lg border border-border p-4"
            onSubmit={(event) => {
                event.preventDefault()
                create.mutate()
            }}
        >
            <div className="min-w-48 flex-1 space-y-1.5">
                <Label htmlFor="organization-name">New organization</Label>
                <Input
                    id="organization-name"
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    placeholder="Acme Labs"
                    required
                    minLength={2}
                />
            </div>

            <Button
                type="submit"
                disabled={create.isPending || name.trim().length < 2}
            >
                {create.isPending ? "Creating…" : "Create"}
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
                        No projects yet.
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
                                        New work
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
                    New project
                </Label>
                <Input
                    id={`project-${organizationReference}`}
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    placeholder="Apollo"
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
