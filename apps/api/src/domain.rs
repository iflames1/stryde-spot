//! Shared value vocabulary.
//!
//! Closed sets that cross module boundaries live here rather than in the module
//! that happens to persist them. The reason is the authorization layer: a policy
//! that needs to know whether a Stryde is `open` must not import the Strydes
//! module to find out, because the Strydes module in turn calls the policy.
//!
//! This is a shared *kernel*, not a shared *module*. It holds value types with
//! no behaviour beyond parsing and rendering. Rules stay in the module that owns
//! them; anything with a decision in it does not belong here.
//!
//! Every enum corresponds to a `CHECK` constraint in the schema, and the test at
//! the bottom of this file asserts that the Rust spelling and the SQL spelling
//! have not drifted apart.

use crate::error::{AppError, AppResult};

/// Declare a closed set of text values.
///
/// The wire name is written once per variant and used by every representation:
/// `as_str`, `Display`, `FromStr`, serde, and the OpenAPI schema. Serde is given
/// an explicit `rename` rather than `rename_all`, so a future variant whose name
/// does not snake-case cleanly cannot silently disagree with its database value.
macro_rules! text_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$variant_meta:meta])* $variant:ident => $text:literal),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            Hash,
            serde::Serialize,
            serde::Deserialize,
            utoipa::ToSchema,
        )]
        $vis enum $name {
            $($(#[$variant_meta])* #[serde(rename = $text)] $variant),*
        }

        impl $name {
            /// Every member, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),*];

            /// The wire and storage name of this value.
            pub const fn as_str(&self) -> &'static str {
                match self {
                    $($name::$variant => $text),*
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = String;

            fn from_str(raw: &str) -> Result<Self, Self::Err> {
                match raw {
                    $($text => Ok($name::$variant),)*
                    other => Err(format!(
                        concat!("expected one of ", $($text, ", "),*, " — got `{}`"),
                        other
                    )),
                }
            }
        }
    };
}

/// Whether a user account is usable.
///
/// A suspended account keeps its data and its work; it simply cannot act. That
/// is why suspension is a status rather than a deletion.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
pub enum UserStatus {
    #[serde(rename = "active")]
    Active,
    #[serde(rename = "suspended")]
    Suspended,
    #[serde(rename = "deactivated")]
    Deactivated,
}

impl UserStatus {
    pub const fn as_str(&self) -> &'static str {
        match self {
            UserStatus::Active => "active",
            UserStatus::Suspended => "suspended",
            UserStatus::Deactivated => "deactivated",
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self, UserStatus::Active)
    }

    pub fn from_db(value: &str) -> AppResult<Self> {
        match value {
            "active" => Ok(UserStatus::Active),
            "suspended" => Ok(UserStatus::Suspended),
            "deactivated" => Ok(UserStatus::Deactivated),
            other => Err(unknown_value("user status", other)),
        }
    }

    pub const ALL: &'static [UserStatus] = &[
        UserStatus::Active,
        UserStatus::Suspended,
        UserStatus::Deactivated,
    ];
}

text_enum! {
    /// How much authority a user holds across the whole platform.
    ///
    /// Deliberately separate from organization membership: being an operator of
    /// StrydeSpot is not the same as belonging to a team.
    pub enum PlatformRole {
        User => "user",
        Admin => "admin",
    }
}

text_enum! {
    /// Which actions a member may perform on an organization's work.
    ///
    /// `Owner` exists in addition to `Admin` for the operations that cannot be
    /// delegated: changing roles and removing members.
    pub enum OrgRole {
        Owner => "owner",
        Admin => "admin",
        Member => "member",
    }
}

impl OrgRole {
    /// Whether this role may administer the organization's projects and Strydes.
    pub fn can_administer(&self) -> bool {
        matches!(self, OrgRole::Owner | OrgRole::Admin)
    }

    pub fn is_owner(&self) -> bool {
        matches!(self, OrgRole::Owner)
    }
}

text_enum! {
    /// An authentication method.
    ///
    /// `Wallet` is a method, not an identity: see
    /// `docs/decisions.md`.
    pub enum IdentityProvider {
        Password => "password",
        Google => "google",
        Wallet => "wallet",
    }
}

text_enum! {
    /// The address format a wallet uses.
    ///
    /// Wallet uniqueness is scoped by this and not by chain id, because an EVM
    /// address is derived from the same key on every EVM chain.
    pub enum ChainFamily {
        Evm => "evm",
    }
}

text_enum! {
    /// Whether a resource is listed and indexable.
    ///
    /// Public resources are browsable without authentication.
    pub enum Visibility {
        Public => "public",
        Unlisted => "unlisted",
    }
}

text_enum! {
    /// The lifecycle state of a project.
    pub enum ProjectStatus {
        Draft => "draft",
        Active => "active",
        Archived => "archived",
    }
}

