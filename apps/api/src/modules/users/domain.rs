//! User accounts.
//!
//! A user is the account itself, independent of how they sign in and of any
//! wallet they own. See `docs/decisions.md`.

use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::{PlatformRole, UserStatus};
use crate::error::{AppError, AppResult};

/// A user account.
#[derive(Debug, Clone)]
pub struct User {
    pub id: Uuid,
    pub handle: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub bio: Option<String>,
    pub website_url: Option<String>,
    pub github_url: Option<String>,
    pub x_url: Option<String>,
    pub other_links: serde_json::Value,
    pub skills: Vec<String>,
    pub primary_email: Option<String>,
    pub email_verified_at: Option<DateTime<Utc>>,
    pub status: UserStatus,
    pub platform_role: PlatformRole,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl User {
    /// Whether this account may act. A suspended account keeps its data and its
    /// work; it simply cannot do anything.
    pub fn is_active(&self) -> bool {
        self.status.is_active()
    }

    pub fn email_is_verified(&self) -> bool {
        self.email_verified_at.is_some()
    }
}

/// The public view of a user.
///
/// A separate type from [`User`] rather than a `#[serde(skip)]` on the full
/// record: a field added to the account is not exposed by accident, because
/// exposing it requires adding it here too.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PublicProfile {
    pub id: Uuid,
    pub handle: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub bio: Option<String>,
    pub website_url: Option<String>,
    pub github_url: Option<String>,
    pub x_url: Option<String>,
    pub other_links: serde_json::Value,
    pub skills: Vec<String>,
    pub completed_strydes: i64,
    pub organizations_worked_with: i64,
    pub approved_contributions: i64,
    pub contribution_history: Vec<ContributionView>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ContributionView {
    pub stryde_path: String,
    pub title: String,
    pub organization_name: String,
    pub completed_at: Option<DateTime<Utc>>,
}

/// The private view of the requesting user's own account.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OwnProfile {
    pub id: Uuid,
    pub handle: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub bio: Option<String>,
    pub website_url: Option<String>,
    pub github_url: Option<String>,
    pub x_url: Option<String>,
    pub other_links: serde_json::Value,
    pub skills: Vec<String>,
    pub email: Option<String>,
    pub email_verified: bool,
    pub status: UserStatus,
    pub platform_role: PlatformRole,
    pub created_at: DateTime<Utc>,
}

impl From<&User> for OwnProfile {
    fn from(user: &User) -> Self {
        Self {
            id: user.id,
            handle: user.handle.clone(),
            display_name: user.display_name.clone(),
            avatar_url: user.avatar_url.clone(),
            bio: user.bio.clone(),
            website_url: user.website_url.clone(),
            github_url: user.github_url.clone(),
            x_url: user.x_url.clone(),
            other_links: user.other_links.clone(),
            skills: user.skills.clone(),
            email: user.primary_email.clone(),
            email_verified: user.email_is_verified(),
            status: user.status,
            platform_role: user.platform_role,
            created_at: user.created_at,
        }
    }
}

/// Fields supplied when a user is created.
#[derive(Debug, Clone, Default)]
pub struct NewUser {
    pub handle: String,
    pub display_name: String,
    pub primary_email: Option<String>,
    pub email_verified_at: Option<DateTime<Utc>>,
}

/// Fields a user may change about themselves.
#[derive(Debug, Clone, Default)]
pub struct ProfileUpdate {
    pub display_name: Option<String>,
    pub bio: Option<Option<String>>,
    pub avatar_url: Option<Option<String>>,
    pub website_url: Option<Option<String>>,
    pub github_url: Option<Option<String>>,
    pub x_url: Option<Option<String>>,
    pub other_links: Option<serde_json::Value>,
    pub skills: Option<Vec<String>>,
}

/// The maximum handle length, matching `users_handle_format`.
const HANDLE_MAX: usize = 30;
/// Handles shorter than this are reserved for future system accounts.
const HANDLE_MIN: usize = 3;

/// Normalise an email address to the form the database stores.
///
/// Lowercased, because `users_email_uniq` is a plain unique index and a mixed
/// case address would otherwise become a second account for one person.
pub fn normalize_email(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim().to_lowercase();

    if trimmed.is_empty() {
        return Err(AppError::field("email", "An email address is required."));
    }

    // Deliberately permissive. Address syntax is decided by the receiving mail
    // server; the job here is to reject the obviously wrong without refusing a
    // valid address that happens to look unusual.
    let Some((local, domain)) = trimmed.split_once('@') else {
        return Err(AppError::field(
            "email",
            "That does not look like an email address.",
        ));
    };

    if local.is_empty() || domain.is_empty() || !domain.contains('.') || trimmed.len() > 254 {
        return Err(AppError::field(
            "email",
            "That does not look like an email address.",
        ));
    }

    if trimmed.contains(char::is_whitespace) {
        return Err(AppError::field(
            "email",
            "An email address cannot contain spaces.",
        ));
    }

    Ok(trimmed)
}

