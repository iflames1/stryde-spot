//! Typed application configuration.
//!
//! Every value the process needs is read from the environment exactly once, at
//! boot, and validated into the types below. A missing or malformed value is a
//! startup failure carrying a readable message — never a runtime `500` that
//! surfaces when a user happens to hit the one code path that reads it.

use std::{collections::HashMap, env, fmt, net::SocketAddr, str::FromStr, time::Duration};

/// Deployment target. Drives log format, secret strictness and error verbosity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    Development,
    Test,
    Production,
}

impl Environment {
    pub fn is_production(self) -> bool {
        matches!(self, Environment::Production)
    }

    pub fn is_development(self) -> bool {
        matches!(self, Environment::Development)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Environment::Development => "development",
            Environment::Test => "test",
            Environment::Production => "production",
        }
    }
}

impl FromStr for Environment {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "development" | "dev" | "local" => Ok(Environment::Development),
            "test" | "ci" => Ok(Environment::Test),
            "production" | "prod" => Ok(Environment::Production),
            other => Err(format!(
                "expected one of development, test, production — got `{other}`"
            )),
        }
    }
}

impl fmt::Display for Environment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Completed configuration. Immutable once built and shared by everything that
/// needs it, so no code path can observe a half-configured process.
#[derive(Debug, Clone)]
pub struct Config {
    pub environment: Environment,
    pub api: ApiConfig,
    pub database: DatabaseConfig,
    pub redis: RedisConfig,
    pub auth: AuthConfig,
    pub connections: ConnectionsConfig,
    pub email: EmailConfig,
    pub jobs: JobsConfig,
    pub rate_limit: RateLimitConfig,
    pub telemetry: TelemetryConfig,
    pub escrow: EscrowConfig,
}

#[derive(Debug, Clone)]
pub struct ApiConfig {
    pub host: String,
    pub port: u16,
    /// Canonical public origin of the API, with no trailing slash. Used for the
    /// SIWE `URI` field and for absolute links in outbound email.
    pub public_url: String,
    /// Origins allowed by CORS. The web app's origin must be listed here.
    pub cors_origins: Vec<String>,
    /// Where the web application lives. Used to build the links in
    /// verification and reset emails, which must point at a page a person can
    /// open rather than at the API.
    pub web_url: String,
}

impl ApiConfig {
    pub fn socket_addr(&self) -> SocketAddr {
        // Bind addresses are resolved by the OS, so a hostname is acceptable.
        let host = self.host.as_str();
        let host = if host.is_empty() { "0.0.0.0" } else { host };
        let ip: std::net::IpAddr = host
            .parse()
            .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
        SocketAddr::new(ip, self.port)
    }
}

#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    pub url: String,
    pub max_connections: u32,
    pub acquire_timeout: Duration,
    pub statement_timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct RedisConfig {
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub jwt_secret: String,
    pub access_ttl: Duration,
    pub refresh_ttl: Duration,
    pub google: GoogleConfig,
    pub siwe: SiweConfig,
    /// Key material for encrypting stored provider credentials.
    ///
    /// Falls back to the JWT secret in development so that a fresh clone runs
    /// without ceremony; production refuses to start without an explicit value,
    /// because rotating a signing secret should not silently make every stored
    /// provider token unreadable.
    pub credential_key: crate::platform::crypto::CredentialKey,
}

/// OAuth applications for the providers a contributor can connect.
///
/// Each is independent: an operator may configure GitHub and not X. A condition
/// exists in this build regardless of configuration — the catalog is a fact
/// about the code — so an unconfigured provider does not make a Stryde invalid.
/// It means the check cannot be satisfied automatically, and the engine routes
/// it to a person. Submission is only blocked where a connection is actually
/// obtainable.
#[derive(Debug, Clone, Default)]
pub struct ConnectionsConfig {
    pub github: OAuthClient,
    pub x: OAuthClient,
}

impl ConnectionsConfig {
    /// Which providers this deployment can actually connect.
    pub fn configured(&self) -> Vec<crate::domain::ConnectionProvider> {
        let mut providers = Vec::new();
        if self.github.is_configured() {
            providers.push(crate::domain::ConnectionProvider::Github);
        }
        if self.x.is_configured() {
            providers.push(crate::domain::ConnectionProvider::X);
        }
        providers
    }

