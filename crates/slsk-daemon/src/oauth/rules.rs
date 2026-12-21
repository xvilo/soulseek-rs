//! The checks of the OAuth flow that need no database: scopes, PKCE and
//! which redirect URIs an app may register.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::{Host, Url};

/// What an app may do through the MCP endpoint. Every grant has `Read`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Search, browse, user info, transfers, rooms and chat history.
    Read,
    /// Join and leave rooms, and send messages.
    Chat,
    /// Start and cancel downloads.
    Download,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::Read, Scope::Chat, Scope::Download];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Read => "read",
            Scope::Chat => "chat",
            Scope::Download => "download",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scope| scope.as_str() == text)
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A set of scopes, kept in the order of [`Scope::ALL`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Scopes(u8);

impl Scopes {
    #[must_use]
    pub fn all() -> Self {
        Scope::ALL.into_iter().collect()
    }

    #[must_use]
    pub fn contains(self, scope: Scope) -> bool {
        self.0 & Self::bit(scope) != 0
    }

    #[must_use]
    pub fn with(self, scope: Scope) -> Self {
        Self(self.0 | Self::bit(scope))
    }

    #[must_use]
    pub fn is_subset_of(self, other: Self) -> bool {
        self.0 & !other.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Scope> {
        Scope::ALL
            .into_iter()
            .filter(move |scope| self.contains(*scope))
    }

    /// The names, as stored and as sent in a `scope` parameter.
    #[must_use]
    pub fn names(self) -> Vec<String> {
        self.iter().map(|scope| scope.as_str().to_owned()).collect()
    }

    /// Scopes from stored names, skipping ones this seekd doesn't know.
    #[must_use]
    pub fn from_names(names: &[String]) -> Self {
        names.iter().filter_map(|name| Scope::parse(name)).collect()
    }

    /// A `scope` parameter: names separated by spaces. Without one an app
    /// asks for everything, and the consent screen decides.
    pub fn parse_param(param: Option<&str>) -> Result<Self, String> {
        let Some(param) = param.filter(|param| !param.trim().is_empty()) else {
            return Ok(Self::all());
        };
        let mut scopes = Self::default();
        for name in param.split_whitespace() {
            let scope = Scope::parse(name).ok_or_else(|| format!("unknown scope {name:?}"))?;
            scopes = scopes.with(scope);
        }
        Ok(scopes.with(Scope::Read))
    }

    fn bit(scope: Scope) -> u8 {
        match scope {
            Scope::Read => 1,
            Scope::Chat => 2,
            Scope::Download => 4,
        }
    }
}

impl FromIterator<Scope> for Scopes {
    fn from_iter<I: IntoIterator<Item = Scope>>(iter: I) -> Self {
        iter.into_iter().fold(Self::default(), Scopes::with)
    }
}

impl fmt::Display for Scopes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.names().join(" "))
    }
}

/// A random secret for a code, a token or an id: 32 bytes, base64url.
#[must_use]
pub fn random_secret() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// How codes and tokens are stored. They are random and long, so a plain
/// hash can't be guessed back.
#[must_use]
pub fn hash_secret(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

/// Whether `challenge` looks like an S256 PKCE challenge: the base64url of
/// a SHA-256 hash.
#[must_use]
pub fn is_s256_challenge(challenge: &str) -> bool {
    challenge.len() == 43
        && challenge
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// RFC 7636: the verifier is 43 to 128 unreserved characters, and the
/// challenge is the base64url of its SHA-256 hash.
#[must_use]
pub fn pkce_matches(verifier: &str, challenge: &str) -> bool {
    let well_formed = (43..=128).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte));
    if !well_formed {
        return false;
    }
    let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    bool::from(expected.as_bytes().ct_eq(challenge.as_bytes()))
}

