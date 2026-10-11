import type { Metadata } from "next"
import { RequireAuth } from "@/lib/auth-guard"
import { OrganizationsView } from "./_components/organizations-view"

export const metadata: Metadata = {
    title: "Organizations",
}

export default function OrganizationsPage() {
    return (
        <RequireAuth>
            <OrganizationsView />
        </RequireAuth>
    )
}