    pub fn for_provider(&self, provider: crate::domain::ConnectionProvider) -> &OAuthClient {
        match provider {
            crate::domain::ConnectionProvider::Github => &self.github,
            crate::domain::ConnectionProvider::X => &self.x,
        }
    }
}

/// One OAuth 2.0 client.
#[derive(Clone, Default)]
pub struct OAuthClient {
    pub client_id: Option<String>,
    /// Never logged and never returned.
    pub client_secret: Option<String>,
    pub redirect_uri: Option<String>,
}

impl fmt::Debug for OAuthClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthClient")
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "[redacted]"),
            )
            .field("redirect_uri", &self.redirect_uri)
            .finish()
    }
}

impl OAuthClient {
    pub fn is_configured(&self) -> bool {
        self.client_id.is_some() && self.client_secret.is_some() && self.redirect_uri.is_some()
    }
}

/// Google OIDC. Absent when the deployment has not configured Google sign-in,
/// in which case the endpoint reports that the method is unavailable rather
/// than failing at the redirect.
///
/// `Debug` is written out rather than derived, because `Config` derives it and a
/// stray `{:?}` on the configuration would otherwise print every client secret in
/// the process. The client id and redirect URI are not secret and are printed, so
/// a misconfiguration is still diagnosable from a dump.
#[derive(Clone, Default)]
pub struct GoogleConfig {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub redirect_uri: Option<String>,
}

impl fmt::Debug for GoogleConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleConfig")
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "[redacted]"),
            )
            .field("redirect_uri", &self.redirect_uri)
            .finish()
    }
}

impl GoogleConfig {
    pub fn is_configured(&self) -> bool {
        self.client_id.is_some() && self.client_secret.is_some() && self.redirect_uri.is_some()
    }
}

/// Sign-In With Ethereum parameters. The domain is what the user sees in the
/// signed message, so it is derived from the public API URL rather than
/// hard-coded.
#[derive(Debug, Clone)]
pub struct SiweConfig {
    pub domain: String,
    pub statement: String,
    pub nonce_ttl: Duration,
}

#[derive(Debug, Clone)]
pub struct EmailConfig {
    pub provider: EmailProvider,
    /// The From address every message is sent from. May carry a display name,
    /// e.g. `StrydeSpot <no-reply@strydespot.dev>`.
    pub from: String,
    /// The Resend API key. Read only when `EMAIL_PROVIDER=resend`.
    pub resend_api_key: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailProvider {
    /// Writes the message to the log instead of sending it. Development only.
    Log,
    /// Sends through a transactional provider. Selected in production.
    Smtp,
    /// Sends through Resend (https://resend.com). Selected in production.
    Resend,
}

impl FromStr for EmailProvider {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "log" => Ok(EmailProvider::Log),
            "smtp" => Ok(EmailProvider::Smtp),
            "resend" => Ok(EmailProvider::Resend),
            other => Err(format!("expected one of log, smtp, resend — got `{other}`")),
        }
    }
}

impl fmt::Display for EmailProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            EmailProvider::Log => "log",
            EmailProvider::Smtp => "smtp",
            EmailProvider::Resend => "resend",
        })
    }
}

#[derive(Debug, Clone)]
pub struct JobsConfig {
    /// Identifies this process when it leases an outbox row or a job.
    pub instance_id: String,
    pub outbox_poll_interval: Duration,
    pub job_poll_interval: Duration,
    pub outbox_reap_after: Duration,
    /// A job whose lease is older than this is assumed dead and reclaimed.
    pub job_lease: Duration,
}

