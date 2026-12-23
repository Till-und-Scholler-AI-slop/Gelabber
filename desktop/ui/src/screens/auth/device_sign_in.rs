//! "Mit anderem Gerät anmelden" on /login (GEL-266): the code a signed-in
//! device approves under Einstellungen › Sicherheit › Gerät anmelden, and
//! its QR code. While it shows, the app asks every 2 s whether the code
//! was approved; an approval signs in as a password does. A code that
//! expired or is gone is replaced by a new one. Closing the view drops the
//! requests on their way.

use egui::{Rect, Sense, Ui, Vec2, vec2};
use gelabber_client::{
    ApiError, DeviceSignInCode, DeviceSignInPoll, SignIn, approve_device_url, format_device_code,
};
use gelabber_i18n::{auth, common};
use qrcodegen::{QrCode, QrCodeEcc};

use super::{layout, sign_in_code::after_sign_in};
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message};
use crate::task::Pending;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, FormError};

/// How often the app asks whether the code was approved.
const POLL_S: f64 = 2.0;

/// The view while it is open.
pub struct DeviceSignIn {
    phase: Phase,
}

enum Phase {
    /// A new code is on its way.
    Creating(Pending<Result<DeviceSignInCode, ApiError>>),
    /// No code came: why.
    Failed(String),
    Showing(Box<Shown>),
}

/// A code on the screen.
struct Shown {
    code: DeviceSignInCode,
    qr: Option<QrCode>,
    /// When it expires, in egui time.
    expires: f64,
    /// When to ask next, in egui time, while no poll is on its way.
    next_poll: f64,
    poll: Option<Pending<Result<Polled, ApiError>>>,
}

/// What a poll came to.
enum Polled {
    Waiting,
    SignedIn(SignIn),
}

/// What the view came to this frame.
pub enum Next {
    Stay,
    /// "Zurück zur Anmeldung".
    Close,
    /// Approved and signed in; the app moved on.
    SignedIn,
}

impl DeviceSignIn {
    pub fn open(app: &AppCtx) -> Self {
        Self {
            phase: Phase::Creating(create(app)),
        }
    }
}

fn create(app: &AppCtx) -> Pending<Result<DeviceSignInCode, ApiError>> {
    let http = app.client.http().clone();
    Pending::spawn_abortable(app.client, async move { http.device_sign_in_start().await })
}

fn poll(app: &AppCtx, secret: String) -> Pending<Result<Polled, ApiError>> {
    let http = app.client.http().clone();
    Pending::spawn_abortable(app.client, async move {
        Ok(match http.device_sign_in_poll(&secret).await? {
            DeviceSignInPoll::Pending => Polled::Waiting,
            // As a passkey's sign-in: the session as the login gets it.
            DeviceSignInPoll::SignedIn(_) => {
                Polled::SignedIn(SignIn::Session(http.session().await?))
            }
        })
    })
}

impl Shown {
    fn new(app: &AppCtx, code: DeviceSignInCode, now: f64) -> Self {
        let url = approve_device_url(app.client.http().base(), &code.code);
        let left = (code.expires_at - app.client.http().server_now()).num_milliseconds() as f64;
        Self {
            qr: QrCode::encode_text(&url, QrCodeEcc::Medium).ok(),
            // A clock off by more than the code's life still polls, and the
            // server's 410 replaces it.
            expires: now + (left / 1000.0).max(POLL_S),
            next_poll: now + POLL_S,
            poll: None,
            code,
        }
    }
}

/// Moves the view on: a new code, a poll's answer, the next poll.
fn advance(ui: &Ui, app: &mut AppCtx, s: &mut DeviceSignIn, redirect: Option<&str>) -> Next {
    let now = ui.input(|i| i.time);
    match &mut s.phase {
        Phase::Creating(pending) => match pending.take() {
            Some(Ok(code)) => s.phase = Phase::Showing(Box::new(Shown::new(app, code, now))),
            Some(Err(error)) => {
                let message = failure_message(&Failure::from_api(&error), chrono::Utc::now());
                s.phase = Phase::Failed(message);
            }
            None => {}
        },
        Phase::Failed(_) => {}
        Phase::Showing(shown) => {
            match shown.poll.as_ref().and_then(Pending::take) {
                Some(Ok(Polled::SignedIn(sign_in))) => {
                    after_sign_in(app, sign_in, redirect);
                    return Next::SignedIn;
                }
                // Unknown, expired or used: a new one.
                Some(Err(error)) if error.code() == "token_invalid" => {
                    s.phase = Phase::Creating(create(app));
                    return Next::Stay;
                }
                // Not yet, or no answer: ask again in a while.
                Some(_) => {
                    shown.poll = None;
                    shown.next_poll = now + POLL_S;
                }
                None => {}
            }
            if shown.poll.is_some() {
                return Next::Stay;
            }
            if now >= shown.expires {
                s.phase = Phase::Creating(create(app));
            } else if now >= shown.next_poll {
                shown.poll = Some(poll(app, shown.code.secret.clone()));
            } else {
                let due = shown.next_poll.min(shown.expires) - now;
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(due));
            }
        }
    }
    Next::Stay
}

