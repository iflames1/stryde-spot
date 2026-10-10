import { ButtonLink } from "@/components/ui/button-link"

/** A 404 that offers a way onward rather than only stating the problem. */
export default function NotFound() {
    return (
        <div className="mx-auto flex min-h-[calc(100svh-3.5rem)] max-w-md flex-col items-center justify-center gap-4 px-4 text-center">
            <div className="space-y-1.5">
                <h1 className="text-2xl font-semibold tracking-tight">
                    Nothing here
                </h1>
                <p className="text-sm text-muted-foreground">
                    That page does not exist, or you do not have access to it.
                </p>
            </div>

            <ButtonLink href="/strydes">Find Strydes</ButtonLink>
        </div>
    )
}
