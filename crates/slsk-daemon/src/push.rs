//! Web push: notifications for browsers with no web UI tab open. `seekd`
//! keeps a VAPID key (RFC 8292) and the browsers' subscriptions in
//! `push.json` in the data folder, encrypts each alert for each
//! subscription (RFC 8291) and posts it to the browser's push service.
//! While a web UI tab is attached it shows notifications itself, so no push
//! is sent then.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::{PublicKey, SecretKey};
use serde::{Deserialize, Serialize};
use slsk_model::alert::Alert;
use tokio::sync::broadcast::error::RecvError;
use ureq::http::{self, HeaderValue, Uri, header};

use crate::hub::Hub;

const FILE_NAME: &str = "push.json";
/// More browsers than anyone uses; past it the oldest subscription goes.
const MAX_SUBSCRIPTIONS: usize = 50;
/// A notification older than this isn't worth showing any more.
const TIME_TO_LIVE: Duration = Duration::from_hours(12);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Who push services may contact about our pushes, when seekd has no
/// https public URL of its own.
const FALLBACK_SUBJECT: &str = "https://github.com/xvilo/soulseek-rs";

#[derive(Debug, thiserror::Error)]
pub enum PushError {
    #[error("could not read {0}: {1}")]
    Read(String, std::io::Error),
    #[error("{0} is not a push file seekd can read: {1}")]
    Parse(String, serde_json::Error),
    #[error("could not write {0}: {1}")]
    Write(String, std::io::Error),
}

/// What a browser's `PushSubscription.toJSON()` holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    pub endpoint: String,
    pub keys: SubscriptionKeys,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionKeys {
    pub p256dh: String,
    pub auth: String,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SubscribeError {
    #[error("a push endpoint must be an https:// address")]
    NotHttps,
    #[error("the subscription's keys aren't valid")]
    BadKeys,
}

#[derive(Serialize, Deserialize)]
struct PushFile {
    /// The VAPID private key, 32 bytes in URL-safe base64.
    vapid_key: String,
    #[serde(default)]
    subscriptions: Vec<Subscription>,
}

/// The JSON the service worker gets.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Payload {
    pub title: String,
    pub body: String,
    pub url: String,
    pub tag: String,
}

impl Payload {
    #[must_use]
    pub fn of(alert: &Alert) -> Self {
        let url = alert.target.web_path();
        Self {
            title: alert.title.clone(),
            body: alert.body.clone(),
            tag: url.clone(),
            url,
        }
    }
}

pub struct Push {
    path: PathBuf,
    key: SigningKey,
    public_key: String,
    subject: String,
    subscriptions: Mutex<Vec<Subscription>>,
}

impl std::fmt::Debug for Push {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Push")
            .field("path", &self.path)
            .field("subscriptions", &self.subscription_count())
            .finish_non_exhaustive()
    }
}

