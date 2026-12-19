//! The account password, kept in the OS keychain and never in settings.

use std::collections::HashMap;
use std::sync::Mutex;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CredentialError {
    #[error("the keychain is unavailable: {0}")]
    Unavailable(String),
}

pub trait CredentialStore: Send + Sync {
    fn password(&self, username: &str) -> Result<Option<String>, CredentialError>;
    fn set_password(&self, username: &str, password: &str) -> Result<(), CredentialError>;
    /// Succeeds when there was no password to delete.
    fn delete_password(&self, username: &str) -> Result<(), CredentialError>;
}

const KEYCHAIN_SERVICE: &str = "org.soulseek-rs.Seek";

/// The OS keychain: Keychain Services on macOS, Credential Manager on
/// Windows and the Secret Service on Linux. Each Soulseek username is
/// one entry under the service `org.soulseek-rs.Seek`.
#[derive(Debug, Clone, Copy, Default)]
pub struct KeychainStore;

impl KeychainStore {
    fn entry(username: &str) -> Result<keyring::Entry, CredentialError> {
        Ok(keyring::Entry::new(KEYCHAIN_SERVICE, username)?)
    }
}

impl From<keyring::Error> for CredentialError {
    fn from(err: keyring::Error) -> Self {
        Self::Unavailable(err.to_string())
    }
}

impl CredentialStore for KeychainStore {
    fn password(&self, username: &str) -> Result<Option<String>, CredentialError> {
        match Self::entry(username)?.get_password() {
            Ok(password) => Ok(Some(password)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn set_password(&self, username: &str, password: &str) -> Result<(), CredentialError> {
        Ok(Self::entry(username)?.set_password(password)?)
    }

    fn delete_password(&self, username: &str) -> Result<(), CredentialError> {
        match Self::entry(username)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

/// Keeps passwords only while the app runs: for tests, and for users who
/// don't want the password remembered.
#[derive(Debug, Default)]
pub struct MemoryStore(Mutex<HashMap<String, String>>);

impl MemoryStore {
    fn passwords(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl CredentialStore for MemoryStore {
    fn password(&self, username: &str) -> Result<Option<String>, CredentialError> {
        Ok(self.passwords().get(username).cloned())
    }

    fn set_password(&self, username: &str, password: &str) -> Result<(), CredentialError> {
        self.passwords()
            .insert(username.to_owned(), password.to_owned());
        Ok(())
    }

    fn delete_password(&self, username: &str) -> Result<(), CredentialError> {
        self.passwords().remove(username);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(store: &dyn CredentialStore, username: &str) {
        assert_eq!(store.password(username).unwrap(), None);
        store.set_password(username, "first").unwrap();
        store.set_password(username, "second").unwrap();
        assert_eq!(store.password(username).unwrap().as_deref(), Some("second"));
        store.delete_password(username).unwrap();
        assert_eq!(store.password(username).unwrap(), None);
        store.delete_password(username).unwrap();
    }

    #[test]
    fn memory_store_roundtrip() {
        roundtrip(&MemoryStore::default(), "someone");
    }

    #[test]
    #[ignore = "touches the real keychain; run with --ignored on a Mac"]
    fn keychain_roundtrip() {
        roundtrip(&KeychainStore, "slsk-config-test-account");
    }
}