/// Validate and normalise a handle.
pub fn validate_handle(raw: &str) -> AppResult<String> {
    let handle = raw.trim().to_lowercase();

    if handle.len() < HANDLE_MIN || handle.len() > HANDLE_MAX {
        return Err(AppError::field(
            "handle",
            format!("A handle must be between {HANDLE_MIN} and {HANDLE_MAX} characters."),
        ));
    }

    let first = handle.chars().next().expect("non-empty by length check");

    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(AppError::field(
            "handle",
            "A handle must start with a letter or a number.",
        ));
    }

    if !handle
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(AppError::field(
            "handle",
            "A handle may contain only letters, numbers, hyphens and underscores.",
        ));
    }

    Ok(handle)
}

/// Validate a display name.
pub fn validate_display_name(raw: &str) -> AppResult<String> {
    let name = raw.trim().to_string();

    if name.is_empty() {
        return Err(AppError::field(
            "display_name",
            "A display name is required.",
        ));
    }

    if name.chars().count() > 80 {
        return Err(AppError::field(
            "display_name",
            "A display name may be at most 80 characters.",
        ));
    }

    Ok(name)
}

/// Validate a bio.
pub fn validate_bio(raw: &str) -> AppResult<String> {
    let bio = raw.trim().to_string();

    if bio.chars().count() > 500 {
        return Err(AppError::field(
            "bio",
            "A bio may be at most 500 characters.",
        ));
    }

    Ok(bio)
}

/// Suggest a handle from a display name or an email address.
///
/// Best-effort: the caller still has to handle a collision, because a
/// suggestion is not a reservation.
pub fn handle_from_seed(seed: &str) -> String {
    let local = seed.split('@').next().unwrap_or(seed);

    let mut handle: String = local
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect();

    // Collapse runs of separators, so `a__b` does not become `a--b`.
    while handle.contains("--") {
        handle = handle.replace("--", "-");
    }

    handle = handle.trim_matches(|c| c == '-' || c == '_').to_string();

    if handle.len() > HANDLE_MAX {
        handle.truncate(HANDLE_MAX);
        handle = handle.trim_end_matches('-').to_string();
    }

    // A handle must start alphanumerically and be long enough to be valid.
    if handle.len() < HANDLE_MIN || !handle.starts_with(|c: char| c.is_ascii_alphanumeric()) {
        let mut candidate: String = handle
            .chars()
            .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
            .collect();
        candidate.push_str(&random_suffix(4));
        handle = candidate;
    }

    if handle.len() < HANDLE_MIN {
        handle.push_str(&random_suffix(4));
    }

    handle
}