impl Push {
    /// Reads `push.json` in `data_dir`, or makes a new VAPID key there.
    /// `public_url` names who to contact when it is https.
    pub fn open(data_dir: &Path, public_url: Option<&str>) -> Result<Arc<Self>, PushError> {
        let path = data_dir.join(FILE_NAME);
        let shown = path.display().to_string();
        let file = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<PushFile>(&text)
                .map_err(|err| PushError::Parse(shown.clone(), err))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => PushFile {
                vapid_key: URL_SAFE_NO_PAD.encode(new_secret().to_bytes()),
                subscriptions: Vec::new(),
            },
            Err(err) => return Err(PushError::Read(shown, err)),
        };
        let secret = URL_SAFE_NO_PAD
            .decode(&file.vapid_key)
            .ok()
            .and_then(|bytes| SecretKey::from_slice(&bytes).ok())
            .ok_or_else(|| {
                PushError::Parse(
                    shown.clone(),
                    serde::de::Error::custom("the VAPID key is not a P-256 private key"),
                )
            })?;
        let subject = public_url
            .filter(|url| url.starts_with("https://"))
            .unwrap_or(FALLBACK_SUBJECT)
            .trim_end_matches('/')
            .to_owned();
        let push = Arc::new(Self {
            path,
            public_key: URL_SAFE_NO_PAD.encode(secret.public_key().to_sec1_bytes()),
            key: SigningKey::from(secret),
            subject,
            subscriptions: Mutex::new(file.subscriptions),
        });
        push.save()?;
        Ok(push)
    }

    /// The VAPID public key in URL-safe base64, as `pushManager.subscribe`
    /// takes it for `applicationServerKey`.
    #[must_use]
    pub fn public_key(&self) -> &str {
        &self.public_key
    }

    fn subscriptions(&self) -> MutexGuard<'_, Vec<Subscription>> {
        self.subscriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn subscription_count(&self) -> usize {
        self.subscriptions().len()
    }

    /// Adds `subscription`, or replaces the one with the same endpoint.
    pub fn subscribe(&self, subscription: Subscription) -> Result<(), SubscribeError> {
        check_endpoint(&subscription.endpoint)?;
        decode_keys(&subscription.keys).ok_or(SubscribeError::BadKeys)?;
        {
            let mut subscriptions = self.subscriptions();
            subscriptions.retain(|other| other.endpoint != subscription.endpoint);
            subscriptions.push(subscription);
            let excess = subscriptions.len().saturating_sub(MAX_SUBSCRIPTIONS);
            subscriptions.drain(..excess);
        }
        self.save_or_log();
        Ok(())
    }

    pub fn unsubscribe(&self, endpoint: &str) {
        self.forget(&[endpoint.to_owned()]);
    }

    fn forget(&self, endpoints: &[String]) {
        let removed = {
            let mut subscriptions = self.subscriptions();
            let before = subscriptions.len();
            subscriptions.retain(|other| !endpoints.contains(&other.endpoint));
            before != subscriptions.len()
        };
        if removed {
            self.save_or_log();
        }
    }

    fn save_or_log(&self) {
        if let Err(err) = self.save() {
            tracing::warn!("{err}");
        }
    }

    /// Writes a new file and renames it over the old one, so a crash never
    /// leaves half a key. Only the owner may read it: it holds the key.
    fn save(&self) -> Result<(), PushError> {
        let file = PushFile {
            vapid_key: URL_SAFE_NO_PAD.encode(self.key.to_bytes()),
            subscriptions: self.subscriptions().clone(),
        };
        let shown = self.path.display().to_string();
        let text = serde_json::to_string_pretty(&file).expect("the push file always encodes");
        let temporary = self.path.with_extension("json.new");
        write_private(&temporary, text.as_bytes())
            .and_then(|()| std::fs::rename(&temporary, &self.path))
            .map_err(|err| PushError::Write(shown, err))
    }

    /// The push request for one subscription: the encrypted payload with
    /// the VAPID signature.
    pub fn request(
        &self,
        subscription: &Subscription,
        payload: &Payload,
        now: SystemTime,
    ) -> Option<http::Request<Vec<u8>>> {
        let endpoint: Uri = subscription.endpoint.parse().ok()?;
        let (public, auth) = decode_keys(&subscription.keys)?;
        let body = serde_json::to_vec(payload).ok()?;
        let mut request = web_push_native::WebPushBuilder::new(endpoint.clone(), public, auth)
            .with_valid_duration(TIME_TO_LIVE)
            .build(body)
            .ok()?;
        let token = self.vapid_token(&endpoint, now)?;
        let authorization = format!("vapid t={token}, k={}", self.public_key);
        request.headers_mut().insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&authorization).ok()?,
        );
        request
            .headers_mut()
            .insert("Urgency", HeaderValue::from_static("normal"));
        Some(request)
    }

    /// A JWT signed with ES256 that names the push service's origin, as
    /// RFC 8292 asks.
    fn vapid_token(&self, endpoint: &Uri, now: SystemTime) -> Option<String> {
        let audience = format!("{}://{}", endpoint.scheme_str()?, endpoint.authority()?);
        let expires = now.duration_since(UNIX_EPOCH).ok()? + TIME_TO_LIVE;
        let header = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = serde_json::json!({
            "aud": audience,
            "exp": expires.as_secs(),
            "sub": self.subject,
        });
        let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
        let signed = format!("{header}.{claims}");
        let signature: Signature = self.key.sign(signed.as_bytes());
        Some(format!(
            "{signed}.{}",
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        ))
    }

    /// Pushes every alert the hub sees while no web UI tab is attached.
    pub async fn run(self: Arc<Self>, hub: Arc<Hub>) {
        let mut alerts = hub.alerts();
        let agent = agent();
        loop {
            let alert = match alerts.recv().await {
                Ok(alert) => alert,
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "skipped web pushes that piled up");
                    continue;
                }
                Err(RecvError::Closed) => return,
            };
            if hub.web_sessions() > 0 {
                continue;
            }
            let targets = self.subscriptions().clone();
            if targets.is_empty() {
                continue;
            }
            let payload = Payload::of(&alert);
            let push = self.clone();
            let agent = agent.clone();
            let gone = tokio::task::spawn_blocking(move || {
                let now = SystemTime::now();
                targets
                    .iter()
                    .filter(|subscription| {
                        push.request(subscription, &payload, now)
                            .is_some_and(|request| send(&agent, request))
                    })
                    .map(|subscription| subscription.endpoint.clone())
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            self.forget(&gone);
        }
    }
}

