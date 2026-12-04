//! User persistence. All SQL for this module lives here.

use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::Row;
use uuid::Uuid;

use crate::domain::{PlatformRole, UserStatus};
use crate::modules::users::domain::{NewUser, ProfileUpdate, User};
use crate::platform::db::Conn;

/// Columns selected for a user row.
///
/// A macro rather than a `const &str` so that `concat!` can fold it into the
/// `&'static str` that `sqlx::query` requires, keeping the SQL static and the
/// list in one place.
macro_rules! user_columns {
    () => {
        "id, handle, display_name, avatar_url, bio, primary_email, \
         email_verified_at, status, platform_role, website_url, github_url, x_url, \
         other_links, skills, created_at, updated_at"
    };
}

fn map_user(row: &sqlx::postgres::PgRow) -> Result<User, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let platform_role: String = row.try_get("platform_role")?;

    Ok(User {
        id: row.try_get("id")?,
        handle: row.try_get("handle")?,
        display_name: row.try_get("display_name")?,
        avatar_url: row.try_get("avatar_url")?,
        bio: row.try_get("bio")?,
        website_url: row.try_get("website_url")?,
        github_url: row.try_get("github_url")?,
        x_url: row.try_get("x_url")?,
        other_links: row.try_get("other_links")?,
        skills: row.try_get("skills")?,
        primary_email: row.try_get("primary_email")?,
        email_verified_at: row.try_get("email_verified_at")?,
        // A value the schema's CHECK should have prevented. Reported rather than
        // silently defaulted, because defaulting would hide a schema drift.
        status: UserStatus::from_db(&status).map_err(|_| unexpected(&status))?,
        platform_role: PlatformRole::from_str(&platform_role)
            .map_err(|_| unexpected(&platform_role))?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn unexpected(value: &str) -> sqlx::Error {
    sqlx::Error::Decode(format!("unrecognised value `{value}` in a closed column").into())
}

pub async fn insert(conn: &mut Conn, id: Uuid, new: &NewUser) -> sqlx::Result<User> {
    let row = sqlx::query(concat!(
        "INSERT INTO users (id, handle, display_name, primary_email, email_verified_at)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING ",
        user_columns!()
    ))
    .bind(id)
    .bind(&new.handle)
    .bind(&new.display_name)
    .bind(new.primary_email.as_deref())
    .bind(new.email_verified_at)
    .fetch_one(&mut *conn)
    .await?;

    map_user(&row)
}

pub async fn find_by_id(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<User>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        user_columns!(),
        " FROM users WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_user).transpose()
}

pub async fn find_by_handle(conn: &mut Conn, handle: &str) -> sqlx::Result<Option<User>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        user_columns!(),
        " FROM users WHERE handle = lower($1)"
    ))
    .bind(handle)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_user).transpose()
}

/// Find by the sign-in email.
///
/// Matches either the account's own address or an identity's, so that a user who
/// changed their email can still be found by the one they authenticate with.
pub async fn find_by_email(conn: &mut Conn, email: &str) -> sqlx::Result<Option<User>> {
    let row = sqlx::query(concat!(
        "SELECT ",
        user_columns!(),
        " FROM users
         WHERE primary_email = lower($1)
            OR id IN (SELECT user_id FROM auth_identities WHERE email = lower($1))
         LIMIT 1"
    ))
    .bind(email)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_user).transpose()
}

/// The display name and verified email of a user, when they have one.
///
/// Notification emails go only to a verified address: a missing or unverified
/// email simply means no message, never a failed transaction. The display name
/// is returned with the address so a caller renders one message.
pub async fn verified_email_of(
    conn: &mut Conn,
    user_id: Uuid,
) -> sqlx::Result<Option<(String, String)>> {
    let Some(row) = sqlx::query(
        "SELECT display_name, primary_email, email_verified_at
         FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };

    let email: Option<String> = row.try_get("primary_email")?;
    let verified_at: Option<DateTime<Utc>> = row.try_get("email_verified_at")?;
    let display_name: String = row.try_get("display_name")?;

    match (email, verified_at) {
        (Some(email), Some(_)) => Ok(Some((email, display_name))),
        _ => Ok(None),
    }
}

