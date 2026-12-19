//! The two kinds of request the updater makes: a small one to GitHub's API
//! and the download of the release files.

use std::io::{self, Write};
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::tls::TlsConfig;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

// Ring is already in the build through other crates; ureq's default,
// aws-lc, would need cmake and NASM on Windows. Its deprecation is only about
// post-quantum key exchange, which a version check doesn't need.
#[allow(deprecated)]
fn agent(timeout: Duration) -> Agent {
    let tls = TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    Agent::config_builder()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(CONNECT_TIMEOUT.min(timeout)))
        .user_agent("Seek-updater")
        .tls_config(tls)
        .build()
        .new_agent()
}

pub fn get_text(url: &str, timeout: Duration) -> Result<String, ureq::Error> {
    agent(timeout)
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .read_to_string()
}

/// Streams the file into `out` and returns its SHA-256 in hex.
pub fn download(url: &str, timeout: Duration, out: &mut impl Write) -> Result<String, ureq::Error> {
    let mut response = agent(timeout).get(url).call()?;
    let mut reader = response.body_mut().as_reader();
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = io::Read::read(&mut reader, &mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        out.write_all(&buffer[..read])?;
    }
    out.flush()?;
    Ok(crate::sums::hex_digest(hasher))
}
