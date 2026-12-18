use std::fmt::Write;

use md5::{Digest, Md5};

/// The protocol reserves 177 for experimental clients. We use it instead of
/// another client's number until we have one of our own.
pub const CLIENT_MAJOR_VERSION: u32 = 177;
pub const CLIENT_MINOR_VERSION: u32 = 1;

/// The server expects the lowercase hex MD5 of the username followed by the
/// password.
#[must_use]
pub fn login_hash(username: &str, password: &str) -> String {
    let digest = Md5::new()
        .chain_update(username.as_bytes())
        .chain_update(password.as_bytes())
        .finalize();
    digest
        .iter()
        .fold(String::with_capacity(32), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}