/// A short random suffix, for making a colliding handle unique.
pub fn random_suffix(len: usize) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";

    let mut bytes = vec![0u8; len];
    if getrandom::fill(&mut bytes).is_err() {
        // A fixed fallback would make collisions certain rather than unlikely,
        // so this returns something the caller must still retry on.
        return "0000".chars().take(len).collect();
    }

    bytes
        .into_iter()
        .map(|b| ALPHABET[(b as usize) % ALPHABET.len()] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_are_normalised_to_lowercase() {
        assert_eq!(
            normalize_email("  Alice@Example.COM ").expect("valid"),
            "alice@example.com"
        );
    }

    #[test]
    fn malformed_emails_are_rejected_as_a_field_error() {
        for bad in [
            "",
            "  ",
            "no-at-sign",
            "@example.com",
            "alice@",
            "alice@nodot",
            "a b@c.com",
        ] {
            let error = normalize_email(bad).expect_err("must be rejected");
            assert_eq!(
                error.code(),
                crate::error::codes::VALIDATION_FAILED,
                "{bad}"
            );
        }
    }

    #[test]
    fn handles_are_normalised_and_validated() {
        assert_eq!(validate_handle("  Alice-B  ").expect("valid"), "alice-b");
        assert_eq!(validate_handle("abc123").expect("valid"), "abc123");
    }

    #[test]
    fn invalid_handles_are_rejected() {
        assert!(validate_handle("ab").is_err());
        assert!(validate_handle("a").is_err());
        assert!(validate_handle(&"a".repeat(31)).is_err());
        assert!(validate_handle("-leading").is_err());
        assert!(validate_handle("_leading").is_err());
        assert!(validate_handle("has space").is_err());
        assert!(validate_handle("has.dot").is_err());
        assert!(validate_handle("").is_err());
    }

    #[test]
    fn a_handle_may_not_be_started_with_a_separator() {
        for bad in ["-abc", "_abc"] {
            let error = validate_handle(bad).expect_err("must be rejected");
            assert!(
                error.detail().contains("start with"),
                "got: {}",
                error.detail()
            );
        }
    }

    #[test]
    fn display_names_are_trimmed_and_length_capped() {
        assert_eq!(validate_display_name("  Alice  ").expect("valid"), "Alice");
        assert!(validate_display_name("").is_err());
        assert!(validate_display_name("   ").is_err());
        assert!(validate_display_name(&"a".repeat(81)).is_err());
        assert!(validate_display_name(&"a".repeat(80)).is_ok());
    }

    #[test]
    fn bios_are_capped() {
        assert!(validate_bio(&"a".repeat(500)).is_ok());
        assert!(validate_bio(&"a".repeat(501)).is_err());
    }

    #[test]
    fn a_suggested_handle_is_always_valid() {
        // Whatever the seed, the suggestion has to satisfy the same rules the
        // user's own input would.
        for seed in [
            "alice@example.com",
            "Alice Smith",
            "a@b.com",
            "@@weird@@",
            "Unicode Name",
            "x",
            "!!!",
            "verylonglocalpartthatgoesonandonandon@example.com",
        ] {
            let handle = handle_from_seed(seed);
            assert!(
                validate_handle(&handle).is_ok(),
                "seed {seed:?} produced invalid handle {handle:?}"
            );
        }
    }

    #[test]
    fn a_suggested_handle_is_recognisable_as_the_seed() {
        assert_eq!(handle_from_seed("alice@example.com"), "alice");
        assert_eq!(handle_from_seed("Alice Smith"), "alice-smith");
        assert_eq!(handle_from_seed("a_b"), "a-b");
    }

    #[test]
    fn a_suggested_handle_is_capped_at_the_maximum() {
        let handle = handle_from_seed(&format!("{}@example.com", "a".repeat(60)));
        assert!(handle.len() <= HANDLE_MAX, "got {handle:?}");
    }

    #[test]
    fn random_suffixes_vary_and_respect_their_length() {
        let suffixes: std::collections::HashSet<String> =
            (0..50).map(|_| random_suffix(4)).collect();

        assert_eq!(suffixes.len(), 50, "suffixes must not repeat");
        for suffix in &suffixes {
            assert_eq!(suffix.len(), 4);
            assert!(
                suffix
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            );
        }
    }

    #[test]
    fn the_public_profile_does_not_carry_private_fields() {
        let user = User {
            id: Uuid::now_v7(),
            handle: "alice".into(),
            display_name: "Alice".into(),
            avatar_url: None,
            bio: Some("Builds things".into()),
            website_url: None,
            github_url: None,
            x_url: None,
            other_links: serde_json::json!([]),
            skills: vec![],
            primary_email: Some("alice@example.com".into()),
            email_verified_at: Some(Utc::now()),
            status: UserStatus::Active,
            platform_role: PlatformRole::Admin,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };

        let public = PublicProfile {
            id: user.id,
            handle: user.handle.clone(),
            display_name: user.display_name.clone(),
            avatar_url: user.avatar_url.clone(),
            bio: user.bio.clone(),
            website_url: user.website_url.clone(),
            github_url: user.github_url.clone(),
            x_url: user.x_url.clone(),
            other_links: user.other_links.clone(),
            skills: user.skills.clone(),
            completed_strydes: 0,
            organizations_worked_with: 0,
            approved_contributions: 0,
            contribution_history: vec![],
            created_at: user.created_at,
        };
        let json = serde_json::to_string(&public).expect("serialisable");

        assert!(!json.contains("alice@example.com"), "email must not leak");
        assert!(
            !json.contains("admin"),
            "a platform role must not be published"
        );
        assert!(!json.contains("status"));
        assert!(json.contains("alice"));

        // The owner's own view does include them.
        let own = serde_json::to_string(&OwnProfile::from(&user)).expect("serialisable");
        assert!(own.contains("alice@example.com"));
    }
}
