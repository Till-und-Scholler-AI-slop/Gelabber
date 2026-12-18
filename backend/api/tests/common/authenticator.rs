//! An authenticator app for the tests of two-factor sign-in (GEL-258).

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::auth::two_factor::{key::TotpKey, totp};
use serde_json::json;
use sqlx::PgPool;

use super::Client;

/// 64 hex characters, as `API_TOTP_KEY` takes them.
pub const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

/// Lets accounts of `state` set two-factor up.
pub fn available(state: &mut AppState) {
    state.totp_key = TotpKey::parse(KEY);
}

pub struct Authenticator {
    secret: Vec<u8>,
    pub recovery_codes: Vec<String>,
}

impl Authenticator {
    /// The app after scanning the `otpauth://` link of a setup answer.
    pub fn scan(uri: &str) -> Self {
        let uri = url::Url::parse(uri).expect("otpauth link");
        let secret = uri
            .query_pairs()
            .find(|(name, _)| name == "secret")
            .expect("a secret in the link")
            .1;
        Self {
            secret: unbase32(&secret),
            recovery_codes: Vec::new(),
        }
    }

    /// Turns two-factor on for the signed-in `client`.
    pub async fn turn_on(client: &mut Client, password: &str) -> Self {
        let res = client
            .send(
                Method::POST,
                "/api/auth/totp/setup",
                Some(json!({ "current_password": password })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let mut app = Self::scan(res.body["uri"].as_str().unwrap());
        let res = client
            .send(
                Method::POST,
                "/api/auth/totp/confirm",
                Some(json!({ "code": app.code() })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        app.recovery_codes = serde_json::from_value(res.body["recovery_codes"].clone()).unwrap();
        app
    }

    /// What the app shows now.
    pub fn code(&self) -> String {
        self.code_in(0)
    }

    /// What it shows `steps` codes later.
    pub fn code_in(&self, steps: i64) -> String {
        let now = totp::step_at(chrono::Utc::now().timestamp());
        totp::code_at(&self.secret, now + steps)
    }

    /// A code nobody used, without waiting 30 seconds for the next one.
    pub async fn unused_code(&self, pool: &PgPool) -> String {
        sqlx::query("UPDATE user_totp SET last_step = NULL")
            .execute(pool)
            .await
            .unwrap();
        self.code()
    }

    /// Six digits that are wrong now and for the next minutes.
    pub fn wrong_code(&self) -> String {
        let near: Vec<String> = (-2..20).map(|steps| self.code_in(steps)).collect();
        (0..100)
            .map(|n| format!("{n:06}"))
            .find(|code| !near.contains(code))
            .expect("22 codes are not 100")
    }
}

fn unbase32(text: &str) -> Vec<u8> {
    let (mut out, mut buffer, mut bits) = (Vec::new(), 0u32, 0);
    for digit in text.bytes() {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'2'..=b'7' => digit - b'2' + 26,
            _ => panic!("{text} is not base32"),
        };
        buffer = (buffer << 5) | u32::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    out
}
