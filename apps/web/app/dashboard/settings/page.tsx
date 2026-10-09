import type { Metadata } from "next"
import { RequireAuth } from "@/lib/auth-guard"
import { SettingsView } from "./_components/settings-view"

export const metadata: Metadata = {
    title: "Settings",
}

export default function SettingsPage() {
    return (
        <RequireAuth>
            <SettingsView />
        </RequireAuth>
    )
}