/// Whether a handle is already taken.
pub async fn handle_exists(conn: &mut Conn, handle: &str) -> sqlx::Result<bool> {
    let exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM users WHERE handle = lower($1))",
    )
    .bind(handle)
    .fetch_one(&mut *conn)
    .await?;

    Ok(exists)
}

pub async fn apply_profile_update(
    conn: &mut Conn,
    id: Uuid,
    update: &ProfileUpdate,
) -> sqlx::Result<Option<User>> {
    let row = sqlx::query(concat!(
        "UPDATE users
         SET display_name = COALESCE($2, display_name),
             bio = CASE WHEN $3 THEN $4 ELSE bio END,
             avatar_url = CASE WHEN $5 THEN $6 ELSE avatar_url END,
             website_url = CASE WHEN $7 THEN $8 ELSE website_url END,
             github_url = CASE WHEN $9 THEN $10 ELSE github_url END,
             x_url = CASE WHEN $11 THEN $12 ELSE x_url END,
             other_links = COALESCE($13, other_links),
             skills = COALESCE($14, skills)
         WHERE id = $1
         RETURNING ",
        user_columns!()
    ))
    .bind(id)
    .bind(update.display_name.as_deref())
    // Two flags distinguish "leave this field alone" from "clear it", which a
    // single nullable parameter cannot express.
    .bind(update.bio.is_some())
    .bind(update.bio.clone().flatten())
    .bind(update.avatar_url.is_some())
    .bind(update.avatar_url.clone().flatten())
    .bind(update.website_url.is_some())
    .bind(update.website_url.clone().flatten())
    .bind(update.github_url.is_some())
    .bind(update.github_url.clone().flatten())
    .bind(update.x_url.is_some())
    .bind(update.x_url.clone().flatten())
    .bind(update.other_links.clone())
    .bind(update.skills.clone())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_user).transpose()
}

/// Record that the account's own address is verified.
pub async fn mark_email_verified(conn: &mut Conn, id: Uuid) -> sqlx::Result<Option<User>> {
    let row = sqlx::query(concat!(
        "UPDATE users
         SET email_verified_at = COALESCE(email_verified_at, now())
         WHERE id = $1
         RETURNING ",
        user_columns!()
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_user).transpose()
}

/// Set the account's primary email, clearing verification.
///
/// Clearing verification is the point: a new address is unverified until the
/// token sent to it is consumed.
pub async fn set_primary_email(
    conn: &mut Conn,
    id: Uuid,
    email: &str,
    verified_at: Option<DateTime<Utc>>,
) -> sqlx::Result<Option<User>> {
    let row = sqlx::query(concat!(
        "UPDATE users SET primary_email = lower($2), email_verified_at = $3
         WHERE id = $1
         RETURNING ",
        user_columns!()
    ))
    .bind(id)
    .bind(email)
    .bind(verified_at)
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_user).transpose()
}

pub async fn set_status(
    conn: &mut Conn,
    id: Uuid,
    status: UserStatus,
) -> sqlx::Result<Option<User>> {
    let row = sqlx::query(concat!(
        "UPDATE users SET status = $2 WHERE id = $1 RETURNING ",
        user_columns!()
    ))
    .bind(id)
    .bind(status.as_str())
    .fetch_optional(&mut *conn)
    .await?;

    row.as_ref().map(map_user).transpose()
}

/// A page of users, newest first.
///
/// Cursor pagination rather than offset: on a list that changes while it is being
/// read, an offset silently duplicates and skips rows.
pub async fn list(
    conn: &mut Conn,
    limit: i64,
    cursor: Option<(DateTime<Utc>, Uuid)>,
    search: Option<&str>,
) -> sqlx::Result<Vec<User>> {
    let rows = sqlx::query(concat!("SELECT ", user_columns!(), " FROM users
         WHERE ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3))
           AND ($4::text IS NULL OR handle ILIKE '%' || $4 || '%' OR display_name ILIKE '%' || $4 || '%')
         ORDER BY created_at DESC, id DESC
         LIMIT $1"))
    .bind(limit)
    .bind(cursor.map(|c| c.0))
    .bind(cursor.map(|c| c.1))
    .bind(search)
    .fetch_all(&mut *conn)
    .await?;

    rows.iter().map(map_user).collect()
}