#[derive(Debug, Clone, Copy)]
pub struct RateLimitConfig {
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct TelemetryConfig {
    pub log_level: String,
    /// Structured JSON logs. Forced on in production, where log lines are
    /// consumed by machines rather than people.
    pub json: bool,
}

/// The on-chain escrow rail.
///
/// A single deployment serves every Stryde. The API never holds a key: it reads
/// the chain to verify transactions a user signed in their own wallet. That is
/// why `contract_address` being absent is a supported configuration — the rest
/// of StrydeSpot keeps working, and only the escrow endpoints report that the
/// rail is unavailable.
#[derive(Clone)]
pub struct EscrowConfig {
    pub rpc_url: String,
    pub chain_id: u64,
    /// The deployed `StrydeEscrow`. `None` means the rail is not configured.
    pub contract_address: Option<String>,
    pub token_address: String,
    pub token_symbol: String,
    pub token_decimals: u8,
    /// Blocks that must be mined after the transaction's block before it is
    /// treated as confirmed.
    pub confirmations: u64,
    pub explorer_url: String,
    /// A stored view older than this is refreshed from the chain on read.
    pub sync_stale_seconds: u64,
    pub request_timeout: Duration,
    /// The platform wallet that settles automatic Strydes. Read from the worker
    /// only; the HTTP process never uses it.
    pub operator_private_key: Option<String>,
    /// The address of that wallet, derived from the key at boot.
    pub operator_address: Option<String>,
    /// Whether automatic review may sign payouts at all.
    pub autopay_enabled: bool,
}

impl std::fmt::Debug for EscrowConfig {
    /// The key is a secret and must never reach a log line, including the one a
    /// failed startup prints.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EscrowConfig")
            .field("rpc_url", &self.rpc_url)
            .field("chain_id", &self.chain_id)
            .field("contract_address", &self.contract_address)
            .field("token_address", &self.token_address)
            .field("token_symbol", &self.token_symbol)
            .field("operator_address", &self.operator_address)
            .field(
                "operator_private_key",
                &self.operator_private_key.as_ref().map(|_| "<redacted>"),
            )
            .field("autopay_enabled", &self.autopay_enabled)
            .finish_non_exhaustive()
    }
}

impl EscrowConfig {
    pub fn enabled(&self) -> bool {
        self.contract_address.is_some()
    }

    /// The explorer link for a transaction.
    pub fn transaction_url(&self, tx_hash: &str) -> String {
        format!("{}/tx/{}", self.explorer_url.trim_end_matches('/'), tx_hash)
    }

    /// The explorer link for an address.
    pub fn address_url(&self, address: &str) -> String {
        format!(
            "{}/address/{}",
            self.explorer_url.trim_end_matches('/'),
            address
        )
    }
}