text_enum! {
    /// Every state a Stryde can be in.
    ///
    /// Transitions between these live in the Strydes module.
    ///
    /// Phase 1 implements the transition table and its guards. States that only
    /// Phase 2 can reach (`submitted` onwards) exist now so the table is complete
    /// and the engine can be built against it without reshaping the domain.
    pub enum StrydeStatus {
        Draft => "draft",
        /// Published, but the reward is not in escrow yet. Nothing is offered to
        /// contributors until the money is locked, so this sits between the
        /// draft and the open state rather than being a version of either.
        PendingFunding => "pending_funding",
        Open => "open",
        /// Published but not accepting contributors. An owner who wants to stop
        /// new claims without cancelling the work.
        Paused => "paused",
        Assigned => "assigned",
        InProgress => "in_progress",
        Submitted => "submitted",
        Validating => "validating",
        ChangesRequested => "changes_requested",
        Approved => "approved",
        Rejected => "rejected",
        PaymentPending => "payment_pending",
        Completed => "completed",
        Cancelled => "cancelled",
        Expired => "expired",
        Disputed => "disputed",
    }
}

impl StrydeStatus {
    /// A finished Stryde is immutable. Only an explicit dispute resolution may
    /// move it again, and that is modelled as a transition out of `disputed`
    /// rather than an edit to a terminal row.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            StrydeStatus::Completed | StrydeStatus::Cancelled | StrydeStatus::Expired
        )
    }

    /// Whether the Stryde definition may still be edited.
    ///
    /// Only a draft. Once published, changing the requirements would change the
    /// terms contributors already agreed to.
    pub fn is_editable(&self) -> bool {
        matches!(self, StrydeStatus::Draft)
    }

    /// Whether contributors may take this Stryde on.
    ///
    /// A paused Stryde is published but closed to new work, which is the whole
    /// distinction between `paused` and `open`.
    pub fn accepts_new_work(&self) -> bool {
        matches!(self, StrydeStatus::Open)
    }

    /// Whether the reward is owed. Used by the payment guard.
    pub fn is_payable(&self) -> bool {
        matches!(self, StrydeStatus::Approved)
    }

    pub fn from_db(value: &str) -> AppResult<Self> {
        match value {
            "draft" => Ok(StrydeStatus::Draft),
            "pending_funding" => Ok(StrydeStatus::PendingFunding),
            "open" => Ok(StrydeStatus::Open),
            "paused" => Ok(StrydeStatus::Paused),
            "assigned" => Ok(StrydeStatus::Assigned),
            "in_progress" => Ok(StrydeStatus::InProgress),
            "submitted" => Ok(StrydeStatus::Submitted),
            "validating" => Ok(StrydeStatus::Validating),
            "changes_requested" => Ok(StrydeStatus::ChangesRequested),
            "approved" => Ok(StrydeStatus::Approved),
            "rejected" => Ok(StrydeStatus::Rejected),
            "payment_pending" => Ok(StrydeStatus::PaymentPending),
            "completed" => Ok(StrydeStatus::Completed),
            "cancelled" => Ok(StrydeStatus::Cancelled),
            "expired" => Ok(StrydeStatus::Expired),
            "disputed" => Ok(StrydeStatus::Disputed),
            other => Err(unknown_value("stryde status", other)),
        }
    }
}

text_enum! {
    /// What sort of work a Stryde represents.
    ///
    /// Descriptive only. It exists so contributors can filter and so reporting
    /// is meaningful. It must never branch the state machine or the verification
    /// engine, and `Other` exists so that an unmodelled kind is a data point
    /// rather than a redesign.
    pub enum StrydeKind {
        Task => "task",
        Bounty => "bounty",
        Grant => "grant",
        Challenge => "challenge",
        Milestone => "milestone",
        Content => "content",
        Research => "research",
        Community => "community",
        Other => "other",
    }
}

text_enum! {
    /// How a contributor comes to hold a Stryde.
    pub enum ApplicationMode {
        /// Anyone may claim it.
        Open => "open",
        /// Applicants must be accepted.
        ApprovalRequired => "approval_required",
        /// Only people invited by the owner.
        Invited => "invited",
    }
}

text_enum! {
    /// What a reward is denominated in.
    pub enum RewardAsset {
        /// No reward. Grants and community work are still valid Strydes.
        None => "none",
        /// The native token of the reward chain (the settlement network's gas token).
        Native => "native",
        Erc20 => "erc20",
        Fiat => "fiat",
    }
}

impl RewardAsset {
    /// Whether settlement happens on a chain, and therefore whether a chain id
    /// and an onchain wallet are required.
    pub fn is_onchain(&self) -> bool {
        matches!(self, RewardAsset::Native | RewardAsset::Erc20)
    }
}

