"use client"

import { useState } from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, organizations } from "@/lib/api"
import { useAuthToken } from "@/stores/auth-store"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"

/**
 * An organization's settings.
 *
 * The name is shown and not editable. It is the address, so changing it would
 * break every link to the organization, and this version does not offer that. The
 * API refuses a rename for the same reason, so the field being read-only here is
 * the interface agreeing with the rule rather than a rule of its own.
 */
export function OrganizationSettings({
    organizationSlug,
}: {
    organizationSlug: string
}) {
    const token = useAuthToken()
    const queryClient = useQueryClient()
    const [description, setDescription] = useState<string | null>(null)
    const [errors, setErrors] = useState<Record<string, string>>({})

    const organization = useQuery({
        queryKey: ["organization", organizationSlug],
        queryFn: () => organizations.get(organizationSlug, { token }),
    })

    const save = useMutation({
        mutationFn: (value: string) =>
            organizations.update(
                organizationSlug,
                { description: value },
                token ?? ""
            ),
        onSuccess: async () => {
            setDescription(null)
            await queryClient.invalidateQueries({ queryKey: ["organization"] })
            toast.success("Saved.")
        },
        onError: (error) => {
            if (error instanceof ApiError) {
                setErrors(error.fieldErrors())
                if (error.fields.length === 0) {
                    toast.error(error.message)
                }
                return
            }

            toast.error("Could not save.")
        },
    })

    if (organization.isPending) {
        return (
            <div className="space-y-4">
                <Skeleton className="h-8 w-40" />
                <Skeleton className="h-32 w-full" />
            </div>
        )
    }

    if (organization.error) {
        return (
            <ErrorState
                error={organization.error}
                onRetry={() => void organization.refetch()}
            />
        )
    }

    const data = organization.data
    const value = description ?? data.description ?? ""

    return (
        <div className="space-y-8">
            <header className="space-y-2">
                <p className="text-sm text-muted-foreground">
                    {data.name}
                </p>
                <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                    Settings
                </h1>
            </header>

            <div className="space-y-1.5">
                <Label htmlFor="settings-name">Name</Label>
                <Input
                    id="settings-name"
                    value={data.name}
                    readOnly
                    disabled
                    aria-describedby="settings-name-note"
                />
                <p
                    id="settings-name-note"
                    className="text-xs text-muted-foreground"
                >
                    This is also the address, /o/{data.slug}. Renaming would
                    break every link to it, so it cannot be changed yet.
                </p>
            </div>

            <form
                className="space-y-4"
                onSubmit={(event) => {
                    event.preventDefault()
                    setErrors({})
                    save.mutate(value.trim())
                }}
            >
                <div className="space-y-1.5">
                    <Label htmlFor="settings-description">
                        What it does
                    </Label>
                    <Textarea
                        id="settings-description"
                        value={value}
                        onChange={(event) =>
                            setDescription(event.target.value)
                        }
                        rows={4}
                        maxLength={1000}
                        placeholder="One or two lines. This is what contributors read first."
                    />
                    {errors.description ? (
                        <p className="text-xs text-destructive">
                            {errors.description}
                        </p>
                    ) : (
                        <p className="text-xs text-muted-foreground">
                            {value.length} of 1000
                        </p>
                    )}
                </div>

                <Button
                    type="submit"
                    disabled={save.isPending || description === null}
                >
                    {save.isPending ? "Saving…" : "Save"}
                </Button>
            </form>
        </div>
    )
}
