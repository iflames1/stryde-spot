/**
 * Where the interface's navigation points.
 *
 * Two levels, and keeping them separate is the whole design:
 *
 * - **Primary** is the same everywhere, and signing in only ever *adds* to it.
 *   Losing "Find Strydes" and "Projects" the moment you sign in was the bug: the
 *   destinations you browse as a visitor are the ones you keep needing as a
 *   contributor, and hiding them made the product feel like it had changed into
 *   something else.
 * - **Context** appears only where it applies — inside an organization — and
 *   describes the place, not the product. That is what stops organization
 *   settings from competing with "Find Strydes" for attention.
 */

export type NavItem = {
    href: string
    label: string
    exact?: boolean
}

/**
 * The product's destinations.
 *
 * A visitor sees the two that need no account; a signed-in reader sees those and
 * two more, in the same order and the same position. Nothing moves.
 */
export function primaryNavigation(signedIn: boolean): NavItem[] {
    const base: NavItem[] = [
        { href: "/strydes", label: "Find Strydes" },
        { href: "/projects", label: "Projects" },
    ]

    if (!signedIn) return base

    return [
        ...base,
        { href: "/me", label: "Your Strydes" },
        { href: "/organizations", label: "Organizations" },
    ]
}

/** The organization slug in the path, or an empty string. */
export function organizationSegment(pathname: string): string {
    if (!pathname.startsWith("/o/")) return ""

    return pathname.slice("/o/".length).split("/")[0] ?? ""
}

/** The project slug in the path, or an empty string. */
export function projectSegment(pathname: string): string {
    const parts = pathname.split("/").filter(Boolean)
    // /o/{org}/{project}/…
    if (parts[0] !== "o" || parts.length < 3) return ""

    return parts[2]
}

/**
 * The pages of one organization.
 *
 * Secondary navigation, rendered under the primary one and only inside an
 * organization. `Overview` is exact because it is the prefix of its siblings: a
 * prefix test would leave it highlighted on Members and Settings.
 *
 * Membership and settings are behind a session, so a visitor is given no tabs at
 * all rather than links that bounce to sign-in.
 */
export function organizationNavigation(
    segment: string,
    signedIn: boolean
): NavItem[] {
    if (!signedIn) return []

    return [
        { href: `/o/${segment}`, label: "Overview", exact: true },
        { href: `/o/${segment}/members`, label: "Members" },
        { href: `/o/${segment}/settings`, label: "Settings" },
    ]
}

/**
 * The pages of one project.
 *
 * The second level of the same idea: inside a project, the tabs are the
 * project's pages, not the organization's. A reader on a project who clicks
 * "Overview" expects that project, so offering the organization's overview there
 * would be a tab that lies about where it goes.
 */
export function projectNavigation(
    segment: string,
    project: string,
    signedIn: boolean
): NavItem[] {
    const base = `/o/${segment}/${project}`

    if (!signedIn) return []

    return [
        { href: base, label: "Overview", exact: true },
        { href: `${base}/settings`, label: "Settings" },
    ]
}

/**
 * The navigation bar on a phone.
 *
 * The same four destinations as the header on desktop, in the same order, so a
 * reader who moves between phone and laptop does not have to relearn the map. A
 * visitor gets three; signing in adds the fourth.
 */
export function bottomNavigation(signedIn: boolean): NavItem[] {
    if (!signedIn) {
        return [
            { href: "/strydes", label: "Find Strydes" },
            { href: "/projects", label: "Projects" },
            { href: "/auth/sign-in", label: "Sign in" },
        ]
    }

    return [
        { href: "/strydes", label: "Find Strydes" },
        { href: "/projects", label: "Projects" },
        { href: "/me", label: "Your Strydes" },
        { href: "/organizations", label: "Organizations" },
    ]
}

/** Whether a destination is the page the reader is on. */
export function isActive(pathname: string, item: NavItem): boolean {
    if (item.exact) return pathname === item.href

    return pathname === item.href || pathname.startsWith(`${item.href}/`)
}
