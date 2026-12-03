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
        <div className="grid gap-8 lg:grid-cols-[280px_minmax(0,1fr)]">
            <aside className="space-y-5">
                <Avatar className="size-24">
                    {data.avatar_url ? (
                        <AvatarImage src={data.avatar_url} alt="" />
                    ) : null}
                    <AvatarFallback className="text-xl">
                        {initials}
                    </AvatarFallback>
                </Avatar>
                <div>
                    <h1 className="text-2xl font-semibold tracking-tight">
                        {data.display_name}
                    </h1>
                    <p className="text-sm text-muted-foreground">
                        @{data.handle}
                    </p>
                </div>
                {data.bio ? (
                    <p className="text-sm whitespace-pre-wrap text-muted-foreground">
                        {data.bio}
                    </p>
                ) : null}
                <div className="space-y-2 text-sm">
                    {data.website_url ? (
                        <a
                            className="flex items-center gap-2 hover:underline"
                            href={data.website_url}
                            target="_blank"
                            rel="noreferrer"
                        >
                            <Globe2 className="size-4" /> Website
                        </a>
                    ) : null}
                    {data.github_url ? (
                        <a
                            className="flex items-center gap-2 hover:underline"
                            href={data.github_url}
                            target="_blank"
                            rel="noreferrer"
                        >
                            <LinkIcon className="size-4" /> GitHub
                        </a>
                    ) : null}
                    {data.x_url ? (
                        <a
                            className="flex items-center gap-2 hover:underline"
                            href={data.x_url}
                            target="_blank"
                            rel="noreferrer"
                        >
                            <LinkIcon className="size-4" /> X
                        </a>
                    ) : null}
                    {data.other_links.map((link) => (
                        <a
                            key={`${link.label}:${link.url}`}
                            className="flex items-center gap-2 hover:underline"
                            href={link.url}
                            target="_blank"
                            rel="noreferrer"
                        >
                            <LinkIcon className="size-4" /> {link.label}
                        </a>
                    ))}
                </div>
                {isOwner ? (
                    <Button size="sm" variant="outline" onClick={openEditor}>
                        Edit profile
                    </Button>
                ) : null}
                <p className="text-xs text-muted-foreground">
                    Joined {formatDate(data.created_at)}
                </p>
            </aside>

            <div className="min-w-0 space-y-8">
                <section className="grid grid-cols-3 gap-3">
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
                                <span
                                    key={skill}
                                    className="rounded-full border border-border px-3 py-1 text-sm"
                                >
                                    {skill}
                                </span>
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
                                    className="flex items-baseline justify-between gap-4 py-4 hover:text-foreground"
                                >
                                    <div>
                                        <p className="text-sm font-medium text-foreground">
                                            {item.title}
                                        </p>
                                        <p className="text-xs text-muted-foreground">
                                            {item.organization_name}
                                        </p>
                                    </div>
                                    {item.completed_at ? (
                                        <p className="shrink-0 text-xs text-muted-foreground">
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
                <DialogContent>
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
        <div className="rounded-lg border border-border p-4">
            <p className="text-xl font-semibold">{value}</p>
            <p className="text-xs text-muted-foreground">{label}</p>
        </div>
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
