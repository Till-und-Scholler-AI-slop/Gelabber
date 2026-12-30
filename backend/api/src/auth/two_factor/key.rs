//! `API_TOTP_KEY`: the server key that encrypts the authenticator secrets
//! at rest (AES-256-GCM), so a copy of the database alone yields no codes.
//! Losing or changing it makes every stored secret unreadable; only
//! recovery codes, which need no key, then still sign people in.

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use uuid::Uuid;

const NONCE_LEN: usize = 12;

#[derive(Clone)]
pub struct TotpKey([u8; 32]);

impl std::fmt::Debug for TotpKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TotpKey(<redacted>)")
    }
}

impl TotpKey {
    /// 64 hex characters, as `openssl rand -hex 32` prints them.
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim().as_bytes();
        if raw.len() != 64 {
            return None;
        }
        let digit = |byte: u8| char::from(byte).to_digit(16);
        let mut key = [0u8; 32];
        for (byte, [high, low]) in key.iter_mut().zip(raw.as_chunks().0) {
            *byte = u8::try_from(digit(*high)? * 16 + digit(*low)?).ok()?;
        }
        Some(Self(key))
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&self.0).expect("a 256-bit key")
    }

    /// `secret` encrypted for `user_id`: a random nonce, then the sealed
    /// bytes. Bound to the account, so a row copied to another one does not
    /// open there.
    pub fn seal(&self, user_id: Uuid, secret: &[u8]) -> Vec<u8> {
        let nonce: [u8; NONCE_LEN] = rand::random();
        let payload = Payload {
            msg: secret,
            aad: user_id.as_bytes(),
        };
        let sealed = self
            .cipher()
            .encrypt(&nonce.into(), payload)
            .expect("a short secret fits AES-GCM");
        [nonce.as_slice(), &sealed].concat()
    }

    /// The secret [`Self::seal`] encrypted, `None` with another key, for
    /// another account or after a change to the bytes.
    pub fn open(&self, user_id: Uuid, stored: &[u8]) -> Option<Vec<u8>> {
        let (nonce, sealed) = stored.split_at_checked(NONCE_LEN)?;
        let nonce: [u8; NONCE_LEN] = nonce.try_into().ok()?;
        let payload = Payload {
            msg: sealed,
            aad: user_id.as_bytes(),
        };
        self.cipher().decrypt(&nonce.into(), payload).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1F";

    #[test]
    fn a_key_is_64_hex_characters() {
        assert!(TotpKey::parse(KEY).is_some());
        assert!(TotpKey::parse(&format!(" {KEY}\n")).is_some());
        for bad in ["", "abc", &KEY[..63], &format!("{KEY}0"), &"g".repeat(64)] {
            assert!(TotpKey::parse(bad).is_none(), "{bad:?}");
        }
        let shown = format!("{:?}", TotpKey::parse(KEY));
        assert_eq!(shown, "Some(TotpKey(<redacted>))");
    }

    #[test]
    fn a_secret_opens_only_with_its_key_and_account() {
        let key = TotpKey::parse(KEY).unwrap();
        let other = TotpKey::parse(&"7".repeat(64)).unwrap();
        let ada = Uuid::new_v4();
        let sealed = key.seal(ada, b"12345678901234567890");
        assert!(!sealed.windows(8).any(|part| part == b"12345678"));
        assert_ne!(sealed, key.seal(ada, b"12345678901234567890"));
        assert_eq!(
            key.open(ada, &sealed).as_deref(),
            Some(b"12345678901234567890".as_slice())
        );
        assert_eq!(other.open(ada, &sealed), None);
        assert_eq!(key.open(Uuid::new_v4(), &sealed), None);
        assert_eq!(key.open(ada, &sealed[1..]), None);
        assert_eq!(key.open(ada, b"short"), None);
    }
}