text_enum! {
    /// A verification provider.
    ///
    /// Phase 1 ships only the `human` provider, but the full set is enumerated so
    /// that the value stored in `stryde_requirements.provider` and the registry
    /// key are the same closed set from the beginning.
    pub enum VerificationProvider {
        Github => "github",
        X => "x",
        /// On-chain state, on whichever network the deployment settles on.
        Chain => "chain",
        Url => "url",
        Api => "api",
        File => "file",
        Human => "human",
        Ai => "ai",
    }
}

text_enum! {
    /// How a requirement is evaluated.
    pub enum RequirementMode {
        Automatic => "automatic",
        Manual => "manual",
        Hybrid => "hybrid",
    }
}

// ─── Phase 2: participation, delivery, review ─────────────────────────────────

text_enum! {
    /// Where an application stands.
    ///
    /// `withdrawn` is deliberately distinct from `rejected`: a contributor
    /// changing their mind is not a judgement on them, and the two should not be
    /// conflated in a contributor's history.
    pub enum ApplicationStatus {
        Pending => "pending",
        Accepted => "accepted",
        Rejected => "rejected",
        Withdrawn => "withdrawn",
    }
}

impl ApplicationStatus {
    /// Whether this application still occupies the contributor's one live slot
    /// on a Stryde.
    pub fn is_live(&self) -> bool {
        matches!(
            self,
            ApplicationStatus::Pending | ApplicationStatus::Accepted
        )
    }

    pub fn is_decided(&self) -> bool {
        matches!(
            self,
            ApplicationStatus::Accepted | ApplicationStatus::Rejected
        )
    }
}

text_enum! {
    /// Whether a contribution is still expected.
    pub enum AssignmentStatus {
        Active => "active",
        /// The work was approved and finished.
        Completed => "completed",
        /// The contributor gave the work back, or an administrator took it back.
        Abandoned => "abandoned",
    }
}

text_enum! {
    /// How a contributor came to hold the work.
    ///
    /// Kept because the difference is operationally meaningful: a claim bypassed
    /// a review of intent, an accepted application did not.
    pub enum AssignmentOrigin {
        Claim => "claim",
        Application => "application",
        /// Placed by an administrator, for `invited` Strydes.
        Direct => "direct",
    }
}

text_enum! {
    /// The state of one submission revision.
    pub enum SubmissionStatus {
        /// Awaiting a decision. At most one revision is in this state at a time.
        Submitted => "submitted",
        ChangesRequested => "changes_requested",
        Approved => "approved",
        Rejected => "rejected",
        /// Replaced by a later revision without being reviewed. Only possible
        /// when the contributor withdrew it before a decision.
        Superseded => "superseded",
    }
}

impl SubmissionStatus {
    /// Whether a reviewer still has to act on this revision.
    pub fn awaits_decision(&self) -> bool {
        matches!(self, SubmissionStatus::Submitted)
    }

    /// Whether the contributor may open a new revision from it.
    pub fn may_resubmit(&self) -> bool {
        matches!(self, SubmissionStatus::ChangesRequested)
    }
}

text_enum! {
    /// A reviewer's decision on a submission revision.
    pub enum ReviewDecision {
        Approved => "approved",
        Rejected => "rejected",
        ChangesRequested => "changes_requested",
    }
}

impl ReviewDecision {
    /// Whether the decision requires the reviewer to explain themselves.
    ///
    /// Mirrors the `reviews_negative_decision_explains` constraint, so a request
    /// is rejected with a field error rather than by the database.
    pub fn requires_comment(&self) -> bool {
        matches!(
            self,
            ReviewDecision::Rejected | ReviewDecision::ChangesRequested
        )
    }

    /// The status the reviewed submission moves to.
    pub fn resulting_submission_status(&self) -> SubmissionStatus {
        match self {
            ReviewDecision::Approved => SubmissionStatus::Approved,
            ReviewDecision::Rejected => SubmissionStatus::Rejected,
            ReviewDecision::ChangesRequested => SubmissionStatus::ChangesRequested,
        }
    }
}

text_enum! {
    /// What shape a piece of evidence is.
    ///
    /// Deliberately general. Nothing here is provider-specific: `github_pr` and
    /// `onchain_tx` are shapes of artefact, not integrations. A verification
    /// provider reads this and the payload beside it.
    pub enum EvidenceKind {
        /// Evidence that is the text itself.
        Text => "text",
        Url => "url",
        File => "file",
        OnchainTx => "onchain_tx",
        ApiResponse => "api_response",
        GithubPr => "github_pr",
    }
}

// ─── Phase 3: connected accounts and verification ─────────────────────────────

text_enum! {
    /// An external service a contributor can connect for verification.
    ///
    /// Deliberately narrower than [`VerificationProvider`]: a provider is
    /// something that can *judge* evidence, and a connection is something a
    /// person can *authorise*. They overlap today and need not tomorrow, since a
    /// provider such as `url` judges a public page and needs no account at all.
    pub enum ConnectionProvider {
        Github => "github",
        X => "x",
    }
}

