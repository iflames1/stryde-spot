//! Connection use cases: start an authorisation, complete it, refresh, unlink,
//! and hand a usable credential to the verification engine.

use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use crate::authz::Actor;
use crate::config::ConnectionsConfig;
use crate::domain::{ConnectionProvider, ConnectionStatus};
use crate::error::{AppError, AppResult, codes};
use crate::modules::connections::oauth::{
    self, PendingFlow, ProviderIdentity, ProviderSpec, ProviderTokens, TokenResponse,
};
use crate::modules::connections::repo::{self, Connection, NewConnection};
use crate::modules::connections::{AvailableProvider, ConnectionView, ConnectionsResponse};
use crate::platform::cache::{Cache, keys};
use crate::platform::clock::Clock;
use crate::platform::crypto::{
    CredentialKey, Secret, decrypt_credential, encrypt_credential, generate_token,
};
use crate::platform::db::{Conn, Db};
use crate::platform::ids;

/// How long the outbound calls to a provider may take.
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

/// What a completed authorisation produced.
pub struct ConnectOutcome {
    pub connection: ConnectionView,
    pub user_id: Uuid,
}

/// A summary of one connection, for callers that need a handle and a status but
/// not a credential.
#[derive(Debug, Clone)]
pub struct ConnectionSummary {
    pub provider: ConnectionProvider,
    pub handle: Option<String>,
    pub status: ConnectionStatus,
    pub scopes: Vec<String>,
}

#[derive(Clone)]
pub struct ConnectionService {
    db: Db,
    cache: Cache,
    clock: Arc<dyn Clock>,
    config: ConnectionsConfig,
    key: CredentialKey,
    http: reqwest::Client,
}

impl ConnectionService {
    pub fn new(
        db: Db,
        cache: Cache,
        clock: Arc<dyn Clock>,
        config: ConnectionsConfig,
        key: CredentialKey,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            // A provider behind a redirect is normal; following redirects on the
            // API calls is not, and would hide a moved endpoint.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();

        Self {
            db,
            cache,
            clock,
            config,
            key,
            http,
        }
    }

    /// Which providers this deployment can connect.
    pub fn available(&self) -> Vec<AvailableProvider> {
        self.config
            .configured()
            .into_iter()
            .map(|provider| AvailableProvider {
                provider,
                display_name: provider.display_name().to_string(),
                access_summary: provider.access_summary().to_string(),
            })
            .collect()
    }

    pub fn is_available(&self, provider: ConnectionProvider) -> bool {
        self.config.for_provider(provider).is_configured()
    }

    /// The account's connections, plus what else this deployment offers.
    pub async fn list(&self, actor: &Actor) -> AppResult<ConnectionsResponse> {
        let user_id = require_user(actor)?;

        let mut conn = self.db.acquire().await?;
        let rows = repo::list_for_user(&mut conn, user_id).await?;

        let connected: Vec<ConnectionProvider> = rows.iter().map(|row| row.provider).collect();

        Ok(ConnectionsResponse {
            data: rows.into_iter().map(view_of).collect(),
            available: self
                .available()
                .into_iter()
                .filter(|available| !connected.contains(&available.provider))
                .collect(),
        })
    }

    /// Begin a connection, returning where to send the browser.
    ///
    /// `extra_scopes` is how an additional permission is requested: a Stryde that
    /// needs to read a private repository asks for `repo`, and the user is sent
    /// back through consent with an explanation rather than a surprise.
    pub async fn start(
        &self,
        actor: &Actor,
        provider: ConnectionProvider,
        extra_scopes: &[String],
    ) -> AppResult<String> {
        let user_id = require_user(actor)?;
        let client = self.config.for_provider(provider);

        let (client_id, _, redirect_uri) = credentials(client, provider)?;

        let spec = oauth::spec_for(provider);

        let scopes = scopes_to_request(spec, extra_scopes);

        let state = generate_token()?;
        let code_verifier = generate_token()?;
        let code_challenge = oauth::pkce_challenge(&code_verifier);

        // Whether this is a reconnection, which is what decides if we have to ask
        // for consent again.
        let mut conn = self.db.acquire().await?;
        let existing = repo::find_for_user(&mut conn, user_id, provider).await?;
        let broadening = match &existing {
            Some(row) => scopes.iter().any(|scope| !row.scopes.contains(scope)),
            // A first connection always needs consent.
            None => true,
        };

        let flow = PendingFlow {
            provider,
            code_verifier,
            extra_scopes: extra_scopes.to_vec(),
            started_at: self.clock.now(),
            user_id,
        };

        self.cache
            .set_ex(
                &keys::oauth_flow(&state),
                &serde_json::to_string(&flow)
                    .map_err(|error| AppError::internal(anyhow::anyhow!(error)))?,
                oauth::FLOW_TTL,
            )
            .await?;

        Ok(oauth::authorize_url(
            spec,
            &client_id,
            &redirect_uri,
            &state,
            &scopes,
            &code_challenge,
            broadening,
        ))
    }

