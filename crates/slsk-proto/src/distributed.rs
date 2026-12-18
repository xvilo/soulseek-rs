//! Messages on a `D` connection in the distributed network, which passes
//! search requests from the server down a tree of clients. Field layouts
//! follow <https://nicotine-plus.org/doc/SLSKPROTOCOL.html#distributed-messages>.

use crate::Message;
use crate::error::DecodeError;
use crate::frame::CodeWidth;
use crate::wire::{Reader, Writer};

const PING: u32 = 0;
const SEARCH: u32 = 3;
const BRANCH_LEVEL: u32 = 4;
const BRANCH_ROOT: u32 = 5;
const EMBEDDED: u32 = 93;

/// Every distributed search starts with this constant. The reference says
/// to reject the message when it differs.
const SEARCH_IDENTIFIER: u32 = 49;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DistributedMessage {
    Ping,
    Search {
        username: String,
        token: u32,
        query: String,
    },
    BranchLevel {
        level: i32,
    },
    BranchRoot {
        username: String,
    },
    Embedded {
        code: u8,
        message: Vec<u8>,
    },
    Unknown {
        code: u32,
        payload: Vec<u8>,
    },
}

impl Message for DistributedMessage {
    const WIDTH: CodeWidth = CodeWidth::U8;

    fn code(&self) -> u32 {
        match self {
            Self::Ping => PING,
            Self::Search { .. } => SEARCH,
            Self::BranchLevel { .. } => BRANCH_LEVEL,
            Self::BranchRoot { .. } => BRANCH_ROOT,
            Self::Embedded { .. } => EMBEDDED,
            Self::Unknown { code, .. } => *code,
        }
    }

    fn encode_payload(&self, w: &mut Writer) {
        match self {
            Self::Ping => {}
            Self::Search {
                username,
                token,
                query,
            } => {
                w.put_u32(SEARCH_IDENTIFIER);
                w.put_str(username);
                w.put_u32(*token);
                w.put_str(query);
            }
            Self::BranchLevel { level } => w.put_i32(*level),
            Self::BranchRoot { username } => w.put_str(username),
            Self::Embedded { code, message } => {
                w.put_u8(*code);
                w.put_raw(message);
            }
            Self::Unknown { payload, .. } => w.put_raw(payload),
        }
    }

    fn decode(code: u32, payload: &[u8]) -> Result<Self, DecodeError> {
        let r = &mut Reader::new(payload);
        Ok(match code {
            PING => Self::Ping,
            SEARCH => {
                let identifier = r.get_u32()?;
                if identifier != SEARCH_IDENTIFIER {
                    return Err(DecodeError::InvalidValue {
                        field: "distributed search identifier",
                        value: identifier,
                    });
                }
                Self::Search {
                    username: r.get_string()?,
                    token: r.get_u32()?,
                    query: r.get_string()?,
                }
            }
            BRANCH_LEVEL => Self::BranchLevel {
                level: r.get_i32()?,
            },
            BRANCH_ROOT => Self::BranchRoot {
                username: r.get_string()?,
            },
            EMBEDDED => Self::Embedded {
                code: r.get_u8()?,
                message: r.rest().to_vec(),
            },
            other => Self::Unknown {
                code: other,
                payload: payload.to_vec(),
            },
        })
    }
}

/// Decodes the distributed message wrapped in a server `Embedded` message
/// (server code 93) or a distributed one.
pub fn decode_embedded(code: u8, message: &[u8]) -> Result<DistributedMessage, DecodeError> {
    DistributedMessage::decode(u32::from(code), message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn decode_frame(frame: &[u8]) -> Result<DistributedMessage, DecodeError> {
        DistributedMessage::decode(u32::from(frame[4]), &frame[5..])
    }

    fn any_distributed() -> impl Strategy<Value = DistributedMessage> {
        prop_oneof![
            Just(DistributedMessage::Ping),
            ("[a-z]{0,8}", any::<u32>(), "[a-z ]{0,12}").prop_map(|(username, token, query)| {
                DistributedMessage::Search {
                    username,
                    token,
                    query,
                }
            }),
            any::<i32>().prop_map(|level| DistributedMessage::BranchLevel { level }),
            "[a-z]{0,8}".prop_map(|username| DistributedMessage::BranchRoot { username }),
            (any::<u8>(), proptest::collection::vec(any::<u8>(), 0..8))
                .prop_map(|(code, message)| DistributedMessage::Embedded { code, message }),
        ]
    }

    proptest! {
        #[test]
        fn roundtrip_every_distributed_variant(message in any_distributed()) {
            prop_assert_eq!(decode_frame(&message.to_frame())?, message);
        }
    }

    #[test]
    fn search_rejects_wrong_identifier() {
        let mut w = Writer::new();
        w.put_u32(48);
        w.put_str("u");
        w.put_u32(1);
        w.put_str("q");
        assert_eq!(
            DistributedMessage::decode(3, &w.into_bytes()),
            Err(DecodeError::InvalidValue {
                field: "distributed search identifier",
                value: 48
            })
        );
    }

    #[test]
    fn embedded_search_decodes() {
        let search = DistributedMessage::Search {
            username: "carol".into(),
            token: 77,
            query: "ambient".into(),
        };
        let frame = search.to_frame();
        assert_eq!(decode_embedded(frame[4], &frame[5..]).unwrap(), search);
    }
}
