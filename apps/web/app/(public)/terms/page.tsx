import type { Metadata } from "next"
import { LegalPage, LegalSection } from "@/components/legal/legal-page"

export const metadata: Metadata = {
    title: "Terms of Service",
    description:
        "The terms that govern the use of StrydeSpot by visitors, contributors, and organizations.",
}

const TERMS_CONTACT = "support@strydespot.hiflames.dev"

const sections = [
    {
        id: "acceptance",
        title: "Acceptance of these terms",
        lede: "What you agree to when you use StrydeSpot.",
    },
    {
        id: "eligibility",
        title: "Eligibility",
    },
    {
        id: "account-registration-and-security",
        title: "Account registration and security",
    },
    {
        id: "user-responsibilities",
        title: "User responsibilities and acceptable use",
    },
    {
        id: "organizations",
        title: "Organization responsibilities",
        lede: "Publishing and managing Strydes.",
    },
    {
        id: "contributors",
        title: "Contributor responsibilities",
        lede: "Participating in and submitting work.",
    },
    {
        id: "submission-review",
        title: "Submission review, approval, and rejection",
    },
    {
        id: "capacity-and-acceptance",
        title: "Stryde capacity and acceptance rules",
    },
    {
        id: "visibility",
        title: "Public and unlisted Strydes",
    },
    {
        id: "payments-rewards-fees",
        title: "Payments, rewards, and fees",
        lede: "Escrow, approval, refunds, and cancellation.",
    },
    {
        id: "intellectual-property",
        title: "Intellectual property",
    },
    {
        id: "prohibited-activities",
        title: "Prohibited activities",
        lede: "Fraud, manipulation, and abuse.",
    },
    {
        id: "disputes",
        title: "Organization and contributor disputes",
    },
    {
        id: "suspension-and-termination",
        title: "Account suspension and termination",
    },
    {
        id: "availability-and-modifications",
        title: "Platform availability and modifications",
    },
    {
        id: "disclaimers-and-limitation-of-liability",
        title: "Disclaimers and limitation of liability",
    },
    {
        id: "indemnification",
        title: "Indemnification",
    },
    {
        id: "governing-law-and-disputes",
        title: "Governing law and dispute resolution",
    },
    {
        id: "changes-to-these-terms",
        title: "Changes to these terms",
    },
    {
        id: "contact",
        title: "Contact",
    },
]

