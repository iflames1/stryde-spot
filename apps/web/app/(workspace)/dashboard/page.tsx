import type { Metadata } from "next"
import { RequireAuth } from "@/lib/auth-guard"
import { DashboardOverview } from "./_components/dashboard-overview"

export const metadata: Metadata = {
    title: "Dashboard",
}

export default function DashboardPage() {
    return (
        <RequireAuth>
            <DashboardOverview />
        </RequireAuth>
    )
}