impl Config {
    /// Read and validate configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_source(EnvSource::from_process())
    }

    /// Read and validate configuration from an explicit key/value source. The
    /// environment is the only caller in production; tests use this to build a
    /// configuration without mutating process-wide state.
    pub fn from_source(mut src: EnvSource) -> Result<Self, ConfigError> {
        let environment: Environment = src.parse_or("ENVIRONMENT", Environment::Development);

        let cors_origins: Vec<String> = src
            .or("API_CORS_ORIGINS", "http://localhost:3000")
            .split(',')
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .collect();

        // Defaults to the first allowed origin, because the web app is the
        // thing a user is meant to open and the two are configured together.
        let web_url = src
            .optional("WEB_APP_URL")
            .or_else(|| cors_origins.first().cloned())
            .unwrap_or_else(|| "http://localhost:3000".to_string())
            .trim_end_matches('/')
            .to_string();

        let api = ApiConfig {
            host: src.or("API_HOST", "0.0.0.0"),
            port: src.parse_or("API_PORT", 8080u16),
            public_url: src
                .or("API_PUBLIC_URL", "http://localhost:8080")
                .trim_end_matches('/')
                .to_string(),
            cors_origins,
            web_url,
        };

        let database = DatabaseConfig {
            url: src.required("DATABASE_URL"),
            max_connections: src.parse_or("DATABASE_MAX_CONNECTIONS", 10u32),
            acquire_timeout: Duration::from_secs(
                src.parse_or("DATABASE_ACQUIRE_TIMEOUT_SECONDS", 5u64),
            ),
            statement_timeout: Duration::from_secs(
                src.parse_or("DATABASE_STATEMENT_TIMEOUT_SECONDS", 15u64),
            ),
        };

        let redis = RedisConfig {
            url: src.required("REDIS_URL"),
        };

        let jwt_secret = src.required("JWT_SECRET");
        let google = GoogleConfig {
            client_id: src.optional("GOOGLE_CLIENT_ID").filter(|s| !s.is_empty()),
            client_secret: src
                .optional("GOOGLE_CLIENT_SECRET")
                .filter(|s| !s.is_empty()),
            redirect_uri: src
                .optional("GOOGLE_REDIRECT_URI")
                .filter(|s| !s.is_empty()),
        };

        // Google is either fully configured or entirely absent. A partial
        // configuration would produce a redirect that fails at Google with a
        // message about the *client*, which sends an operator looking in the
        // wrong place.
        let supplied = [
            google.client_id.is_some(),
            google.client_secret.is_some(),
            google.redirect_uri.is_some(),
        ]
        .iter()
        .filter(|present| **present)
        .count();
        if supplied != 0 && supplied != 3 {
            src.push_error(
                "GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET and GOOGLE_REDIRECT_URI must all be set, or all left empty",
            );
        }

        let siwe_domain = host_of(&api.public_url).unwrap_or_else(|| "localhost".to_string());
        let credential_key = credential_key(&mut src, &jwt_secret, environment);

        let auth = AuthConfig {
            jwt_secret,
            access_ttl: Duration::from_secs(src.parse_or("JWT_ACCESS_TTL_SECONDS", 900u64)),
            refresh_ttl: Duration::from_secs(
                src.parse_or("REFRESH_TOKEN_TTL_SECONDS", 2_592_000u64),
            ),
            google,
            siwe: SiweConfig {
                domain: siwe_domain,
                statement: src.or("SIWE_STATEMENT", "Sign in to StrydeSpot."),
                nonce_ttl: Duration::from_secs(src.parse_or("SIWE_NONCE_TTL_SECONDS", 300u64)),
            },
            credential_key,
        };

        let connections = ConnectionsConfig {
            github: oauth_client(&mut src, "GITHUB"),
            x: oauth_client(&mut src, "X"),
        };

        let email = EmailConfig {
            provider: src.parse_or("EMAIL_PROVIDER", EmailProvider::Log),
            from: src.or("EMAIL_FROM", "StrydeSpot <no-reply@strydespot.local>"),
            resend_api_key: src.optional("EMAIL_RESEND_API_KEY"),
        };

        let jobs = JobsConfig {
            instance_id: src.or("WORKER_INSTANCE_ID", "api-1"),
            outbox_poll_interval: Duration::from_millis(
                src.parse_or("OUTBOX_POLL_INTERVAL_MS", 1000u64),
            ),
            job_poll_interval: Duration::from_millis(src.parse_or("JOB_POLL_INTERVAL_MS", 1000u64)),
            outbox_reap_after: Duration::from_secs(
                src.parse_or("OUTBOX_REAP_AFTER_SECONDS", 300u64),
            ),
            job_lease: Duration::from_secs(src.parse_or("JOB_LEASE_SECONDS", 300u64)),
        };

        let rate_limit = RateLimitConfig {
            enabled: src.bool_or("RATE_LIMIT_ENABLED", true),
        };

        let telemetry = TelemetryConfig {
            log_level: src.or("LOG_LEVEL", "info"),
            json: environment.is_production()
                || src.bool_or("LOG_JSON", environment.is_production()),
        };

        // The platform key is read only by the worker. It is optional so the API
        // runs without one; automatic review simply cannot pay until it is set.
        let operator_private_key = src
            .optional("ESCROW_OPERATOR_PRIVATE_KEY")
            .or_else(|| src.optional("PRIVATE_KEY_EVM"))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        let operator_address = operator_private_key
            .as_deref()
            .and_then(crate::modules::escrow::signer::address_of_key);

        let escrow = EscrowConfig {
            rpc_url: src.or("ESCROW_RPC_URL", "https://rpc-test.qday.info"),
            chain_id: src.parse_or("ESCROW_CHAIN_ID", 44005u64),
            contract_address: optional_address(&mut src, "ESCROW_CONTRACT_ADDRESS"),
            token_address: optional_address(&mut src, "ESCROW_TOKEN_ADDRESS")
                .unwrap_or_else(|| "0x456569838f1d43009a91eba4263147afd7233483".to_string()),
            token_symbol: src.or("ESCROW_TOKEN_SYMBOL", "tUSD8"),
            token_decimals: src.parse_or("ESCROW_TOKEN_DECIMALS", 6u8),
            confirmations: src.parse_or("ESCROW_CONFIRMATIONS", 1u64),
            explorer_url: src
                .or("ESCROW_EXPLORER_URL", "https://explorer-test.qday.info")
                .trim_end_matches('/')
                .to_string(),
            sync_stale_seconds: src.parse_or("ESCROW_SYNC_STALE_SECONDS", 60u64),
            request_timeout: Duration::from_secs(src.parse_or("ESCROW_RPC_TIMEOUT_SECONDS", 15u64)),
            operator_private_key,
            operator_address,
            autopay_enabled: src.bool_or("ESCROW_AUTOPAY_ENABLED", true),
        };

        let config = Config {
            environment,
            api,
            database,
            redis,
            auth,
            connections,
            email,
            jobs,
            rate_limit,
            telemetry,
            escrow,
        };

        let mut errors = src.take_errors();
        errors.extend(config.validate());
        if errors.is_empty() {
            Ok(config)
        } else {
            Err(ConfigError { errors })
        }
    }

    /// A development configuration, for tests that need a `Config` and do not
    /// care what is in it.
    ///
    /// Exposed rather than hidden behind `cfg(test)` because it is reachable from
    /// integration tests too, which are separate crates. It builds no secrets a
    /// deployment could use, and the values are the ones development already
    /// defaults to.
    #[doc(hidden)]
    pub fn for_tests() -> Config {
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
        ]))
        .expect("a test configuration")
    }

    /// Cross-field rules that cannot be checked while reading a single value.
    fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();

        // A short secret is the difference between a signed token and a forged
        // one, so it is enforced rather than warned about.
        const MIN_SECRET_BYTES: usize = 32;
        if self.auth.jwt_secret.len() < MIN_SECRET_BYTES {
            errors.push(format!(
                "JWT_SECRET must be at least {MIN_SECRET_BYTES} bytes; generate one with `openssl rand -base64 48`"
            ));
        }

        if self.environment.is_production() {
            if self.auth.jwt_secret.contains("dev-only")
                || self.auth.jwt_secret.contains("insecure")
            {
                errors.push("JWT_SECRET still holds a development placeholder".to_string());
            }
            if self
                .api
                .cors_origins
                .iter()
                .any(|o| o.contains("localhost"))
            {
                errors.push("API_CORS_ORIGINS must not list localhost in production".to_string());
            }
            if !self.api.public_url.starts_with("https://") {
                errors.push("API_PUBLIC_URL must use https in production".to_string());
            }
            if self.email.provider == EmailProvider::Log {
                errors.push("EMAIL_PROVIDER=log is not permitted in production".to_string());
            }
            if self.email.provider == EmailProvider::Resend
                && self
                    .email
                    .resend_api_key
                    .as_deref()
                    .unwrap_or_default()
                    .is_empty()
            {
                errors.push("EMAIL_PROVIDER=resend requires EMAIL_RESEND_API_KEY".to_string());
            }
        }

        // `smtp` is deliberately *not* rejected here. Selecting it fails at boot
        // in `platform::email::build_sender`, which is where the missing
        // transport actually is — one place, with a message naming the work.
        if self.database.max_connections == 0 {
            errors.push("DATABASE_MAX_CONNECTIONS must be greater than zero".to_string());
        }

        if self.escrow.chain_id == 0 {
            errors.push("ESCROW_CHAIN_ID must be greater than zero".to_string());
        }

        if self.escrow.token_decimals > 36 {
            errors.push("ESCROW_TOKEN_DECIMALS must be between 0 and 36".to_string());
        }

        if self.escrow.confirmations == 0 {
            errors.push("ESCROW_CONFIRMATIONS must be at least 1".to_string());
        }

        if self.escrow.enabled() && self.environment.is_production() {
            if !self.escrow.rpc_url.starts_with("https://") {
                errors.push("ESCROW_RPC_URL must use https in production".to_string());
            }
            if !self.escrow.explorer_url.starts_with("https://") {
                errors.push("ESCROW_EXPLORER_URL must use https in production".to_string());
            }
        }

        errors
    }
}

