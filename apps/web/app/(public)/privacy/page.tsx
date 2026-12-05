import type { Metadata } from "next"
import { LegalPage, LegalSection } from "@/components/legal/legal-page"

export const metadata: Metadata = {
    title: "Privacy Policy",
    description:
        "How StrydeSpot collects, uses, and protects the personal information of visitors, contributors, and organizations.",
}

const PRIVACY_CONTACT = "support@strydespot.hiflames.dev"

const sections = [
    {
        id: "overview",
        title: "Overview",
        lede: "Who this policy covers, and what StrydeSpot is.",
    },
    {
        id: "information-we-collect",
        title: "Information we collect",
        lede: "Account details, activity, and technical information.",
    },
    {
        id: "how-we-use-information",
        title: "How we use your information",
    },
    {
        id: "authentication",
        title: "Google and third-party authentication",
    },
    {
        id: "sharing-between-contributors-and-organizations",
        title: "How information is shared on the platform",
    },
    {
        id: "public-profiles",
        title: "Public profiles and your choices",
    },
    {
        id: "stryde-visibility",
        title: "Stryde visibility and access restrictions",
    },
    {
        id: "storage-security-retention",
        title: "Storage, security, and retention",
    },
    {
        id: "third-party-services",
        title: "Third-party services and infrastructure",
    },
    {
        id: "cookies-and-similar-technologies",
        title: "Cookies and similar technologies",
    },
    {
        id: "your-rights",
        title: "Your rights",
    },
    {
        id: "children",
        title: "Children's privacy",
    },
    {
        id: "changes",
        title: "Changes to this policy",
    },
    {
        id: "contact",
        title: "Contact",
    },
]

