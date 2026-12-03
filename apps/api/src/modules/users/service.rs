//! User use cases.

use std::sync::Arc;

use sqlx::Row;
use uuid::Uuid;

use crate::error::{AppError, AppResult, codes};
use crate::modules::activity;
use crate::modules::users::domain::{
    ContributionView, NewUser, OwnProfile, ProfileUpdate, PublicProfile, User, handle_from_seed,
    normalize_email, random_suffix, validate_bio, validate_display_name, validate_handle,
};
use crate::modules::users::repo;
use crate::platform::clock::Clock;
use crate::platform::db::Db;

fn validate_profile_url(
    value: Option<Option<String>>,
    field: &'static str,
) -> AppResult<Option<Option<String>>> {
    let Some(Some(raw)) = value.as_ref() else {
        return Ok(value);
    };
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(Some(None));
    }

    let parsed = reqwest::Url::parse(raw)
        .map_err(|_| AppError::field(field, "Enter a complete http or https URL."))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::field(
            field,
            "Enter a complete http or https URL.",
        ));
    }

    Ok(Some(Some(parsed.to_string())))
}

fn validate_other_links(value: serde_json::Value) -> AppResult<serde_json::Value> {
    let links = value.as_array().ok_or_else(|| {
        AppError::field("other_links", "Links must be a list of labels and URLs.")
    })?;
    if links.len() > 10 {
        return Err(AppError::field(
            "other_links",
            "Add no more than 10 additional links.",
        ));
    }

    let mut validated = Vec::with_capacity(links.len());
    for link in links {
        let label = link
            .get("label")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty() && value.len() <= 40)
            .ok_or_else(|| {
                AppError::field("other_links", "Each link needs a label of 1–40 characters.")
            })?;
        let url = link
            .get("url")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| AppError::field("other_links", "Each link needs a URL."))?;
        let checked = validate_profile_url(Some(Some(url.to_owned())), "other_links")?
            .flatten()
            .expect("a validated URL is present");
        validated.push(serde_json::json!({ "label": label, "url": checked }));
    }

    Ok(serde_json::Value::Array(validated))
}

fn validate_skills(skills: Vec<String>) -> AppResult<Vec<String>> {
    if skills.len() > 20 {
        return Err(AppError::field("skills", "Add no more than 20 skills."));
    }
    let mut validated: Vec<String> = Vec::with_capacity(skills.len());
    for skill in skills {
        let skill = skill.trim();
        if skill.is_empty() || skill.len() > 40 {
            return Err(AppError::field(
                "skills",
                "Each skill must be between 1 and 40 characters.",
            ));
        }
        if !validated
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(skill))
        {
            validated.push(skill.to_owned());
        }
    }
    Ok(validated)
}
use crate::platform::events::{ActorRef, AggregateType, DomainEventDraft, EventType};

/// A dial that names the source of the request, so the event log can tell a
/// password signup from a wallet one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignupMethod {
    Password,
    Google,
    Wallet,
}

impl SignupMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            SignupMethod::Password => "password",
            SignupMethod::Google => "google",
            SignupMethod::Wallet => "wallet",
        }
    }
}

#[derive(Clone)]
pub struct UserService {
    db: Db,
    clock: Arc<dyn Clock>,
}

impl UserService {
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Create an account, generating a free handle.
    ///
    /// The caller supplies a display name and optionally a preferred handle. A
    /// handle is a public identifier, so a collision is resolved by making the
    /// new one unique rather than by failing: refusing a signup because somebody
    /// else took `alice` would be a poor first impression.
    pub async fn create(
        &self,
        conn: &mut crate::platform::db::Conn,
        display_name: &str,
        preferred_handle: Option<&str>,
        email: Option<&str>,
        email_verified: bool,
        method: SignupMethod,
    ) -> AppResult<User> {
        let display_name = validate_display_name(display_name)?;

        let email = match email {
            Some(raw) => Some(normalize_email(raw)?),
            None => None,
        };

        if let Some(email) = &email
            && repo::find_by_email(conn, email).await?.is_some()
        {
            return Err(AppError::conflict(
                codes::EMAIL_ALREADY_REGISTERED,
                "An account already uses that email address.",
            ));
        }

        let handle = self
            .resolve_handle(conn, preferred_handle, &display_name, email.as_deref())
            .await?;

        let id = crate::platform::ids::new_id();
        let verified_at = email_verified.then(|| self.clock.now());

        let user = repo::insert(
            conn,
            id,
            &NewUser {
                handle,
                display_name,
                primary_email: email,
                email_verified_at: verified_at,
            },
        )
        .await?;

        crate::platform::events::append(
            conn,
            DomainEventDraft::new(
                EventType::UserCreated,
                AggregateType::User,
                user.id,
                ActorRef::user(user.id),
                serde_json::json!({
                    "method": method.as_str(),
                    "handle": user.handle,
                    "has_email": user.primary_email.is_some(),
                }),
            ),
        )
        .await?;

        Ok(user)
    }

