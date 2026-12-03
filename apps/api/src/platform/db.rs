//! Database pool construction and migrations.

use std::str::FromStr;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

use crate::config::{DatabaseConfig, Environment};

const DESTRUCTIVE_SUBMISSION_MIGRATION: i64 = 11;
const DESTRUCTIVE_SUBMISSION_MIGRATION_APPROVAL: &str = "ALLOW_DESTRUCTIVE_SUBMISSION_MIGRATION";

/// The database handle passed to repositories.
pub type Db = PgPool;

/// A single connection, borrowed from the pool or from a transaction.
///
/// Repositories take `&mut PgConnection` rather than the pool so that the same
/// function works inside a transaction and outside one. A repository that could
/// only take a pool would force every multi-statement operation to either
/// abandon atomicity or reimplement the query.
pub type Conn = sqlx::PgConnection;

/// Connect and verify the connection actually works.
///
/// A pool that is created lazily would let the process start with an unreachable
/// database and only fail on the first request, which turns a deploy mistake
/// into a user-visible outage.
pub async fn connect(config: &DatabaseConfig) -> anyhow::Result<Db> {
    let options = PgConnectOptions::from_str(&config.url)?
        .application_name("stryde-api")
        // A statement that runs longer than the configured bound is a bug or a
        // missing index, not something to wait out. The database enforces it so
        // a cancelled request cannot leave the query running.
        .options([
            (
                "statement_timeout",
                config.statement_timeout.as_millis().to_string(),
            ),
            ("idle_in_transaction_session_timeout", "30000".to_string()),
        ]);

    let pool = PgPoolOptions::new()
        .max_connections(config.max_connections)
        .acquire_timeout(config.acquire_timeout)
        .test_before_acquire(false)
        .connect_with(options)
        .await?;

    Ok(pool)
}

/// Apply pending migrations.
///
/// Migrations are embedded in the binary, so a deploy cannot run a version of
/// the server without the schema it expects.
pub async fn migrate(pool: &Db, environment: Environment) -> anyhow::Result<()> {
    if environment.is_production() {
        let migration_table_exists: bool =
            sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
                .fetch_one(pool)
                .await?;

        let submission_migration_applied = if migration_table_exists {
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (
                    SELECT 1 FROM _sqlx_migrations
                    WHERE version = $1 AND success
                )",
            )
            .bind(DESTRUCTIVE_SUBMISSION_MIGRATION)
            .fetch_one(pool)
            .await?
        } else {
            false
        };

        let explicitly_approved = std::env::var(DESTRUCTIVE_SUBMISSION_MIGRATION_APPROVAL)
            .is_ok_and(|value| value.eq_ignore_ascii_case("true"));

        ensure_destructive_migration_approval(
            environment,
            submission_migration_applied,
            explicitly_approved,
        )?;
    }

    sqlx::migrate!("./migrations").run(pool).await?;
    Ok(())
}

fn ensure_destructive_migration_approval(
    environment: Environment,
    migration_applied: bool,
    explicitly_approved: bool,
) -> anyhow::Result<()> {
    if environment.is_production() && !migration_applied && !explicitly_approved {
        anyhow::bail!(
            "migration 0011 deletes existing Stryde submission history; set {DESTRUCTIVE_SUBMISSION_MIGRATION_APPROVAL}=true only after explicitly approving that data loss"
        );
    }

    Ok(())
}

/// Round-trip check used by the readiness probe.
pub async fn health(pool: &Db) -> Result<(), sqlx::Error> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(pool)
        .await?;
    Ok(())
}

/// Connect using `DATABASE_URL`, for integration tests and local tooling.
pub async fn connect_from_env() -> anyhow::Result<Db> {
    let url = std::env::var("DATABASE_URL")
        .map_err(|_| anyhow::anyhow!("DATABASE_URL must be set to run integration tests"))?;

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&url)
        .await?;

    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destructive_submission_migration_requires_explicit_production_approval() {
        assert!(
            ensure_destructive_migration_approval(Environment::Production, false, false).is_err()
        );
        assert!(
            ensure_destructive_migration_approval(Environment::Production, false, true).is_ok()
        );
        assert!(
            ensure_destructive_migration_approval(Environment::Development, false, false).is_ok()
        );
        assert!(
            ensure_destructive_migration_approval(Environment::Production, true, false).is_ok()
        );
    }
}