/// Read an address, normalised to lowercase, or report why it is not one.
///
/// An optional address that is present but malformed is an error rather than
/// silently `None`: a deployment that mistyped the contract address must fail at
/// boot, not quietly disable the payment rail.
fn optional_address(src: &mut EnvSource, key: &str) -> Option<String> {
    let raw = src.optional(key)?;

    match raw.trim().parse::<alloy_primitives::Address>() {
        Ok(address) => Some(format!("{address:#x}")),
        Err(_) => {
            src.push_error(format!(
                "{key} must be a 0x-prefixed 20-byte Ethereum address"
            ));
            None
        }
    }
}

/// Extract the host (with port, when non-default) from a URL without pulling in
/// a URL parsing dependency for one call.
/// Read one OAuth client's three settings.
///
/// Partial configuration is an error rather than a silent half-connection: a
/// GitHub button that fails at GitHub's redirect screen tells the user nothing
/// and the operator less.
fn oauth_client(src: &mut EnvSource, prefix: &str) -> OAuthClient {
    let key = |name: &str| format!("{prefix}_{name}");

    let client = OAuthClient {
        client_id: src.optional(&key("CLIENT_ID")).filter(|s| !s.is_empty()),
        client_secret: src
            .optional(&key("CLIENT_SECRET"))
            .filter(|s| !s.is_empty()),
        redirect_uri: src.optional(&key("REDIRECT_URI")).filter(|s| !s.is_empty()),
    };

    let supplied = [
        client.client_id.is_some(),
        client.client_secret.is_some(),
        client.redirect_uri.is_some(),
    ]
    .iter()
    .filter(|present| **present)
    .count();

    if supplied != 0 && supplied != 3 {
        src.push_error(format!(
            "{prefix}_CLIENT_ID, {prefix}_CLIENT_SECRET and {prefix}_REDIRECT_URI must all be set, or all left empty"
        ));
    }

    client
}

