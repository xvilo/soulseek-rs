//! The first message on a new direct connection between two peers. It says
//! who is connecting and what the connection is for.

use crate::Message;
use crate::error::DecodeError;
use crate::frame::CodeWidth;
use crate::types::ConnectionType;
use crate::wire::{Reader, Writer};

const PIERCE_FIREWALL: u32 = 0;
const PEER_INIT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerInit {
    /// Sent when we connect back to a peer that asked the server to reach
    /// us. The token comes from the server's `ConnectToPeerRequest`.
    PierceFirewall {
        token: u32,
    },
    /// Sent when we open the connection ourselves. Current clients always
    /// send a token of 0.
    PeerInit {
        username: String,
        kind: ConnectionType,
        token: u32,
    },
    Unknown {
        code: u32,
        payload: Vec<u8>,
    },
}

impl Message for PeerInit {
    const WIDTH: CodeWidth = CodeWidth::U8;

    fn code(&self) -> u32 {
        match self {
            Self::PierceFirewall { .. } => PIERCE_FIREWALL,
            Self::PeerInit { .. } => PEER_INIT,
            Self::Unknown { code, .. } => *code,
        }
    }

    fn encode_payload(&self, w: &mut Writer) {
        match self {
            Self::PierceFirewall { token } => w.put_u32(*token),
            Self::PeerInit {
                username,
                kind,
                token,
            } => {
                w.put_str(username);
                kind.encode(w);
                w.put_u32(*token);
            }
            Self::Unknown { payload, .. } => w.put_raw(payload),
        }
    }

    fn decode(code: u32, payload: &[u8]) -> Result<Self, DecodeError> {
        let r = &mut Reader::new(payload);
        Ok(match code {
            PIERCE_FIREWALL => Self::PierceFirewall {
                token: r.get_u32()?,
            },
            PEER_INIT => Self::PeerInit {
                username: r.get_string()?,
                kind: ConnectionType::decode(r)?,
                token: r.get_u32()?,
            },
            other => Self::Unknown {
                code: other,
                payload: payload.to_vec(),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ConnectionType;

    #[test]
    fn peer_init_golden() {
        let frame = PeerInit::PeerInit {
            username: "me".into(),
            kind: ConnectionType::Peer,
            token: 0,
        }
        .to_frame();
        assert_eq!(
            frame,
            vec![
                16, 0, 0, 0, 1, 2, 0, 0, 0, b'm', b'e', 1, 0, 0, 0, b'P', 0, 0, 0, 0
            ]
        );
    }

    #[test]
    fn pierce_roundtrip() {
        let message = PeerInit::PierceFirewall { token: 0xDEAD_BEEF };
        let frame = message.to_frame();
        assert_eq!(frame[4], 0);
        assert_eq!(PeerInit::decode(0, &frame[5..]).unwrap(), message);
    }

    #[test]
    fn unknown_init_code_is_preserved() {
        assert_eq!(
            PeerInit::decode(7, &[1]).unwrap(),
            PeerInit::Unknown {
                code: 7,
                payload: vec![1]
            }
        );
    }
}
