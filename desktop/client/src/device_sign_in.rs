//! Signing in a new device by approval from a signed-in one (GEL-266): the
//! new device shows an 8-character code and polls until a signed-in device
//! approves it; the signed-in device looks the code up and approves it.

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::http::{ApiError, Http};
use crate::models::{DeviceClient, DeviceOs, SessionResponse, Timestamp};

type Result<T> = std::result::Result<T, ApiError>;

/// The characters of a code: no 0, O, 1, I or L, which read alike.
const ALPHABET: &str = "23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// The length of a code without its dash.
const CODE_LEN: usize = 8;

/// A code as typed, in any case, with or without spaces and the dash:
/// the 8 characters the server knows it by, or `None` when it cannot be
/// one.
pub fn normalize_device_code(typed: &str) -> Option<String> {
    let code: String = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.chars().count() == CODE_LEN && code.chars().all(|c| ALPHABET.contains(c))).then_some(code)
}

/// A code as people read it: `ABCD-2345`.
pub fn format_device_code(code: &str) -> String {
    match code.char_indices().nth(CODE_LEN / 2) {
        Some((at, _)) => format!("{}-{}", &code[..at], &code[at..]),
        None => code.to_owned(),
    }
}

/// What the QR code of `code` holds: `{server}/approve-device#{CODE}`, the
/// page of the instance the app talks to.
pub fn approve_device_url(base: &url::Url, code: &str) -> String {
    let mut url = base
        .join("/approve-device")
        .unwrap_or_else(|_| base.clone());
    url.set_fragment(Some(code));
    url.to_string()
}

/// `POST /api/auth/device-sign-in`: the code the new device shows, and the
/// secret only it polls with.
#[derive(Clone, PartialEq, Deserialize)]
pub struct DeviceSignInCode {
    /// 8 characters, without the dash.
    pub code: String,
    pub secret: String,
    pub expires_at: Timestamp,
}

impl std::fmt::Debug for DeviceSignInCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceSignInCode")
            .field("code", &self.code)
            .field("secret", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// `POST /api/auth/device-sign-in/poll`, by its `result`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum DeviceSignInPoll {
    /// Nobody approved the code yet.
    Pending,
    /// Approved: signed in, the session cookie is in the jar.
    SignedIn(Box<SessionResponse>),
}

/// `POST /api/auth/device-sign-in/lookup`: the device that waits for the
/// code's approval, as the signed-in devices list names it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceSignInLookup {
    pub client: DeviceClient,
    pub os: DeviceOs,
    pub version: Option<String>,
    pub created_at: Timestamp,
    /// The approval needs the account's authenticator or recovery code.
    pub two_factor: bool,
    /// The account could confirm with a passkey instead; this app cannot
    /// ask for one.
    #[serde(default)]
    pub passkey: bool,
}

impl Http {
    /// `POST /api/auth/device-sign-in`: a new code for this device. Counts
    /// in the sign-in rate limit.
    pub async fn device_sign_in_start(&self) -> Result<DeviceSignInCode> {
        self.send(Method::POST, "/auth/device-sign-in", &json!({}))
            .await
    }

    /// `POST /api/auth/device-sign-in/poll`: whether the code of `secret`
    /// was approved; then signed in. `410 token_invalid` once the code is
    /// unknown, expired or used.
    pub async fn device_sign_in_poll(&self, secret: &str) -> Result<DeviceSignInPoll> {
        self.send(
            Method::POST,
            "/auth/device-sign-in/poll",
            &json!({ "secret": secret }),
        )
        .await
    }

    /// `POST /api/auth/device-sign-in/lookup`: the device waiting with
    /// `device_code`. `422` with `device_code` `invalid` or `wrong`, `429`
    /// after five wrong codes.
    pub async fn device_sign_in_lookup(&self, device_code: &str) -> Result<DeviceSignInLookup> {
        self.send(
            Method::POST,
            "/auth/device-sign-in/lookup",
            &json!({ "device_code": device_code }),
        )
        .await
    }