    /// Complete an authorisation.
    ///
    /// Takes no actor, and that is deliberate rather than an oversight. The
    /// callback arrives as a browser redirect *from the provider*, so it carries
    /// no bearer token: the state is the credential, which is what the state
    /// parameter is for. It is 256 bits of CSPRNG output, single-use, short-lived,
    /// and bound below to the account that began the flow, so a callback cannot
    /// complete somebody else's connection even if the value leaks.
    ///
    /// The state is consumed before anything else happens, so a replayed callback
    /// cannot be exchanged twice and an abandoned flow leaves nothing behind but
    /// an expiring key.
    pub async fn complete(&self, code: &str, state: &str) -> AppResult<ConnectOutcome> {
        let Some(raw) = self.cache.take(&keys::oauth_flow(state)).await? else {
            return Err(AppError::unprocessable(
                codes::INVALID_TOKEN,
                "That connection attempt has expired. Start again.",
            ));
        };

        let flow: PendingFlow = serde_json::from_str(&raw).map_err(|_| {
            AppError::internal(anyhow::anyhow!("a stored connection flow was unreadable"))
        })?;

        let user_id = flow.user_id;

        if self.clock.now()
            > flow.started_at + chrono::Duration::from_std(oauth::FLOW_TTL).unwrap_or_default()
        {
            return Err(AppError::unprocessable(
                codes::INVALID_TOKEN,
                "That connection attempt has expired. Start again.",
            ));
        }

        let provider = flow.provider;
        let client = self.config.for_provider(provider);
        let (client_id, client_secret, redirect_uri) = credentials(client, provider)?;
        let spec = oauth::spec_for(provider);

        let tokens = self
            .exchange_code(
                spec,
                &client_id,
                &client_secret,
                &redirect_uri,
                code,
                &flow.code_verifier,
            )
            .await?;

        let identity = self.fetch_identity(spec, &tokens.access_token).await?;

        let mut conn = self.db.begin().await?;

        // Refuse a provider account that already belongs to somebody else. Two
        // StrydeSpot accounts sharing one GitHub would make "who did this work"
        // ambiguous, which is the question verification exists to answer.
        if let Some(existing) =
            repo::find_by_subject(&mut conn, provider, &identity.subject).await?
            && existing.user_id != user_id
        {
            conn.rollback().await?;
            return Err(AppError::conflict(
                codes::CONFLICT,
                format!(
                    "That {} account is already connected to a different StrydeSpot account.",
                    provider.display_name()
                ),
            ));
        }

        let expires_at = tokens.expires_at;

        let connection = repo::upsert(
            &mut conn,
            ids::new_id(),
            &NewConnection {
                user_id,
                provider,
                provider_subject: &identity.subject,
                handle: identity.handle.as_deref(),
                display_name: identity.display_name.as_deref(),
                avatar_url: identity.avatar_url.as_deref(),
                scopes: &tokens.scopes,
                access_token_ct: &encrypt_credential(&self.key, &tokens.access_token)?,
                refresh_token_ct: tokens
                    .refresh_token
                    .as_deref()
                    .map(|token| encrypt_credential(&self.key, token))
                    .transpose()?
                    .as_deref(),
                token_expires_at: expires_at,
            },
        )
        .await?;

        conn.commit().await?;

        Ok(ConnectOutcome {
            connection: view_of(connection),
            user_id,
        })
    }

