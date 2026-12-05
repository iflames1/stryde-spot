//! StrydeSpot API entry point.
//!
//! One binary, several modes. `serve` runs the HTTP server and `worker` drains
//! the outbox and the job queue. They are separate processes in every
//! environment because they scale and fail independently — a stuck consumer must
//! not stop the API from answering — but they share this binary so that local
//! development, the Docker image, and the deploy configuration all refer to one
//! artifact.
//!
//! Modes are taken from `argv` rather than from a CLI framework: there are four
//! of them, they take no options, and a parser dependency would be more surface
//! than the thing it parses.

use std::sync::Arc;

use anyhow::Context as _;
use stryde_api::config::Config;
use stryde_api::http::bootstrap::{self, Dependencies};
use stryde_api::http::router;
use stryde_api::platform::{cache::Cache, clock::SystemClock, db, email, events, jobs};
use stryde_api::{telemetry, workers};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Two TLS stacks are compiled in: reqwest pulls aws-lc-rs and the redis
    // TLS feature pulls ring. rustls refuses to guess between them, so the
    // provider is chosen explicitly before any TLS-using dependency starts.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    // `.env` is a development convenience. It is loaded before configuration is
    // read, and its absence is not an error, because deployed environments
    // provide real variables.
    let _ = dotenvy::dotenv();

    let mode = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "serve".to_string());

    let config = Config::from_env().context("loading configuration")?;
    telemetry::init(&config)?;

    match mode.as_str() {
        "serve" => serve(config).await,
        "worker" => worker(config).await,
        "migrate" => migrate(config).await,
        "check-config" => {
            print_config(&config);
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print_usage();
            Ok(())
        }
        other => {
            eprintln!("unrecognised mode `{other}`\n");
            print_usage();
            std::process::exit(2);
        }
    }
}

fn print_usage() {
    println!(
        "stryde-api <mode>\n\n\
         Modes:\n\
           serve         run the HTTP API\n\
           worker        drain the domain event outbox and the job queue\n\
           migrate       apply pending database migrations and exit\n\
           check-config  validate the environment and print what was understood\n\
           help          show this message\n\n\
         Configuration is read from the environment; see .env.example."
    );
}

/// Print what the environment was understood to mean.
///
/// Deliberately contains no secret values: an operator diagnosing a deployment
/// needs to know that a secret was *read*, not what it was.
fn print_config(config: &Config) {
    println!(
        "environment:  {}\n\
         listen:       {}\n\
         public url:   {}\n\
         cors:         {}\n\
         database:     {} connections, {}s acquire timeout\n\
         cache:        configured\n\
         email:        {}\n\
         log:          {} ({})\n\
         google:       {}\n\
         siwe domain:  {}\n\
         escrow:       {} (chain {}, token {})",
        config.environment,
        config.api.socket_addr(),
        config.api.public_url,
        config.api.cors_origins.join(", "),
        config.database.max_connections,
        config.database.acquire_timeout.as_secs(),
        config.email.provider,
        config.telemetry.log_level,
        if config.telemetry.json {
            "json"
        } else {
            "human"
        },
        if config.auth.google.is_configured() {
            "configured"
        } else {
            "not configured"
        },
        config.auth.siwe.domain,
        if config.escrow.enabled() {
            "configured"
        } else {
            "not configured"
        },
        config.escrow.chain_id,
        config.escrow.token_symbol,
    );
}

/// Open the shared dependencies, failing fast on any of them.
async fn connect(config: &Config) -> anyhow::Result<(db::Db, Cache)> {
    let database = db::connect(&config.database)
        .await
        .context("connecting to the database")?;

    let cache = Cache::connect(&config.redis.url).context("configuring the cache")?;

    Ok((database, cache))
}

fn build_email_sender(config: &Config) -> anyhow::Result<Arc<dyn email::EmailSender>> {
    email::build_sender(config).context("building the email transport")
}

