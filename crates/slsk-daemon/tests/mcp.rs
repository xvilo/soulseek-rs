//! The MCP endpoint and the OAuth flow in front of it, against a real
//! seekd and database: an app registers, is approved on the consent API,
//! swaps its code for tokens, and uses the tools its scopes allow. Needs
//! `SEEK_TEST_DATABASE_URL`, see `support/database.rs`; without it every
//! test returns early, saying so.
#![cfg(feature = "postgres")]

mod support;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, SystemTime};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use clap::Parser;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use slsk_core::api::ChatLine;
use slsk_core::remote::ChatTarget;
use slsk_core::{EngineConfig, PortMappingMode};
use slsk_daemon::store::Write;
use slsk_daemon::{Options, Running};
use support::database::TestDatabase;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SECRET: &str = "a secret key that is long enough";
const TOKEN: &str = "let-me-in";
const VERIFIER: &str = "a-code-verifier-that-is-long-enough-to-be-accepted-by-pkce";
const REDIRECT: &str = "http://127.0.0.1:9999/callback";

fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Seekd {
    running: Running,
    addr: SocketAddr,
    public: String,
}

async fn start(root: &std::path::Path, database: &TestDatabase) -> Seekd {
    let public = "https://seek.example.com".to_owned();
    let options = Options::try_parse_from([
        "seekd",
        "--data-dir",
        root.to_str().unwrap(),
        "--listen",
        "127.0.0.1:0",
        "--token",
        TOKEN,
        "--port-mapping",
        "false",
        "--listen-port",
        &free_port().to_string(),
        "--database-url",
        &database.url,
        "--secret-key",
        SECRET,
        "--public-url",
        &public,
        "--mcp",
    ])
    .unwrap();
    let config = EngineConfig {
        listen_ip: Ipv4Addr::LOCALHOST,
        port_mapping: PortMappingMode::Disabled,
        port_checker: None,
        ..EngineConfig::default()
    };
    let running = slsk_daemon::start(&options, config).await.unwrap();
    Seekd {
        addr: running.addr,
        running,
        public,
    }
}

struct Answer {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|err| panic!("{err}: {} {}", self.status, self.body))
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
}

/// One plain HTTP/1.1 request, for a test that shouldn't need an HTTP
/// client crate.
async fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answer {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut text = format!(
        "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("host"))
    {
        let _ = write!(text, "Host: {addr}\r\n");
    }
    for (name, value) in headers {
        let _ = write!(text, "{name}: {value}\r\n");
    }
    text.push_str("\r\n");
    text.push_str(body);
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8(raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let status = lines.next().unwrap()[9..12].parse().unwrap();
    let headers: BTreeMap<String, String> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_lowercase(), value.trim().to_owned()))
        .collect();
    let body = if headers.get("transfer-encoding").map(String::as_str) == Some("chunked") {
        unchunk(body)
    } else {
        body.to_owned()
    };
    Answer {
        status,
        headers,
        body,
    }
}

fn unchunk(mut body: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = body.split_once("\r\n") {
        let size = usize::from_str_radix(size.trim(), 16).unwrap();
        if size == 0 {
            break;
        }
        out.push_str(&rest[..size]);
        body = &rest[size + 2..];
    }
    out
}

fn form(pairs: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
}

/// The query parameters of a URL.
fn query(url: &str) -> BTreeMap<String, String> {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

struct Tokens {
    access: String,
    refresh: String,
}

impl Tokens {
    fn from(answer: &Answer) -> Self {
        assert_eq!(answer.status, 200, "{}", answer.body);
        assert_eq!(answer.header("cache-control"), "no-store");
        let body = answer.json();
        Self {
            access: body["access_token"].as_str().unwrap().to_owned(),
            refresh: body["refresh_token"].as_str().unwrap().to_owned(),
        }
    }
}

async fn register(seekd: &Seekd) -> String {
    let answer = request(
        seekd.addr,
        "POST",
        "/oauth/register",
        &[("Content-Type", "application/json")],
        &json!({ "client_name": "Test agent", "redirect_uris": [REDIRECT] }).to_string(),
    )
    .await;
    assert_eq!(answer.status, 201, "{}", answer.body);
    answer.json()["client_id"].as_str().unwrap().to_owned()
}

/// Starts an authorization asking for `scope` and returns the pending
/// request's id. The redirect URI differs from the registered one in its
/// port, which loopback redirects may.
async fn authorize(seekd: &Seekd, client_id: &str, scope: &str) -> String {
    let answer = ask(seekd, client_id, scope, "the-state").await;
    assert_eq!(answer.status, 303, "{}", answer.body);
    let location = answer.header("location");
    location
        .strip_prefix("/oauth/consent?request=")
        .unwrap_or_else(|| panic!("not the consent screen: {location}"))
        .to_owned()
}

async fn ask(seekd: &Seekd, client_id: &str, scope: &str, state: &str) -> Answer {
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()));
    let resource = format!("{}/mcp", seekd.public);
    let path = format!(
        "/oauth/authorize?{}",
        form(&[
            ("response_type", "code"),
            ("client_id", client_id),
            ("redirect_uri", "http://127.0.0.1:4321/callback"),
            ("scope", scope),
            ("state", state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("resource", &resource),
        ])
    );
    request(seekd.addr, "GET", &path, &[], "").await
}

