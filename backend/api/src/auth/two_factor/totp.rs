//! Time-based one-time codes (RFC 6238) and recovery codes: pure functions
//! over bytes and a clock reading. The parameters are the ones every
//! authenticator app takes without asking: SHA-1, six digits, 30 seconds.

use aws_lc_rs::hmac;
use rand::{Rng, RngExt};
use subtle::ConstantTimeEq;

use crate::friends::code::ALPHABET;

/// 160 bits, the size RFC 4226 recommends.
const SECRET_LEN: usize = 20;
const PERIOD_SECS: i64 = 30;
/// Codes of this many steps before and after the current one count too, for
/// a phone whose clock is off or a person who types slowly.
const SKEW_STEPS: i64 = 1;

pub fn new_secret() -> [u8; SECRET_LEN] {
    let mut secret = [0u8; SECRET_LEN];
    rand::rng().fill_bytes(&mut secret);
    secret
}

/// The time step `unix_secs` falls into.
pub fn step_at(unix_secs: i64) -> i64 {
    unix_secs.div_euclid(PERIOD_SECS)
}

/// The code of `secret` in time step `step`.
pub fn code_at(secret: &[u8], step: i64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let tag = tag.as_ref();
    let offset = usize::from(tag[tag.len() - 1] & 0x0f);
    let word = u32::from_be_bytes([
        tag[offset] & 0x7f,
        tag[offset + 1],
        tag[offset + 2],
        tag[offset + 3],
    ]);
    format!("{:06}", word % 1_000_000)
}

/// The newest step around `now` whose code is `code`, `None` when it is
/// wrong.
pub fn matching_step(secret: &[u8], code: &str, now: i64) -> Option<i64> {
    let current = step_at(now);
    (current - SKEW_STEPS..=current + SKEW_STEPS)
        .rfind(|&step| bool::from(code_at(secret, step).as_bytes().ct_eq(code.as_bytes())))
}

/// RFC 4648 base32 without padding, the form authenticator apps take.
pub fn base32(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::with_capacity(bytes.len().div_ceil(5) * 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for &byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(DIGITS[(buffer >> bits) as usize & 31]));
        }
    }
    if bits > 0 {
        out.push(char::from(DIGITS[(buffer << (5 - bits)) as usize & 31]));
    }
    out
}

/// The `otpauth://` link the QR code holds. The issuer names the instance,
/// so an account on two of them shows as two entries in the app.
pub fn uri(secret: &str, instance: Option<&str>, email: &str) -> String {
    let issuer = match instance {
        Some(host) => format!("Gelabber ({host})"),
        None => "Gelabber".to_owned(),
    };
    let (issuer, email) = (encoded(&issuer), encoded(email));
    format!(
        "otpauth://totp/{issuer}:{email}?secret={secret}&issuer={issuer}\
         &algorithm=SHA1&digits=6&period={PERIOD_SECS}"
    )
}

/// Percent-encoding with `%20` for a space: apps show a `+` as it is.
fn encoded(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

const RECOVERY_LEN: usize = 16;

/// A fresh recovery code, `K7QX-M2PD-9HTR-4WBC`: 80 random bits without
/// look-alike characters. That much chance needs no slow password hash;
/// the SHA-256 at rest ([`crate::token::hash`]) cannot be searched.
pub fn recovery_code() -> String {
    let mut rng = rand::rng();
    let mut out = String::with_capacity(RECOVERY_LEN + 3);
    for i in 0..RECOVERY_LEN {
        if i > 0 && i % 4 == 0 {
            out.push('-');
        }
        out.push(char::from(ALPHABET[rng.random_range(0..ALPHABET.len())]));
    }
    out
}

/// What a person typed into a code field.
#[derive(Debug, PartialEq, Eq)]
pub enum Typed {
    /// Six digits from the app.
    Totp(String),
    /// A recovery code, without its dashes and in capitals.
    Recovery(String),
}

impl Typed {
    /// Spaces, dashes and case do not matter. `None` when it can be neither.
    pub fn parse(raw: &str) -> Option<Self> {
        let code: String = raw
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
            return Some(Self::Totp(code));
        }
        (code.len() == RECOVERY_LEN && code.bytes().all(|b| ALPHABET.contains(&b)))
            .then_some(Self::Recovery(code))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238, appendix B (SHA-1), the last six of its eight digits.
    #[test]
    fn codes_match_the_rfc() {
        let secret = b"12345678901234567890";
        for (unix_secs, code) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
            (20_000_000_000, "353130"),
        ] {
            assert_eq!(code_at(secret, step_at(unix_secs)), code, "{unix_secs}");
        }
    }

    #[test]
    fn a_code_counts_one_step_early_or_late() {
        let secret = b"12345678901234567890";
        let now = 1_234_567_890;
        let step = step_at(now);
        for offset in -1..=1 {
            let code = code_at(secret, step + offset);
            assert_eq!(matching_step(secret, &code, now), Some(step + offset));
        }
        for offset in [-2, 2] {
            let code = code_at(secret, step + offset);
            assert_eq!(matching_step(secret, &code, now), None);
        }
        assert_eq!(matching_step(secret, "", now), None);
    }

    #[test]
    fn base32_matches_the_rfc() {
        for (bytes, text) in [
            ("", ""),
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("fooba", "MZXW6YTB"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(base32(bytes.as_bytes()), text);
        }
        assert_eq!(base32(&new_secret()).len(), 32);
    }

    #[test]
    fn the_link_names_the_instance_and_the_account() {
        assert_eq!(
            uri("ABC", Some("chat.example.org"), "ada+x@example.com"),
            "otpauth://totp/Gelabber%20%28chat.example.org%29:ada%2Bx%40example.com\
             ?secret=ABC&issuer=Gelabber%20%28chat.example.org%29\
             &algorithm=SHA1&digits=6&period=30"
        );
        assert!(uri("ABC", None, "a@b.c").starts_with("otpauth://totp/Gelabber:a%40b.c?"));
    }

    #[test]
    fn typed_codes_are_told_apart() {
        assert_eq!(
            Typed::parse(" 123 456 "),
            Some(Typed::Totp("123456".into()))
        );
        let code = recovery_code();
        assert_eq!(code.len(), 19);
        assert_ne!(code, recovery_code());
        let plain = code.replace('-', "");
        for typed in [
            code.clone(),
            code.to_lowercase(),
            plain.clone(),
            code.replace('-', " "),
        ] {
            assert_eq!(Typed::parse(&typed), Some(Typed::Recovery(plain.clone())));
        }
        for bad in [
            "",
            "12345",
            "1234567",
            "abcdef",
            "K7QX-M2PD",
            "０１２３４５",
        ] {
            assert_eq!(Typed::parse(bad), None, "{bad:?}");
        }
    }
}
