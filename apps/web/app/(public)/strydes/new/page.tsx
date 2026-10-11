import type { Metadata } from "next"
import { RequireAuth } from "@/lib/auth-guard"
import { ChooseProject } from "./_components/choose-project"

export const metadata: Metadata = {
    title: "Post a Stryde",
}

/**
 * Posting a Stryde when you did not start from a project.
 *
 * A Stryde is always published against a project, so the action belongs on the
 * project page, and that is where it is offered. This route exists so the global
 * "Post a Stryde" entry point still works: it asks which project, then sends you
 * to that project's own form.
 *
 * Deliberately a chooser rather than the form. It is the only place a project has
 * to be picked, it is reached only when the creator did not start from one, and
 * the form itself stays free of the choice.
 */
export default function NewStrydePage() {
    return (
        <RequireAuth>
            <div className="mx-auto max-w-2xl px-4 py-12">
                <ChooseProject />
            </div>
        </RequireAuth>
    )
}
