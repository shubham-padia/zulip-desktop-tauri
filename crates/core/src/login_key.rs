use std::fmt;

use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce, aead::Aead};
use serde::Deserialize;

const NONCE_LENGTH: usize = 12;

/// Receives a login that the user completed in their browser.
///
/// The server encrypts a login token with this key, and the user copies the
/// result. Nothing else on the clipboard can be decrypted with it, so the page
/// that chose the key can't use it to read what the user copies.
///
/// The format is that of `finish_desktop_flow` in zulip/zulip.
#[derive(Clone, Deserialize)]
#[serde(from = "[u8; 32]")]
pub struct LoginKey(Key<Aes256Gcm>);

impl LoginKey {
    /// Returns the login token if the text on the clipboard holds one that was
    /// made for this key.
    #[must_use]
    pub fn decrypt(&self, clipboard_text: &str) -> Option<String> {
        let data = hex::decode(clipboard_text.trim()).ok()?;
        let (nonce, ciphertext) = data.split_first_chunk::<NONCE_LENGTH>()?;
        let token = Aes256Gcm::new(&self.0)
            .decrypt(&Nonce::from(*nonce), ciphertext)
            .ok()?;
        String::from_utf8(token).ok()
    }
}

impl From<[u8; 32]> for LoginKey {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes.into())
    }
}

impl fmt::Debug for LoginKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Keep the key out of the logs.
        formatter.write_str("LoginKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "a-login-token", encrypted by the server's code with the key below.
    const ENCRYPTED_TOKEN: &str =
        "6465666768696a6b6c6d6e6f2936b2091e8038b34a0d348db4935aa3145e910cbef815b6854594fdf8";

    fn key() -> LoginKey {
        let bytes: [u8; 32] = std::array::from_fn(|index| u8::try_from(index).unwrap());
        bytes.into()
    }

    #[test]
    fn it_reads_a_token_from_the_server() {
        assert_eq!(
            key().decrypt(ENCRYPTED_TOKEN).as_deref(),
            Some("a-login-token")
        );
        assert_eq!(
            key().decrypt(&format!("{ENCRYPTED_TOKEN}\n")).as_deref(),
            Some("a-login-token")
        );
    }

    #[test]
    fn a_token_for_another_key_is_not_read() {
        assert_eq!(LoginKey::from([0; 32]).decrypt(ENCRYPTED_TOKEN), None);
    }

    #[test]
    fn other_text_is_not_read() {
        let changed = ENCRYPTED_TOKEN.replace('6', "7");
        for text in [
            "",
            "a private message",
            "00",
            "00112233445566778899aabb",
            &changed,
        ] {
            assert_eq!(key().decrypt(text), None, "{text}");
        }
    }

    #[test]
    fn the_key_is_not_logged() {
        assert_eq!(format!("{:?}", key()), "LoginKey(..)");
    }
}