/// The card: what to do on the other device, the QR code and the code.
pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut DeviceSignIn, redirect: Option<&str>) -> Next {
    if let Next::SignedIn = advance(ui, app, s, redirect) {
        return Next::SignedIn;
    }
    let mut next = Next::Stay;
    layout::frame(ui, app, "login-device", |ui, app| {
        layout::focused_heading(ui, auth::device_sign_in());
        layout::lead(ui, auth::device_sign_in_lead());
        ui.add_space(space::S6);
        match &s.phase {
            Phase::Creating(_) => muted_line(ui, auth::device_sign_in_creating()),
            Phase::Failed(message) => {
                let theme = Theme::of(ui.ctx());
                ui.add(FormError::new(message).on(theme.c.panel));
                ui.add_space(space::S3);
                if ui
                    .add(Button::new(common::try_again()).large().fill())
                    .clicked()
                {
                    s.phase = Phase::Creating(create(app));
                }
            }
            Phase::Showing(shown) => {
                if let Some(qr) = &shown.qr {
                    crate::widgets::qr::qr_code(ui, qr, auth::device_sign_in_qr());
                    ui.add_space(space::S5);
                }
                code_line(ui, &format_device_code(&shown.code.code));
                ui.add_space(space::S3);
                muted_line(ui, auth::device_sign_in_renewed());
            }
        }
        ui.add_space(space::S6);
        if layout::recovery_link(ui, auth::page_back_to_sign_in()) {
            next = Next::Close;
        }
    });
    next
}

/// The code, large in the fixed-width font and centred.
fn code_line(ui: &mut Ui, code: &str) {
    let theme = Theme::of(ui.ctx());
    let galley =
        ui.painter()
            .layout_no_wrap(code.to_owned(), egui::FontId::monospace(28.0), theme.c.text);
    let (row, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, code);
    let at = Rect::from_center_size(row.center(), galley.size()).min;
    ui.painter().galley(at, galley, theme.c.text);
}