    /// Forget an authorisation.
    pub async fn unlink(&self, actor: &Actor, provider: ConnectionProvider) -> AppResult<()> {
        let user_id = require_user(actor)?;

        let mut conn = self.db.begin().await?;

        let existing = repo::find_for_user(&mut conn, user_id, provider)
            .await?
            .ok_or_else(|| {
                AppError::not_found(format!(
                    "There is no {} account connected to this StrydeSpot account.",
                    provider.display_name()
                ))
            })?;

        repo::delete(&mut conn, existing.id).await?;

        conn.commit().await?;

        Ok(())
    }

    /// A usable access token for this provider, or `None` when the account has
    /// not connected it.
    ///
    /// The only way out of this module with a credential in hand. It refreshes
    /// when the token is near expiry, marks the connection broken when the
    /// provider refuses it, and never returns a token that the provider has
    /// already rejected.
    pub async fn access_token(
        &self,
        conn: &mut Conn,
        user_id: Uuid,
        provider: ConnectionProvider,
    ) -> AppResult<Option<Secret<String>>> {
        let Some(connection) = repo::find_for_user(conn, user_id, provider).await? else {
            return Ok(None);
        };

        if !connection.status.is_usable() {
            return Ok(None);
        }

        let Some(ciphertext) = connection.access_token_ct.as_deref() else {
            return Ok(None);
        };

        if !connection.needs_refresh(self.clock.now()) {
            return Ok(Some(Secret::new(decrypt_credential(
                &self.key, ciphertext,
            )?)));
        }

        let refreshed = self.refresh(conn, &connection).await?;

        Ok(refreshed.map(Secret::new))
    }

    /// Summary of a connection, for the requirement preview.
    pub async fn summary(
        &self,
        conn: &mut Conn,
        user_id: Uuid,
        provider: ConnectionProvider,
    ) -> AppResult<Option<ConnectionSummary>> {
        let Some(connection) = repo::find_for_user(conn, user_id, provider).await? else {
            return Ok(None);
        };

        Ok(Some(ConnectionSummary {
            provider: connection.provider,
            handle: connection.handle.clone(),
            status: connection.status,
            scopes: connection.scopes.clone(),
        }))
    }

    /// Note that a check used this connection successfully.
    pub async fn mark_verified(&self, conn: &mut Conn, connection_id: Uuid) -> AppResult<()> {
        repo::mark_verified(conn, connection_id).await?;
        Ok(())
    }

    /// Note that the provider refused the credential.
    ///
    /// Called by the verification engine when a provider answers 401, so that the
    /// connection list tells the truth the next time the user looks at it.
    pub async fn mark_refused(&self, connection_id: Uuid, error: &str) -> AppResult<()> {
        let mut conn = self.db.acquire().await?;

        repo::mark_broken(&mut conn, connection_id, ConnectionStatus::Revoked, error).await?;

        Ok(())
    }

    // ─── Provider calls ───────────────────────────────────────────────────────

    async fn exchange_code(
        &self,
        spec: &ProviderSpec,
        client_id: &str,
        client_secret: &str,
        redirect_uri: &str,
        code: &str,
        code_verifier: &str,
    ) -> AppResult<ProviderTokens> {
        let mut form = vec![
            ("client_id", client_id.to_string()),
            ("code", code.to_string()),
            ("redirect_uri", redirect_uri.to_string()),
            ("grant_type", "authorization_code".to_string()),
            ("code_verifier", code_verifier.to_string()),
        ];

        // X wants the secret in a Basic header and rejects it in the body;
        // GitHub accepts the body and is unreliable with Basic for some app
        // types. This is the one place the two genuinely differ on the wire.
        if spec.credentials_in_body {
            form.push(("client_secret", client_secret.to_string()));
        }

        let mut request = self
            .http
            .post(spec.token_endpoint)
            .header(reqwest::header::ACCEPT, "application/json")
            .form(&form);

        if !spec.credentials_in_body {
            request = request.basic_auth(client_id, Some(client_secret));
        }

        let response = request.send().await.map_err(|error| {
            tracing::warn!(?error, provider = %spec.provider, "token exchange failed");
            AppError::unavailable(
                codes::UNAVAILABLE,
                "We could not reach the provider just now. Try again in a moment.",
            )
        })?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            tracing::warn!(
                provider = %spec.provider,
                status = %status,
                "the provider refused a token exchange"
            );
            return Err(oauth::classify_token_error(status.as_u16(), &body));
        }

