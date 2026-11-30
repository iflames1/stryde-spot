"use client"

import Link from "next/link"
import { useRouter } from "next/navigation"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { auth, type OwnProfile } from "@/lib/api"
import { useAuthActions } from "@/stores/auth-store"
import { announceSessionEvent } from "@/lib/session-channel"
import { secondaryNavigation } from "@/lib/navigation"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import { Button } from "@/components/ui/button"
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuGroup,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"

/**
 * The signed-in controls.
 *
 * This is also the toggle for everything that is not a primary destination: Your
 * Strydes, Organizations and Projects moved here when the header was reduced to
 * the two surfaces a person uses every day. Keeping the list in
 * `lib/navigation.ts` means the menu cannot drift from wherever else it is shown.
 */
export function AccountMenu({ user }: { user: OwnProfile }) {
    const router = useRouter()
    const queryClient = useQueryClient()
    const { clear } = useAuthActions()

    const logout = useMutation({
        mutationFn: () => auth.logout(),
        onSettled: () => {
            // Cleared regardless of the answer: the intent was to sign out, and
            // holding a token after a failed logout would be worse than the
            // failure.
            clear()
            // Anything already fetched belonged to the session that just ended.
            queryClient.clear()
            announceSessionEvent({ kind: "signed-out" })
            router.push("/")
            toast.success("Signed out")
        },
    })

    const initials = user.display_name
        .split(" ")
        .map((part) => part[0])
        .join("")
        .slice(0, 2)
        .toUpperCase()

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon"
                        className="rounded-full"
                        aria-label="Your account"
                    />
                }
            >
                <Avatar className="size-7">
                    {user.avatar_url ? (
                        <AvatarImage src={user.avatar_url} alt="" />
                    ) : null}
                    <AvatarFallback className="text-xs">
                        {initials}
                    </AvatarFallback>
                </Avatar>
            </DropdownMenuTrigger>

            <DropdownMenuContent align="end" className="w-56">
                {/* Wrapped in a group because a base-ui group label has to have
                    one: ungrouped, it throws `MenuGroupContext is missing` and
                    takes the whole page down with it. */}
                <DropdownMenuGroup>
                    <DropdownMenuLabel className="font-normal">
                        <p className="text-sm font-medium">
                            {user.display_name}
                        </p>
                        <p className="text-xs text-muted-foreground">
                            @{user.handle}
                        </p>
                        {!user.email_verified && user.email ? (
                            <p className="mt-1 text-xs text-destructive">
                                Email not confirmed
                            </p>
                        ) : null}
                    </DropdownMenuLabel>
                </DropdownMenuGroup>

                <DropdownMenuSeparator />

                <DropdownMenuItem render={<Link href="/strydes/new" />}>
                    Post a Stryde
                </DropdownMenuItem>
                <DropdownMenuItem render={<Link href={`/u/${user.handle}`} />}>
                    Your profile
                </DropdownMenuItem>

                <DropdownMenuSeparator />

                {secondaryNavigation().map((item) => (
                    <DropdownMenuItem
                        key={item.href}
                        render={<Link href={item.href} />}
                    >
                        {item.label}
                    </DropdownMenuItem>
                ))}
                <DropdownMenuItem render={<Link href="/me/settings" />}>
                    Settings
                </DropdownMenuItem>

                <DropdownMenuSeparator />

                <DropdownMenuItem
                    variant="destructive"
                    // base-ui's menu item has no `onSelect`; the handler has to
                    // be `onClick`, or the click is swallowed and nothing
                    // happens.
                    onClick={() => logout.mutate()}
                >
                    Sign out
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    )
}
