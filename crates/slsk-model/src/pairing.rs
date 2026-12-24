//! Pairing links: `seek://pair?url=…&token=…&name=…`. `seekd` shows one as
//! text and as a QR code, and an app that opens it knows where its daemon is
//! and how to get in, without anyone typing a token.

use std::fmt::{self, Write as _};
use std::net::{IpAddr, Ipv6Addr};

pub const SCHEME: &str = "seek";
const PREFIX: &str = "seek://pair?";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingLink {
    /// The daemon's WebSocket, `ws://` or `wss://`.
    pub url: String,
    pub token: String,
    /// What the app calls this daemon in its list of servers.
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingError {
    NotALink,
    Missing(&'static str),
    BadUrl,
    Garbled,
    /// An address someone typed that can't lead to a daemon.
    BadAddress,
    NoToken,
}

impl fmt::Display for PairingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotALink => write!(f, "not a Seek pairing link; those start with {PREFIX}"),
            Self::Missing(what) => write!(f, "the pairing link has no {what}"),
            Self::BadUrl => {
                f.write_str("the pairing link's address can't be used; it needs ws:// or wss:// and a plain host name")
            }
            Self::Garbled => f.write_str("the pairing link is garbled"),
            Self::BadAddress => {
                f.write_str("that address can't be used; try one like https://seek.example.com")
            }
            Self::NoToken => f.write_str("enter the access token seekd was started with"),
        }
    }
}

impl std::error::Error for PairingError {}

impl PairingLink {
    #[must_use]
    pub fn to_link(&self) -> String {
        let mut link = format!(
            "{PREFIX}url={}&token={}",
            encode(&self.url),
            encode(&self.token)
        );
        if let Some(name) = &self.name {
            let _ = write!(link, "&name={}", encode(name));
        }
        link
    }

    /// Accepts the link with surrounding whitespace, as pasted.
    pub fn parse(text: &str) -> Result<Self, PairingError> {
        let query = text
            .trim()
            .strip_prefix(PREFIX)
            .ok_or(PairingError::NotALink)?;
        let (mut url, mut token, mut name) = (None, None, None);
        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = decode(value).ok_or(PairingError::Garbled)?;
            match key {
                "url" => url = Some(value),
                "token" => token = Some(value),
                "name" => name = Some(value).filter(|name| !name.is_empty()),
                _ => {}
            }
        }
        let url = url
            .filter(|url| !url.is_empty())
            .ok_or(PairingError::Missing("address"))?;
        // `wss://seek.example.com:x@evil.example` connects to the second
        // host while looking like the first.
        let rest = url
            .strip_prefix("wss://")
            .or_else(|| url.strip_prefix("ws://"))
            .ok_or(PairingError::BadUrl)?;
        is_local(authority_of(rest)).ok_or(PairingError::BadUrl)?;
        let token = token
            .filter(|token| !token.is_empty())
            .ok_or(PairingError::Missing("token"))?;
        Ok(Self { url, token, name })
    }

    /// The server someone typed the address and access token of. A pairing
    /// link in place of the address brings its own token.
    pub fn from_typed(address: &str, token: &str) -> Result<Self, PairingError> {
        if address.trim().starts_with(PREFIX) {
            return Self::parse(address);
        }
        let url = typed_websocket_url(address).ok_or(PairingError::BadAddress)?;
        let token = token.trim();
        if token.is_empty() {
            return Err(PairingError::NoToken);
        }
        Ok(Self {
            url,
            token: token.to_owned(),
            name: None,
        })
    }

    /// The address without the part every daemon shares, for showing.
    #[must_use]
    pub fn shown_address(&self) -> &str {
        self.url
            .strip_suffix(crate::remote::WEBSOCKET_PATH)
            .unwrap_or(&self.url)
    }
}