async fn approve(seekd: &Seekd, request_id: &str, scopes: &[&str]) -> Answer {
    request(
        seekd.addr,
        "POST",
        &format!("/api/oauth/requests/{request_id}/approve"),
        &[
            ("Authorization", &format!("Bearer {TOKEN}")),
            ("Content-Type", "application/json"),
        ],
        &json!({ "scopes": scopes }).to_string(),
    )
    .await
}

async fn exchange(seekd: &Seekd, client_id: &str, code: &str) -> Answer {
    request(
        seekd.addr,
        "POST",
        "/oauth/token",
        &[("Content-Type", "application/x-www-form-urlencoded")],
        &form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", VERIFIER),
            ("redirect_uri", "http://127.0.0.1:4321/callback"),
            ("client_id", client_id),
        ]),
    )
    .await
}

async fn refresh(seekd: &Seekd, client_id: &str, refresh_token: &str) -> Answer {
    request(
        seekd.addr,
        "POST",
        "/oauth/token",
        &[("Content-Type", "application/x-www-form-urlencoded")],
        &form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
        ]),
    )
    .await
}

/// Registers, asks for `scope`, is approved with `granted` and returns the
/// client id and its tokens.
async fn connect(seekd: &Seekd, scope: &str, granted: &[&str]) -> (String, Tokens) {
    let client_id = register(seekd).await;
    let request_id = authorize(seekd, &client_id, scope).await;
    let approved = approve(seekd, &request_id, granted).await;
    assert_eq!(approved.status, 200, "{}", approved.body);
    let redirect = approved.json()["redirect"].as_str().unwrap().to_owned();
    let code = query(&redirect)["code"].clone();
    let tokens = Tokens::from(&exchange(seekd, &client_id, &code).await);
    (client_id, tokens)
}

/// One MCP request; the answer's JSON-RPC message, or the HTTP status when
/// there is none.
async fn mcp(
    seekd: &Seekd,
    access: &str,
    id: u32,
    method: &str,
    params: Value,
) -> Result<Value, u16> {
    let auth = format!("Bearer {access}");
    let answer = request(
        seekd.addr,
        "POST",
        "/mcp",
        &[
            ("Authorization", &auth),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("MCP-Protocol-Version", "2025-06-18"),
        ],
        &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string(),
    )
    .await;
    if answer.status != 200 {
        return Err(answer.status);
    }
    if answer
        .header("content-type")
        .starts_with("text/event-stream")
    {
        let data = answer
            .body
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(str::trim)
            .find(|data| data.contains("\"jsonrpc\""))
            .unwrap();
        return Ok(serde_json::from_str(data).unwrap());
    }
    Ok(answer.json())
}

async fn initialize(seekd: &Seekd, access: &str) -> Result<Value, u16> {
    mcp(
        seekd,
        access,
        1,
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" },
        }),
    )
    .await
}

