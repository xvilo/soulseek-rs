//! The HTTP endpoints of the authorization server: discovery, registration,
//! `/oauth/authorize`, `/oauth/token`, and the JSON API the consent screen
//! and the list of connected apps use, which needs the seekd access token.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post};
use axum::{Form, Json, Router};
use serde_json::json;

use super::{Authorize, AuthorizeParams, OAuth, OAuthError, Scope, Scopes};
use crate::http::{offered_token, token_matches};

/// Registration requests are a few redirect URIs and a name.
const REGISTER_BODY_LIMIT: usize = 16 * 1024;

#[derive(Clone)]
struct Context {
    oauth: OAuth,
    token: Arc<str>,
}

/// The authorization server's routes. `web_ui` answers `/oauth/consent`,
/// the one path under `/oauth` the web UI draws.
pub fn routes<H, T>(oauth: OAuth, token: Arc<str>, web_ui: H) -> Router
where
    H: axum::handler::Handler<T, ()>,
    T: 'static,
{
    let public = Router::new()
        .route(
            "/.well-known/oauth-protected-resource",
            get(protected_resource),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(protected_resource),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_server),
        )
        .route(
            "/oauth/register",
            post(register).layer(DefaultBodyLimit::max(REGISTER_BODY_LIMIT)),
        )
        .route("/oauth/token", post(exchange))
        .layer(middleware::from_fn(cors));
    let consent_api = Router::new()
        .route("/api/oauth/requests/{id}", get(pending))
        .route("/api/oauth/requests/{id}/approve", post(approve))
        .route("/api/oauth/requests/{id}/deny", post(deny))
        .route("/api/oauth/grants", get(grants))
        .route("/api/oauth/grants/{id}", delete(revoke));
    public
        .merge(consent_api)
        .route("/oauth/authorize", get(authorize))
        .route("/oauth/{*rest}", get(not_found).post(not_found))
        .route("/.well-known/{*rest}", get(not_found))
        .with_state(Context { oauth, token })
        .route(
            "/oauth/consent",
            get(web_ui).layer(middleware::from_fn(no_framing)),
        )
}

/// The `WWW-Authenticate` header of a 401 from the MCP endpoint, which tells
/// an app where to start (RFC 9728).
#[must_use]
pub fn bearer_challenge(oauth: &OAuth, error: Option<&str>) -> HeaderValue {
    let metadata = oauth.public().join("/.well-known/oauth-protected-resource");
    let value = match error {
        Some(error) => format!(r#"Bearer error="{error}", resource_metadata="{metadata}""#),
        None => format!(r#"Bearer resource_metadata="{metadata}""#),
    };
    HeaderValue::from_str(&value).unwrap_or_else(|_| HeaderValue::from_static("Bearer"))
}

/// Apps in a browser, such as an MCP inspector, call discovery, register,
/// token and the MCP endpoint from another origin. None of them use
/// cookies, so any origin may.
pub async fn cors(request: Request, next: Next) -> Response {
    let mut response = if request.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static(
            "Authorization, Content-Type, Accept, Mcp-Session-Id, Mcp-Protocol-Version, Mcp-Method, Mcp-Name, Last-Event-ID",
        ),
    );
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("WWW-Authenticate, Mcp-Session-Id"),
    );
    response
}

/// Another site could frame the consent screen and trick a click on
/// Approve, so browsers are told not to frame it.
async fn no_framing(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("frame-ancestors 'none'"),
    );
    response
}

async fn not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

fn scope_names() -> Vec<&'static str> {
    Scope::ALL.iter().map(|scope| scope.as_str()).collect()
}

async fn protected_resource(State(context): State<Context>) -> Response {
    let public = context.oauth.public();
    Json(json!({
        "resource": public.resource(),
        "authorization_servers": [public.issuer()],
        "scopes_supported": scope_names(),
        "bearer_methods_supported": ["header"],
        "resource_name": "Seek",
    }))
    .into_response()
}

async fn authorization_server(State(context): State<Context>) -> Response {
    let public = context.oauth.public();
    Json(json!({
        "issuer": public.issuer(),
        "authorization_endpoint": public.join("/oauth/authorize"),
        "token_endpoint": public.join("/oauth/token"),
        "registration_endpoint": public.join("/oauth/register"),
        "scopes_supported": scope_names(),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "token_endpoint_auth_methods_supported": ["none"],
        "code_challenge_methods_supported": ["S256"],
        "authorization_response_iss_parameter_supported": true,
    }))
    .into_response()
}

/// An RFC 6749 error body, never cached.
fn oauth_error(status: StatusCode, code: &str, description: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": code, "error_description": description })),
    )
        .into_response()
}

