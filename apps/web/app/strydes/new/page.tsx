import type { Metadata } from "next"
import { Suspense } from "react"
import { RequireAuth } from "@/lib/auth-guard"
import { CreateStrydeForm } from "./_components/create-stryde-form"
import { Skeleton } from "@/components/ui/skeleton"

export const metadata: Metadata = {
    title: "Publish work",
}

export default function NewStrydePage() {
    return (
        <RequireAuth>
            <div className="mx-auto max-w-2xl px-4 py-10">
                <header className="mb-8 space-y-1.5">
                    <h1 className="text-2xl font-semibold tracking-tight">
                        Publish work
                    </h1>
                    <p className="text-sm text-muted-foreground">
                        It stays a draft until you publish it, and only a draft
                        can be edited.
                    </p>
                </header>

                <Suspense fallback={<Skeleton className="h-96 w-full" />}>
                    <CreateStrydeForm />
                </Suspense>
            </div>
        </RequireAuth>
    )
}
