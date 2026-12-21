//! Encryption for what the store keeps secret, with keys derived from the
//! secret key `seekd` is given (`SEEK_SECRET_KEY`).

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;

const SALT: &[u8] = b"seekd";

/// A 32-byte key for one `purpose`, such as `"account"`. Different purposes
/// get unrelated keys from the same secret.
///
/// # Panics
/// Never: HKDF-SHA256 can make up to 8160 bytes.
#[must_use]
pub fn derive_key(secret: &[u8], purpose: &str) -> [u8; 32] {
    let mut key = [0; 32];
    Hkdf::<Sha256>::new(Some(SALT), secret)
        .expand(purpose.as_bytes(), &mut key)
        .expect("32 bytes is a valid HKDF-SHA256 output length");
    key
}

/// AES-256-GCM with a key for one purpose. Each message gets a random
/// nonce, stored next to it.
#[derive(Clone)]
pub struct Cipher {
    aead: Aes256Gcm,
    purpose: String,
}

impl Cipher {
    #[must_use]
    pub fn new(secret: &[u8], purpose: &str) -> Self {
        let key: Key<Aes256Gcm> = derive_key(secret, purpose).into();
        Self {
            aead: Aes256Gcm::new(&key),
            purpose: purpose.to_owned(),
        }
    }

    /// The nonce and the ciphertext. The purpose is bound in as associated
    /// data, so a ciphertext can't be passed off as one for another purpose.
    ///
    /// # Panics
    /// For a message over 64 GiB, which AES-GCM can't encrypt.
    #[must_use]
    pub fn encrypt(&self, plaintext: &[u8]) -> ([u8; 12], Vec<u8>) {
        let nonce: [u8; 12] = rand::random();
        let ciphertext = self
            .aead
            .encrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: plaintext,
                    aad: self.purpose.as_bytes(),
                },
            )
            .expect("AES-GCM encrypts any message this short");
        (nonce, ciphertext)
    }

    /// `None` when the ciphertext was changed or made with another key.
    #[must_use]
    pub fn decrypt(&self, nonce: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
        let nonce: [u8; 12] = nonce.try_into().ok()?;
        self.aead
            .decrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: ciphertext,
                    aad: self.purpose.as_bytes(),
                },
            )
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_encrypted_decrypts_with_the_same_secret() {
        let cipher = Cipher::new(b"a long enough secret", "account");
        let (nonce, ciphertext) = cipher.encrypt(b"me\0hunter2");
        assert_ne!(ciphertext, b"me\0hunter2");
        assert_eq!(
            cipher.decrypt(&nonce, &ciphertext).as_deref(),
            Some(&b"me\0hunter2"[..])
        );
        let (other_nonce, _) = cipher.encrypt(b"me\0hunter2");
        assert_ne!(nonce, other_nonce, "every message gets its own nonce");
    }

    #[test]
    fn another_secret_or_purpose_cannot_decrypt() {
        let (nonce, ciphertext) = Cipher::new(b"the right secret", "account").encrypt(b"pw");
        assert_eq!(
            Cipher::new(b"the wrong secret", "account").decrypt(&nonce, &ciphertext),
            None
        );
        assert_eq!(
            Cipher::new(b"the right secret", "tokens").decrypt(&nonce, &ciphertext),
            None
        );
        let mut tampered = ciphertext.clone();
        tampered[0] ^= 1;
        assert_eq!(
            Cipher::new(b"the right secret", "account").decrypt(&nonce, &tampered),
            None
        );
    }

    #[test]
    fn keys_differ_per_purpose() {
        assert_ne!(derive_key(b"s", "account"), derive_key(b"s", "tokens"));
        assert_eq!(derive_key(b"s", "account"), derive_key(b"s", "account"));
    }
}