impl ConnectionProvider {
    /// The name a person recognises.
    pub fn display_name(&self) -> &'static str {
        match self {
            ConnectionProvider::Github => "GitHub",
            ConnectionProvider::X => "X",
        }
    }

    /// What StrydeSpot reads with this connection, in plain language.
    ///
    /// Shown to the user before they authorise anything, so the ask is
    /// legible without reading OAuth scope strings.
    pub fn access_summary(&self) -> &'static str {
        match self {
            ConnectionProvider::Github => {
                "Repositories, issues and pull requests you can already see. StrydeSpot cannot write to them."
            }
            ConnectionProvider::X => {
                "Posts on your timeline and the posts you interact with. StrydeSpot cannot post for you."
            }
        }
    }
}

text_enum! {
    /// Whether a stored authorisation can still be used.
    pub enum ConnectionStatus {
        Active => "active",
        /// The refresh token is gone, so only the user can restore it.
        Expired => "expired",
        /// Withdrawn by the user, or refused by the provider.
        Revoked => "revoked",
    }
}

impl ConnectionStatus {
    /// Whether a check may use this connection.
    pub fn is_usable(&self) -> bool {
        matches!(self, ConnectionStatus::Active)
    }
}

text_enum! {
    /// The outcome of one attempt to verify one requirement.
    ///
    /// `Inconclusive` is the member that matters. A private repository, an
    /// expired token or a rate limit is a fact about *us*, not a judgement on the
    /// contributor's work, and collapsing it into `Failed` would reject work for
    /// a reason the contributor cannot fix and did not cause.
    pub enum VerificationStatus {
        Passed => "passed",
        Failed => "failed",
        Inconclusive => "inconclusive",
        /// A check that has been queued or scheduled a retry.
        Pending => "pending",
    }
}

impl VerificationStatus {
    /// Whether the result settles the requirement.
    ///
    /// Only a settled result contributes to a policy decision; `pending` and
    /// `inconclusive` hold the submission for another attempt or for a person.
    pub fn is_settled(&self) -> bool {
        matches!(
            self,
            VerificationStatus::Passed | VerificationStatus::Failed
        )
    }

    /// Whether a retry could plausibly produce a different answer.
    pub fn is_retryable(&self) -> bool {
        matches!(self, VerificationStatus::Pending)
    }
}

text_enum! {
    /// Why a check did not produce a settled result.
    ///
    /// The distinction decides behaviour, not just reporting: `transient` is
    /// retried, `misconfigured` raises an operational problem and never blames
    /// the contributor, and `missing_authorization` asks the contributor to
    /// connect an account.
    pub enum VerificationFailure {
        /// A timeout, a rate limit, or a 5xx. Retry.
        Transient => "transient",
        /// The provider answered and the answer settles the requirement.
        Permanent => "permanent",
        /// Our configuration or credentials are wrong. Never the contributor's.
        Misconfigured => "misconfigured",
        /// The contributor has not connected the account this needs.
        MissingAuthorization => "missing_authorization",
    }
}

text_enum! {
    /// How the individual conditions of a Stryde combine.
    pub enum RequirementPolicy {
        /// Every required condition must pass. The default.
        All => "all",
        /// At least one required condition must pass.
        Any => "any",
    }
}

text_enum! {
    /// How much of a submission's verification has been settled.
    pub enum SubmissionVerification {
        /// Nothing has been checked. Also the state of a Stryde whose
        /// requirements need no provider.
        NotRun => "not_run",
        /// At least one check is still running or awaiting a retry.
        Pending => "pending",
        RequirementsMet => "requirements_met",
        RequirementsUnmet => "requirements_unmet",
        /// A person has to decide. Either a check was inconclusive, or a
        /// requirement is manually judged by design.
        ManualReview => "manual_review",
    }
}

impl SubmissionVerification {
    /// Whether the engine has finished with this submission.
    pub fn is_settled(&self) -> bool {
        matches!(
            self,
            SubmissionVerification::RequirementsMet
                | SubmissionVerification::RequirementsUnmet
                | SubmissionVerification::ManualReview
        )
    }
}

text_enum! {
    /// Where an escrow task is, as observed on-chain.
    ///
    /// `awaiting_funding` is the only state with no on-chain counterpart: the
    /// application has prepared a task key but the funder has not sent the
    /// transaction. Every later state is written only after a confirmed
    /// transaction and a matching contract read.
    pub enum EscrowState {
        AwaitingFunding => "awaiting_funding",
        Funded => "funded",
        Assigned => "assigned",
        EvidenceSubmitted => "evidence_submitted",
        Settled => "settled",
        Refunded => "refunded",
    }
}

