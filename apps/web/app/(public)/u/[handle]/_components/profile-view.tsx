"use client"

import { useState } from "react"
import Link from "next/link"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError, auth, users } from "@/lib/api"
import { useAuthActions, useAuthToken, useAuthUser } from "@/stores/auth-store"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import {
    Dialog,
    DialogContent,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from "@/components/ui/dialog"
import { Skeleton } from "@/components/ui/skeleton"
import { ErrorState } from "@/components/states/error-state"
import { formatDate } from "@/lib/format"
import { Badge } from "@/components/ui/badge"
import { Globe2, LinkIcon } from "lucide-react"

export function ProfileView({ handle }: { handle: string }) {
    const token = useAuthToken()
    const ownUser = useAuthUser()
    const { setUser } = useAuthActions()
    const queryClient = useQueryClient()
    const [editing, setEditing] = useState(false)
    const { data, isPending, error, refetch } = useQuery({
        queryKey: ["profile", handle],
        queryFn: () => users.profile(handle),
    })

    const [displayName, setDisplayName] = useState("")
    const [bio, setBio] = useState("")
    const [website, setWebsite] = useState("")
    const [github, setGithub] = useState("")
    const [x, setX] = useState("")
    const [skills, setSkills] = useState("")
    const [otherLinks, setOtherLinks] = useState("")

    const openEditor = () => {
        if (!data) return
        setDisplayName(data.display_name)
        setBio(data.bio ?? "")
        setWebsite(data.website_url ?? "")
        setGithub(data.github_url ?? "")
        setX(data.x_url ?? "")
        setSkills(data.skills.join(", "))
        setOtherLinks(
            data.other_links
                .map((link) => `${link.label} | ${link.url}`)
                .join("\n")
        )
        setEditing(true)
    }

    const save = useMutation({
        mutationFn: () =>
            auth.updateMe(token ?? "", {
                display_name: displayName,
                bio,
                website_url: website || null,
                github_url: github || null,
                x_url: x || null,
                skills: skills
                    .split(",")
                    .map((skill) => skill.trim())
                    .filter(Boolean),
                other_links: otherLinks
                    .split("\n")
                    .map((line) => line.split("|").map((part) => part.trim()))
                    .filter(([label, url]) => Boolean(label && url))
                    .map(([label, url]) => ({ label, url })),
            }),
        onSuccess: async (updated) => {
            setUser(updated)
            await queryClient.invalidateQueries({ queryKey: ["profile"] })
            setEditing(false)
            toast.success("Profile saved.")
        },
        onError: (error) =>
            toast.error(
                error instanceof ApiError
                    ? error.message
                    : "Could not save profile."
            ),
    })

    if (isPending) {
        return (
            <div className="space-y-6">
                <Skeleton className="h-28 w-full" />
                <Skeleton className="h-40 w-full" />
            </div>
        )
    }
    if (error)
        return <ErrorState error={error} onRetry={() => void refetch()} />

    const isOwner = ownUser?.handle === data.handle
    const initials = data.display_name
        .split(" ")
        .map((part) => part[0])
        .join("")
        .slice(0, 2)
        .toUpperCase()

    return (
        <div className="min-w-0 space-y-8 sm:space-y-10">
            <header className="space-y-5 rounded-xl border border-border p-4 sm:p-6">
                <div className="flex items-start justify-between gap-3 sm:gap-5">
                    <div className="flex min-w-0 items-center gap-3 sm:gap-5">
                        <Avatar className="size-16 sm:size-20">
                            {data.avatar_url ? (
                                <AvatarImage src={data.avatar_url} alt="" />
                            ) : null}
                            <AvatarFallback className="text-lg sm:text-xl">
                                {initials}
                            </AvatarFallback>
                        </Avatar>
                        <div className="min-w-0">
                            <h1 className="text-xl font-semibold tracking-tight break-words sm:text-2xl">
                                {data.display_name}
                            </h1>
                            <p className="text-sm break-all text-muted-foreground">
                                @{data.handle}
                            </p>
                        </div>
                    </div>
                    {isOwner ? (
                        <Button
                            size="sm"
                            variant="outline"
                            className="shrink-0"
                            onClick={openEditor}
                        >
                            Edit profile
                        </Button>
                    ) : null}
                </div>

                {data.bio ? (
                    <p className="max-w-3xl text-sm whitespace-pre-wrap text-muted-foreground">
                        {data.bio}
                    </p>
                ) : null}

                <div className="flex flex-wrap gap-2">
                    {data.website_url ? (
                        <ProfileLink
                            href={data.website_url}
                            label="Website"
                            icon={
                                <Globe2
                                    aria-hidden="true"
                                    className="size-4 shrink-0"
                                />
                            }
                        />
                    ) : null}
                    {data.github_url ? (
                        <ProfileLink
                            href={data.github_url}
                            label="GitHub"
                            icon={<GithubBrandIcon />}
                        />
                    ) : null}
                    {data.x_url ? (
                        <ProfileLink
                            href={data.x_url}
                            label="X"
                            icon={<XBrandIcon />}
                        />
                    ) : null}
                    {data.other_links.map((link) => (
                        <ProfileLink
                            key={`${link.label}:${link.url}`}
                            href={link.url}
                            label={link.label}
                            icon={
                                <LinkIcon
                                    aria-hidden="true"
                                    className="size-4 shrink-0"
                                />
                            }
                        />
                    ))}
                </div>

                <p className="text-xs text-muted-foreground">
                    Joined {formatDate(data.created_at)}
                </p>
            </header>

            <div className="min-w-0 space-y-8">
                <section className="grid grid-cols-3 gap-2 sm:gap-3">
                    <Stat
                        value={data.completed_strydes}
                        label="Completed Strydes"
                    />
                    <Stat
                        value={data.organizations_worked_with}
                        label="Organizations"
                    />
                    <Stat
                        value={data.approved_contributions}
                        label="Contributions"
                    />
                </section>

                <section className="space-y-3">
                    <h2 className="text-lg font-semibold">
                        Skills and expertise
                    </h2>
                    {data.skills.length > 0 ? (
                        <div className="flex flex-wrap gap-2">
                            {data.skills.map((skill) => (
                                <Badge key={skill} variant="outline">
                                    {skill}
                                </Badge>
                            ))}
                        </div>
                    ) : (
                        <p className="text-sm text-muted-foreground">
                            No skills have been added yet.
                        </p>
                    )}
                </section>

                <section className="space-y-3">
                    <h2 className="text-lg font-semibold">
                        Contribution history
                    </h2>
                    {data.contribution_history.length === 0 ? (
                        <p className="text-sm text-muted-foreground">
                            No completed contributions yet.
                        </p>
                    ) : (
                        <div className="divide-y divide-border border-y border-border">
                            {data.contribution_history.map((item) => (
                                <Link
                                    key={item.stryde_path}
                                    href={`/strydes/${item.stryde_path}`}
                                    className="flex min-w-0 flex-col gap-1 py-4 hover:text-foreground sm:flex-row sm:items-center sm:justify-between sm:gap-4"
                                >
                                    <div className="min-w-0">
                                        <p className="text-sm font-medium break-words text-foreground">
                                            {item.title}
                                        </p>
                                        <p className="text-xs break-words text-muted-foreground">
                                            {item.organization_name}
                                        </p>
                                    </div>
                                    {item.completed_at ? (
                                        <p className="text-xs text-muted-foreground sm:shrink-0">
                                            {formatDate(item.completed_at)}
                                        </p>
                                    ) : null}
                                </Link>
                            ))}
                        </div>
                    )}
                </section>
            </div>

            <Dialog open={editing} onOpenChange={setEditing}>
                <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-lg">
                    <DialogHeader>
                        <DialogTitle>Edit public profile</DialogTitle>
                    </DialogHeader>
                    <div className="space-y-4">
                        <Field label="Display name">
                            <Input
                                value={displayName}
                                onChange={(event) =>
                                    setDisplayName(event.target.value)
                                }
                            />
                        </Field>
                        <Field label="Bio">
                            <Textarea
                                value={bio}
                                onChange={(event) => setBio(event.target.value)}
                                rows={4}
                            />
                        </Field>
                        <Field label="Website">
                            <Input
                                value={website}
                                onChange={(event) =>
                                    setWebsite(event.target.value)
                                }
                                placeholder="https://"
                            />
                        </Field>
                        <Field label="GitHub">
                            <Input
                                value={github}
                                onChange={(event) =>
                                    setGithub(event.target.value)
                                }
                                placeholder="https://github.com/…"
                            />
                        </Field>
                        <Field label="X">
                            <Input
                                value={x}
                                onChange={(event) => setX(event.target.value)}
                                placeholder="https://x.com/…"
                            />
                        </Field>
                        <Field label="Skills">
                            <Input
                                value={skills}
                                onChange={(event) =>
                                    setSkills(event.target.value)
                                }
                                placeholder="Design, Rust, Research"
                            />
                        </Field>
                        <Field label="Other links">
                            <Textarea
                                value={otherLinks}
                                onChange={(event) =>
                                    setOtherLinks(event.target.value)
                                }
                                placeholder={
                                    "Blog | https://example.com\nMastodon | https://…"
                                }
                                rows={3}
                            />
                            <p className="text-xs text-muted-foreground">
                                One link per line, formatted as “Label | URL”.
                            </p>
                        </Field>
                    </div>
                    <DialogFooter>
                        <Button
                            variant="ghost"
                            onClick={() => setEditing(false)}
                        >
                            Cancel
                        </Button>
                        <Button
                            onClick={() => save.mutate()}
                            disabled={save.isPending}
                        >
                            {save.isPending ? "Saving…" : "Save profile"}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </div>
    )
}

function Stat({ value, label }: { value: number; label: string }) {
    return (
        <div className="min-w-0 rounded-lg border border-border p-2.5 sm:p-4">
            <p className="text-lg font-semibold sm:text-xl">{value}</p>
            <p className="text-[11px] leading-tight text-muted-foreground sm:text-xs">
                {label}
            </p>
        </div>
    )
}

function ProfileLink({
    href,
    label,
    icon,
}: {
    href: string
    label: string
    icon: React.ReactNode
}) {
    return (
        <a
            className="inline-flex min-h-10 max-w-full items-center gap-2 rounded-md border border-border px-3 text-sm hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
            href={href}
            target="_blank"
            rel="noreferrer"
        >
            {icon}
            <span className="truncate">{label}</span>
        </a>
    )
}

function XBrandIcon() {
    return (
        <svg
            aria-hidden="true"
            className="size-4 shrink-0 fill-current"
            viewBox="0 0 24 24"
        >
            <path d="M18.901 1.153h3.68L14.54 11.004 24 22.847h-7.406l-5.8-7.583-6.64 7.583H.472l8.6-9.83L0 1.154h7.594l5.243 6.932zm-1.29 19.61h2.039L6.486 3.127H4.298z" />
        </svg>
    )
}

function GithubBrandIcon() {
    return (
        <svg
            aria-hidden="true"
            className="size-4 shrink-0 fill-current"
            viewBox="0 0 24 24"
        >
            <path d="M12 .297a12 12 0 0 0-3.797 23.382c.6.112.82-.258.82-.577v-2.234c-3.338.726-4.043-1.416-4.043-1.416-.546-1.387-1.333-1.757-1.333-1.757-1.09-.745.083-.729.083-.729 1.205.084 1.84 1.237 1.84 1.237 1.07 1.835 2.807 1.305 3.492.998.108-.776.418-1.305.762-1.605-2.665-.3-5.467-1.334-5.467-5.931 0-1.31.469-2.381 1.236-3.221-.124-.303-.536-1.524.117-3.176 0 0 1.008-.322 3.301 1.23a11.5 11.5 0 0 1 6.006 0c2.292-1.552 3.3-1.23 3.3-1.23.654 1.653.243 2.874.12 3.176.77.84 1.235 1.911 1.235 3.221 0 4.609-2.807 5.628-5.479 5.921.43.372.823 1.102.823 2.222v3.293c0 .32.216.694.825.576A12.001 12.001 0 0 0 12 .297" />
        </svg>
    )
}

function Field({
    label,
    children,
}: {
    label: string
    children: React.ReactNode
}) {
    return (
        <div className="space-y-1.5">
            <Label>{label}</Label>
            {children}
        </div>
    )
}
