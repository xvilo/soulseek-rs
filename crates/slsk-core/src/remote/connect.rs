//! Checking a server someone typed or scanned before keeping it, so a typo
//! shows up in the form rather than after a restart.

use std::time::Duration;

use slsk_config::servers::{SavedServer, ServerFiles};
use slsk_remote::{PairingLink, RemoteError};

const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// Attaches to the server and lets go again. Blocks for up to 10 seconds
/// when nothing answers.
pub fn try_server(link: &PairingLink) -> Result<(), RemoteError> {
    let (client, _events) = slsk_remote::connect(&link.url, Some(&link.token))?;
    let _ = client.shutdown(DISCONNECT_TIMEOUT);
    Ok(())
}

/// Saves the server and its token. Returns the list as it now stands too.
pub fn save_server(
    files: &ServerFiles,
    link: &PairingLink,
) -> (Result<SavedServer, String>, Vec<SavedServer>) {
    files.edit(|servers, tokens| {
        servers
            .add(
                link.name.as_deref().unwrap_or_default(),
                &link.url,
                &link.token,
                tokens,
            )
            .map_err(|err| err.to_string())
    })
}