fn tool_names(list: &Value) -> Vec<String> {
    list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn an_approved_app_uses_the_tools_its_scopes_allow_until_it_is_revoked() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let store = database.open(SECRET).await;
    store.write(Write::Line {
        target: ChatTarget::Room("jazz".into()),
        line: ChatLine {
            username: "erin".into(),
            text: "anyone up for some coltrane?".into(),
            time: SystemTime::now() - Duration::from_secs(60),
            incoming: true,
        },
    });
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_123);
    for text in ["one", "two", "three"] {
        store.write(Write::Line {
            target: ChatTarget::Private("erin".into()),
            line: ChatLine {
                username: "erin".into(),
                text: text.into(),
                time: now,
                incoming: true,
            },
        });
    }
    store.flush().await;
    store.close().await;
    let root = tempfile::tempdir().unwrap();
    let seekd = start(root.path(), &database).await;

    let metadata = request(
        seekd.addr,
        "GET",
        "/.well-known/oauth-protected-resource",
        &[],
        "",
    )
    .await;
    assert_eq!(metadata.json()["resource"], format!("{}/mcp", seekd.public));
    assert_eq!(metadata.header("access-control-allow-origin"), "*");
    let server = request(
        seekd.addr,
        "GET",
        "/.well-known/oauth-authorization-server",
        &[],
        "",
    )
    .await;
    assert_eq!(server.json()["issuer"], seekd.public.as_str());
    assert_eq!(
        server.json()["code_challenge_methods_supported"],
        json!(["S256"])
    );

    let anonymous = request(
        seekd.addr,
        "POST",
        "/mcp",
        &[("Content-Type", "application/json")],
        "{}",
    )
    .await;
    assert_eq!(anonymous.status, 401);
    assert!(
        anonymous.header("www-authenticate").contains(&format!(
            r#"resource_metadata="{}/.well-known/oauth-protected-resource""#,
            seekd.public
        )),
        "{}",
        anonymous.header("www-authenticate")
    );

    let refused = request(
        seekd.addr,
        "POST",
        "/oauth/register",
        &[("Content-Type", "application/json")],
        &json!({ "redirect_uris": ["javascript:alert(1)"] }).to_string(),
    )
    .await;
    assert_eq!(refused.status, 400);

    let client_id = register(&seekd).await;
    let request_id = authorize(&seekd, &client_id, "read chat").await;
    let pending = request(
        seekd.addr,
        "GET",
        &format!("/api/oauth/requests/{request_id}"),
        &[("Authorization", &format!("Bearer {TOKEN}"))],
        "",
    )
    .await;
    assert_eq!(
        pending.json(),
        json!({ "client_name": "Test agent", "redirect_host": "127.0.0.1:4321", "scopes": ["read", "chat"] })
    );
    let without_token = request(
        seekd.addr,
        "GET",
        &format!("/api/oauth/requests/{request_id}"),
        &[],
        "",
    )
    .await;
    assert_eq!(without_token.status, 401);

    let more_than_asked = approve(&seekd, &request_id, &["read", "download"]).await;
    assert_eq!(more_than_asked.status, 400, "{}", more_than_asked.body);
    let approved = approve(&seekd, &request_id, &[]).await;
    assert_eq!(approved.status, 200, "{}", approved.body);
    let redirect = approved.json()["redirect"].as_str().unwrap().to_owned();
    assert!(
        redirect.starts_with("http://127.0.0.1:4321/callback?"),
        "{redirect}"
    );
    let params = query(&redirect);
    assert_eq!(params["state"], "the-state");
    assert_eq!(params["iss"], seekd.public);
    assert_eq!(
        approve(&seekd, &request_id, &[]).await.status,
        404,
        "answered once"
    );

    let first = exchange(&seekd, &client_id, &params["code"]).await;
    assert_eq!(first.json()["scope"], "read");
    let tokens = Tokens::from(&first);
    let again = exchange(&seekd, &client_id, &params["code"]).await;
    assert_eq!(again.status, 400);
    assert_eq!(again.json()["error"], "invalid_grant");

    let hello = initialize(&seekd, &tokens.access).await.unwrap();
    assert_eq!(hello["result"]["serverInfo"]["name"], "seekd", "{hello}");
    let list = mcp(&seekd, &tokens.access, 2, "tools/list", json!({}))
        .await
        .unwrap();
    let names = tool_names(&list);
    assert!(names.contains(&"search".to_owned()), "{names:?}");
    assert!(names.contains(&"read_room_history".to_owned()), "{names:?}");
    assert!(!names.contains(&"join_room".to_owned()), "{names:?}");
    assert!(!names.contains(&"download_file".to_owned()), "{names:?}");

    let history = mcp(
        &seekd,
        &tokens.access,
        3,
        "tools/call",
        json!({ "name": "read_room_history", "arguments": { "room": "jazz" } }),
    )
    .await
    .unwrap();
    let text = history["result"]["content"][0]["text"].as_str().unwrap();
    let history: Value = serde_json::from_str(text).unwrap();
    assert_eq!(history["lines"][0]["text"], "anyone up for some coltrane?");
    assert_eq!(history["room"], "jazz");

    let call_text = |answer: Value| -> Value {
        serde_json::from_str(answer["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let newest = call_text(
        mcp(
            &seekd,
            &tokens.access,
            30,
            "tools/call",
            json!({ "name": "read_private_history", "arguments": { "username": "erin", "limit": 2 } }),
        )
        .await
        .unwrap(),
    );
    assert_eq!(newest["lines"][0]["text"], "two", "{newest}");
    assert_eq!(newest["more"], true);
    let older = call_text(
        mcp(
            &seekd,
            &tokens.access,
            31,
            "tools/call",
            json!({ "name": "read_private_history", "arguments": {
                "username": "erin",
                "limit": 2,
                "before_ms": newest["next_before_ms"],
                "skip": newest["next_skip"],
            } }),
        )
        .await
        .unwrap(),
    );
    assert_eq!(
        older["lines"][0]["text"], "one",
        "lines that share a time aren't lost: {older}"
    );
    assert_eq!(older["lines"].as_array().unwrap().len(), 1);

    let foreign_host = request(
        seekd.addr,
        "POST",
        "/mcp",
        &[
            ("Host", "evil.example"),
            ("Authorization", &format!("Bearer {}", tokens.access)),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
        ],
        &json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/list", "params": {} }).to_string(),
    )
    .await;
    assert_ne!(foreign_host.status, 200, "{}", foreign_host.body);
    let public_host = request(
        seekd.addr,
        "POST",
        "/mcp",
        &[
            ("Host", "seek.example.com"),
            ("Authorization", &format!("Bearer {}", tokens.access)),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("MCP-Protocol-Version", "2025-06-18"),
        ],
        &json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/list", "params": {} }).to_string(),
    )
    .await;
    assert_eq!(public_host.status, 200, "{}", public_host.body);

    let preflight = request(
        seekd.addr,
        "OPTIONS",
        "/mcp",
        &[
            ("Origin", "https://inspector.example"),
            ("Access-Control-Request-Method", "POST"),
        ],
        "",
    )
    .await;
    assert_eq!(preflight.status, 204);
    assert!(
        preflight
            .header("access-control-allow-headers")
            .contains("Authorization")
    );

    let join = mcp(
        &seekd,
        &tokens.access,
        4,
        "tools/call",
        json!({ "name": "join_room", "arguments": { "room": "jazz" } }),
    )
    .await
    .unwrap();
    assert!(
        join["error"]["message"]
            .as_str()
            .unwrap()
            .contains("chat scope"),
        "{join}"
    );

    let rotated = Tokens::from(&refresh(&seekd, &client_id, &tokens.refresh).await);
    assert!(initialize(&seekd, &rotated.access).await.is_ok());
    let replayed = refresh(&seekd, &client_id, &tokens.refresh).await;
    assert_eq!(replayed.json()["error"], "invalid_grant");
    assert_eq!(
        initialize(&seekd, &rotated.access).await,
        Err(401),
        "reusing a refresh token revokes the grant"
    );

    let (_, tokens) = connect(&seekd, "read chat download", &["chat", "download"]).await;
    let list = mcp(&seekd, &tokens.access, 5, "tools/list", json!({}))
        .await
        .unwrap();
    let names = tool_names(&list);
    assert!(names.contains(&"join_room".to_owned()), "{names:?}");
    assert!(names.contains(&"download_file".to_owned()), "{names:?}");
    let transfers = mcp(
        &seekd,
        &tokens.access,
        6,
        "tools/call",
        json!({ "name": "list_transfers", "arguments": {} }),
    )
    .await
    .unwrap();
    assert_eq!(transfers["result"]["isError"], json!(false), "{transfers}");

    let auth = format!("Bearer {TOKEN}");
    let grants = request(
        seekd.addr,
        "GET",
        "/api/oauth/grants",
        &[("Authorization", &auth)],
        "",
    )
    .await;
    let grants = grants.json();
    assert_eq!(grants.as_array().unwrap().len(), 1, "{grants}");
    assert_eq!(grants[0]["client_name"], "Test agent");
    assert_eq!(grants[0]["scopes"], json!(["read", "chat", "download"]));
    assert!(grants[0]["last_used_at"].is_i64(), "{grants}");
    let id = grants[0]["id"].as_i64().unwrap();
    let revoked = request(
        seekd.addr,
        "DELETE",
        &format!("/api/oauth/grants/{id}"),
        &[("Authorization", &auth)],
        "",
    )
    .await;
    assert_eq!(revoked.status, 204);
    assert_eq!(initialize(&seekd, &tokens.access).await, Err(401));

    seekd.running.stop().await;
    database.remove().await;
}

#[tokio::test]
async fn authorize_redirects_errors_only_to_apps_approved_before() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let seekd = start(root.path(), &database).await;

    let unknown = request(
        seekd.addr,
        "GET",
        "/oauth/authorize?response_type=code&client_id=nobody&redirect_uri=https%3A%2F%2Fevil.example%2Fcb",
        &[],
        "",
    )
    .await;
    assert_eq!(unknown.status, 400);
    assert_eq!(unknown.header("location"), "");

    let client_id = register(&seekd).await;
    let wrong_redirect = request(
        seekd.addr,
        "GET",
        &format!(
            "/oauth/authorize?{}",
            form(&[
                ("response_type", "code"),
                ("client_id", &client_id),
                ("redirect_uri", "https://evil.example/cb"),
            ])
        ),
        &[],
        "",
    )
    .await;
    assert_eq!(wrong_redirect.status, 400);
    assert_eq!(wrong_redirect.header("location"), "");

    let without_pkce = |client_id: String| async move {
        request(
            seekd.addr,
            "GET",
            &format!(
                "/oauth/authorize?{}",
                form(&[
                    ("response_type", "code"),
                    ("client_id", &client_id),
                    ("state", "s"),
                ])
            ),
            &[],
            "",
        )
        .await
    };
    let unapproved = without_pkce(client_id.clone()).await;
    assert_eq!(unapproved.status, 400, "{}", unapproved.body);
    assert_eq!(
        unapproved.header("location"),
        "",
        "an app nobody approved can't send browsers to its address"
    );
    assert!(unapproved.body.contains("PKCE"), "{}", unapproved.body);

    let (approved_id, _) = connect(&seekd, "read", &["read"]).await;
    let approved = without_pkce(approved_id).await;
    assert_eq!(approved.status, 303);
    let params = query(approved.header("location"));
    assert_eq!(params["error"], "invalid_request");
    assert_eq!(params["state"], "s");

    let request_id = authorize(&seekd, &client_id, "read").await;
    let denied = request(
        seekd.addr,
        "POST",
        &format!("/api/oauth/requests/{request_id}/deny"),
        &[("Authorization", &format!("Bearer {TOKEN}"))],
        "",
    )
    .await;
    let redirect = denied.json()["redirect"].as_str().unwrap().to_owned();
    let params = query(&redirect);
    assert_eq!(params["error"], "access_denied");
    assert_eq!(params["state"], "the-state");

    assert_eq!(
        request(seekd.addr, "GET", "/oauth/nothing-here", &[], "")
            .await
            .status,
        404
    );
    assert_eq!(
        request(
            seekd.addr,
            "GET",
            "/.well-known/openid-configuration",
            &[],
            ""
        )
        .await
        .status,
        404
    );

    seekd.running.stop().await;
    database.remove().await;
}