        let parsed: TokenResponse = serde_json::from_str(&body).map_err(|error| {
            tracing::warn!(?error, provider = %spec.provider, "unreadable token reply");
            AppError::unavailable(codes::UNAVAILABLE, "The provider's reply was unreadable.")
        })?;

        // What was asked for, used only as the fallback when the provider does
        // not report the granted set. X omits it; GitHub returns it.
        let requested: Vec<String> = spec
            .default_scopes
            .iter()
            .map(|scope| scope.to_string())
            .collect();

        let expires_at = parsed.expires_at(self.clock.now());

        Ok(ProviderTokens {
            scopes: parsed.granted_scopes(&requested),
            access_token: parsed.access_token,
            refresh_token: parsed.refresh_token,
            expires_at,
        })
    }

    async fn fetch_identity(
        &self,
        spec: &ProviderSpec,
        access_token: &str,
    ) -> AppResult<ProviderIdentity> {
        let response = self
            .http
            .get(spec.profile_endpoint)
            .bearer_auth(access_token)
            .header(reqwest::header::ACCEPT, "application/json")
            // GitHub refuses requests without one, and it is polite to say who
            // is asking.
            .header(reqwest::header::USER_AGENT, "StrydeSpot")
            .send()
            .await
            .map_err(|error| {
                tracing::warn!(?error, provider = %spec.provider, "profile fetch failed");
                AppError::unavailable(
                    codes::UNAVAILABLE,
                    "We could not reach the provider just now. Try again in a moment.",
                )
            })?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            return Err(oauth::classify_token_error(status.as_u16(), &body));
        }

        match spec.provider {
            ConnectionProvider::Github => {
                let profile: oauth::GithubProfile =
                    serde_json::from_str(&body).map_err(|error| {
                        tracing::warn!(?error, "unreadable GitHub profile");
                        AppError::unavailable(codes::UNAVAILABLE, "GitHub's reply was unreadable.")
                    })?;
                Ok(profile.into())
            }
            ConnectionProvider::X => {
                let envelope: oauth::XProfileEnvelope =
                    serde_json::from_str(&body).map_err(|error| {
                        tracing::warn!(?error, "unreadable X profile");
                        AppError::unavailable(codes::UNAVAILABLE, "X's reply was unreadable.")
                    })?;
                Ok(envelope.data.into())
            }
        }
    }

    /// Exchange a refresh token for a new access token.
    async fn refresh(&self, conn: &mut Conn, connection: &Connection) -> AppResult<Option<String>> {
        let client = self.config.for_provider(connection.provider);

        let Some(refresh_ciphertext) = connection.refresh_token_ct.as_deref() else {
            // Nothing to refresh with. A provider that does not issue refresh
            // tokens lands here, and so does a connection whose refresh token was
            // lost; either way the user has to reconnect.
            repo::mark_broken(
                conn,
                connection.id,
                ConnectionStatus::Expired,
                "The authorisation has expired. Reconnect the account.",
            )
            .await?;
            return Ok(None);
        };

        let (client_id, client_secret) =
            match (client.client_id.as_deref(), client.client_secret.as_deref()) {
                (Some(client_id), Some(client_secret)) => (client_id, client_secret),
                _ => {
                    repo::mark_broken(
                        conn,
                        connection.id,
                        ConnectionStatus::Expired,
                        "This provider is no longer configured on this deployment.",
                    )
                    .await?;
                    return Ok(None);
                }
            };

        let spec = oauth::spec_for(connection.provider);
        let refresh_token = decrypt_credential(&self.key, refresh_ciphertext)?;

        let form = vec![
            ("client_id", client_id.to_string()),
            ("grant_type", "refresh_token".to_string()),
            ("refresh_token", refresh_token),
        ];

        let mut request = self
            .http
            .post(spec.token_endpoint)
            .header(reqwest::header::ACCEPT, "application/json")
            .form(&form);

        if !spec.credentials_in_body {
            request = request.basic_auth(client_id, Some(client_secret));
        }

        let response = request.send().await.map_err(|error| {
            tracing::warn!(?error, provider = %spec.provider, "token refresh failed");
            AppError::unavailable(
                codes::UNAVAILABLE,
                "We could not reach the provider just now. Try again in a moment.",
            )
        })?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            // A refused refresh token cannot be repaired by retrying: the user
            // has to authorise again. Marking it here is what turns a silent
            // 401 on every future check into a prompt.
            tracing::warn!(
                provider = %spec.provider,
                status = %status,
                "the provider refused a token refresh"
            );

            repo::mark_broken(
                conn,
                connection.id,
                if status.as_u16() == 400 || status.as_u16() == 401 {
                    ConnectionStatus::Expired
                } else {
                    // A 5xx is the provider's problem, so the connection is left
                    // alone and retried later rather than being declared dead.
                    ConnectionStatus::Active
                },
                "The provider refused to renew this connection.",
            )
            .await?;

            return Ok(None);
        }

        let parsed: TokenResponse = serde_json::from_str(&body).map_err(|error| {
            tracing::warn!(?error, provider = %spec.provider, "unreadable refresh reply");
            AppError::unavailable(codes::UNAVAILABLE, "The provider's reply was unreadable.")
        })?;

        let access_token_ct = encrypt_credential(&self.key, &parsed.access_token)?;
        let refresh_token_ct = parsed
            .refresh_token
            .as_deref()
            .map(|token| encrypt_credential(&self.key, token))
            .transpose()?;

        repo::store_refreshed(
            conn,
            connection.id,
            &access_token_ct,
            refresh_token_ct.as_deref(),
            parsed.expires_at(self.clock.now()),
        )
        .await?;

        Ok(Some(parsed.access_token))
    }
}