/// The longest redirect URI an app may register.
const MAX_REDIRECT_URI: usize = 2000;

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Checks a redirect URI an app registers. Only `https`, or `http` to this
/// machine (RFC 8252 loopback redirects), so the consent screen can only
/// ever send the browser to a web page or a local app. Custom schemes are
/// refused: the consent screen navigates there with the browser that holds
/// the seekd access token, and a `javascript:` or look-alike scheme would
/// run in its page.
pub fn check_redirect_uri(uri: &str) -> Result<Url, String> {
    if uri.len() > MAX_REDIRECT_URI {
        return Err("redirect URI is too long".into());
    }
    let url = Url::parse(uri).map_err(|err| format!("redirect URI {uri:?}: {err}"))?;
    if url.fragment().is_some() {
        return Err(format!("redirect URI {uri:?} has a fragment"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(format!("redirect URI {uri:?} carries a user name"));
    }
    match url.scheme() {
        "https" if url.host().is_some() => Ok(url),
        "http" if is_loopback(&url) => Ok(url),
        _ => Err(format!(
            "redirect URI {uri:?} must use https, or http to 127.0.0.1, [::1] or localhost"
        )),
    }
}

/// Whether `asked` is one of an app's `registered` redirect URIs. They must
/// match exactly, except that a loopback URI may differ in its port: native
/// apps listen on whatever port is free (RFC 8252, section 7.3).
#[must_use]
pub fn redirect_matches(registered: &str, asked: &str) -> bool {
    if registered == asked {
        return true;
    }
    let (Ok(mut registered), Ok(mut asked)) = (Url::parse(registered), Url::parse(asked)) else {
        return false;
    };
    if registered.scheme() != "http" || !is_loopback(&registered) {
        return false;
    }
    let _ = registered.set_port(None);
    let _ = asked.set_port(None);
    registered == asked
}

/// The host a consent screen shows for a redirect URI, with the port for a
/// loopback one, so it's clear the code goes to a local app.
#[must_use]
pub fn redirect_host(uri: &str) -> String {
    Url::parse(uri)
        .ok()
        .and_then(|url| {
            let host = url.host_str()?.to_owned();
            Some(match url.port() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verifier_matches_only_its_own_challenge() {
        // The example from RFC 7636, appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert!(is_s256_challenge(challenge));
        assert!(pkce_matches(verifier, challenge));
        assert!(!pkce_matches(
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXl",
            challenge
        ));
        assert!(!pkce_matches("short", challenge));
        assert!(!pkce_matches(&format!("{verifier}!"), challenge));
        assert!(!is_s256_challenge("plain-text-challenge"));
    }

    #[test]
    fn redirect_uris_are_https_or_loopback() {
        for good in [
            "https://claude.ai/api/mcp/auth_callback",
            "http://127.0.0.1:33418/callback",
            "http://localhost:8080/cb",
            "http://[::1]/cb",
        ] {
            assert!(check_redirect_uri(good).is_ok(), "{good}");
        }
        for bad in [
            "http://example.com/cb",
            "javascript:alert(1)",
            "data:text/html,hi",
            "cursor://anysphere.cursor-retrieval/oauth/callback",
            "https://example.com/cb#frag",
            "https://user:pw@example.com/cb",
            "http://127.0.0.1.example.com/cb",
            "not a url",
        ] {
            assert!(check_redirect_uri(bad).is_err(), "{bad}");
        }
        assert!(check_redirect_uri(&format!("https://a.example/{}", "x".repeat(2000))).is_err());
    }

    #[test]
    fn loopback_redirects_may_change_port_but_nothing_else() {
        assert!(redirect_matches(
            "https://app.example/cb",
            "https://app.example/cb"
        ));
        assert!(!redirect_matches(
            "https://app.example/cb",
            "https://app.example/cb/"
        ));
        assert!(!redirect_matches(
            "https://app.example:8443/cb",
            "https://app.example:9443/cb"
        ));
        assert!(redirect_matches(
            "http://127.0.0.1:1234/cb",
            "http://127.0.0.1:5678/cb"
        ));
        assert!(redirect_matches(
            "http://localhost/cb",
            "http://localhost:5678/cb"
        ));
        assert!(!redirect_matches(
            "http://127.0.0.1:1234/cb",
            "http://127.0.0.1:1234/other"
        ));
        assert!(!redirect_matches(
            "http://127.0.0.1:1234/cb",
            "http://localhost:1234/cb"
        ));
    }

    #[test]
    fn scopes_parse_from_a_space_separated_list_and_always_include_read() {
        assert_eq!(Scopes::parse_param(None).unwrap(), Scopes::all());
        assert_eq!(Scopes::parse_param(Some("  ")).unwrap(), Scopes::all());
        let chat = Scopes::parse_param(Some("chat")).unwrap();
        assert_eq!(chat.to_string(), "read chat");
        assert!(!chat.contains(Scope::Download));
        assert_eq!(
            Scopes::parse_param(Some("download read"))
                .unwrap()
                .to_string(),
            "read download"
        );
        assert!(Scopes::parse_param(Some("read admin")).is_err());
        assert!(chat.is_subset_of(Scopes::all()));
        assert!(!Scopes::all().is_subset_of(chat));
        assert_eq!(Scopes::from_names(&chat.names()), chat);
    }

    #[test]
    fn the_consent_screen_shows_the_redirect_host() {
        assert_eq!(redirect_host("https://claude.ai/api/cb"), "claude.ai");
        assert_eq!(
            redirect_host("http://127.0.0.1:33418/cb"),
            "127.0.0.1:33418"
        );
    }

    #[test]
    fn secrets_are_long_and_differ() {
        let a = random_secret();
        assert_eq!(a.len(), 43);
        assert_ne!(a, random_secret());
        assert_eq!(hash_secret(&a).len(), 32);
    }
}
