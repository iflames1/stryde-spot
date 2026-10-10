import type { Metadata } from "next"
import { RequireAuth } from "@/lib/auth-guard"
import { DashboardView } from "./_components/dashboard-view"

export const metadata: Metadata = {
    title: "Your Strydes",
}

export default function DashboardPage() {
    return (
        <RequireAuth>
            <DashboardView />
        </RequireAuth>
    )
}