    /// Pick a handle that is free, trying the preference first.
    async fn resolve_handle(
        &self,
        conn: &mut crate::platform::db::Conn,
        preferred: Option<&str>,
        display_name: &str,
        email: Option<&str>,
    ) -> AppResult<String> {
        // An explicit preference is validated strictly: if the user chose a
        // handle, being silently given a different one is worse than being told
        // it is taken.
        if let Some(preferred) = preferred {
            let handle = validate_handle(preferred)?;

            if repo::handle_exists(conn, &handle).await? {
                return Err(AppError::conflict(
                    codes::HANDLE_TAKEN,
                    "That handle is already taken.",
                ));
            }

            return Ok(handle);
        }

        let seed = if display_name.trim().is_empty() {
            email.unwrap_or("user")
        } else {
            display_name
        };

        let base = handle_from_seed(seed);

        if !repo::handle_exists(conn, &base).await? {
            return Ok(base);
        }

        // A handful of attempts, each with fresh entropy. Enough that a
        // collision means bad luck rather than a stuck loop.
        for _ in 0..8 {
            let mut candidate = base.clone();
            candidate.truncate(26);
            candidate.push('-');
            candidate.push_str(&random_suffix(3));

            if !repo::handle_exists(conn, &candidate).await? {
                return Ok(candidate);
            }
        }

        Err(AppError::conflict(
            codes::HANDLE_TAKEN,
            "We could not allocate a handle just now. Try a different display name.",
        ))
    }

