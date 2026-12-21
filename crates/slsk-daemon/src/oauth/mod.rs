//! The OAuth 2.1 authorization server in front of the MCP endpoint. Apps
//! register themselves without asking anyone (RFC 7591), send the browser to
//! `/oauth/authorize`, and the web UI's consent screen, which needs the
//! seekd access token, approves or denies them. Codes and tokens are random,
//! short-lived and stored hashed; refresh tokens rotate on every use.

mod routes;
pub mod rules;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use thiserror::Error;
use url::Url;

pub use routes::{bearer_challenge, cors, routes};
pub use rules::{Scope, Scopes};

use crate::store::Store;

/// How long an approved code may wait to be swapped for tokens.
const CODE_SECONDS: i64 = 60;
/// How long the consent screen may take.
const REQUEST_SECONDS: i64 = 600;
pub const ACCESS_TOKEN_SECONDS: i64 = 3600;
const REFRESH_TOKEN_SECONDS: i64 = 30 * 24 * 3600;
/// Registered apps nobody approved yet. Registering needs no login, so this
/// keeps strangers from filling the database; past it the oldest go, so
/// they can't keep anyone else from registering either.
const MAX_UNAPPROVED_CLIENTS: i64 = 100;
/// Requests waiting on the consent screen, per app and in all. Asking needs
/// no login either; past these the oldest go.
const MAX_REQUESTS_PER_CLIENT: i64 = 10;
const MAX_REQUESTS: i64 = 1000;
/// An app nobody approved within this long is removed.
const UNAPPROVED_CLIENT_HOURS: i64 = 24;
const MAX_REDIRECT_URIS: usize = 10;
pub const MAX_CLIENT_NAME: usize = 100;
const MAX_STATE: usize = 512;

/// Where this seekd is reached; the issuer and the MCP resource derive from
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicUrl(String);

impl PublicUrl {
    /// `https://…`, or `http://` to this machine, without a path, query or
    /// fragment: every route is served from the root.
    pub fn parse(text: &str) -> Result<Self, String> {
        let url = Url::parse(text.trim()).map_err(|err| format!("{text:?}: {err}"))?;
        let local = rules::check_redirect_uri(url.as_str()).is_ok() && url.scheme() == "http";
        if url.scheme() != "https" && !local {
            return Err(format!(
                "{text:?} must use https (or http to 127.0.0.1, [::1] or localhost)"
            ));
        }
        if url.query().is_some() || url.fragment().is_some() || url.path() != "/" {
            return Err(format!(
                "{text:?} must be the address seekd answers at, without a path, query or fragment"
            ));
        }
        Ok(Self(url.as_str().trim_end_matches('/').to_owned()))
    }

    /// The issuer: the public URL itself.
    #[must_use]
    pub fn issuer(&self) -> &str {
        &self.0
    }

    /// The MCP endpoint, the resource tokens are for.
    #[must_use]
    pub fn resource(&self) -> String {
        format!("{}/mcp", self.0)
    }

    #[must_use]
    pub fn join(&self, path: &str) -> String {
        format!("{}{path}", self.0)
    }

    /// The host, and `host:port` when it has a port, for checking the
    /// `Host` of requests to the MCP endpoint.
    #[must_use]
    pub fn hosts(&self) -> Vec<String> {
        let Ok(url) = Url::parse(&self.0) else {
            return Vec::new();
        };
        let Some(host) = url.host_str() else {
            return Vec::new();
        };
        let mut hosts = vec![host.to_owned()];
        if let Some(port) = url.port() {
            hosts.push(format!("{host}:{port}"));
        }
        hosts
    }
}

#[derive(Debug, Error)]
pub enum OAuthError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    /// RFC 6749 error code and description.
    #[error("{0}: {1}")]
    Refused(&'static str, String),
}

impl OAuthError {
    fn refused(code: &'static str, description: impl Into<String>) -> Self {
        Self::Refused(code, description.into())
    }
}

/// The app behind an access token, for one request to the MCP endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authorized {
    pub grant: i64,
    pub scopes: Scopes,
}