#[tokio::test]
async fn strangers_registering_and_asking_push_out_the_oldest_instead_of_blocking_anyone() {
    let Some(database) = TestDatabase::create().await else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let seekd = start(root.path(), &database).await;
    let pool = seekd.running.hub().store().unwrap().pool().clone();
    let count = |sql: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };

    let (approved, _) = connect(&seekd, "read", &["read"]).await;
    let waiting = register(&seekd).await;
    let waiting_request = authorize(&seekd, &waiting, "read").await;
    let oldest = register(&seekd).await;
    for _ in 0..110 {
        register(&seekd).await;
    }
    assert_eq!(
        count("SELECT count(*) FROM oauth_clients WHERE NOT approved").await,
        100
    );
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM oauth_clients")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(ids.contains(&approved), "approved apps stay");
    assert!(
        ids.contains(&waiting),
        "an app in the middle of being approved stays"
    );
    assert!(!ids.contains(&oldest), "the oldest idle one went");
    assert_eq!(
        approve(&seekd, &waiting_request, &["read"]).await.status,
        200
    );

    let client_id = register(&seekd).await;
    let first = authorize(&seekd, &client_id, "read").await;
    for _ in 0..11 {
        authorize(&seekd, &client_id, "read").await;
    }
    assert_eq!(
        count("SELECT count(*) FROM oauth_requests").await,
        10,
        "one app keeps at most 10 waiting"
    );
    assert_eq!(approve(&seekd, &first, &["read"]).await.status, 404);

    let long_state = ask(&seekd, &client_id, "read", &"s".repeat(513)).await;
    assert_eq!(long_state.status, 400);
    assert!(long_state.body.contains("state"), "{}", long_state.body);

    seekd.running.stop().await;
    database.remove().await;
}