    pub async fn by_id(&self, conn: &mut crate::platform::db::Conn, id: Uuid) -> AppResult<User> {
        repo::find_by_id(conn, id)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))
    }

    pub async fn by_handle(
        &self,
        conn: &mut crate::platform::db::Conn,
        handle: &str,
    ) -> AppResult<User> {
        let handle = validate_handle(handle)?;

        repo::find_by_handle(conn, &handle)
            .await?
            .ok_or_else(|| AppError::not_found("No account with that handle."))
    }

    pub async fn public_profile(&self, handle: &str) -> AppResult<PublicProfile> {
        let mut conn = self.db.acquire().await?;
        let user = self.by_handle(&mut conn, handle).await?;

        let counts = sqlx::query(
            "SELECT
                count(*) FILTER (WHERE s.status = 'approved') AS approved_contributions,
                count(DISTINCT st.id) FILTER (WHERE s.status = 'approved' AND st.status = 'completed') AS completed_strydes,
                count(DISTINCT o.id) FILTER (WHERE s.status = 'approved' AND st.status = 'completed') AS organizations_worked_with
             FROM submissions s
             JOIN strydes st ON st.id = s.stryde_id
             JOIN projects p ON p.id = st.project_id
             JOIN organizations o ON o.id = p.organization_id
             WHERE s.contributor_user_id = $1
               AND st.visibility = 'public'",
        )
        .bind(user.id)
        .fetch_one(&mut *conn)
        .await?;

        let history_rows = sqlx::query(
            "SELECT st.path AS stryde_path, st.title, o.name AS organization_name,
                    st.completed_at
             FROM submissions s
             JOIN strydes st ON st.id = s.stryde_id
             JOIN projects p ON p.id = st.project_id
             JOIN organizations o ON o.id = p.organization_id
             WHERE s.contributor_user_id = $1
               AND s.status = 'approved'
               AND st.visibility = 'public'
               AND st.status = 'completed'
             ORDER BY st.completed_at DESC NULLS LAST
             LIMIT 20",
        )
        .bind(user.id)
        .fetch_all(&mut *conn)
        .await?;

        let history = history_rows
            .iter()
            .map(|row| {
                Ok(ContributionView {
                    stryde_path: row.try_get("stryde_path")?,
                    title: row.try_get("title")?,
                    organization_name: row.try_get("organization_name")?,
                    completed_at: row.try_get("completed_at")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;

        Ok(PublicProfile {
            id: user.id,
            handle: user.handle,
            display_name: user.display_name,
            avatar_url: user.avatar_url,
            bio: user.bio,
            website_url: user.website_url,
            github_url: user.github_url,
            x_url: user.x_url,
            other_links: user.other_links,
            skills: user.skills,
            completed_strydes: counts.try_get("completed_strydes")?,
            organizations_worked_with: counts.try_get("organizations_worked_with")?,
            approved_contributions: counts.try_get("approved_contributions")?,
            contribution_history: history,
            created_at: user.created_at,
        })
    }

    pub async fn own_profile(&self, id: Uuid) -> AppResult<OwnProfile> {
        let mut conn = self.db.acquire().await?;
        let user = self.by_id(&mut conn, id).await?;

        Ok(OwnProfile::from(&user))
    }

    pub async fn update_profile(&self, id: Uuid, update: ProfileUpdate) -> AppResult<OwnProfile> {
        let update = ProfileUpdate {
            display_name: match update.display_name {
                Some(name) => Some(validate_display_name(&name)?),
                None => None,
            },
            bio: match update.bio {
                Some(Some(bio)) => Some(Some(validate_bio(&bio)?)),
                Some(None) => Some(None),
                None => None,
            },
            avatar_url: update.avatar_url,
            website_url: validate_profile_url(update.website_url, "website_url")?,
            github_url: validate_profile_url(update.github_url, "github_url")?,
            x_url: validate_profile_url(update.x_url, "x_url")?,
            other_links: update.other_links.map(validate_other_links).transpose()?,
            skills: update.skills.map(validate_skills).transpose()?,
        };

        let mut tx = self.db.begin().await?;

        let user = repo::apply_profile_update(&mut tx, id, &update)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::UserUpdated,
                AggregateType::User,
                user.id,
                ActorRef::user(user.id),
                serde_json::json!({ "handle": user.handle }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(OwnProfile::from(&user))
    }

    /// Suspend or reinstate an account. Platform administrators only.
    pub async fn set_status(
        &self,
        id: Uuid,
        status: crate::domain::UserStatus,
        actor: &crate::authz::Actor,
    ) -> AppResult<OwnProfile> {
        let mut tx = self.db.begin().await?;

        let user = repo::set_status(&mut tx, id, status)
            .await?
            .ok_or_else(|| AppError::not_found("That account no longer exists."))?;

        // Suspension must end the sessions, not just forbid new ones. A valid
        // access token issued before the suspension would otherwise keep working.
        if !status.is_active() {
            crate::modules::auth::repo::revoke_all_sessions(
                &mut tx,
                id,
                crate::domain::RevokeReason::Admin,
            )
            .await?;
        }

        crate::platform::events::append(
            &mut tx,
            DomainEventDraft::new(
                EventType::UserSuspended,
                AggregateType::User,
                user.id,
                activity::actor_ref(actor),
                serde_json::json!({ "status": status.as_str() }),
            ),
        )
        .await?;

        tx.commit().await?;

        Ok(OwnProfile::from(&user))
    }

    /// Resolve a handle to an id, for callers that only need the reference.
    pub async fn id_for_handle(&self, handle: &str) -> AppResult<Uuid> {
        let mut conn = self.db.acquire().await?;
        Ok(self.by_handle(&mut conn, handle).await?.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_urls_only_allow_http_and_https() {
        assert!(
            validate_profile_url(Some(Some("https://example.com".into())), "website_url").is_ok()
        );
        assert!(
            validate_profile_url(Some(Some("javascript:alert(1)".into())), "website_url").is_err()
        );
        assert!(validate_profile_url(Some(Some("".into())), "website_url").is_ok());
    }

    #[test]
    fn profile_skills_are_bounded_and_case_insensitively_unique() {
        assert_eq!(
            validate_skills(vec!["Rust".into(), " rust ".into(), "Design".into()])
                .expect("valid skills"),
            vec!["Rust", "Design"]
        );
        assert!(validate_skills(vec!["x".repeat(41)]).is_err());
    }
}