/// What `/oauth/authorize` asked for, before the consent screen.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct AuthorizeParams {
    pub response_type: Option<String>,
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub scope: Option<String>,
    pub state: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
    pub resource: Option<String>,
}

/// Where `/oauth/authorize` sends the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Authorize {
    /// To the consent screen for this request.
    Consent(String),
    /// Back to the app with an error, once its redirect URI is known good
    /// and someone approved the app before.
    Redirect(String),
    /// Nowhere: the app or its redirect URI is unknown, or the app was never
    /// approved, so the browser sees the error itself.
    Refuse(String),
}

/// A request waiting on the consent screen, as the screen shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Pending {
    /// What the app calls itself. Anyone can register any name.
    pub client_name: String,
    pub redirect_host: String,
    pub scopes: Vec<String>,
}

/// An approved app, for the list of connected apps.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GrantInfo {
    pub id: i64,
    pub client_name: String,
    pub scopes: Vec<String>,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: &'static str,
    pub expires_in: i64,
    pub refresh_token: String,
    pub scope: String,
}

#[derive(Clone)]
pub struct OAuth {
    pool: PgPool,
    public: PublicUrl,
}

impl OAuth {
    #[must_use]
    pub fn new(store: &Store, public: PublicUrl) -> Self {
        Self {
            pool: store.pool().clone(),
            public,
        }
    }

    #[must_use]
    pub fn public(&self) -> &PublicUrl {
        &self.public
    }

