//! Database pool construction and migrations.

use std::str::FromStr;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

use crate::config::DatabaseConfig;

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
pub async fn migrate(pool: &Db) -> anyhow::Result<()> {
    sqlx::migrate!("./migrations").run(pool).await?;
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
