"use client"

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { useState } from "react"
import { ApiError, organizations, type OrgRole } from "@/lib/api"
import { useAuthToken, useAuthUser } from "@/stores/auth-store"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import { Button } from "@/components/ui/button"
import { Badge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"
import { EmptyState } from "@/components/states/empty"

const ROLES: OrgRole[] = ["owner", "admin", "member"]

/**
 * Who is in an organization, and what they may do.
 *
 * Adding and removing are here because the API already exposes them and a member
 * list nobody can act on is a dead end. There are no invitations yet: an add
 * needs an existing StrydeSpot handle, and somebody without an account has to
 * make one first. That is a real limitation rather than a hidden one, and it is
 * stated on the form.
 */
export function MembersView({ organizationSlug }: { organizationSlug: string }) {
    const token = useAuthToken()
    const viewer = useAuthUser()
    const queryClient = useQueryClient()
    const [handle, setHandle] = useState("")
    const [role, setRole] = useState<OrgRole>("member")

    const organization = useQuery({
        queryKey: ["organization", organizationSlug],
        queryFn: () => organizations.get(organizationSlug, { token }),
    })

    const members = useQuery({
        queryKey: ["organization", organizationSlug, "members"],
        queryFn: () => organizations.members(organizationSlug, token ?? ""),
        enabled: token !== null,
    })

    const canAdminister =
        organization.data?.viewer_role === "owner" ||
        organization.data?.viewer_role === "admin"

    const add = useMutation({
        mutationFn: () =>
            organizations.addMember(
                organizationSlug,
                handle.trim(),
                role,
                token ?? ""
            ),
        onSuccess: async () => {
            setHandle("")
            await queryClient.invalidateQueries({
                queryKey: ["organization", organizationSlug, "members"],
            })
            toast.success("Added.")
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not add them."
            ),
    })

    const change = useMutation({
        mutationFn: (input: { userId: string; role: OrgRole }) =>
            organizations.changeRole(
                organizationSlug,
                input.userId,
                input.role,
                token ?? ""
            ),
        onSuccess: async () => {
            await queryClient.invalidateQueries({
                queryKey: ["organization", organizationSlug, "members"],
            })
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not change the role."
            ),
    })

    const remove = useMutation({
        mutationFn: (userId: string) =>
            organizations.removeMember(
                organizationSlug,
                userId,
                token ?? ""
            ),
        onSuccess: async () => {
            await queryClient.invalidateQueries({
                queryKey: ["organization", organizationSlug, "members"],
            })
            toast.success("Removed.")
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not remove them."
            ),
    })

    if (members.isPending) {
        return (
            <div className="space-y-3">
                <Skeleton className="h-8 w-40" />
                {Array.from({ length: 3 }).map((_, index) => (
                    <Skeleton key={index} className="h-16 w-full" />
                ))}
            </div>
        )
    }

    if (members.error) {
        return (
            <ErrorState
                error={members.error}
                onRetry={() => void members.refetch()}
            />
        )
    }

    const items = members.data ?? []

    return (
        <div className="space-y-8">
            <header className="space-y-2">
                <p className="text-sm text-muted-foreground">
                    {organization.data?.name ?? "Organization"}
                </p>
                <h1 className="text-2xl font-semibold tracking-[-0.02em]">
                    Members
                </h1>
                <p className="max-w-[65ch] text-sm text-muted-foreground">
                    Anyone here can review submissions and manage the Strydes
                    of this organization, within what their role allows.
                </p>
            </header>

            {items.length === 0 ? (
                <EmptyState title="No members to show" />
            ) : (
                <ul className="divide-y divide-border rounded-xl border border-border">
                    {items.map((member) => {
                        const isSelf = member.user_id === viewer?.id
                        const owners = items.filter(
                            (candidate) => candidate.role === "owner"
                        ).length
                        // An organization with no owner can never be administered
                        // again, so the last one is not removable or demotable.
                        const lastOwner =
                            member.role === "owner" && owners === 1

                        return (
                            <li
                                key={member.user_id}
                                className="flex flex-wrap items-center gap-3 p-4"
                            >
                                <Avatar className="size-9">
                                    {member.avatar_url ? (
                                        <AvatarImage
                                            src={member.avatar_url}
                                            alt=""
                                        />
                                    ) : null}
                                    <AvatarFallback className="text-xs">
                                        {initials(member.display_name)}
                                    </AvatarFallback>
                                </Avatar>

                                <div className="min-w-0 flex-1">
                                    <p className="text-sm font-medium">
                                        {member.display_name}
                                        {isSelf ? (
                                            <span className="ml-2 text-xs font-normal text-muted-foreground">
                                                you
                                            </span>
                                        ) : null}
                                    </p>
                                    <p className="truncate text-sm text-muted-foreground">
                                        @{member.handle}
                                    </p>
                                </div>

                                {canAdminister && !lastOwner ? (
                                    <div className="flex items-center gap-2">
                                        <Select
                                            value={member.role}
                                            onValueChange={(next) =>
                                                change.mutate({
                                                    userId: member.user_id,
                                                    role: (next ??
                                                        "member") as OrgRole,
                                                })
                                            }
                                        >
                                            <SelectTrigger
                                                className="w-32"
                                                aria-label={`Role for ${member.display_name}`}
                                            >
                                                <SelectValue>
                                                    {(value) =>
                                                        cap(String(value))
                                                    }
                                                </SelectValue>
                                            </SelectTrigger>
                                            <SelectContent>
                                                {ROLES.map((candidate) => (
                                                    <SelectItem
                                                        key={candidate}
                                                        value={candidate}
                                                    >
                                                        {cap(candidate)}
                                                    </SelectItem>
                                                ))}
                                            </SelectContent>
                                        </Select>

                                        <Button
                                            variant="ghost"
                                            size="sm"
                                            disabled={remove.isPending}
                                            onClick={() =>
                                                remove.mutate(member.user_id)
                                            }
                                        >
                                            Remove
                                        </Button>
                                    </div>
                                ) : (
                                    <Badge
                                        variant="secondary"
                                        className="capitalize"
                                    >
                                        {member.role}
                                        {lastOwner ? " · the only one" : ""}
                                    </Badge>
                                )}
                            </li>
                        )
                    })}
                </ul>
            )}

            {canAdminister ? (
                <section className="space-y-4 rounded-xl border border-border p-5">
                    <div className="space-y-1">
                        <h2 className="text-sm font-medium">Add someone</h2>
                        <p className="text-sm text-muted-foreground">
                            They need a StrydeSpot account already. Invitations
                            for people without one are not built yet.
                        </p>
                    </div>

                    <form
                        className="flex flex-wrap items-end gap-3"
                        onSubmit={(event) => {
                            event.preventDefault()
                            add.mutate()
                        }}
                    >
                        <div className="min-w-48 flex-1 space-y-1.5">
                            <Label htmlFor="member-handle">Their handle</Label>
                            <Input
                                id="member-handle"
                                value={handle}
                                onChange={(event) =>
                                    setHandle(event.target.value)
                                }
                                placeholder="without the @"
                                required
                            />
                        </div>

                        <div className="space-y-1.5">
                            <Label htmlFor="member-role">Role</Label>
                            <Select
                                value={role}
                                onValueChange={(next) =>
                                    setRole((next ?? "member") as OrgRole)
                                }
                            >
                                <SelectTrigger
                                    id="member-role"
                                    className="w-32"
                                >
                                    <SelectValue>
                                        {(value) => cap(String(value))}
                                    </SelectValue>
                                </SelectTrigger>
                                <SelectContent>
                                    {ROLES.map((candidate) => (
                                        <SelectItem
                                            key={candidate}
                                            value={candidate}
                                        >
                                            {cap(candidate)}
                                        </SelectItem>
                                    ))}
                                </SelectContent>
                            </Select>
                        </div>

                        <Button
                            type="submit"
                            disabled={add.isPending || handle.trim() === ""}
                        >
                            {add.isPending ? "Adding…" : "Add"}
                        </Button>
                    </form>
                </section>
            ) : null}
        </div>
    )
}

function initials(name: string): string {
    return name
        .split(" ")
        .map((part) => part[0])
        .join("")
        .slice(0, 2)
        .toUpperCase()
}

function cap(value: string): string {
    return value.charAt(0).toUpperCase() + value.slice(1)
}
