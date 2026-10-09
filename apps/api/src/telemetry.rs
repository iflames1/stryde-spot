//! Logging setup.
//!
//! One subscriber, installed once, before anything else runs. Locally it renders
//! for a human; in production it emits JSON, because log lines there are read by
//! machines rather than people.
//!
//! Secrets are kept out of logs structurally rather than by convention: values
//! that must never be logged are wrapped in `platform::crypto::Secret`, whose
//! `Debug` and `Display` output is redacted, and token or password values are
//! never bound to a tracing field in the first place.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::Config;

/// Install the global subscriber. Idempotent enough to call from tests: a second
/// call is ignored rather than panicking, so a test binary can set it up twice
/// without a fight.
pub fn init(config: &Config) -> anyhow::Result<()> {
    let filter = filter_for(config);

    let registry = tracing_subscriber::registry().with(filter);

    if config.telemetry.json {
        let layer = tracing_subscriber::fmt::layer()
            .json()
            // Flatten so an operator can query `request_id` as a top-level field
            // instead of digging through nested span objects.
            .flatten_event(true)
            .with_current_span(true)
            .with_span_list(false)
            .with_target(true)
            .with_level(true);

        registry.with(layer).try_init().ok();
    } else {
        let layer = tracing_subscriber::fmt::layer()
            .with_target(true)
            .with_level(true)
            .with_ansi(true);

        registry.with(layer).try_init().ok();
    }

    Ok(())
}

/// Build the filter.
///
/// `RUST_LOG` wins when set, because that is what a developer reaching for a
/// verbose trace expects. Otherwise the configured level applies to everything,
/// and this crate is pinned to it explicitly so a dependency's chatter cannot
/// bury our own lines.
fn filter_for(config: &Config) -> EnvFilter {
    if let Ok(from_env) = std::env::var("RUST_LOG")
        && !from_env.trim().is_empty()
    {
        return EnvFilter::new(from_env);
    }

    let level = config.telemetry.log_level.trim().to_ascii_lowercase();
    let level = match level.as_str() {
        "trace" | "debug" | "info" | "warn" | "error" => level,
        // A typo in LOG_LEVEL must not silence the service.
        _ => "info".to_string(),
    };

    EnvFilter::new(format!("{level},stryde_api={level}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::EnvSource;

    fn config_with(level: &str) -> Config {
        Config::from_source(EnvSource::from_pairs([
            (
                "DATABASE_URL",
                "postgres://stryde:stryde@localhost:5432/stryde_spot",
            ),
            ("REDIS_URL", "redis://localhost:6379"),
            (
                "JWT_SECRET",
                "a-test-secret-that-is-comfortably-longer-than-thirty-two-bytes",
            ),
            ("LOG_LEVEL", level),
            // Keep the test independent of the ambient environment, which
            // may have RUST_LOG set by the developer or CI.
            ("RUST_LOG", ""),
        ]))
        .expect("configuration should load")
    }

    #[test]
    fn json_output_is_forced_in_production() {
        let config = Config::from_source(EnvSource::from_pairs([
            (
                "DATABASE_URL",
                "postgres://stryde:stryde@localhost:5432/stryde_spot",
            ),
            ("REDIS_URL", "redis://localhost:6379"),
            (
                "JWT_SECRET",
                "a-production-grade-secret-that-is-long-enough-to-pass",
            ),
            ("ENVIRONMENT", "production"),
            ("API_PUBLIC_URL", "https://api.strydespot.io"),
            ("API_CORS_ORIGINS", "https://strydespot.io"),
            ("EMAIL_PROVIDER", "smtp"),
            // Production refuses to start without this, because the provider
            // credentials it protects cannot be recovered if the key changes.
            (
                "CREDENTIAL_ENCRYPTION_KEY",
                "a-production-grade-credential-key-of-its-own",
            ),
        ]))
        .expect("configuration should load");

        assert!(
            config.telemetry.json,
            "production logs must be machine-readable"
        );
    }

    #[test]
    fn development_logs_are_human_readable_by_default() {
        assert!(!config_with("debug").telemetry.json);
    }

    #[test]
    fn an_unrecognised_level_does_not_silence_the_service() {
        // A typo must fall back to a usable level rather than filtering
        // everything out, which would look like a service that logs nothing.
        let filter = filter_for(&config_with("verbose-ish"));
        assert!(filter.to_string().contains("info"), "got {filter}");
    }

    #[test]
    fn the_configured_level_is_applied() {
        let filter = filter_for(&config_with("warn"));
        assert!(filter.to_string().contains("warn"), "got {filter}");
    }
}