/// A muted line, centred, that screen readers read.
fn muted_line(ui: &mut Ui, line: &str) {
    let theme = Theme::of(ui.ctx());
    let block = Block::wrapped(ui, line, text::META, theme.c.muted, ui.available_width());
    let size = Vec2::new(
        ui.available_width(),
        crate::widgets::field::layout_unit(block.height()),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, line);
    let left = rect.center().x - block.width() / 2.0;
    block.paint(ui.painter(), egui::pos2(left.max(rect.left()), rect.top()));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, Reply, click_role, launcher, wait_for, wait_for_label, wait_for_path,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::lena_once;

    const OPEN: &str = "Mit anderem Gerät anmelden";

    /// `201` with `code`, expiring `seconds` from now.
    fn created(code: &str, seconds: i64) -> Reply {
        let expires = chrono::Utc::now() + chrono::Duration::seconds(seconds);
        Reply::status(
            201,
            json!({"code": code, "secret": code.repeat(8).to_lowercase(), "expires_at": expires.to_rfc3339()}),
        )
    }

    fn polls(seen: &FakeApi) -> usize {
        seen.seen
            .lock()
            .iter()
            .filter(|r| *r == "POST /auth/device-sign-in/poll")
            .count()
    }

    /// The code and its QR code show with what to do on the other device;
    /// the app asks until the code is approved, then is signed in and goes
    /// where the sign-in was headed.
    #[test]
    fn an_approved_code_signs_in() {
        let _config = TempConfig::new("auth-device-approved");
        let signed_in = Arc::new(AtomicBool::new(false));
        let asked = Arc::new(AtomicUsize::new(0));
        let secrets: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (flag, count, kept) = (signed_in.clone(), asked.clone(), secrets.clone());
        let api = FakeApi::start(false, move |method, at, body| match (method, at) {
            ("POST", "/auth/device-sign-in") => Some(created("ABCD2345", 120)),
            ("POST", "/auth/device-sign-in/poll") => {
                kept.lock()
                    .push(serde_json::from_str::<Value>(body).expect("body")["secret"].clone());
                // Approved on the other device after the first ask.
                if count.fetch_add(1, Ordering::SeqCst) == 0 {
                    return Some(Reply::json(json!({"result": "pending"})));
                }
                flag.store(true, Ordering::SeqCst);
                Some(
                    Reply::json(json!({
                        "result": "signed_in", "user": crate::app::testkit::lena(),
                        "csrf_token": "c2", "operator": false,
                        "server_version": env!("CARGO_PKG_VERSION")
                    }))
                    .header("Set-Cookie", "gelabber_session=approved; Path=/; HttpOnly"),
                )
            }
            _ => lena_once(&flag, method, at),
        });
        let mut harness = launcher(&api, "/login?redirect=%2Fsettings%2Fprofile");
        wait_for_label(&mut harness, OPEN);
        click_role(&mut harness, Role::Button, OPEN);
        wait_for_label(&mut harness, "ABCD-2345");
        for label in [
            "QR-Code zum Anmelden dieses Geräts",
            "Läuft der Code ab, erscheint von selbst ein neuer.",
        ] {
            assert!(harness.query_by_label(label).is_some(), "{label}");
        }
        assert!(harness.query_by_label("E-Mail-Adresse").is_none());
        wait_for_path(&mut harness, "/settings/profile");
        assert!(signed_in.load(Ordering::SeqCst));
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert!(
            secrets.lock().iter().all(|s| *s == "abcd2345".repeat(8)),
            "{secrets:?}"
        );
    }

    /// A code the server no longer knows (410) and one that expired are
    /// replaced by a new one; back on the form, the app stops asking.
    #[test]
    fn a_dead_code_is_replaced_and_closing_stops_asking() {
        let _config = TempConfig::new("auth-device-replaced");
        let made = Arc::new(AtomicUsize::new(0));
        let count = made.clone();
        let api = FakeApi::start(false, move |method, at, _| match (method, at) {
            ("POST", "/auth/device-sign-in") => Some(match count.fetch_add(1, Ordering::SeqCst) {
                0 => created("ABCD2345", 120),
                // Expired already: the next one comes without an ask.
                1 => created("WXYZ6789", -5),
                _ => created("MNPQ2345", 120),
            }),
            ("POST", "/auth/device-sign-in/poll") if count.load(Ordering::SeqCst) == 1 => {
                Some(Reply::error(410, "token_invalid"))
            }
            ("POST", "/auth/device-sign-in/poll") => {
                Some(Reply::json(json!({"result": "pending"})))
            }
            _ => None,
        });
        let mut harness = launcher(&api, "/login");
        wait_for_label(&mut harness, OPEN);
        click_role(&mut harness, Role::Button, OPEN);
        wait_for_label(&mut harness, "ABCD-2345");
        wait_for_label(&mut harness, "MNPQ-2345");
        assert_eq!(made.load(Ordering::SeqCst), 3);
        assert_eq!(polls(&api), 1, "the expired code was not asked about");
        wait_for(&mut harness, "an ask about the new code", |_| {
            polls(&api) == 2
        });

        crate::app::testkit::click(&mut harness, "Zurück zur Anmeldung");
        wait_for_label(&mut harness, "E-Mail-Adresse");
        crate::app::testkit::wait_until_idle(&mut harness);
        let asked = polls(&api);
        // Longer than a few rounds of asking, in the app's time.
        harness.run_steps(600);
        crate::app::testkit::wait_until_idle(&mut harness);
        assert_eq!(polls(&api), asked);
    }

    /// No code came: why, and a way to try again.
    #[test]
    fn a_refused_code_says_why_and_tries_again() {
        let _config = TempConfig::new("auth-device-refused");
        let made = Arc::new(AtomicUsize::new(0));
        let count = made.clone();
        let api = FakeApi::start(false, move |method, at, _| match (method, at) {
            ("POST", "/auth/device-sign-in") if count.fetch_add(1, Ordering::SeqCst) == 0 => {
                Some(Reply::error(429, "rate_limited"))
            }
            ("POST", "/auth/device-sign-in") => Some(created("ABCD2345", 120)),
            ("POST", "/auth/device-sign-in/poll") => {
                Some(Reply::json(json!({"result": "pending"})))
            }
            _ => None,
        });
        let mut harness = launcher(&api, "/login");
        wait_for_label(&mut harness, OPEN);
        click_role(&mut harness, Role::Button, OPEN);
        crate::app::testkit::wait_for_text(
            &mut harness,
            "Zu viele Anfragen. Bitte kurz warten und noch einmal versuchen.",
        );
        click_role(&mut harness, Role::Button, "Erneut versuchen");
        wait_for_label(&mut harness, "ABCD-2345");
    }
}