export default function TermsOfServicePage() {
    return (
        <LegalPage
            title="Terms of Service"
            updatedLabel="Last updated: December 4, 2026"
            sections={sections}
        >
            <LegalSection section={sections[0]}>
                <p>
                    These Terms of Service (“Terms”) govern your use of the
                    StrydeSpot platform, operated by StrydeSpot (“StrydeSpot”,
                    “we”, “us”, or “our”). The platform lets organizations
                    publish opportunities called <strong>Strydes</strong>, and
                    lets contributors discover them, participate, and submit
                    work that organizations review and approve.
                </p>
                <p>
                    By creating an account or using the platform, you agree to
                    these Terms and to our Privacy Policy, which is part of
                    these Terms. If you do not agree, please do not use the
                    platform.
                </p>
            </LegalSection>

            <LegalSection section={sections[1]}>
                <p>
                    You must be at least 18 years old, or the age of majority
                    where you live, to create an account and use the platform.
                    By creating an account, you confirm that you meet this
                    requirement and that the information you provide is
                    accurate.
                </p>
                <p>
                    You may browse public Strydes without an account. To submit
                    work, publish a Stryde, or manage an organization, you need
                    a registered account.
                </p>
            </LegalSection>

            <LegalSection section={sections[2]}>
                <p>
                    You are responsible for your account and for what happens
                    under it. You agree to:
                </p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        Keep your password and sign-in credentials secure, and
                        not share them with anyone.
                    </li>
                    <li>
                        Keep your email address current, because we use it for
                        account security and transactional notices.
                    </li>
                    <li>
                        Not use someone else&apos;s account, and not let someone
                        else use yours.
                    </li>
                    <li>
                        Notify us promptly if you believe your account has been
                        compromised.
                    </li>
                </ul>
                <p>
                    You are responsible for all activity that happens on your
                    account, whether or not you authorized it, unless your
                    account was compromised through no fault of your own and you
                    notified us.
                </p>
            </LegalSection>

            <LegalSection section={sections[3]}>
                <p>When using the platform you agree not to:</p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        Violate any applicable law, regulation, or these Terms.
                    </li>
                    <li>
                        Post, submit, or publish content that is unlawful,
                        infringing, defamatory, or otherwise harmful.
                    </li>
                    <li>
                        Interfere with or disrupt the platform, its systems, or
                        other users&apos; access to it.
                    </li>
                    <li>
                        Attempt to gain unauthorized access to accounts,
                        systems, or data.
                    </li>
                    <li>
                        Misuse the platform for spam, phishing, or fraudulent
                        activity.
                    </li>
                    <li>
                        Circumvent or attempt to circumvent any technical or
                        policy control we put in place.
                    </li>
                </ul>
                <p>
                    You are responsible for the content you submit — your
                    submissions, evidence, profile, and any Stryde you publish —
                    and for making sure you have the right to share it.
                </p>
            </LegalSection>

            <LegalSection section={sections[4]}>
                <p>
                    When you publish a Stryde on behalf of an organization, you
                    confirm you are authorized to act for that organization. You
                    agree to:
                </p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        Describe the Stryde accurately — its requirements,
                        reward, places, deadline, and visibility.
                    </li>
                    <li>
                        Fund the reward before the Stryde opens, as required by
                        the platform&apos;s escrow model.
                    </li>
                    <li>
                        Review submissions in good faith and in line with the
                        Stryde&apos;s published review mode.
                    </li>
                    <li>
                        Not publish misleading, deceptive, or unachievable
                        opportunities.
                    </li>
                    <li>
                        Manage your organization&apos;s membership and access.
                    </li>
                </ul>
                <p>
                    Published Stryde terms are fixed. A draft is editable, but
                    once a Stryde is published and funded, its terms — including
                    the reward and requirements — cannot be changed. Changing
                    them means publishing a new Stryde.
                </p>
            </LegalSection>

            <LegalSection section={sections[5]}>
                <p>When you participate in a Stryde, you agree to:</p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        Submit your own work, with evidence for every required
                        condition of the Stryde.
                    </li>
                    <li>
                        Not misrepresent your work, your identity, or your
                        qualifications.
                    </li>
                    <li>
                        Follow the Stryde&apos;s submission rules, including its
                        capacity and deadline.
                    </li>
                    <li>
                        Provide a valid wallet address where you can receive
                        payment for approved work.
                    </li>
                </ul>
                <p>
                    You do not need to claim or reserve a place in a Stryde
                    before submitting work. Multiple contributors can submit to
                    the same Stryde, subject to its capacity and submission
                    rules, and the organization decides which submissions to
                    approve.
                </p>
            </LegalSection>

            <LegalSection section={sections[6]}>
                <p>
                    Organizations review submissions and decide whether to
                    approve or reject them. The platform supports two review
                    modes, which are set per Stryde:
                </p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        <strong>Manual review.</strong> An organization reviews
                        each submission and approves or rejects it. Approval
                        authorizes payment for that submission.
                    </li>
                    <li>
                        <strong>Automatic review.</strong> Where configured,
                        submissions are checked automatically, and the first
                        submission whose checks pass is accepted and paid.
                    </li>
                </ul>
                <p>
                    A submission must include evidence for every required
                    condition before it is accepted. A rejection is final for
                    that submission; the platform does not offer a revision
                    flow. The organization may choose to review a new submission
                    from the same contributor.
                </p>
                <p>
                    Approval of a submission authorizes payment to be released
                    from escrow. Rejection does not.
                </p>
            </LegalSection>

            <LegalSection section={sections[7]}>
                <p>
                    Each Stryde has a capacity — the number of places available
                    — between 1 and 32. A place is allocated when a submission
                    is approved. When every place has been paid, the Stryde is
                    completed.
                </p>
                <p>
                    Submissions are accepted subject to the Stryde&apos;s
                    capacity. Once all places are filled, the Stryde is complete
                    and no further submissions are accepted.
                </p>
                <p>
                    An organization can pause a Stryde, which stops new
                    submissions without touching the money. An organization can
                    also cancel a Stryde, subject to the rules in the payments
                    section below.
                </p>
            </LegalSection>

            <LegalSection section={sections[8]}>
                <p>
                    A <strong>public</strong> Stryde is visible to anyone, with
                    or without an account. An <strong>unlisted</strong> Stryde
                    is visible only to members of the owning organization and
                    does not appear in public discovery. Access to unlisted
                    Strydes is limited to the owning organization&apos;s
                    members.
                </p>
                <p>
                    Submitting work to an unlisted Stryde does not make your
                    submission public; it is visible to the contributor and to
                    the owning organization&apos;s members.
                </p>
            </LegalSection>

            <LegalSection section={sections[9]}>
                <p>
                    <strong>Rewards.</strong> A Stryde&apos;s reward is set by
                    the organization and is mandatory. The total reward is the
                    reward per place multiplied by the number of places, and it
                    is locked in escrow before the Stryde opens.
                </p>
                <p>
                    <strong>Payment.</strong> Payment is released only against
                    an approved submission, and it is paid to the wallet that
                    delivered the work. On this testnet deployment, payments
                    settle on the QDay Aevum Testnet in the platform&apos;s
                    stablecoin.
                </p>
                <p>
                    <strong>Fees.</strong> We do not currently charge a fee for
                    using the platform. You are responsible for any network
                    (gas) costs and any taxes that apply to you.
                </p>
                <p>
                    <strong>Cancellation and refunds.</strong> A draft Stryde
                    can be cancelled with no money moved. A funded Stryde can be
                    cancelled while no submission awaits a decision, and
                    cancellation returns every unpaid place to the organization.
                    A Stryde that has had a place paid cannot be cancelled, and
                    a submission awaiting a decision must be decided before the
                    Stryde can be cancelled. Refunds are subject to these
                    platform rules; we do not offer any other refund
                    arrangement.
                </p>
            </LegalSection>

            <LegalSection section={sections[10]}>
                <p>
                    You retain ownership of the content you submit — your
                    submissions, evidence, and profile information. By
                    submitting work to a Stryde, you grant the organization the
                    right to review it and, if approved, to record and display
                    it as an accepted contribution on your public profile.
                </p>
                <p>
                    Organizations retain ownership of the Strydes and projects
                    they publish. By publishing a Stryde, you grant the platform
                    the right to host, display, and process it so the platform
                    can operate.
                </p>
                <p>
                    Nothing in these Terms transfers ownership of either
                    party&apos;s intellectual property. You may not use another
                    person&apos;s content without their permission.
                </p>
            </LegalSection>

            <LegalSection section={sections[11]}>
                <p>The following are prohibited on the platform:</p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        Fraud, including submitting work you did not do,
                        misrepresenting evidence, or creating fake organizations
                        or contributors.
                    </li>
                    <li>
                        Manipulation, including colluding to inflate or deflate
                        reviews, or coordinating fake approvals.
                    </li>
                    <li>
                        Abuse, including harassment, threats, or using the
                        platform to harm others.
                    </li>
                    <li>
                        Attempting to gain unauthorized access to accounts,
                        systems, or funds.
                    </li>
                    <li>
                        Using automated means to submit work, spam the platform,
                        or otherwise abuse it.
                    </li>
                </ul>
                <p>
                    If we determine you have engaged in prohibited activity, we
                    may reject or reverse submissions, withhold or recover
                    payments, suspend or terminate your account, and take other
                    action permitted by these Terms or by law.
                </p>
            </LegalSection>

            <LegalSection section={sections[12]}>
                <p>
                    The platform provides tools for organizations and
                    contributors to communicate and review work, but disputes
                    between an organization and a contributor are primarily
                    theirs to resolve. We expect both parties to act in good
                    faith and to resolve disagreements directly.
                </p>
                <p>
                    Where we are able to help — for example, where a dispute
                    concerns abuse, fraud, or a clear breach of these Terms — we
                    may investigate and take action, including pausing or
                    reversing activity. We are not a dispute-resolution service,
                    and we do not arbitrate claims about the quality of work or
                    the fairness of a review decision.
                </p>
                <p>
                    The escrow contract that holds funds is a separate system
                    with its own rules, which the parties accept when they use
                    it.
                </p>
            </LegalSection>

            <LegalSection section={sections[13]}>
                <p>
                    We may suspend or terminate an account that breaches these
                    Terms, engages in prohibited activity, or is used in a way
                    that harms the platform or other users. A suspended account
                    keeps its data and its work; it simply cannot act on the
                    platform.
                </p>
                <p>
                    We may also terminate or suspend your access if required to
                    do so by law or to protect the security of the platform.
                </p>
                <p>
                    You may stop using the platform and delete your account at
                    any time. Deleting your account does not remove records of
                    work that was reviewed and paid, which the platform retains
                    as described in the Privacy Policy.
                </p>
            </LegalSection>

            <LegalSection section={sections[14]}>
                <p>
                    We aim to keep StrydeSpot available, but we do not guarantee
                    uninterrupted availability. The platform may be unavailable
                    from time to time for maintenance, upgrades, or reasons
                    outside our control. We may modify, suspend, or discontinue
                    any part of the platform, with or without notice.
                </p>
                <p>
                    We may add, change, or remove features. When a change
                    affects how a Stryde works, published Stryde terms remain
                    fixed; we do not retroactively change the terms of a
                    published Stryde.
                </p>
            </LegalSection>

            <LegalSection section={sections[15]}>
                <p>
                    <strong>
                        THE PLATFORM IS PROVIDED “AS IS” AND “AS AVAILABLE”,
                        WITHOUT WARRANTIES OF ANY KIND, EXPRESS OR IMPLIED,
                        INCLUDING WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
                        PARTICULAR PURPOSE, OR NON-INFRINGEMENT.
                    </strong>{" "}
                    We do not warrant that the platform will be uninterrupted,
                    error-free, or secure, or that it will meet your needs.
                </p>
                <p>
                    <strong>
                        TO THE MAXIMUM EXTENT PERMITTED BY LAW, WE WILL NOT BE
                        LIABLE FOR ANY INDIRECT, INCIDENTAL, SPECIAL,
                        CONSEQUENTIAL, OR PUNITIVE DAMAGES, OR FOR ANY LOSS OF
                        PROFITS, DATA, OR BUSINESS OPPORTUNITIES, ARISING OUT OF
                        OR RELATED TO YOUR USE OF THE PLATFORM.
                    </strong>{" "}
                    Our total liability for any claim arising out of or related
                    to your use of the platform will not exceed the greater of
                    the amount you paid us in the twelve months before the
                    claim, or one hundred US dollars.
                </p>
                <p>
                    Some jurisdictions do not allow the exclusion or limitation
                    of certain warranties or liabilities, so some of these
                    limitations may not apply to you.
                </p>
            </LegalSection>

            <LegalSection section={sections[16]}>
                <p>
                    You agree to indemnify and hold harmless StrydeSpot and its
                    operators, affiliates, and service providers from and
                    against any claims, damages, liabilities, and expenses
                    (including reasonable legal fees) arising out of or related
                    to your use of the platform, your content, your breach of
                    these Terms, or your violation of any law or the rights of a
                    third party.
                </p>
            </LegalSection>

            <LegalSection section={sections[17]}>
                <p>
                    These Terms are governed by the laws applicable in the
                    jurisdiction where StrydeSpot&apos;s operator is
                    established, without regard to conflict-of-law principles.
                    You and StrydeSpot agree to attempt to resolve any dispute
                    arising out of these Terms in good faith before resorting to
                    legal proceedings.
                </p>
                <p>
                    If any provision of these Terms is held to be invalid or
                    unenforceable, the remaining provisions will continue in
                    full force and effect.
                </p>
            </LegalSection>

            <LegalSection section={sections[18]}>
                <p>
                    We may update these Terms from time to time. When we do, we
                    will update the “Last updated” date at the top of this page,
                    and if a change is material we will make reasonable efforts
                    to notify you. Your continued use of the platform after a
                    change takes effect means you accept the updated Terms. If
                    you do not accept the updated Terms, you should stop using
                    the platform.
                </p>
            </LegalSection>

            <LegalSection section={sections[19]}>
                <p>
                    Questions about these Terms can be sent to{" "}
                    <a href={`mailto:${TERMS_CONTACT}`}>{TERMS_CONTACT}</a>.
                </p>
            </LegalSection>
        </LegalPage>
    )
}
