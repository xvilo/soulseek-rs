use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DecodeError {
    #[error("message ended early: needed {needed} bytes, {remaining} left")]
    UnexpectedEnd { needed: usize, remaining: usize },
    #[error("unknown message code {0}")]
    UnknownCode(u32),
    #[error("invalid value {value} for {field}")]
    InvalidValue { field: &'static str, value: u32 },
    #[error("could not decompress payload: {0}")]
    Decompress(String),
    #[error("list claims {0} items, more than the message can hold")]
    ListTooLong(u32),
    #[error("payload inflates past the {0}-byte limit")]
    TooLarge(usize),
}