fn failed(err: &OAuthError) -> Response {
    match err {
        OAuthError::Refused(code, description) => {
            let status = if *code == "temporarily_unavailable" {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::BAD_REQUEST
            };
            oauth_error(status, code, description)
        }
        OAuthError::Database(err) => {
            tracing::warn!("the OAuth tables couldn't be read or written: {err}");
            oauth_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "the database didn't answer",
            )
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct Registration {
    #[serde(default)]
    redirect_uris: Vec<String>,
    client_name: Option<String>,
    token_endpoint_auth_method: Option<String>,
    grant_types: Option<Vec<String>>,
    response_types: Option<Vec<String>>,
}

/// RFC 7591 registration, open to anyone. Only public clients: there is no
/// client secret, PKCE stands in for it.
async fn register(State(context): State<Context>, body: axum::body::Bytes) -> Response {
    let registration: Registration = match serde_json::from_slice(&body) {
        Ok(registration) => registration,
        Err(err) => {
            return oauth_error(
                StatusCode::BAD_REQUEST,
                "invalid_client_metadata",
                &err.to_string(),
            );
        }
    };
    if registration
        .token_endpoint_auth_method
        .as_deref()
        .is_some_and(|method| method != "none")
    {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "only public clients: token_endpoint_auth_method must be none",
        );
    }
    let grant_types = registration
        .grant_types
        .unwrap_or_else(|| vec!["authorization_code".into(), "refresh_token".into()]);
    if grant_types
        .iter()
        .any(|grant| grant != "authorization_code" && grant != "refresh_token")
    {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "grant_types may be authorization_code and refresh_token",
        );
    }
    if registration
        .response_types
        .as_ref()
        .is_some_and(|types| types.iter().any(|kind| kind != "code"))
    {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "response_types may only be code",
        );
    }
    match context
        .oauth
        .register(
            registration.client_name.as_deref(),
            &registration.redirect_uris,
        )
        .await
    {
        Ok(client_id) => (
            StatusCode::CREATED,
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({
                "client_id": client_id,
                "client_id_issued_at": std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
                "client_name": registration.client_name,
                "redirect_uris": registration.redirect_uris,
                "token_endpoint_auth_method": "none",
                "grant_types": grant_types,
                "response_types": ["code"],
            })),
        )
            .into_response(),
        Err(err) => failed(&err),
    }
}

async fn authorize(
    State(context): State<Context>,
    Query(params): Query<AuthorizeParams>,
) -> Response {
    match context.oauth.authorize(params).await {
        Ok(Authorize::Consent(id)) => {
            Redirect::to(&format!("/oauth/consent?request={id}")).into_response()
        }
        Ok(Authorize::Redirect(url)) => Redirect::to(&url).into_response(),
        Ok(Authorize::Refuse(reason)) => (
            StatusCode::BAD_REQUEST,
            format!("This app can't connect to Seek: {reason}."),
        )
            .into_response(),
        Err(err) => failed(&err),
    }
}

#[derive(Debug, serde::Deserialize)]
struct TokenRequest {
    grant_type: String,
    code: Option<String>,
    code_verifier: Option<String>,
    redirect_uri: Option<String>,
    client_id: Option<String>,
    refresh_token: Option<String>,
    scope: Option<String>,
}

async fn exchange(State(context): State<Context>, Form(request): Form<TokenRequest>) -> Response {
    let Some(client_id) = request.client_id.as_deref() else {
        return oauth_error(
            StatusCode::UNAUTHORIZED,
            "invalid_client",
            "client_id is missing",
        );
    };
    let result = match request.grant_type.as_str() {
        "authorization_code" => {
            let (Some(code), Some(verifier)) = (&request.code, &request.code_verifier) else {
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "code and code_verifier are required",
                );
            };
            context
                .oauth
                .exchange_code(code, verifier, request.redirect_uri.as_deref(), client_id)
                .await
        }
        "refresh_token" => {
            let Some(refresh_token) = &request.refresh_token else {
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "refresh_token is required",
                );
            };
            context
                .oauth
                .refresh(refresh_token, client_id, request.scope.as_deref())
                .await
        }
        _ => {
            return oauth_error(
                StatusCode::BAD_REQUEST,
                "unsupported_grant_type",
                "use authorization_code or refresh_token",
            );
        }
    };
    match result {
        Ok(tokens) => (
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::PRAGMA, "no-cache"),
            ],
            Json(tokens),
        )
            .into_response(),
        Err(err) => failed(&err),
    }
}

fn signed_in(context: &Context, headers: &HeaderMap) -> bool {
    token_matches(offered_token(headers).as_deref(), &context.token)
}

async fn pending(
    State(context): State<Context>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if !signed_in(&context, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match context.oauth.pending(&id).await {
        Ok(Some(pending)) => Json(pending).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            "This request expired or was already answered. Connect the app again.",
        )
            .into_response(),
        Err(err) => failed(&err),
    }
}

#[derive(Debug, serde::Deserialize)]
struct Approval {
    scopes: Vec<String>,
}

fn redirect_json(result: Result<Option<String>, OAuthError>) -> Response {
    match result {
        Ok(Some(redirect)) => Json(json!({ "redirect": redirect })).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            "This request expired or was already answered. Connect the app again.",
        )
            .into_response(),
        Err(err) => failed(&err),
    }
}

async fn approve(
    State(context): State<Context>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(approval): Json<Approval>,
) -> Response {
    if !signed_in(&context, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut scopes = Scopes::default();
    for name in &approval.scopes {
        let Some(scope) = Scope::parse(name) else {
            return (StatusCode::BAD_REQUEST, format!("unknown scope {name:?}")).into_response();
        };
        scopes = scopes.with(scope);
    }
    redirect_json(context.oauth.approve(&id, scopes).await)
}

async fn deny(
    State(context): State<Context>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if !signed_in(&context, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    redirect_json(context.oauth.deny(&id).await)
}

async fn grants(State(context): State<Context>, headers: HeaderMap) -> Response {
    if !signed_in(&context, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match context.oauth.grants().await {
        Ok(grants) => Json(grants).into_response(),
        Err(err) => failed(&err),
    }
}

async fn revoke(
    State(context): State<Context>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if !signed_in(&context, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match context.oauth.revoke(id).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(err) => failed(&err),
    }
}