/// Run the HTTP server until a shutdown signal arrives.
async fn serve(config: Config) -> anyhow::Result<()> {
    let config = Arc::new(config);

    let (database, cache) = connect(&config).await?;

    // Migrations run at boot outside production so a fresh checkout is usable
    // with one command. In production they are an explicit step, because several
    // instances start at once and a schema change deserves its own moment.
    if !config.environment.is_production() {
        db::migrate(&database, config.environment)
            .await
            .context("applying migrations")?;
    }

    // Prove the cache is reachable now. The connection is lazy, so without this
    // a deploy with an unreachable Redis would look healthy until the first
    // sign-in attempt.
    cache.health().await.context("the cache is not reachable")?;

    let email_sender = build_email_sender(&config)?;
    if config.email.provider == stryde_api::config::EmailProvider::Log {
        tracing::warn!("emails are written to the log and not delivered");
    } else {
        // Prove the transport is usable now. Without this a deploy with a bad
        // Resend key would look healthy until the first signup.
        email_sender
            .health()
            .await
            .context("the email transport is not usable")?;
    }

    let verification = bootstrap::verification_engine(
        &config,
        database.clone(),
        cache.clone(),
        Arc::new(SystemClock),
    );

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);

    let mut state = bootstrap::assemble(Dependencies {
        config: config.clone(),
        db: database,
        cache,
        clock: Arc::new(SystemClock),
        email: email_sender.clone(),
        events: Arc::new(events::EventBus::empty()),
        jobs: Arc::new(workers::build_registry(email_sender, verification, None)),
    });
    state.shutdown = Some(shutdown_rx.clone());

    let app = router::build(state);
    let address = config.api.socket_addr();

    let listener = tokio::net::TcpListener::bind(address)
        .await
        .with_context(|| format!("binding {address}"))?;

    tracing::info!(
        address = %address,
        environment = %config.environment,
        public_url = %config.api.public_url,
        docs = router::serves_docs(config.environment),
        "api listening"
    );

    tokio::spawn(async move {
        if let Err(error) = shutdown_signal().await {
            tracing::error!(error = ?error, "failed to listen for a shutdown signal");
        }
        let _ = shutdown_tx.send(true);
    });

    let mut graceful_shutdown = shutdown_rx.clone();
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = graceful_shutdown.wait_for(|shutdown| *shutdown).await;
    });
    let server = std::future::IntoFuture::into_future(server);
    tokio::pin!(server);

    let mut shutdown_observer = shutdown_rx.clone();
    tokio::select! {
        result = &mut server => result.context("serving")?,
        _ = shutdown_observer.wait_for(|shutdown| *shutdown) => {
            match tokio::time::timeout(std::time::Duration::from_secs(10), &mut server).await {
                Ok(result) => result.context("serving")?,
                Err(_) => tracing::warn!("api shutdown timed out while draining active connections"),
            }
        }
    }

    tracing::info!("api stopped");
    Ok(())
}

/// Drain the outbox and the job queue until a shutdown signal arrives.
async fn worker(config: Config) -> anyhow::Result<()> {
    let config = Arc::new(config);
    let (database, cache) = connect(&config).await?;

    // Proving the cache is reachable at boot rather than at the first job that
    // needs it: a broken dependency should stop a deploy, not a delivery.
    cache.health().await.context("cache is not reachable")?;

    let email_sender = build_email_sender(&config)?;
    if config.email.provider == stryde_api::config::EmailProvider::Log {
        tracing::warn!("emails are written to the log and not delivered");
    } else {
        email_sender
            .health()
            .await
            .context("the email transport is not usable")?;
    }
    let verification = bootstrap::verification_engine(
        &config,
        database.clone(),
        cache.clone(),
        Arc::new(SystemClock),
    );
    let escrow = bootstrap::worker_escrow(&config, database.clone(), Arc::new(SystemClock));
    let registry = Arc::new(workers::build_registry(
        email_sender,
        verification,
        Some(escrow),
    ));

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);

    tokio::spawn(async move {
        if let Err(error) = shutdown_signal().await {
            tracing::error!(error = ?error, "failed to listen for a shutdown signal");
        }
        let _ = shutdown_tx.send(true);
    });

    tracing::info!(
        instance_id = %config.jobs.instance_id,
        kinds = ?registry.kinds(),
        "worker starting"
    );

    let outbox = events::run_worker(
        database.clone(),
        Arc::new(events::EventBus::empty()),
        config.jobs.outbox_poll_interval,
        shutdown_rx.clone(),
    );

    let queue = jobs::run_worker(
        database.clone(),
        registry,
        config.jobs.instance_id.clone(),
        config.jobs.job_poll_interval,
        config.jobs.job_lease,
        std::time::Duration::from_secs(5),
        shutdown_rx.clone(),
    );

    // `try_join` rather than `join`: a failure in one loop should stop the
    // process, not leave half a worker running.
    tokio::try_join!(outbox, queue)?;

    tracing::info!("worker stopped");
    Ok(())
}

/// Apply migrations and exit.
async fn migrate(config: Config) -> anyhow::Result<()> {
    let database = db::connect(&config.database)
        .await
        .context("connecting to the database")?;

    db::migrate(&database, config.environment)
        .await
        .context("applying migrations")?;

    println!("migrations applied");
    Ok(())
}

/// Resolve when the process is asked to stop.
async fn shutdown_signal() -> anyhow::Result<()> {
    use tokio::signal;

    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .context("installing the interrupt handler")?;
        Ok::<(), anyhow::Error>(())
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .context("installing the termination handler")?
            .recv()
            .await;
        Ok(())
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<Result<(), anyhow::Error>>();

    tokio::select! {
        result = ctrl_c => result,
        result = terminate => result,
    }
}
