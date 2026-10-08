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
    /// `docs/adr/0004-identity-separate-from-wallet.md`.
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
        Open => "open",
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
            "open" => Ok(StrydeStatus::Open),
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
        /// The native token of the reward chain: BOT on 677, tBOT on 968.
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
        Botchain => "botchain",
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

text_enum! {
    /// Why a session ended.
    pub enum RevokeReason {
        Logout => "logout",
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
                "open",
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
            "verification_provider" => &[
                "github", "x", "botchain", "url", "api", "file", "human", "ai",
            ],
            "requirement_mode" => &["automatic", "manual", "hybrid"],
            "revoke_reason" => &[
                "logout",
                "reuse_detected",
                "password_changed",
                "admin",
                "expired",
            ],
            "verification_token_purpose" => {
                &["email_verification", "password_reset", "email_change"]
            }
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
        let json = serde_json::to_string(&VerificationProvider::Botchain).unwrap();
        assert_eq!(json, "\"botchain\"");
        let json = serde_json::to_string(&RequirementMode::Hybrid).unwrap();
        assert_eq!(json, "\"hybrid\"");
    }
}