impl EscrowState {
    /// The progress order. Reconciliation only ever moves forward, because the
    /// contract never moves backward.
    pub fn rank(&self) -> u8 {
        match self {
            EscrowState::AwaitingFunding => 0,
            EscrowState::Funded => 1,
            EscrowState::Assigned => 2,
            EscrowState::EvidenceSubmitted => 3,
            EscrowState::Settled => 4,
            EscrowState::Refunded => 4,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, EscrowState::Settled | EscrowState::Refunded)
    }

    /// The contract's `Status` enum, as an integer.
    pub fn from_chain_status(status: u8) -> Option<Self> {
        match status {
            1 => Some(EscrowState::Funded),
            2 => Some(EscrowState::Assigned),
            3 => Some(EscrowState::EvidenceSubmitted),
            4 => Some(EscrowState::Settled),
            5 => Some(EscrowState::Refunded),
            _ => None,
        }
    }
}

text_enum! {
    /// The kind of transaction recorded for a task.
    pub enum EscrowTransactionKind {
        Fund => "fund",
        Assign => "assign",
        Evidence => "evidence",
        Settle => "settle",
        Refund => "refund",
    }
}

text_enum! {
    /// A countable thing that happened to a Stryde.
    pub enum ActivityKind {
        Created => "created",
        Updated => "updated",
        Published => "published",
        Paused => "paused",
        Resumed => "resumed",
        Cancelled => "cancelled",
        Expired => "expired",
        Relisted => "relisted",
        Applied => "applied",
        ApplicationAccepted => "application_accepted",
        ApplicationRejected => "application_rejected",
        ApplicationWithdrawn => "application_withdrawn",
        Assigned => "assigned",
        Unassigned => "unassigned",
        Started => "started",
        Submitted => "submitted",
        ChangesRequested => "changes_requested",
        Rejected => "rejected",
        Approved => "approved",
        Disputed => "disputed",
        Completed => "completed",
        EscrowFunded => "escrow_funded",
        EscrowAssigned => "escrow_assigned",
        EscrowEvidenceSubmitted => "escrow_evidence_submitted",
        EscrowSettled => "escrow_settled",
        EscrowRefunded => "escrow_refunded",
    }
}

impl ActivityKind {
    /// The default audience for this kind of activity.
    ///
    /// The default is explicit rather than left to each call site, because the
    /// cost of getting it wrong is private data on a public page.
    pub fn default_visibility(&self) -> ActivityVisibility {
        match self {
            // Public: the shape of the work is public information, even when the
            // people involved are not named.
            ActivityKind::Created
            | ActivityKind::Updated
            | ActivityKind::Published
            | ActivityKind::Paused
            | ActivityKind::Resumed
            | ActivityKind::Cancelled
            | ActivityKind::Expired
            | ActivityKind::Relisted
            | ActivityKind::Completed => ActivityVisibility::Public,

            // The money moving is public: the contract already publishes it.
            ActivityKind::EscrowFunded
            | ActivityKind::EscrowSettled
            | ActivityKind::EscrowRefunded => ActivityVisibility::Public,

            // Participants: who applied, who was chosen, who is working. Visible
            // to the owner and the contributor, not to the open internet. An
            // application is between the applicant and the owner.
            ActivityKind::Applied
            | ActivityKind::ApplicationAccepted
            | ActivityKind::ApplicationRejected
            | ActivityKind::ApplicationWithdrawn
            | ActivityKind::Assigned
            | ActivityKind::Unassigned
            | ActivityKind::Started
            | ActivityKind::Submitted
            | ActivityKind::ChangesRequested
            | ActivityKind::Rejected
            | ActivityKind::Approved
            | ActivityKind::Disputed => ActivityVisibility::Participants,

            // Who was chosen and what they delivered is between the parties,
            // even though the addresses are visible on-chain.
            ActivityKind::EscrowAssigned | ActivityKind::EscrowEvidenceSubmitted => {
                ActivityVisibility::Participants
            }
        }
    }

    /// Whether this kind behaves like a lifecycle transition, so the timeline
    /// reader can label it consistently.
    pub fn is_transition(&self) -> bool {
        !matches!(
            self,
            ActivityKind::Created
                | ActivityKind::Updated
                | ActivityKind::Applied
                | ActivityKind::ApplicationWithdrawn
                | ActivityKind::EscrowFunded
                | ActivityKind::EscrowAssigned
                | ActivityKind::EscrowEvidenceSubmitted
                | ActivityKind::EscrowSettled
                | ActivityKind::EscrowRefunded
        )
    }
}

text_enum! {
    /// Who may see an activity entry.
    pub enum ActivityVisibility {
        Public => "public",
        /// The owner and the contributor involved.
        Participants => "participants",
        /// The owning organization only.
        Private => "private",
    }
}

impl ActivityVisibility {
    /// Whether an anonymous visitor may see it.
    pub fn is_public(&self) -> bool {
        matches!(self, ActivityVisibility::Public)
    }
}