/// Sends one push. True when the push service says the subscription is
/// gone (404 or 410), so it can be dropped.
fn send(agent: &ureq::Agent, request: http::Request<Vec<u8>>) -> bool {
    match agent.run(request) {
        Ok(response) => {
            let status = response.status().as_u16();
            if !(200..300).contains(&status) && status != 404 && status != 410 {
                tracing::warn!(status, "a push service refused a push");
            }
            status == 404 || status == 410
        }
        Err(err) => {
            tracing::warn!("could not send a push: {err}");
            false
        }
    }
}

fn check_endpoint(endpoint: &str) -> Result<(), SubscribeError> {
    let uri: Uri = endpoint.parse().map_err(|_| SubscribeError::NotHttps)?;
    if uri.scheme_str() == Some("https") && uri.authority().is_some() {
        Ok(())
    } else {
        Err(SubscribeError::NotHttps)
    }
}

fn decode_keys(keys: &SubscriptionKeys) -> Option<(PublicKey, [u8; 16])> {
    let decode = |text: &str| URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok();
    let public = PublicKey::from_sec1_bytes(&decode(&keys.p256dh)?).ok()?;
    let auth = decode(&keys.auth)?.try_into().ok()?;
    Some((public, auth))
}

fn new_secret() -> SecretKey {
    loop {
        let bytes: [u8; 32] = rand::random();
        if let Ok(secret) = SecretKey::from_slice(&bytes) {
            return secret;
        }
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

// Ring is already in the build through other crates; ureq's default,
// aws-lc, would need cmake and NASM on Windows.
#[allow(deprecated)]
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .timeout_global(Some(SEND_TIMEOUT))
        .http_status_as_error(false)
        .user_agent("seekd")
        .tls_config(tls)
        .build()
        .new_agent()
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier;
    use slsk_model::alert::{AlertKind, AlertTarget};

    use super::*;

    fn browser() -> Subscription {
        let secret = new_secret();
        Subscription {
            endpoint: "https://push.example.com/send/abc".into(),
            keys: SubscriptionKeys {
                p256dh: URL_SAFE_NO_PAD.encode(secret.public_key().to_sec1_bytes()),
                auth: URL_SAFE_NO_PAD.encode([7_u8; 16]),
            },
        }
    }

    fn alert() -> Alert {
        Alert {
            kind: AlertKind::PrivateMessage,
            title: "Message from erin".into(),
            body: "hi".into(),
            target: AlertTarget::PrivateChat("erin".into()),
        }
    }

    #[test]
    fn subscriptions_and_the_key_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let push = Push::open(dir.path(), None).unwrap();
        let key = push.public_key().to_owned();
        push.subscribe(browser()).unwrap();
        push.subscribe(browser()).unwrap();
        assert_eq!(push.subscription_count(), 1, "one per endpoint");
        drop(push);

        let again = Push::open(dir.path(), None).unwrap();
        assert_eq!(again.public_key(), key);
        assert_eq!(again.subscription_count(), 1);
        again.unsubscribe("https://push.example.com/send/abc");
        assert_eq!(
            Push::open(dir.path(), None).unwrap().subscription_count(),
            0
        );
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_may_read_the_push_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        Push::open(dir.path(), None).unwrap();
        let mode = std::fs::metadata(dir.path().join(FILE_NAME))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn endpoints_must_be_https_and_keys_valid() {
        let dir = tempfile::tempdir().unwrap();
        let push = Push::open(dir.path(), None).unwrap();
        let plain = Subscription {
            endpoint: "http://push.example.com/x".into(),
            ..browser()
        };
        assert_eq!(push.subscribe(plain), Err(SubscribeError::NotHttps));
        let mut broken = browser();
        broken.keys.auth = "short".into();
        assert_eq!(push.subscribe(broken), Err(SubscribeError::BadKeys));
        assert_eq!(push.subscription_count(), 0);
    }

    #[test]
    fn the_oldest_subscription_makes_room() {
        let dir = tempfile::tempdir().unwrap();
        let push = Push::open(dir.path(), None).unwrap();
        for index in 0..=MAX_SUBSCRIPTIONS {
            push.subscribe(Subscription {
                endpoint: format!("https://push.example.com/{index}"),
                ..browser()
            })
            .unwrap();
        }
        let subscriptions = push.subscriptions().clone();
        assert_eq!(subscriptions.len(), MAX_SUBSCRIPTIONS);
        assert_eq!(subscriptions[0].endpoint, "https://push.example.com/1");
    }

    #[test]
    fn a_push_is_encrypted_and_carries_a_vapid_signature_for_the_push_service() {
        let dir = tempfile::tempdir().unwrap();
        let push = Push::open(dir.path(), Some("https://seek.example.com/")).unwrap();
        let request = push
            .request(&browser(), &Payload::of(&alert()), SystemTime::now())
            .unwrap();
        assert_eq!(request.headers()["content-encoding"], "aes128gcm");
        assert!(
            !request.body().windows(5).any(|w| w == b"erin\""),
            "encrypted"
        );
        let authorization = request.headers()["authorization"].to_str().unwrap();
        let (token, key) = authorization
            .strip_prefix("vapid t=")
            .and_then(|rest| rest.split_once(", k="))
            .unwrap();
        assert_eq!(key, push.public_key());
        let (signed, signature) = token.rsplit_once('.').unwrap();
        let claims: serde_json::Value = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(signed.split_once('.').unwrap().1)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(claims["aud"], "https://push.example.com");
        assert_eq!(claims["sub"], "https://seek.example.com");
        let verifying =
            VerifyingKey::from_sec1_bytes(&URL_SAFE_NO_PAD.decode(key).unwrap()).unwrap();
        let signature = Signature::from_slice(&URL_SAFE_NO_PAD.decode(signature).unwrap()).unwrap();
        assert!(verifying.verify(signed.as_bytes(), &signature).is_ok());
    }

    /// Reads one request from a push service stand-in and answers it with
    /// `status`, returning its head.
    async fn answer_one(listener: &tokio::net::TcpListener, status: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut received = Vec::new();
        let mut buffer = [0_u8; 4096];
        let head_end = loop {
            let read = stream.read(&mut buffer).await.unwrap();
            received.extend_from_slice(&buffer[..read]);
            if let Some(end) = received.windows(4).position(|w| w == b"\r\n\r\n") {
                break end + 4;
            }
        };
        let head = String::from_utf8_lossy(&received[..head_end]).to_lowercase();
        let length: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .map_or(0, |value| value.trim().parse().unwrap());
        while received.len() < head_end + length {
            let read = stream.read(&mut buffer).await.unwrap();
            received.extend_from_slice(&buffer[..read]);
        }
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        stream.write_all(answer.as_bytes()).await.unwrap();
        head
    }

    #[tokio::test]
    async fn alerts_are_pushed_only_while_no_web_tab_is_attached_and_gone_browsers_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let push = Push::open(dir.path(), None).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        push.subscriptions().push(Subscription {
            endpoint: format!("http://127.0.0.1:{port}/send"),
            ..browser()
        });
        let hub = Hub::new(slsk_core::Client::detached().client);
        tokio::spawn(push.clone().run(hub.clone()));
        tokio::time::sleep(Duration::from_millis(50)).await;
        let browsed = || slsk_core::api::Event::SharesBrowsed {
            username: "bob".into(),
            allowed: true,
            folder: None,
        };

        let tab = hub.attach_web();
        hub.publish(browsed());
        let quiet = tokio::time::timeout(Duration::from_millis(300), listener.accept()).await;
        assert!(quiet.is_err(), "a push went out while a tab was attached");
        drop(tab);

        hub.publish(browsed());
        let head = answer_one(&listener, "201 Created").await;
        assert!(head.starts_with("post /send"), "{head}");
        assert!(head.contains("content-encoding: aes128gcm"), "{head}");
        assert!(head.contains("ttl: 43200"), "{head}");
        assert!(head.contains("authorization: vapid t="), "{head}");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(push.subscription_count(), 1);

        hub.publish(browsed());
        answer_one(&listener, "410 Gone").await;
        for _ in 0..50 {
            if push.subscription_count() == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("a gone subscription was kept");
    }

    #[test]
    fn the_payload_opens_the_web_uis_page_for_the_alert() {
        let payload = Payload::of(&alert());
        assert_eq!(payload.url, "/chat/erin");
        assert_eq!(payload.tag, "/chat/erin");
    }
}
