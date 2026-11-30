/**
 * Where the interface's navigation points.
 *
 * Two levels, and keeping them separate is the whole design:
 *
 * - **Primary** is short. It holds the two things a person does repeatedly: check
 *   where they stand, and look for something to take on. Everything else is
 *   reachable, but not from here — a navigation bar that lists every surface makes
 *   the two that matter compete with the six that do not.
 * - **Context** appears only where it applies — inside an organization — and
 *   describes the place, not the product. That is what stops organization
 *   settings from competing with "Strydes" for attention.
 *
 * The destinations that left the primary list did not disappear. Projects, Your
 * Strydes and Organizations live in the account menu, which is the toggle a
 * signed-in reader opens when they want the rest.
 */

export type NavItem = {
    href: string
    label: string
    exact?: boolean
}

/**
 * The product's primary destinations.
 *
 * A visitor gets the one that needs no account. Signing in adds the dashboard,
 * which is the answer to "what is waiting on me" and the reason to open the
 * product at all. Nothing moves position.
 */
export function primaryNavigation(signedIn: boolean): NavItem[] {
    if (!signedIn) {
        return [{ href: "/strydes", label: "Strydes" }]
    }

    return [
        { href: "/dashboard", label: "Dashboard", exact: true },
        { href: "/strydes", label: "Strydes" },
    ]
}

/**
 * The destinations that are useful but not primary.
 *
 * Rendered in the account menu rather than the header. Kept here so the menu and
 * any future surface agree about where they point.
 */
export function secondaryNavigation(): NavItem[] {
    return [
        { href: "/me", label: "Your Strydes" },
        { href: "/organizations", label: "Organizations" },
        { href: "/projects", label: "Projects" },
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

    // `members` and `settings` are the organization's own pages. Read as a
    // project slug they put a project's breadcrumb and tabs on the organization's
    // screen, pointing at "Overview" of a project that does not exist.
    if (ORGANIZATION_SEGMENTS.has(parts[2])) return ""

    return parts[2]
}

/** The segment names that belong to an organization rather than a project. */
const ORGANIZATION_SEGMENTS = new Set(["members", "settings"])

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
 * The same destinations as the header on desktop, in the same order, so a reader
 * who moves between phone and laptop does not have to relearn the map. A visitor
 * gets the listings and a way in; signing in swaps the way in for the dashboard.
 * Everything else is a tap away in the account menu, which the header shows at
 * every width.
 */
export function bottomNavigation(signedIn: boolean): NavItem[] {
    if (!signedIn) {
        return [
            { href: "/strydes", label: "Strydes" },
            { href: "/auth/sign-in", label: "Sign in" },
        ]
    }

    return [
        { href: "/dashboard", label: "Dashboard", exact: true },
        { href: "/strydes", label: "Strydes" },
    ]
}

/** Whether a destination is the page the reader is on. */
export function isActive(pathname: string, item: NavItem): boolean {
    if (item.exact) return pathname === item.href

    return pathname === item.href || pathname.startsWith(`${item.href}/`)
}
