//! Pairing links: `seek://pair?url=…&token=…&name=…`. `seekd` shows one as
//! text and as a QR code, and an app that opens it knows where its daemon is
//! and how to get in, without anyone typing a token.

use std::fmt::{self, Write as _};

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
}

impl fmt::Display for PairingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotALink => write!(f, "not a Seek pairing link; those start with {PREFIX}"),
            Self::Missing(what) => write!(f, "the pairing link has no {what}"),
            Self::BadUrl => {
                f.write_str("the pairing link's address must start with ws:// or wss://")
            }
            Self::Garbled => f.write_str("the pairing link is garbled"),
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
        if !(url.starts_with("ws://") || url.starts_with("wss://")) {
            return Err(PairingError::BadUrl);
        }
        let token = token
            .filter(|token| !token.is_empty())
            .ok_or(PairingError::Missing("token"))?;
        Ok(Self { url, token, name })
    }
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