/// Which scopes an authorisation should ask for.
///
/// The provider's defaults first, then anything a Stryde needs beyond them.
/// Never the extra on its own: a Stryde that needs to read a private repository
/// still needs the identity scope, because `repo` alone does not say *whose*
/// repository was read.
///
/// `offline.access` is included even when it was not asked for, wherever the
/// provider issues refresh tokens. A connection authorised without it cannot be
/// renewed, so it would work for two hours and then silently stop.
pub fn scopes_to_request(spec: &ProviderSpec, extra_scopes: &[String]) -> Vec<String> {
    let mut scopes: Vec<String> = spec
        .default_scopes
        .iter()
        .map(|scope| scope.to_string())
        .collect();

    for scope in extra_scopes {
        if !scopes.iter().any(|have| have == scope) {
            scopes.push(scope.clone());
        }
    }

    if spec.issues_refresh_token
        && let Some(offline) = spec.default_scopes.iter().find(|s| **s == "offline.access")
        && !scopes.iter().any(|have| have == offline)
    {
        scopes.push((*offline).to_string());
    }

    scopes
}

/// The stored row, shaped for a client.
fn view_of(connection: Connection) -> ConnectionView {
    ConnectionView {
        provider: connection.provider,
        access_summary: connection.provider.access_summary().to_string(),
        refreshable: connection.refresh_token_ct.is_some(),
        id: connection.id,
        handle: connection.handle,
        display_name: connection.display_name,
        avatar_url: connection.avatar_url,
        scopes: connection.scopes,
        status: connection.status,
        token_expires_at: connection.token_expires_at,
        last_verified_at: connection.last_verified_at,
        connected_at: connection.connected_at,
    }
}

fn credentials(
    client: &crate::config::OAuthClient,
    provider: ConnectionProvider,
) -> AppResult<(String, String, String)> {
    match (
        client.client_id.as_ref(),
        client.client_secret.as_ref(),
        client.redirect_uri.as_ref(),
    ) {
        (Some(client_id), Some(client_secret), Some(redirect_uri)) => Ok((
            client_id.clone(),
            client_secret.clone(),
            redirect_uri.clone(),
        )),
        _ => Err(AppError::unavailable(
            codes::METHOD_UNAVAILABLE,
            format!(
                "Connecting a {} account is not enabled on this deployment.",
                provider.display_name()
            ),
        )),
    }
}