    /// Registers a public client and returns its id.
    pub async fn register(
        &self,
        name: Option<&str>,
        redirect_uris: &[String],
    ) -> Result<String, OAuthError> {
        if redirect_uris.is_empty() || redirect_uris.len() > MAX_REDIRECT_URIS {
            return Err(OAuthError::refused(
                "invalid_redirect_uri",
                format!("give 1 to {MAX_REDIRECT_URIS} redirect_uris"),
            ));
        }
        for uri in redirect_uris {
            rules::check_redirect_uri(uri)
                .map_err(|err| OAuthError::refused("invalid_redirect_uri", err))?;
        }
        let name = name.map(str::trim).filter(|name| !name.is_empty());
        let name = match name {
            Some(name) if name.chars().count() > MAX_CLIENT_NAME => {
                return Err(OAuthError::refused(
                    "invalid_client_metadata",
                    format!("client_name may be at most {MAX_CLIENT_NAME} characters"),
                ));
            }
            Some(name) if name.chars().any(char::is_control) => {
                return Err(OAuthError::refused(
                    "invalid_client_metadata",
                    "client_name has control characters",
                ));
            }
            Some(name) => name.to_owned(),
            None => "Unnamed app".to_owned(),
        };
        sqlx::query(
            "DELETE FROM oauth_clients WHERE NOT approved
             AND created_at < now() - make_interval(hours => $1)",
        )
        .bind(i32::try_from(UNAPPROVED_CLIENT_HOURS).unwrap_or(i32::MAX))
        .execute(&self.pool)
        .await?;
        // Makes room for this one, removing first the apps no browser is
        // in the middle of approving.
        sqlx::query(
            "DELETE FROM oauth_clients WHERE id IN (
                SELECT c.id FROM oauth_clients c WHERE NOT c.approved
                ORDER BY
                    (EXISTS (SELECT 1 FROM oauth_requests r
                             WHERE r.client_id = c.id AND r.expires_at > now())
                     OR EXISTS (SELECT 1 FROM oauth_codes o
                                WHERE o.client_id = c.id AND o.expires_at > now())) DESC,
                    c.created_at DESC
                OFFSET $1
            )",
        )
        .bind(MAX_UNAPPROVED_CLIENTS - 1)
        .execute(&self.pool)
        .await?;
        let id = rules::random_secret();
        sqlx::query("INSERT INTO oauth_clients (id, name, redirect_uris) VALUES ($1, $2, $3)")
            .bind(&id)
            .bind(name)
            .bind(redirect_uris)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }

    /// Checks an authorization request and keeps it for the consent screen.
    pub async fn authorize(&self, params: AuthorizeParams) -> Result<Authorize, OAuthError> {
        let Some(client_id) = params.client_id.as_deref() else {
            return Ok(Authorize::Refuse("client_id is missing".into()));
        };
        let registered: Option<(Vec<String>, bool)> =
            sqlx::query_as("SELECT redirect_uris, approved FROM oauth_clients WHERE id = $1")
                .bind(client_id)
                .fetch_optional(&self.pool)
                .await?;
        let Some((registered, approved)) = registered else {
            return Ok(Authorize::Refuse(
                "this app isn't registered with this seekd; it may have been removed after a day without approval, so connect it again".into(),
            ));
        };
        let redirect_uri = match (&params.redirect_uri, registered.as_slice()) {
            (Some(asked), _)
                if registered
                    .iter()
                    .any(|uri| rules::redirect_matches(uri, asked)) =>
            {
                asked.clone()
            }
            (Some(_), _) => {
                return Ok(Authorize::Refuse(
                    "redirect_uri isn't one this app registered".into(),
                ));
            }
            (None, [only]) => only.clone(),
            (None, _) => return Ok(Authorize::Refuse("redirect_uri is missing".into())),
        };
        // Anyone can register any redirect URI, so errors go back to an app
        // only once someone approved it; otherwise this would send browsers
        // anywhere with seekd's address in the link.
        let fail = |code: &str, description: &str| {
            Ok(if approved {
                Authorize::Redirect(self.error_redirect(
                    &redirect_uri,
                    code,
                    Some(description),
                    params.state.as_deref(),
                ))
            } else {
                Authorize::Refuse(format!("{code}: {description}"))
            })
        };
        if params.response_type.as_deref() != Some("code") {
            return fail("unsupported_response_type", "only response_type=code");
        }
        let Some(challenge) = params
            .code_challenge
            .as_deref()
            .filter(|challenge| rules::is_s256_challenge(challenge))
        else {
            return fail("invalid_request", "a PKCE code_challenge is required");
        };
        if params.code_challenge_method.as_deref() != Some("S256") {
            return fail("invalid_request", "code_challenge_method must be S256");
        }
        let scopes = match Scopes::parse_param(params.scope.as_deref()) {
            Ok(scopes) => scopes,
            Err(err) => return fail("invalid_scope", &err),
        };
        if let Some(resource) = &params.resource
            && resource.trim_end_matches('/') != self.public.resource()
        {
            return fail("invalid_target", "resource must be this seekd's /mcp");
        }
        if params
            .state
            .as_ref()
            .is_some_and(|state| state.len() > MAX_STATE)
        {
            return fail("invalid_request", "state is too long");
        }
        sqlx::query("DELETE FROM oauth_requests WHERE expires_at < now()")
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "DELETE FROM oauth_requests WHERE id IN (
                SELECT id FROM oauth_requests WHERE client_id = $1
                ORDER BY expires_at DESC OFFSET $2
            )",
        )
        .bind(client_id)
        .bind(MAX_REQUESTS_PER_CLIENT - 1)
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "DELETE FROM oauth_requests WHERE id IN (
                SELECT id FROM oauth_requests ORDER BY expires_at DESC OFFSET $1
            )",
        )
        .bind(MAX_REQUESTS - 1)
        .execute(&self.pool)
        .await?;
        let id = rules::random_secret();
        sqlx::query(
            "INSERT INTO oauth_requests
             (id, client_id, redirect_uri, scopes, state, code_challenge, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(secs => $7))",
        )
        .bind(&id)
        .bind(client_id)
        .bind(&redirect_uri)
        .bind(scopes.names())
        .bind(&params.state)
        .bind(challenge)
        .bind(seconds(REQUEST_SECONDS))
        .execute(&self.pool)
        .await?;
        Ok(Authorize::Consent(id))
    }

    /// A request still waiting on the consent screen.
    pub async fn pending(&self, request: &str) -> Result<Option<Pending>, OAuthError> {
        let row: Option<(String, String, Vec<String>)> = sqlx::query_as(
            "SELECT c.name, r.redirect_uri, r.scopes FROM oauth_requests r
             JOIN oauth_clients c ON c.id = r.client_id
             WHERE r.id = $1 AND r.expires_at > now()",
        )
        .bind(request)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(client_name, redirect_uri, scopes)| Pending {
            client_name,
            redirect_host: rules::redirect_host(&redirect_uri),
            scopes,
        }))
    }

    /// Approves a request with `granted`, which must be among the scopes it
    /// asked for; `read` is always granted. Returns where the browser goes
    /// next, or `None` when the request is gone.
    pub async fn approve(
        &self,
        request: &str,
        granted: Scopes,
    ) -> Result<Option<String>, OAuthError> {
        let granted = granted.with(Scope::Read);
        let asked: Option<Vec<String>> = sqlx::query_scalar(
            "SELECT scopes FROM oauth_requests WHERE id = $1 AND expires_at > now()",
        )
        .bind(request)
        .fetch_optional(&self.pool)
        .await?;
        let Some(asked) = asked else {
            return Ok(None);
        };
        if !granted.is_subset_of(Scopes::from_names(&asked)) {
            return Err(OAuthError::refused(
                "invalid_scope",
                "granted scopes the app didn't ask for",
            ));
        }
        let Some((client_id, redirect_uri, _, state, challenge)) = self.take(request).await? else {
            return Ok(None);
        };
        sqlx::query("DELETE FROM oauth_codes WHERE expires_at < now()")
            .execute(&self.pool)
            .await?;
        let code = rules::random_secret();
        sqlx::query(
            "INSERT INTO oauth_codes
             (hash, client_id, scopes, redirect_uri, code_challenge, expires_at)
             VALUES ($1, $2, $3, $4, $5, now() + make_interval(secs => $6))",
        )
        .bind(rules::hash_secret(&code))
        .bind(&client_id)
        .bind(granted.names())
        .bind(&redirect_uri)
        .bind(&challenge)
        .bind(seconds(CODE_SECONDS))
        .execute(&self.pool)
        .await?;
        let mut url = Url::parse(&redirect_uri)
            .map_err(|err| OAuthError::refused("server_error", err.to_string()))?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("code", &code);
            if let Some(state) = &state {
                query.append_pair("state", state);
            }
            query.append_pair("iss", self.public.issuer());
        }
        Ok(Some(url.into()))
    }

    /// Denies a request. Returns where the browser goes next, or `None`
    /// when the request is gone.
    pub async fn deny(&self, request: &str) -> Result<Option<String>, OAuthError> {
        Ok(self
            .take(request)
            .await?
            .map(|(_, redirect_uri, _, state, _)| {
                self.error_redirect(&redirect_uri, "access_denied", None, state.as_deref())
            }))
    }

    /// Removes a pending request and returns it, once.
    async fn take(
        &self,
        request: &str,
    ) -> Result<Option<(String, String, Vec<String>, Option<String>, String)>, OAuthError> {
        Ok(sqlx::query_as(
            "DELETE FROM oauth_requests WHERE id = $1 AND expires_at > now()
             RETURNING client_id, redirect_uri, scopes, state, code_challenge",
        )
        .bind(request)
        .fetch_optional(&self.pool)
        .await?)
    }

    fn error_redirect(
        &self,
        redirect_uri: &str,
        code: &str,
        description: Option<&str>,
        state: Option<&str>,
    ) -> String {
        let Ok(mut url) = Url::parse(redirect_uri) else {
            return redirect_uri.to_owned();
        };
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("error", code);
            if let Some(description) = description {
                query.append_pair("error_description", description);
            }
            if let Some(state) = state {
                query.append_pair("state", state);
            }
            query.append_pair("iss", self.public.issuer());
        }
        url.into()
    }

    /// The `authorization_code` grant: swaps a code, once, for tokens.
    pub async fn exchange_code(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: Option<&str>,
        client_id: &str,
    ) -> Result<TokenResponse, OAuthError> {
        let row: Option<(String, Vec<String>, String, String, bool)> = sqlx::query_as(
            "DELETE FROM oauth_codes WHERE hash = $1
             RETURNING client_id, scopes, redirect_uri, code_challenge, expires_at > now()",
        )
        .bind(rules::hash_secret(code))
        .fetch_optional(&self.pool)
        .await?;
        let invalid = || OAuthError::refused("invalid_grant", "the code is wrong, used or expired");
        let Some((owner, scopes, expected_redirect, challenge, fresh)) = row else {
            return Err(invalid());
        };
        if !fresh || owner != client_id {
            return Err(invalid());
        }
        if redirect_uri.is_some_and(|uri| uri != expected_redirect) {
            return Err(OAuthError::refused(
                "invalid_grant",
                "redirect_uri differs from the authorization request",
            ));
        }
        if !rules::pkce_matches(verifier, &challenge) {
            return Err(OAuthError::refused(
                "invalid_grant",
                "the code_verifier doesn't match",
            ));
        }
        let mut transaction = self.pool.begin().await?;
        sqlx::query("UPDATE oauth_clients SET approved = true WHERE id = $1")
            .bind(client_id)
            .execute(&mut *transaction)
            .await?;
        let grant: i64 = sqlx::query_scalar(
            "INSERT INTO oauth_grants (client_id, scopes) VALUES ($1, $2) RETURNING id",
        )
        .bind(client_id)
        .bind(&scopes)
        .fetch_one(&mut *transaction)
        .await?;
        let tokens = issue(&mut transaction, grant, Scopes::from_names(&scopes)).await?;
        transaction.commit().await?;
        Ok(tokens)
    }

    /// The `refresh_token` grant. The old refresh token stops working; if it
    /// is ever used again, someone else has it, and the grant is revoked.
    pub async fn refresh(
        &self,
        refresh_token: &str,
        client_id: &str,
        scope: Option<&str>,
    ) -> Result<TokenResponse, OAuthError> {
        let mut transaction = self.pool.begin().await?;
        let row: Option<(i64, String, Vec<String>, bool, bool)> = sqlx::query_as(
            "SELECT t.grant_id, g.client_id, g.scopes, t.expires_at > now(), t.used_at IS NOT NULL
             FROM oauth_tokens t JOIN oauth_grants g ON g.id = t.grant_id
             WHERE t.hash = $1 AND t.kind = 'refresh'
             FOR UPDATE OF t",
        )
        .bind(rules::hash_secret(refresh_token))
        .fetch_optional(&mut *transaction)
        .await?;
        let invalid =
            || OAuthError::refused("invalid_grant", "the refresh token is wrong or expired");
        let Some((grant, owner, scopes, fresh, used)) = row else {
            return Err(invalid());
        };
        if owner != client_id {
            return Err(invalid());
        }
        if used {
            sqlx::query("DELETE FROM oauth_grants WHERE id = $1")
                .bind(grant)
                .execute(&mut *transaction)
                .await?;
            transaction.commit().await?;
            tracing::warn!(
                grant,
                "a refresh token was used twice, so the app's access was revoked"
            );
            return Err(OAuthError::refused(
                "invalid_grant",
                "the refresh token was already used",
            ));
        }
        if !fresh {
            return Err(invalid());
        }
        let granted = Scopes::from_names(&scopes);
        // Tokens carry the grant's scopes, so a narrower `scope` can't be
        // honoured; the answer's `scope` says what the token really has.
        if let Some(scope) = scope {
            let asked = Scopes::parse_param(Some(scope))
                .map_err(|err| OAuthError::refused("invalid_scope", err))?;
            if !asked.is_subset_of(granted) {
                return Err(OAuthError::refused(
                    "invalid_scope",
                    "asked for more than was granted",
                ));
            }
        }
        sqlx::query("UPDATE oauth_tokens SET used_at = now() WHERE hash = $1")
            .bind(rules::hash_secret(refresh_token))
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM oauth_tokens WHERE grant_id = $1 AND expires_at < now()")
            .bind(grant)
            .execute(&mut *transaction)
            .await?;
        let tokens = issue(&mut transaction, grant, granted).await?;
        transaction.commit().await?;
        Ok(tokens)
    }

    /// The app an access token belongs to, if the token is current.
    pub async fn authenticate(&self, access_token: &str) -> Result<Option<Authorized>, OAuthError> {
        let row: Option<(i64, Vec<String>)> = sqlx::query_as(
            "SELECT t.grant_id, g.scopes FROM oauth_tokens t
             JOIN oauth_grants g ON g.id = t.grant_id
             WHERE t.hash = $1 AND t.kind = 'access' AND t.expires_at > now()",
        )
        .bind(rules::hash_secret(access_token))
        .fetch_optional(&self.pool)
        .await?;
        let Some((grant, scopes)) = row else {
            return Ok(None);
        };
        sqlx::query(
            "UPDATE oauth_grants SET last_used_at = now()
             WHERE id = $1 AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')",
        )
        .bind(grant)
        .execute(&self.pool)
        .await?;
        Ok(Some(Authorized {
            grant,
            scopes: Scopes::from_names(&scopes),
        }))
    }

    pub async fn grants(&self) -> Result<Vec<GrantInfo>, OAuthError> {
        let rows: Vec<GrantRow> = sqlx::query_as(
            "SELECT g.id, c.name, g.scopes, g.created_at, g.last_used_at
                 FROM oauth_grants g JOIN oauth_clients c ON c.id = g.client_id
                 ORDER BY g.created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, client_name, scopes, created_at, last_used_at)| GrantInfo {
                    id,
                    client_name,
                    scopes,
                    created_at: created_at.timestamp_millis(),
                    last_used_at: last_used_at.map(|time| time.timestamp_millis()),
                },
            )
            .collect())
    }

    /// Revokes a grant and every token issued under it. Returns whether
    /// there was one.
    pub async fn revoke(&self, grant: i64) -> Result<bool, OAuthError> {
        let done = sqlx::query("DELETE FROM oauth_grants WHERE id = $1")
            .bind(grant)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() > 0)
    }
}