/// Like [`websocket_url`], but for what a person types or copies from the
/// browser's address bar. Without a scheme it uses TLS unless the address is
/// a local one, so the access token never crosses the internet in the clear
/// because someone left out `https://`.
fn typed_websocket_url(address: &str) -> Option<String> {
    let address = address.trim();
    let (scheme, rest) = match address.split_once("://") {
        Some((scheme, rest)) => (Some(scheme.to_ascii_lowercase()), rest),
        None => (None, address),
    };
    let authority = authority_of(rest);
    let path = &rest[authority.len()..];
    let authority = if authority.parse::<Ipv6Addr>().is_ok() {
        format!("[{authority}]")
    } else {
        authority.to_owned()
    };
    let local = is_local(&authority)?;
    let scheme = match scheme.as_deref() {
        Some(scheme @ ("ws" | "wss")) if !matches!(path, "" | "/") => {
            return Some(format!("{scheme}://{authority}{path}"));
        }
        Some("https" | "wss") => "wss",
        Some("http" | "ws") => "ws",
        Some(_) => return None,
        None if local => "ws",
        None => "wss",
    };
    Some(format!(
        "{scheme}://{authority}{}",
        crate::remote::WEBSOCKET_PATH
    ))
}

/// The `host:port` that starts `rest`, a URL without its scheme.
fn authority_of(rest: &str) -> &str {
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// Whether `host` or `host:port` is on this computer or its network. `None`
/// when it isn't a host at all.
fn is_local(authority: &str) -> Option<bool> {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, port) = rest.split_once(']')?;
        (host.parse::<Ipv6Addr>().ok()?.to_string(), port)
    } else {
        let end = authority.find(':').unwrap_or(authority.len());
        (authority[..end].to_ascii_lowercase(), &authority[end..])
    };
    if !port.is_empty() {
        port.strip_prefix(':')?.parse::<u16>().ok()?;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Some(match ip {
            IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
            IpAddr::V6(ip) => {
                ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
            }
        });
    }
    let is_name = !host.is_empty()
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte));
    is_name.then(|| matches!(host.rsplit_once('.'), None | Some((_, "local"))))
}