fn require_user(actor: &Actor) -> AppResult<Uuid> {
    actor
        .acting_user()
        .ok_or_else(|| AppError::unauthenticated(codes::NOT_AUTHENTICATED, "Sign in to do that."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::cache::Cache;

    /// A service with no database behind it.
    ///
    /// `Cache::connect` and the pool are lazy, so this constructs without a
    /// Postgres or a Redis. That is deliberate: the parts worth unit-testing here
    /// are the scope arithmetic and the capability reporting, none of which touch
    /// either.
    async fn service(config: ConnectionsConfig) -> ConnectionService {
        let clock: Arc<dyn Clock> = Arc::new(crate::platform::clock::SystemClock);
        let key = CredentialKey::derive("a-test-key-that-is-long-enough-to-derive");

        ConnectionService::new(
            sqlx::PgPool::connect_lazy("postgres://unused").expect("a lazy pool"),
            Cache::connect("redis://unused").expect("a lazy cache"),
            clock,
            config,
            key,
        )
    }

    fn configured() -> ConnectionsConfig {
        ConnectionsConfig {
            github: crate::config::OAuthClient {
                client_id: Some("github-id".into()),
                client_secret: Some("github-secret".into()),
                redirect_uri: Some("http://localhost:8080/callback".into()),
            },
            x: crate::config::OAuthClient::default(),
        }
    }

    #[tokio::test]
    async fn only_configured_providers_are_offered() {
        let service = service(configured()).await;

        assert!(service.is_available(ConnectionProvider::Github));
        assert!(
            !service.is_available(ConnectionProvider::X),
            "an unconfigured provider must not be offered, or the button fails at the redirect"
        );

        let available = service.available();
        assert_eq!(available.len(), 1);
        assert_eq!(available[0].provider, ConnectionProvider::Github);
        assert!(available[0].access_summary.contains("Repositories"));
    }

    #[tokio::test]
    async fn nothing_configured_offers_nothing() {
        let service = service(ConnectionsConfig::default()).await;
        assert!(service.available().is_empty());
    }

    #[tokio::test]
    async fn connecting_an_unconfigured_provider_is_a_typed_unavailable() {
        let service = service(configured()).await;
        let actor = Actor::user(Uuid::now_v7(), crate::domain::PlatformRole::User);

        let error = service
            .start(&actor, ConnectionProvider::X, &[])
            .await
            .expect_err("X is not configured");

        assert_eq!(error.status(), axum::http::StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(error.code(), codes::METHOD_UNAVAILABLE);
    }

    #[tokio::test]
    async fn an_anonymous_caller_cannot_manage_connections() {
        let service = service(configured()).await;

        let error = service
            .start(&Actor::Anonymous, ConnectionProvider::Github, &[])
            .await
            .expect_err("must sign in");

        assert_eq!(error.status(), axum::http::StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn a_first_connection_asks_for_the_defaults() {
        let scopes = scopes_to_request(&oauth::GITHUB, &[]);

        assert!(scopes.contains(&"read:user".to_string()));
        assert!(scopes.contains(&"public_repo".to_string()));
    }

    #[test]
    fn a_stryde_needing_more_asks_for_that_as_well_as_the_defaults() {
        let scopes = scopes_to_request(&oauth::GITHUB, &["repo".to_string()]);

        assert!(scopes.contains(&"repo".to_string()));
        // The identity scope is not dropped: `repo` alone does not say whose
        // repository was read.
        assert!(scopes.contains(&"read:user".to_string()));
        assert!(scopes.contains(&"public_repo".to_string()));
    }

    #[test]
    fn a_scope_already_in_the_defaults_is_not_duplicated() {
        let scopes = scopes_to_request(&oauth::GITHUB, &["public_repo".to_string()]);

        assert_eq!(
            scopes
                .iter()
                .filter(|scope| *scope == "public_repo")
                .count(),
            1,
            "asking twice for one scope is how a provider ends up returning it twice"
        );
    }

    #[test]
    fn offline_access_is_kept_where_the_provider_supports_refresh() {
        let scopes = scopes_to_request(&oauth::X, &[]);

        // Without this, the connection works for two hours and then stops, with
        // no way to renew it and nothing in the interface to explain why.
        assert!(scopes.contains(&"offline.access".to_string()));
    }

    #[test]
    fn offline_access_is_not_invented_for_a_provider_without_refresh() {
        let scopes = scopes_to_request(&oauth::GITHUB, &[]);

        assert!(
            !scopes.contains(&"offline.access".to_string()),
            "GitHub does not issue refresh tokens by default, and asking for a              scope it does not know is a rejected authorisation"
        );
    }
}