/// Resolve the provider-credential encryption key.
///
/// An explicit `CREDENTIAL_ENCRYPTION_KEY` always wins. Without one, development
/// derives a key from the JWT secret so a fresh clone runs, and production is
/// refused: deriving from a secret that is expected to rotate would turn a
/// routine key rotation into a silent loss of every stored provider token.
fn credential_key(
    src: &mut EnvSource,
    jwt_secret: &str,
    environment: Environment,
) -> crate::platform::crypto::CredentialKey {
    match src
        .optional("CREDENTIAL_ENCRYPTION_KEY")
        .filter(|value| !value.is_empty())
    {
        Some(key) => crate::platform::crypto::CredentialKey::derive(&key),
        None => {
            if environment.is_production() {
                src.push_error(
                    "CREDENTIAL_ENCRYPTION_KEY must be set in production; stored provider credentials are encrypted with it and cannot be recovered if it changes",
                );
            }
            crate::platform::crypto::CredentialKey::derive(jwt_secret)
        }
    }
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = rest.split('/').next()?;
    let authority = authority.split('?').next()?;
    if authority.is_empty() {
        None
    } else {
        Some(authority.to_string())
    }
}

/// A failed configuration load. Carries every problem at once so a deployment
/// mistake is fixed in one pass rather than one restart per missing variable.
#[derive(Debug, Clone)]
pub struct ConfigError {
    pub errors: Vec<String>,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "invalid configuration:")?;
        for error in &self.errors {
            writeln!(f, "  - {error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ConfigError {}

/// Reads variables and accumulates problems, so validation reports everything
/// that is wrong in a single startup message.
#[derive(Debug, Default)]
pub struct EnvSource {
    vars: HashMap<String, String>,
    errors: Vec<String>,
}

impl EnvSource {
    pub fn from_process() -> Self {
        Self {
            vars: env::vars().collect(),
            errors: Vec::new(),
        }
    }

    pub fn from_pairs<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        Self {
            vars: pairs
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            errors: Vec::new(),
        }
    }

    /// Attach a value to the source. Consumes and returns, so a test can build a
    /// source by chaining without holding a mutable borrow.
    #[must_use]
    pub fn set(mut self, key: &str, value: &str) -> Self {
        self.vars.insert(key.to_string(), value.to_string());
        self
    }

    #[must_use]
    pub fn remove(mut self, key: &str) -> Self {
        self.vars.remove(key);
        self
    }

    pub fn push_error(&mut self, message: impl Into<String>) {
        self.errors.push(message.into());
    }

    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }

    fn raw(&self, key: &str) -> Option<&str> {
        self.vars
            .get(key)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    }

    /// A variable with no sensible default. Missing means the process must not
    /// start.
    pub fn required(&mut self, key: &str) -> String {
        match self.raw(key) {
            Some(value) => value.to_string(),
            None => {
                self.errors.push(format!("{key} is required"));
                String::new()
            }
        }
    }

    pub fn optional(&mut self, key: &str) -> Option<String> {
        self.raw(key).map(|value| value.to_string())
    }

    pub fn or(&self, key: &str, default: &str) -> String {
        self.raw(key).unwrap_or(default).to_string()
    }

    pub fn parse_or<T: FromStr>(&mut self, key: &str, default: T) -> T {
        match self.raw(key) {
            None => default,
            Some(value) => match value.parse::<T>() {
                Ok(parsed) => parsed,
                Err(_) => {
                    self.errors
                        .push(format!("{key} is not a valid value — got `{value}`"));
                    default
                }
            },
        }
    }

    pub fn bool_or(&mut self, key: &str, default: bool) -> bool {
        match self.raw(key) {
            None => default,
            Some(value) => match value.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => true,
                "0" | "false" | "no" | "off" => false,
                _ => {
                    self.errors.push(format!(
                        "{key} must be one of true, false, 1, 0 — got `{value}`"
                    ));
                    default
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> EnvSource {
        EnvSource::from_pairs([
            (
                "DATABASE_URL",
                "postgres://stryde:stryde@localhost:5432/stryde_spot",
            ),
            ("REDIS_URL", "redis://localhost:6379"),
            (
                "JWT_SECRET",
                "a-test-secret-that-is-comfortably-longer-than-thirty-two-bytes",
            ),
        ])
    }

    #[test]
    fn minimal_environment_loads_with_documented_defaults() {
        let config = Config::from_source(base()).expect("configuration should load");

        assert_eq!(config.environment, Environment::Development);
        assert_eq!(config.api.port, 8080);
        assert_eq!(config.email.provider, EmailProvider::Log);
        assert!(config.rate_limit.enabled);
        assert_eq!(config.auth.access_ttl, Duration::from_secs(900));
        assert!(!config.auth.google.is_configured());
        // Derived from API_PUBLIC_URL, so the signed SIWE message names the
        // deployment the user is actually on.
        assert_eq!(config.auth.siwe.domain, "localhost:8080");
    }

    #[test]
    fn missing_required_variables_are_all_reported_at_once() {
        let error = Config::from_source(EnvSource::default())
            .expect_err("configuration without required variables must fail");

        let joined = error.errors.join("\n");
        assert!(joined.contains("DATABASE_URL is required"));
        assert!(joined.contains("REDIS_URL is required"));
        assert!(joined.contains("JWT_SECRET is required"));
    }

    #[test]
    fn short_jwt_secret_is_rejected() {
        let error = Config::from_source(base().set("JWT_SECRET", "too-short"))
            .expect_err("a short secret must be rejected");

        assert!(error.errors.iter().any(|e| e.contains("at least 32 bytes")));
    }

    #[test]
    fn production_rejects_development_shortcuts() {
        let error = Config::from_source(base().set("ENVIRONMENT", "production").set(
            "JWT_SECRET",
            "dev-only-insecure-jwt-secret-replace-me-in-production",
        ))
        .expect_err("production must not accept development defaults");

        let joined = error.errors.join("\n");
        assert!(joined.contains("development placeholder"));
        assert!(joined.contains("localhost"));
        assert!(joined.contains("https"));
        assert!(joined.contains("EMAIL_PROVIDER=log"));
        assert!(joined.contains("CREDENTIAL_ENCRYPTION_KEY"));
    }

    #[test]
    fn production_requires_its_own_credential_key() {
        // Deriving from the JWT secret would make a routine rotation of the
        // signing key silently strand every stored provider token, so production
        // demands a key of its own and says why.
        let error = Config::from_source(
            base()
                .set("ENVIRONMENT", "production")
                .set(
                    "JWT_SECRET",
                    "a-production-grade-secret-that-is-long-enough-to-pass",
                )
                .set("API_PUBLIC_URL", "https://api.strydespot.io")
                .set("API_CORS_ORIGINS", "https://strydespot.io")
                .set("EMAIL_PROVIDER", "smtp"),
        )
        .expect_err("production must not derive a credential key");

        assert!(
            error
                .errors
                .iter()
                .any(|message| message.contains("CREDENTIAL_ENCRYPTION_KEY")),
            "{:?}",
            error.errors
        );
    }

    #[test]
    fn development_runs_without_an_explicit_credential_key() {
        // A fresh clone must work. The derived key is documented as unsuitable
        // for production by the check above.
        let config = Config::from_source(base()).expect("development should load");

        assert_eq!(
            format!("{:?}", config.auth.credential_key),
            "CredentialKey([redacted])",
            "the key must not be printable, even in development"
        );
    }

    #[test]
    fn an_oauth_client_must_be_configured_whole_or_not_at_all() {
        // Half a client produces a button that fails at the provider's redirect
        // screen, which tells the user nothing and the operator less.
        let error = Config::from_source(base().set("GITHUB_CLIENT_ID", "an-id"))
            .expect_err("a partial client is a configuration error");

        let joined = error.errors.join("\n");
        assert!(joined.contains("GITHUB_CLIENT_SECRET"), "{joined}");
        assert!(joined.contains("GITHUB_REDIRECT_URI"), "{joined}");
    }

    #[test]
    fn a_fully_configured_oauth_client_is_accepted_and_reported() {
        let config = Config::from_source(
            base()
                .set("GITHUB_CLIENT_ID", "an-id")
                .set("GITHUB_CLIENT_SECRET", "a-secret")
                .set("GITHUB_REDIRECT_URI", "http://localhost:8080/cb"),
        )
        .expect("a whole client is fine");

        let configured = config.connections.configured();
        assert_eq!(configured.len(), 1);
        assert_eq!(configured[0], crate::domain::ConnectionProvider::Github);

        // The line a client secret is never printed must hold in the one place
        // configuration is dumped.
        let dump = format!("{config:?}");
        assert!(
            !dump.contains("a-secret"),
            "a client secret must never appear in a configuration dump"
        );
    }

    #[test]
    fn google_configuration_must_be_complete_or_absent() {
        let error = Config::from_source(base().set("GOOGLE_CLIENT_ID", "client-id"))
            .expect_err("a partial Google configuration must be rejected");

        assert!(
            error
                .errors
                .iter()
                .any(|e| e.contains("must all be set, or all left empty")),
            "got: {:?}",
            error.errors
        );

        // The complete form is accepted, and the absent form already is.
        let complete = Config::from_source(
            base()
                .set("GOOGLE_CLIENT_ID", "client-id")
                .set("GOOGLE_CLIENT_SECRET", "client-secret")
                .set(
                    "GOOGLE_REDIRECT_URI",
                    "http://localhost:8080/api/v1/auth/google/callback",
                ),
        )
        .expect("a complete Google configuration must load");

        assert!(complete.auth.google.is_configured());
    }

    #[test]
    fn invalid_values_name_the_variable_they_belong_to() {
        let error = Config::from_source(base().set("API_PORT", "not-a-port"))
            .expect_err("a malformed port must be rejected");

        assert!(error.errors.iter().any(|e| e.contains("API_PORT")));
    }

    #[test]
    fn cors_origins_are_parsed_and_normalised() {
        let config = Config::from_source(base().set(
            "API_CORS_ORIGINS",
            "http://localhost:3000/, https://strydespot.io",
        ))
        .expect("configuration should load");

        assert_eq!(
            config.api.cors_origins,
            vec!["http://localhost:3000", "https://strydespot.io"]
        );
    }

    #[test]
    fn public_url_trailing_slash_is_removed() {
        let config =
            Config::from_source(base().set("API_PUBLIC_URL", "https://api.strydespot.io/"))
                .expect("configuration should load");

        assert_eq!(config.api.public_url, "https://api.strydespot.io");
        assert_eq!(config.auth.siwe.domain, "api.strydespot.io");
    }
}