/// The WebSocket URL for an address someone typed or configured:
/// `https://seek.example.com` becomes `wss://seek.example.com/api/ws`, and a
/// `ws://` or `wss://` URL is kept as it is.
#[must_use]
pub fn websocket_url(address: &str) -> String {
    let address = address.trim().trim_end_matches('/');
    if address.starts_with("ws://") || address.starts_with("wss://") {
        return address.to_owned();
    }
    let (scheme, rest) = if let Some(rest) = address.strip_prefix("https://") {
        ("wss", rest)
    } else if let Some(rest) = address.strip_prefix("http://") {
        ("ws", rest)
    } else {
        ("ws", address)
    };
    format!("{scheme}://{rest}{}", crate::remote::WEBSOCKET_PATH)
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = text.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_round_trip() {
        let link = PairingLink {
            url: "wss://seek.example.com/api/ws".into(),
            token: "a.b-c_d".into(),
            name: Some("Home & away".into()),
        };
        let text = link.to_link();
        assert_eq!(
            text,
            "seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=a.b-c_d&name=Home%20%26%20away"
        );
        assert_eq!(PairingLink::parse(&format!("  {text}\n")), Ok(link));
    }

    #[test]
    fn the_name_is_optional() {
        let link =
            PairingLink::parse("seek://pair?url=ws%3A%2F%2Fh%3A1%2Fapi%2Fws&token=t").unwrap();
        assert_eq!(link.url, "ws://h:1/api/ws");
        assert_eq!(link.name, None);
    }

    #[test]
    fn broken_links_are_refused() {
        assert_eq!(
            PairingLink::parse("https://example.com"),
            Err(PairingError::NotALink)
        );
        assert_eq!(
            PairingLink::parse("seek://pair?token=t"),
            Err(PairingError::Missing("address"))
        );
        assert_eq!(
            PairingLink::parse("seek://pair?url=ws%3A%2F%2Fh&token="),
            Err(PairingError::Missing("token"))
        );
        assert_eq!(
            PairingLink::parse("seek://pair?url=http%3A%2F%2Fh&token=t"),
            Err(PairingError::BadUrl)
        );
        assert_eq!(
            PairingLink::parse("seek://pair?url=ws%3&token=t"),
            Err(PairingError::Garbled)
        );
    }

    #[test]
    fn a_link_cannot_pass_off_another_host_as_its_own() {
        for url in [
            "wss://seek.example.com:x@evil.example/api/ws",
            "wss://seek.example.com@evil.example/api/ws",
            "wss://evil.example\\@seek.example.com/api/ws",
            "wss:///api/ws",
        ] {
            let link = format!("seek://pair?url={}&token=t", encode(url));
            assert_eq!(
                PairingLink::parse(&link),
                Err(PairingError::BadUrl),
                "{url}"
            );
        }
    }

    fn typed(address: &str) -> Result<String, PairingError> {
        PairingLink::from_typed(address, "t").map(|link| link.url)
    }

    #[test]
    fn typed_addresses_get_the_right_scheme() {
        for (address, url) in [
            (
                "https://seek.example.com/settings?a#b",
                "wss://seek.example.com/api/ws",
            ),
            (
                " HTTPS://seek.example.com ",
                "wss://seek.example.com/api/ws",
            ),
            ("seek.example.com", "wss://seek.example.com/api/ws"),
            ("seek.example.com/rooms", "wss://seek.example.com/api/ws"),
            ("example.com:443", "wss://example.com:443/api/ws"),
            ("http://seek.example.com", "ws://seek.example.com/api/ws"),
            ("192.168.1.20:8080", "ws://192.168.1.20:8080/api/ws"),
            ("10.0.0.2", "ws://10.0.0.2/api/ws"),
            ("127.0.0.1:2280", "ws://127.0.0.1:2280/api/ws"),
            ("localhost:2280", "ws://localhost:2280/api/ws"),
            ("nas.local", "ws://nas.local/api/ws"),
            ("nas:2280", "ws://nas:2280/api/ws"),
            ("[::1]:2280", "ws://[::1]:2280/api/ws"),
            ("[fd00::1]", "ws://[fd00::1]/api/ws"),
            ("[fe80::1]", "ws://[fe80::1]/api/ws"),
            ("::1", "ws://[::1]/api/ws"),
            ("[2001:db8::1]", "wss://[2001:db8::1]/api/ws"),
            ("8.8.8.8", "wss://8.8.8.8/api/ws"),
            ("wss://h/custom/ws", "wss://h/custom/ws"),
            ("wss://seek.example.com", "wss://seek.example.com/api/ws"),
            ("WS://nas:2280/", "ws://nas:2280/api/ws"),
        ] {
            assert_eq!(typed(address).as_deref(), Ok(url), "{address}");
        }
    }

    #[test]
    fn typed_addresses_that_cannot_work_are_refused() {
        for address in [
            "",
            "a b",
            "user@host",
            "ftp://h",
            "https://",
            ":8080",
            "h:port",
            "h:99999",
            "[::1",
            "wss://",
        ] {
            assert_eq!(typed(address), Err(PairingError::BadAddress), "{address}");
        }
        assert_eq!(
            PairingLink::from_typed("seek.example.com", " "),
            Err(PairingError::NoToken)
        );
    }

    #[test]
    fn a_link_typed_as_the_address_brings_its_own_token() {
        let link = PairingLink::from_typed(
            " seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=abc&name=Home",
            "",
        )
        .unwrap();
        assert_eq!(link.token, "abc");
        assert_eq!(link.shown_address(), "wss://seek.example.com");
    }

    #[test]
    fn addresses_become_websocket_urls() {
        assert_eq!(
            websocket_url("https://seek.example.com/"),
            "wss://seek.example.com/api/ws"
        );
        assert_eq!(
            websocket_url("http://10.0.0.2:8080"),
            "ws://10.0.0.2:8080/api/ws"
        );
        assert_eq!(
            websocket_url("nas.local:2280"),
            "ws://nas.local:2280/api/ws"
        );
        assert_eq!(
            websocket_url("wss://seek.example.com/custom/ws"),
            "wss://seek.example.com/custom/ws"
        );
    }
}
