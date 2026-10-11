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
                        Publish a Stryde
                    </h1>
                </header>

                <Suspense fallback={<Skeleton className="h-96 w-full" />}>
                    <CreateStrydeForm />
                </Suspense>
            </div>
        </RequireAuth>
    )
}