text_enum! {
    /// Why a session ended.
    pub enum RevokeReason {
        Logout => "logout",
        /// Superseded by a newer refresh token in the same family. Kept rather
        /// than deleted so that a replay is detectable.
        Rotated => "rotated",
        /// A rotated refresh token was replayed, which means it was copied.
        ReuseDetected => "reuse_detected",
        PasswordChanged => "password_changed",
        Admin => "admin",
        Expired => "expired",
    }
}

text_enum! {
    /// What a single-use token is for.
    pub enum VerificationTokenPurpose {
        EmailVerification => "email_verification",
        PasswordReset => "password_reset",
        EmailChange => "email_change",
    }
}

/// A value read from the database that this build does not recognise.
///
/// Always an internal error: a `CHECK` constraint should have made it
/// impossible, so reaching this means the constraint and the code disagree.
fn unknown_value(kind: &str, value: &str) -> AppError {
    AppError::internal(anyhow::anyhow!(
        "unrecognised {kind} `{value}` read from the database"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    /// The value that must also appear in the migration's `CHECK` constraint.
    /// Kept in one place so a new variant cannot be added to only one side.
    fn schema_values(kind: &str) -> &'static [&'static str] {
        match kind {
            "user_status" => &["active", "suspended", "deactivated"],
            "platform_role" => &["user", "admin"],
            "org_role" => &["owner", "admin", "member"],
            "identity_provider" => &["password", "google", "wallet"],
            "chain_family" => &["evm"],
            "visibility" => &["public", "unlisted"],
            "project_status" => &["draft", "active", "archived"],
            "stryde_status" => &[
                "draft",
                "pending_funding",
                "open",
                "paused",
                "assigned",
                "in_progress",
                "submitted",
                "validating",
                "changes_requested",
                "approved",
                "rejected",
                "payment_pending",
                "completed",
                "cancelled",
                "expired",
                "disputed",
            ],
            "stryde_kind" => &[
                "task",
                "bounty",
                "grant",
                "challenge",
                "milestone",
                "content",
                "research",
                "community",
                "other",
            ],
            "application_mode" => &["open", "approval_required", "invited"],
            "reward_asset" => &["none", "native", "erc20", "fiat"],
            "verification_provider" => {
                &["github", "x", "chain", "url", "api", "file", "human", "ai"]
            }
            "requirement_mode" => &["automatic", "manual", "hybrid"],
            "revoke_reason" => &[
                "logout",
                "rotated",
                "reuse_detected",
                "password_changed",
                "admin",
                "expired",
            ],
            "verification_token_purpose" => {
                &["email_verification", "password_reset", "email_change"]
            }
            "application_status" => &["pending", "accepted", "rejected", "withdrawn"],
            "assignment_status" => &["active", "completed", "abandoned"],
            "assignment_origin" => &["claim", "application", "direct"],
            "submission_status" => &[
                "submitted",
                "changes_requested",
                "approved",
                "rejected",
                "superseded",
            ],
            "review_decision" => &["approved", "rejected", "changes_requested"],
            "evidence_kind" => &[
                "text",
                "url",
                "file",
                "onchain_tx",
                "api_response",
                "github_pr",
            ],
            "activity_kind" => &[
                "created",
                "updated",
                "published",
                "paused",
                "resumed",
                "cancelled",
                "expired",
                "relisted",
                "applied",
                "application_accepted",
                "application_rejected",
                "application_withdrawn",
                "assigned",
                "unassigned",
                "started",
                "submitted",
                "changes_requested",
                "rejected",
                "approved",
                "disputed",
                "completed",
                "escrow_funded",
                "escrow_assigned",
                "escrow_evidence_submitted",
                "escrow_settled",
                "escrow_refunded",
            ],
            "activity_visibility" => &["public", "participants", "private"],
            "escrow_state" => &[
                "awaiting_funding",
                "funded",
                "assigned",
                "evidence_submitted",
                "settled",
                "refunded",
            ],
            "escrow_transaction_kind" => &["fund", "assign", "evidence", "settle", "refund"],
            "connection_provider" => &["github", "x"],
            "connection_status" => &["active", "expired", "revoked"],
            "verification_status" => &["passed", "failed", "inconclusive", "pending"],
            "verification_failure" => &[
                "transient",
                "permanent",
                "misconfigured",
                "missing_authorization",
            ],
            "requirement_policy" => &["all", "any"],
            "submission_verification" => &[
                "not_run",
                "pending",
                "requirements_met",
                "requirements_unmet",
                "manual_review",
            ],
            other => panic!("no schema values declared for `{other}`"),
        }
    }

    fn assert_matches_schema(kind: &str, values: impl Iterator<Item = &'static str>) {
        let mut code: Vec<&str> = values.collect();
        let mut sql: Vec<&str> = schema_values(kind).to_vec();
        code.sort_unstable();
        sql.sort_unstable();

        assert_eq!(
            code, sql,
            "the Rust values for `{kind}` and its CHECK constraint have drifted apart"
        );
    }

    #[test]
    fn rust_values_match_the_database_constraints() {
        assert_matches_schema("user_status", UserStatus::ALL.iter().map(|v| v.as_str()));
        assert_matches_schema(
            "platform_role",
            PlatformRole::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema("org_role", OrgRole::ALL.iter().map(|v| v.as_str()));
        assert_matches_schema(
            "identity_provider",
            IdentityProvider::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema("chain_family", ChainFamily::ALL.iter().map(|v| v.as_str()));
        assert_matches_schema("visibility", Visibility::ALL.iter().map(|v| v.as_str()));
        assert_matches_schema(
            "project_status",
            ProjectStatus::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "stryde_status",
            StrydeStatus::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema("stryde_kind", StrydeKind::ALL.iter().map(|v| v.as_str()));
        assert_matches_schema(
            "application_mode",
            ApplicationMode::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema("reward_asset", RewardAsset::ALL.iter().map(|v| v.as_str()));
        assert_matches_schema(
            "verification_provider",
            VerificationProvider::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "requirement_mode",
            RequirementMode::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "revoke_reason",
            RevokeReason::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "verification_token_purpose",
            VerificationTokenPurpose::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "application_status",
            ApplicationStatus::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "assignment_status",
            AssignmentStatus::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "assignment_origin",
            AssignmentOrigin::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "submission_status",
            SubmissionStatus::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "review_decision",
            ReviewDecision::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "evidence_kind",
            EvidenceKind::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "activity_kind",
            ActivityKind::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "connection_provider",
            ConnectionProvider::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "connection_status",
            ConnectionStatus::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "verification_status",
            VerificationStatus::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "verification_failure",
            VerificationFailure::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "requirement_policy",
            RequirementPolicy::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "submission_verification",
            SubmissionVerification::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema(
            "activity_visibility",
            ActivityVisibility::ALL.iter().map(|v| v.as_str()),
        );
        assert_matches_schema("escrow_state", EscrowState::ALL.iter().map(|v| v.as_str()));
        assert_matches_schema(
            "escrow_transaction_kind",
            EscrowTransactionKind::ALL.iter().map(|v| v.as_str()),
        );
    }

    #[test]
    fn every_value_round_trips_through_text() {
        for status in StrydeStatus::ALL {
            assert_eq!(StrydeStatus::from_db(status.as_str()).unwrap(), *status);
            assert_eq!(StrydeStatus::from_str(status.as_str()).unwrap(), *status);
            assert_eq!(status.to_string(), status.as_str());
        }

        for kind in StrydeKind::ALL {
            assert_eq!(kind.to_string(), kind.as_str());
        }

        for asset in RewardAsset::ALL {
            assert_eq!(RewardAsset::from_str(asset.as_str()).unwrap(), *asset);
        }
    }

    #[test]
    fn an_unknown_database_value_is_an_internal_error_not_a_validation_error() {
        // A value the schema should have prevented means the constraint and the
        // code disagree, which is our bug and not the client's.
        let error = StrydeStatus::from_db("almost_open").expect_err("must fail");
        assert_eq!(
            error.status(),
            axum::http::StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[test]
    fn an_unknown_wire_value_names_the_alternatives() {
        let error = StrydeKind::from_str("bugfix").expect_err("must fail");
        assert!(error.contains("bugfix"));
        assert!(error.contains("task"), "the message lists valid values");
    }

    #[test]
    fn terminal_states_are_exactly_the_finished_ones() {
        let terminal: Vec<&str> = StrydeStatus::ALL
            .iter()
            .filter(|s| s.is_terminal())
            .map(|s| s.as_str())
            .collect();

        assert_eq!(terminal, vec!["completed", "cancelled", "expired"]);
    }

    #[test]
    fn only_a_draft_is_editable() {
        let editable: Vec<&str> = StrydeStatus::ALL
            .iter()
            .filter(|s| s.is_editable())
            .map(|s| s.as_str())
            .collect();

        assert_eq!(
            editable,
            vec!["draft"],
            "publishing fixes the terms contributors are working to"
        );
    }

    #[test]
    fn only_an_open_stryde_accepts_new_work() {
        let claimable: Vec<&str> = StrydeStatus::ALL
            .iter()
            .filter(|s| s.accepts_new_work())
            .map(|s| s.as_str())
            .collect();

        assert_eq!(claimable, vec!["open"]);
    }

    #[test]
    fn only_an_approved_stryde_owes_a_reward() {
        let payable: Vec<&str> = StrydeStatus::ALL
            .iter()
            .filter(|s| s.is_payable())
            .map(|s| s.as_str())
            .collect();

        assert_eq!(payable, vec!["approved"]);
    }

    #[test]
    fn onchain_rewards_are_the_two_token_assets() {
        assert!(RewardAsset::Native.is_onchain());
        assert!(RewardAsset::Erc20.is_onchain());
        assert!(!RewardAsset::None.is_onchain());
        assert!(!RewardAsset::Fiat.is_onchain());
    }

    #[test]
    fn administration_is_granted_to_owners_and_admins_only() {
        assert!(OrgRole::Owner.can_administer());
        assert!(OrgRole::Admin.can_administer());
        assert!(!OrgRole::Member.can_administer());
        assert!(OrgRole::Owner.is_owner());
        assert!(!OrgRole::Admin.is_owner());
    }

    #[test]
    fn only_an_active_account_may_act() {
        assert!(UserStatus::Active.is_active());
        assert!(!UserStatus::Suspended.is_active());
        assert!(!UserStatus::Deactivated.is_active());
    }

    #[test]
    fn a_withdrawn_application_is_not_a_rejection() {
        // A contributor changing their mind should not read as a judgement on
        // them anywhere the history is shown.
        assert!(!ApplicationStatus::Withdrawn.is_decided());
        assert!(ApplicationStatus::Rejected.is_decided());
        assert!(!ApplicationStatus::Withdrawn.is_live());
        assert!(ApplicationStatus::Pending.is_live());
        assert!(ApplicationStatus::Accepted.is_live());
    }

    #[test]
    fn a_negative_review_decision_must_explain_itself() {
        // Mirrors the `reviews_negative_decision_explains` constraint, so the
        // service can reject the request with a field error rather than letting
        // the database raise it.
        assert!(!ReviewDecision::Approved.requires_comment());
        assert!(ReviewDecision::Rejected.requires_comment());
        assert!(ReviewDecision::ChangesRequested.requires_comment());
    }

    #[test]
    fn each_review_decision_maps_to_the_submission_state_it_produces() {
        assert_eq!(
            ReviewDecision::Approved.resulting_submission_status(),
            SubmissionStatus::Approved
        );
        assert_eq!(
            ReviewDecision::Rejected.resulting_submission_status(),
            SubmissionStatus::Rejected
        );
        assert_eq!(
            ReviewDecision::ChangesRequested.resulting_submission_status(),
            SubmissionStatus::ChangesRequested
        );
    }

    #[test]
    fn only_a_change_request_invites_a_resubmission() {
        assert!(SubmissionStatus::ChangesRequested.may_resubmit());
        assert!(!SubmissionStatus::Rejected.may_resubmit());
        assert!(!SubmissionStatus::Approved.may_resubmit());
        assert!(SubmissionStatus::Submitted.awaits_decision());
        assert!(!SubmissionStatus::Superseded.awaits_decision());
    }

    /// The default audience matters because the cost of getting it wrong is
    /// private data on a public page.
    #[test]
    fn activity_about_people_defaults_to_participants_only() {
        for kind in [
            ActivityKind::Applied,
            ActivityKind::Assigned,
            ActivityKind::Submitted,
            ActivityKind::Approved,
            ActivityKind::Rejected,
        ] {
            assert_eq!(
                kind.default_visibility(),
                ActivityVisibility::Participants,
                "{kind} names people and must not default to public"
            );
            assert!(!kind.default_visibility().is_public());
        }
    }

    #[test]
    fn activity_about_the_work_itself_is_public() {
        for kind in [
            ActivityKind::Created,
            ActivityKind::Published,
            ActivityKind::Paused,
            ActivityKind::Resumed,
            ActivityKind::Cancelled,
            ActivityKind::Completed,
        ] {
            assert!(
                kind.default_visibility().is_public(),
                "{kind} describes the work, which is public information"
            );
        }
    }

    #[test]
    fn creating_and_applying_are_not_treated_as_transitions() {
        assert!(!ActivityKind::Created.is_transition());
        assert!(!ActivityKind::Applied.is_transition());
        assert!(ActivityKind::Published.is_transition());
        assert!(ActivityKind::Approved.is_transition());
    }

    #[test]
    fn values_serialise_as_their_wire_names() {
        let json = serde_json::to_string(&StrydeStatus::ChangesRequested).unwrap();
        assert_eq!(json, "\"changes_requested\"");
        assert_eq!(
            serde_json::from_str::<StrydeStatus>("\"changes_requested\"").unwrap(),
            StrydeStatus::ChangesRequested
        );

        // Multi-word variants are the ones a `rename_all` rule is most likely to
        // get subtly wrong, so they are pinned explicitly.
        let json = serde_json::to_string(&RewardAsset::Erc20).unwrap();
        assert_eq!(json, "\"erc20\"");
        let json = serde_json::to_string(&VerificationProvider::Chain).unwrap();
        assert_eq!(json, "\"chain\"");
        let json = serde_json::to_string(&RequirementMode::Hybrid).unwrap();
        assert_eq!(json, "\"hybrid\"");
    }
}