export default function PrivacyPolicyPage() {
    return (
        <LegalPage
            title="Privacy Policy"
            updatedLabel="Last updated: December 4, 2026"
            sections={sections}
        >
            <LegalSection section={sections[0]}>
                <p>
                    StrydeSpot is a platform where organizations publish
                    opportunities called <strong>Strydes</strong>, and
                    contributors discover them, participate, and submit work.
                    This policy explains what we collect, why we collect it, and
                    the choices you have.
                </p>
                <p>
                    This policy applies to everyone who uses StrydeSpot —
                    visitors browsing public Strydes, contributors submitting
                    work, and organizations publishing opportunities. References
                    to <strong>“we”</strong>, <strong>“us”</strong>, and{" "}
                    <strong>“our”</strong> mean StrydeSpot and the people who
                    operate it.
                </p>
                <p>
                    By creating an account or using the platform, you agree to
                    this policy. If you do not agree with how we handle your
                    information, please do not create an account or use the
                    platform.
                </p>
            </LegalSection>

            <LegalSection section={sections[1]}>
                <p>We collect the following categories of information:</p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        <strong>
                            Account information and profile details.
                        </strong>{" "}
                        When you create an account, we collect your display name
                        and email address. You may add a profile bio, website
                        URL, GitHub URL, X URL, other links, and skills. If you
                        sign up with a wallet, we store your wallet address so
                        we can pay you for approved work.
                    </li>
                    <li>
                        <strong>Authentication identifiers.</strong> If you sign
                        in with Google or connect a GitHub or X account, we
                        store the provider&apos;s identifier for your account
                        and the details you chose to share with us through that
                        provider.
                    </li>
                    <li>
                        <strong>Organization and project information.</strong>{" "}
                        When you create or manage an organization, we store its
                        name, description, and membership. Projects and the
                        Strydes published against them are stored as part of the
                        platform.
                    </li>
                    <li>
                        <strong>
                            Stryde participation and submission data.
                        </strong>{" "}
                        When you submit work to a Stryde, we store your
                        submission summary, Markdown body, and its review status
                        (submitted, verified, approved, or rejected). We also
                        store evidence attached to your submission.
                    </li>
                    <li>
                        <strong>Supporting evidence.</strong> Evidence can be
                        text, a URL, a file reference, an on-chain transaction
                        identifier, an API response, or a GitHub pull request
                        reference. This is stored so organizations can review
                        your work.
                    </li>
                    <li>
                        <strong>Technical information, where collected.</strong>{" "}
                        To operate the service and protect it from abuse, we
                        record technical details such as IP addresses, device
                        and browser information, and usage logs. This
                        information is used for security, rate limiting, and
                        diagnostics, and is not used to identify you beyond what
                        the service requires.
                    </li>
                </ul>
                <p>
                    Information you choose to share publicly, such as your
                    public profile and accepted contributions, is visible to
                    other users of the platform as described in the sections
                    below.
                </p>
            </LegalSection>

            <LegalSection section={sections[2]}>
                <p>We use the information we collect to:</p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>Create and manage your account and its security.</li>
                    <li>
                        Let organizations publish Strydes and contributors
                        discover and submit work.
                    </li>
                    <li>
                        Facilitate the review, approval, and rejection of
                        submissions.
                    </li>
                    <li>
                        Record approved contributions and pay approved work to
                        your linked wallet.
                    </li>
                    <li>
                        Send you transactional email, such as a confirmation
                        when you create an account or notifications about your
                        Strydes and submissions.
                    </li>
                    <li>
                        Verify your identity through connected accounts when you
                        choose to connect them.
                    </li>
                    <li>
                        Maintain security, prevent abuse, and enforce our Terms
                        of Service.
                    </li>
                    <li>
                        Understand how the platform is used so we can improve
                        it.
                    </li>
                </ul>
                <p>
                    We do not sell your personal information. We do not use your
                    personal information for advertising.
                </p>
            </LegalSection>

            <LegalSection section={sections[3]}>
                <p>
                    When you sign in with Google, we use Google&apos;s OAuth
                    flow. With your consent, Google shares your name and email
                    address with us, which we use to create or connect to your
                    account. When you connect a GitHub or X account, we store
                    the provider&apos;s identifier and, where required, the
                    details you authorize us to read — for example, to verify
                    your contributions.
                </p>
                <p>
                    We do not receive or store your password for any third-party
                    service. You can disconnect a connected account at any time
                    from your settings. Disconnecting does not delete the data
                    already stored about your prior use of that account.
                </p>
                <p>
                    These providers operate under their own privacy policies,
                    which we encourage you to read before you sign in or connect
                    an account.
                </p>
            </LegalSection>

            <LegalSection section={sections[4]}>
                <p>
                    StrydeSpot is a marketplace between organizations and
                    contributors. Information about your participation is shared
                    between these two groups so the work can be reviewed and
                    paid:
                </p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        When you submit work to an organization&apos;s Stryde,
                        that organization can see your display name, your
                        profile, and the submission and evidence you provided.
                    </li>
                    <li>
                        When an organization publishes a Stryde, contributors
                        can see the organization&apos;s name, the Stryde&apos;s
                        terms, requirements, reward, and places.
                    </li>
                    <li>
                        Accepted contributions are recorded on your public
                        profile, as described below.
                    </li>
                </ul>
                <p>
                    This sharing is a core part of how the platform works: a
                    reviewer cannot judge a submission without seeing the work.
                </p>
            </LegalSection>

            <LegalSection section={sections[5]}>
                <p>
                    Your profile has a public view and a private view. The
                    public view is what other users see, and includes your
                    display name, handle, avatar, bio, links you choose to show,
                    your skills, and your accepted contributions. You control
                    what goes into most of these fields.
                </p>
                <p>
                    Your email address is never shown on your public profile.
                    Information that is needed for the platform to work, such as
                    your wallet address for payments, is only shared with the
                    parties that need it — for example, the organization paying
                    you or the escrow contract that settles the payment.
                </p>
                <p>
                    You can edit your profile information at any time from your
                    settings.
                </p>
            </LegalSection>

            <LegalSection section={sections[6]}>
                <p>
                    Strydes have a visibility setting. A <strong>public</strong>{" "}
                    Stryde is visible to anyone, with or without an account. An{" "}
                    <strong>unlisted</strong> Stryde is only visible to members
                    of the owning organization — it does not appear in discovery
                    and cannot be browsed by people outside that organization.
                </p>
                <p>
                    Submissions to an unlisted Stryde are only visible to the
                    contributor and to members of the owning organization. We do
                    not offer “invited-only” participation or any other access
                    restriction beyond this.
                </p>
                <p>
                    If an organization changes a Stryde&apos;s visibility, the
                    visibility of past submissions does not change
                    retroactively.
                </p>
            </LegalSection>

            <LegalSection section={sections[7]}>
                <p>
                    <strong>Storage.</strong> Your information is stored on
                    managed infrastructure we operate or use. Account data,
                    Strydes, submissions, and evidence are stored in a
                    PostgreSQL database. Ephemeral state such as sign-in nonces,
                    OAuth flow state, and rate-limit counters is stored in a
                    Redis cache with time-to-live limits.
                </p>
                <p>
                    <strong>Security.</strong> Passwords are stored only as
                    salted, hashed values — we never store plaintext passwords.
                    Refresh tokens are stored as hashes. Provider tokens are
                    encrypted at rest. We restrict access to your information to
                    the people and systems that need it to operate the platform,
                    and we apply industry-standard measures to protect it.
                </p>
                <p>
                    No method of transmission or storage is completely secure.
                    We work to protect your information, but we cannot guarantee
                    its absolute security.
                </p>
                <p>
                    <strong>Retention.</strong> We keep account information for
                    as long as your account is active. Submissions, evidence,
                    review decisions, and records of approved work are retained
                    as part of the historical record of the platform — they are
                    what an organization relied on when deciding to pay, and
                    what a contributor relies on when showing accepted work.
                    Ephemeral state (nonces, OAuth state, rate-limit counters)
                    is deleted automatically as it expires.
                </p>
                <p>
                    When you request deletion, we remove your account data that
                    is not required to maintain the platform&apos;s records —
                    for example, records of work that was reviewed and paid may
                    need to be kept.
                </p>
            </LegalSection>

            <LegalSection section={sections[8]}>
                <p>To run StrydeSpot we use third-party services, including:</p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        <strong>Email delivery</strong> (Resend) to send
                        transactional email.
                    </li>
                    <li>
                        <strong>Wallet connectivity</strong> (Reown AppKit /
                        WalletConnect) when you connect a wallet.
                    </li>
                    <li>
                        <strong>Blockchain infrastructure</strong> (QDay Aevum
                        Testnet RPC and explorer) for reading and verifying
                        on-chain escrow transactions.
                    </li>
                    <li>
                        <strong>Hosting and data infrastructure</strong> for the
                        application, database, and cache.
                    </li>
                </ul>
                <p>
                    These providers process information only to the extent
                    needed to provide their service to us. Each operates under
                    its own privacy policy, and we encourage you to review them.
                </p>
            </LegalSection>

            <LegalSection section={sections[9]}>
                <p>
                    We use a small number of cookies and similar technologies
                    that are strictly necessary for the service to work:
                </p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        <strong>An authentication cookie</strong> that carries
                        your session&apos;s refresh token. It is HTTP-only,
                        same-site, and — in production — Secure, and it is
                        required for you to stay signed in.
                    </li>
                    <li>
                        <strong>Local storage</strong> in your browser for small
                        preferences such as onboarding state and your
                        session&apos;s sync channel.
                    </li>
                </ul>
                <p>
                    We do not use advertising cookies, tracking pixels, or
                    cross-site tracking technologies. You can clear cookies and
                    local storage from your browser at any time, but doing so
                    will sign you out.
                </p>
            </LegalSection>

            <LegalSection section={sections[10]}>
                <p>
                    You have the right to access the personal information we
                    hold about you, to correct it where it is inaccurate, and —
                    subject to the retention rules above — to request its
                    deletion. You can exercise most of these rights yourself
                    from your account settings, and you can contact us at{" "}
                    <a href={`mailto:${PRIVACY_CONTACT}`}>{PRIVACY_CONTACT}</a>{" "}
                    for anything you cannot do yourself.
                </p>
                <p>
                    If you believe we process your information in a way that
                    does not comply with applicable law, you may also have the
                    right to complain to your local data protection authority.
                </p>
            </LegalSection>

            <LegalSection section={sections[11]}>
                <p>
                    StrydeSpot is not directed to children under the age of 13.
                    We do not knowingly collect personal information from
                    children. If you believe a child has provided us with
                    personal information, please contact us at{" "}
                    <a href={`mailto:${PRIVACY_CONTACT}`}>{PRIVACY_CONTACT}</a>{" "}
                    and we will delete it where required.
                </p>
            </LegalSection>

            <LegalSection section={sections[12]}>
                <p>
                    We may update this policy from time to time. When we make
                    changes, we will update the “Last updated” date at the top
                    of this page. If a change is material, we will make
                    reasonable efforts to notify you — for example, by email or
                    by a notice in the product. Your continued use of the
                    platform after a change takes effect means you accept the
                    updated policy.
                </p>
            </LegalSection>

            <LegalSection section={sections[13]}>
                <p>
                    Questions, requests, and concerns about this policy or your
                    personal information can be sent to{" "}
                    <a href={`mailto:${PRIVACY_CONTACT}`}>{PRIVACY_CONTACT}</a>.
                </p>
            </LegalSection>
        </LegalPage>
    )
}