    /// `POST /api/auth/device-sign-in/approve` (`204`): signs the device
    /// waiting with `device_code` in to this account, confirmed by `code`
    /// (authenticator or recovery code) while two-factor sign-in is on.
    pub async fn device_sign_in_approve(
        &self,
        device_code: &str,
        code: Option<&str>,
    ) -> Result<()> {
        let mut body = json!({ "device_code": device_code });
        if let Some(code) = code {
            body["code"] = code.into();
        }
        let _: serde_json::Value = self
            .send(Method::POST, "/auth/device-sign-in/approve", &body)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::sync::Arc;

    use parking_lot::Mutex;

    use super::*;

    #[test]
    fn a_typed_code_is_read_in_any_case_with_or_without_the_dash() {
        for typed in ["ABCD2345", "abcd-2345", " abcd 2345 ", "AbCd-23-45"] {
            assert_eq!(
                normalize_device_code(typed).as_deref(),
                Some("ABCD2345"),
                "{typed}"
            );
        }
        // Too short, too long, and characters that read alike.
        for typed in [
            "ABCD234",
            "ABCD23456",
            "ABCD-0123",
            "OILX-2345",
            "ABCÄ2345",
            "",
        ] {
            assert_eq!(normalize_device_code(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_code_reads_with_a_dash_after_four() {
        assert_eq!(format_device_code("ABCD2345"), "ABCD-2345");
    }

    #[test]
    fn the_qr_code_opens_the_approval_page_of_this_server() {
        let base = url::Url::parse("https://gelabber.example.org").unwrap();
        assert_eq!(
            approve_device_url(&base, "ABCD2345"),
            "https://gelabber.example.org/approve-device#ABCD2345"
        );
        let local = url::Url::parse("http://127.0.0.1:8080/").unwrap();
        assert_eq!(
            approve_device_url(&local, "ABCD2345"),
            "http://127.0.0.1:8080/approve-device#ABCD2345"
        );
    }

    /// The requests a stand-in got: the request line and the JSON body.
    type Seen = Arc<Mutex<Vec<(String, serde_json::Value)>>>;

    /// Answers each request by `answer(request line)`: status, extra
    /// headers and body.
    fn serve(answer: fn(&str) -> (u16, &'static str, String)) -> (String, Seen) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen: Seen = Arc::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut text = String::new();
                let mut buf = [0u8; 4096];
                let (head, body) = loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break (text.clone(), String::new());
                    }
                    text.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length: ")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break (head.to_owned(), body.to_owned());
                        }
                    }
                };
                let line = head.lines().next().unwrap_or_default().to_owned();
                let json = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
                log.lock().push((line.clone(), json));
                let (status, headers, body) = answer(&line);
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (base, seen)
    }

    fn session_answer(line: &str) -> Option<(u16, &'static str, String)> {
        line.starts_with("GET /api/auth/session ").then(|| {
            (
                200,
                "",
                r#"{"user":null,"csrf_token":"csrf-anonymous","operator":false}"#.to_owned(),
            )
        })
    }

    /// The new device's side: a code to show, then polls until approved,
    /// which signs it in as a login does.
    #[tokio::test]
    async fn the_new_device_gets_a_code_and_signs_in_once_approved() {
        let (base, seen) = serve(|line| {
            if let Some(answer) = session_answer(line) {
                return answer;
            }
            if line.starts_with("POST /api/auth/device-sign-in/poll ") {
                return (
                    200,
                    "Set-Cookie: gelabber_session=approved; Path=/; HttpOnly\r\nSet-Cookie: gelabber_csrf=c; Path=/\r\n",
                    r#"{"result":"signed_in","user":null,"csrf_token":"csrf-signed-in","operator":false,"server_version":"0.23.0"}"#.to_owned(),
                );
            }
            (
                201,
                "",
                format!(
                    r#"{{"code":"ABCD2345","secret":"{}","expires_at":"2026-12-18T10:02:00Z"}}"#,
                    "a".repeat(64)
                ),
            )
        });
        let http = Http::new(&base).unwrap();
        let code = http.device_sign_in_start().await.unwrap();
        assert_eq!(code.code, "ABCD2345");
        assert_eq!(code.expires_at.to_rfc3339(), "2026-12-18T10:02:00+00:00");
        assert!(!format!("{code:?}").contains(&code.secret));
        let polled = http.device_sign_in_poll(&code.secret).await.unwrap();
        assert!(matches!(polled, DeviceSignInPoll::SignedIn(_)));
        assert_eq!(http.session_cookie().as_deref(), Some("approved"));
        assert_eq!(http.csrf_token().as_deref(), Some("csrf-signed-in"));

        let seen = seen.lock().clone();
        let posts: Vec<_> = seen
            .iter()
            .filter(|(line, _)| line.starts_with("POST "))
            .collect();
        assert!(posts[0].0.starts_with("POST /api/auth/device-sign-in "));
        assert!(
            posts[1]
                .0
                .starts_with("POST /api/auth/device-sign-in/poll ")
        );
        assert_eq!(posts[1].1["secret"], "a".repeat(64));
    }

    #[tokio::test]
    async fn a_code_not_approved_yet_is_pending_and_a_dead_one_is_gone() {
        let (base, _) = serve(|line| {
            session_answer(line).unwrap_or_else(|| (200, "", r#"{"result":"pending"}"#.to_owned()))
        });
        let http = Http::new(&base).unwrap();
        assert_eq!(
            http.device_sign_in_poll("s").await.unwrap(),
            DeviceSignInPoll::Pending
        );
        let (gone, _) = serve(|line| {
            session_answer(line).unwrap_or_else(|| {
                (
                    410,
                    "",
                    r#"{"error":"token_invalid","message":"x"}"#.to_owned(),
                )
            })
        });
        let http = Http::new(&gone).unwrap();
        let error = http.device_sign_in_poll("s").await.unwrap_err();
        assert_eq!(error.code(), "token_invalid");
        assert_eq!(error.status(), Some(410));
    }

    /// The signed-in device's side: the waiting device, then the approval
    /// with the account's code.
    #[tokio::test]
    async fn the_signed_in_device_looks_the_code_up_and_approves_it() {
        let (base, seen) = serve(|line| {
            if let Some(answer) = session_answer(line) {
                return answer;
            }
            if line.starts_with("POST /api/auth/device-sign-in/lookup ") {
                return (
                    200,
                    "",
                    r#"{"client":"firefox","os":"windows","version":"133","created_at":"2026-12-18T10:00:00Z","two_factor":true,"passkey":true}"#.to_owned(),
                );
            }
            (204, "", String::new())
        });
        let http = Http::new(&base).unwrap();
        let device = http.device_sign_in_lookup("abcd-2345").await.unwrap();
        assert_eq!(device.client, DeviceClient::Firefox);
        assert_eq!(device.os, DeviceOs::Windows);
        assert_eq!(device.version.as_deref(), Some("133"));
        assert!(device.two_factor);
        http.device_sign_in_approve("ABCD2345", Some("123456"))
            .await
            .unwrap();
        http.device_sign_in_approve("ABCD2345", None).await.unwrap();

        let seen = seen.lock().clone();
        let bodies: Vec<_> = seen
            .iter()
            .filter(|(line, _)| line.starts_with("POST "))
            .map(|(_, body)| body.clone())
            .collect();
        assert_eq!(bodies[0], json!({"device_code": "abcd-2345"}));
        assert_eq!(
            bodies[1],
            json!({"device_code": "ABCD2345", "code": "123456"})
        );
        assert_eq!(bodies[2], json!({"device_code": "ABCD2345"}));
    }

    #[tokio::test]
    async fn a_wrong_code_is_refused_on_its_field() {
        let (base, _) = serve(|line| {
            session_answer(line).unwrap_or_else(|| {
                (
                    422,
                    "",
                    r#"{"error":"validation_failed","message":"x","fields":{"device_code":"wrong"}}"#
                        .to_owned(),
                )
            })
        });
        let http = Http::new(&base).unwrap();
        let error = http.device_sign_in_lookup("ABCD2345").await.unwrap_err();
        assert_eq!(error.code(), "validation_failed");
        assert_eq!(error.status(), Some(422));
    }
}