type GrantRow = (
    i64,
    String,
    Vec<String>,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
);

/// `make_interval` takes seconds as a double.
#[allow(clippy::cast_precision_loss)]
fn seconds(secs: i64) -> f64 {
    secs as f64
}

async fn issue(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    grant: i64,
    scopes: Scopes,
) -> Result<TokenResponse, OAuthError> {
    let access_token = rules::random_secret();
    let refresh_token = rules::random_secret();
    for (token, kind, secs) in [
        (&access_token, "access", ACCESS_TOKEN_SECONDS),
        (&refresh_token, "refresh", REFRESH_TOKEN_SECONDS),
    ] {
        sqlx::query(
            "INSERT INTO oauth_tokens (hash, grant_id, kind, expires_at)
             VALUES ($1, $2, $3, now() + make_interval(secs => $4))",
        )
        .bind(rules::hash_secret(token))
        .bind(grant)
        .bind(kind)
        .bind(seconds(secs))
        .execute(&mut **transaction)
        .await?;
    }
    Ok(TokenResponse {
        access_token,
        token_type: "Bearer",
        expires_in: ACCESS_TOKEN_SECONDS,
        refresh_token,
        scope: scopes.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_url_is_https_or_local_and_loses_its_trailing_slash() {
        let url = PublicUrl::parse("https://seek.example.com/").unwrap();
        assert_eq!(url.issuer(), "https://seek.example.com");
        assert_eq!(url.resource(), "https://seek.example.com/mcp");
        assert_eq!(url.hosts(), vec!["seek.example.com".to_owned()]);
        let local = PublicUrl::parse("http://127.0.0.1:2280").unwrap();
        assert_eq!(
            local.hosts(),
            vec!["127.0.0.1".to_owned(), "127.0.0.1:2280".to_owned()]
        );
        assert!(PublicUrl::parse("http://seek.example.com").is_err());
        assert!(PublicUrl::parse("https://seek.example.com/?a=b").is_err());
        assert!(PublicUrl::parse("seek.example.com").is_err());
        assert!(PublicUrl::parse("https://example.com/seek").is_err());
    }
}
