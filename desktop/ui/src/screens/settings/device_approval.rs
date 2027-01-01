//! Anmeldung & Sicherheit › Geräte › "Neues Gerät" (GEL-266): the code
//! a new device shows on its sign-in page, typed here; then what waits
//! with it, worded as the device list words a device, and the approval,
//! with the account's authenticator or recovery code while two-factor
//! sign-in is on. The desktop app cannot scan the QR code or confirm with
//! a passkey.

use chrono::{DateTime, Utc};
use egui::Ui;
use gelabber_client::{ApiError, DeviceSignInLookup, normalize_device_code};
use gelabber_i18n::{account, common, intl, settings as texts};

use super::controls::{self, RowButton, action_row};
use super::devices::device_label;
use super::sign_in::dialog_error;
use super::two_factor::StepUpCode;
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message};
use crate::task::{Pending, poll};
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, Modal, TextField, filled};

/// The row's dialog while it is open.
#[derive(Default)]
pub(super) struct DeviceApproval {
    dialog: Option<Dialog>,
}

struct Dialog {
    step: Step,
    /// The code as typed.
    typed: String,
    /// The account's code, while two-factor sign-in asks for it.
    code: StepUpCode,
    errors: FormErrors,
    request: Option<Pending<Result<Answer, ApiError>>>,
}

enum Step {
    /// The code the new device shows.
    Enter,
    /// The device that waits with `device_code`, to approve.
    Confirm {
        device_code: String,
        device: DeviceSignInLookup,
    },
    /// Approved: the device signs itself in.
    Done,
}

enum Answer {
    Found(String, DeviceSignInLookup),
    Approved,
}

/// `"Firefox 133 unter Windows, gerade eben"`: the device as the list of
/// signed-in devices names it, and when its code was made.
fn device_line(device: &DeviceSignInLookup, now: DateTime<Utc>) -> String {
    let label = device_label(device.client, device.os, device.version.as_deref());
    let minutes = (now - device.created_at).num_minutes();
    let when = if minutes < 1 {
        account::devices_last_active_now().to_owned()
    } else {
        intl::format_relative(-minutes, intl::Unit::Minute)
    };
    format!("{label}, {when}")
}

/// The row under the devices, and its dialog.
pub(super) fn row(ui: &mut Ui, app: &mut AppCtx, s: &mut DeviceApproval) {
    let clicked = action_row(
        ui,
        texts::security_device_approve_row(),
        "",
        None,
        Some(RowButton::new(texts::security_device_approve_open())),
    );
    if clicked && s.dialog.is_none() {
        s.dialog = Some(Dialog {
            step: Step::Enter,
            typed: String::new(),
            code: StepUpCode::default(),
            errors: FormErrors::default(),
            request: None,
        });
    }
    if let Some(dialog) = &mut s.dialog
        && !show(ui, app, dialog)
    {
        // An approved device is in the list once it picked its session up.
        if matches!(dialog.step, Step::Done) {
            app.client.load_devices();
        }
        s.dialog = None;
    }
}

/// The dialog; false once it closes.
fn show(ui: &mut Ui, app: &mut AppCtx, d: &mut Dialog) -> bool {
    let ctx = ui.ctx().clone();
    if let Some(result) = poll(&mut d.request) {
        answered(d, result);
    }
    let pending = d.request.is_some();
    let cooldown = d.errors.cooldown();
    let title = match d.step {
        Step::Confirm { .. } => texts::security_device_approve_question(),
        Step::Enter | Step::Done => texts::security_device_approve(),
    };
    let dirty = matches!(d.step, Step::Enter | Step::Confirm { .. })
        && (!d.typed.is_empty() || d.code.is_dirty());
    let output = Modal::new("device-approval", title).dirty(dirty).show(
        &ctx,
        |ui| {
            let theme = Theme::of(ui.ctx());
            let mut submitted = false;
            match &d.step {
                Step::Enter => {
                    let field = TextField::new("device_code", &mut d.typed)
                        .label(texts::security_device_approve_code())
                        .hint(Some(texts::security_device_approve_hint()))
                        .autofocus(true)
                        .error(d.errors.field("device_code"))
                        .show(ui);
                    if field.response.changed() {
                        d.errors.clear_field("device_code");
                    }
                    submitted = field.submitted;
                    ui.add_space(20.0);
                }
                Step::Confirm { device, .. } => {
                    let now = app.client.http().server_now();
                    let line = device_line(device, now);
                    // Its minutes count on.
                    let into = (now - device.created_at)
                        .num_milliseconds()
                        .rem_euclid(60_000);
                    ctx.request_repaint_after(std::time::Duration::from_millis(
                        60_000 - into.unsigned_abs(),
                    ));
                    let strong = text::BODY.weight(600.0);
                    paragraph(ui, &line, strong, theme.c.text, egui::Role::Label);
                    ui.add_space(8.0);
                    let warning = texts::security_device_approve_warning();
                    paragraph(
                        ui,
                        warning,
                        controls::HINT,
                        theme.c.muted,
                        egui::Role::Label,
                    );
                    ui.add_space(20.0);
                    submitted = d.code.show(ui, &mut d.errors);
                }
                Step::Done => {
                    let done = texts::security_device_approve_done();
                    paragraph(ui, done, text::BODY, theme.c.text, egui::Role::Status);
                    ui.add_space(20.0);
                }
            }
            dialog_error(ui, &d.errors);
            let mut out = (false, false);
            crate::widgets::modal::footer(ui, |ui| {
                let (label, busy) = match d.step {
                    Step::Enter => (
                        texts::security_device_approve_continue(),
                        texts::security_device_approve_checking(),
                    ),
                    Step::Confirm { .. } => (
                        texts::security_device_approve_submit(),
                        texts::security_device_approve_submitting(),
                    ),
                    Step::Done => {
                        out.0 = ui.add(Button::new(common::close()).primary()).clicked();
                        return;
                    }
                };
                let there = match d.step {
                    Step::Enter => filled(&[&d.typed]),
                    _ => d.code.there(),
                };
                let waiting = (cooldown > 0).then(|| gelabber_i18n::app::submit_cooldown(cooldown));
                out.1 = ui
                    .add(
                        Button::new(waiting.as_deref().unwrap_or(label))
                            .primary()
                            .needs(there)
                            .disabled(cooldown > 0)
                            .pending(pending.then_some(busy)),
                    )
                    .clicked();
                out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
            });
            (out.0, out.1 || submitted)
        },
        None,
    );
    let (cancel, submit) = output.inner;
    if cancel || output.close_requested {
        return false;
    }
    if submit && !pending && cooldown == 0 {
        send(app, d);
    }
    d.errors.focus = None;
    // An answer, or the end of a wait, arrives without input.
    if pending || cooldown > 0 {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    true
}

/// A paragraph of the dialog that screen readers read as `role`.
fn paragraph(
    ui: &mut Ui,
    line: &str,
    style: text::TextStyle,
    color: egui::Color32,
    role: egui::Role,
) {
    let rect = controls::paragraph(ui, line, style, color, ui.available_width());
    let response = ui.interact(rect, ui.scope_id().with(line), egui::Sense::hover());
    crate::widgets::announce(&response, role, line);
}

/// "Weiter" looks the code up; "Anmelden" approves the device.
fn send(app: &AppCtx, d: &mut Dialog) {
    let http = app.client.http().clone();
    match &d.step {
        Step::Enter => {
            let Some(device_code) = normalize_device_code(&d.typed) else {
                let message = field_message("device_code", "invalid");
                d.errors.set_fields(vec![("device_code", message)]);
                return;
            };
            d.errors = FormErrors::default();
            d.request = Some(Pending::spawn(app.client, async move {
                let device = http.device_sign_in_lookup(&device_code).await?;
                Ok(Answer::Found(device_code, device))
            }));
        }
        Step::Confirm { device_code, .. } => {
            if let Some(missing) = d.code.missing() {
                d.errors.set_fields(vec![missing]);
                return;
            }
            d.errors = FormErrors::default();
            let (device_code, code) = (device_code.clone(), d.code.sent());
            d.request = Some(Pending::spawn(app.client, async move {
                http.device_sign_in_approve(&device_code, code.as_deref())
                    .await?;
                Ok(Answer::Approved)
            }));
        }
        Step::Done => {}
    }
}

fn answered(d: &mut Dialog, result: Result<Answer, ApiError>) {
    match result {
        Ok(Answer::Found(device_code, device)) => {
            d.code = StepUpCode::asked(device.two_factor);
            d.errors = FormErrors::default();
            d.step = Step::Confirm {
                device_code,
                device,
            };
        }
        Ok(Answer::Approved) => {
            d.errors = FormErrors::default();
            d.step = Step::Done;
        }
        Err(error) => {
            let failure = Failure::from_api(&error);
            d.code.note(&failure);
            // The code expired or was used meanwhile: back to typing one.
            if failure.fields.contains_key("device_code") {
                d.step = Step::Enter;
            }
            let order: &[&str] = match d.step {
                Step::Confirm { .. } => &["code"],
                Step::Enter | Step::Done => &["device_code"],
            };
            d.errors.from_failure(&failure, order);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, Reply, click_last, launcher, password_only, pressable, wait_for, wait_for_label,
        wait_until_idle,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{input, type_into, wait_for_painted};

    type App = egui_kittest::Harness<'static, crate::Launcher>;
    /// The bodies the app sent to the device sign-in routes.
    type Sent = Arc<Mutex<Vec<(String, Value)>>>;

    const FIELD: &str = "Code des Geräts";
    const TWO_FACTOR: &str = "Code aus der Authenticator-App";

    fn refused(field: &str, code: &str) -> Reply {
        Reply::status(
            422,
            json!({"error": "validation_failed", "message": "x", "fields": {field: code}}),
        )
    }

    /// Lena's devices; `ABCD2345` waits with Firefox 133 on Windows,
    /// her code is `123456`, and `ZZZZ2345` waited too long.
    fn server(two_factor: bool) -> (FakeApi, Sent) {
        server_with_code(two_factor, chrono::Duration::zero())
    }

    /// [`server`], its codes made `age` ago.
    fn server_with_code(two_factor: bool, age: chrono::Duration) -> (FakeApi, Sent) {
        let sent: Sent = Arc::default();
        let seen = sent.clone();
        let api = FakeApi::start(true, move |method, at, body| {
            let body: Value = serde_json::from_str(body).unwrap_or_default();
            let reply = match (method, at) {
                ("GET", "/auth/sessions") => return Some(Reply::json(json!({"sessions": []}))),
                ("GET", "/auth/methods") => {
                    return Some(Reply::json(password_only()));
                }
                ("GET", "/me/export") => {
                    return Some(Reply::json(
                        json!({"export": null, "mail": false, "max_bytes": 1}),
                    ));
                }
                ("POST", "/auth/device-sign-in/lookup" | "/auth/device-sign-in/approve")
                    if body["device_code"] == "ZZZZ2345" =>
                {
                    refused("device_code", "wrong")
                }
                ("POST", "/auth/device-sign-in/lookup") if body["device_code"] == "ABCD2345" => {
                    Reply::json(json!({
                        "client": "firefox", "os": "windows", "version": "133",
                        "created_at": (chrono::Utc::now() - age).to_rfc3339(),
                        "two_factor": two_factor, "passkey": true
                    }))
                }
                ("POST", "/auth/device-sign-in/approve")
                    if two_factor && body["code"].is_null() =>
                {
                    refused("code", "required")
                }
                ("POST", "/auth/device-sign-in/approve")
                    if two_factor && body["code"] != "123456" =>
                {
                    refused("code", "wrong")
                }
                ("POST", "/auth/device-sign-in/approve") => Reply::status(204, Value::Null),
                _ => return None,
            };
            seen.lock().push((at.to_owned(), body));
            Some(reply)
        });
        (api, sent)
    }

    fn devices(api: &FakeApi) -> App {
        let mut h = launcher(api, "/settings/devices");
        wait_for_label(&mut h, "Neues Gerät");
        h
    }

    /// Replaces what the field `label` holds with `text`.
    fn type_over(h: &mut App, label: &str, text: &str) {
        input(h, label).focus();
        h.step();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.step();
        type_into(h, label, text);
    }

    fn open(h: &mut App) {
        click_last(h, Role::Button, "Anmelden");
        wait_for(h, "the dialog", |h| {
            h.query_all_by_label(FIELD)
                .any(|n| n.accesskit_node().role() == Role::TextInput)
        });
    }

    /// Typed in any case and with a space, the code finds the device, worded
    /// as the device list words it; the approval asks for the account's
    /// code, says when it is wrong and ends with the device signed in.
    #[test]
    fn a_device_is_signed_in_with_the_accounts_code() {
        let _config = TempConfig::new("security-device-approve");
        let (api, sent) = server(true);
        let mut h = devices(&api);
        open(&mut h);
        type_into(&mut h, FIELD, "abcd 2345");
        click_last(&mut h, Role::Button, "Weiter");
        wait_for_label(&mut h, "Firefox 133 unter Windows, gerade eben");
        for label in [
            "Dieses Gerät anmelden?",
            "Gib nie Codes ein, die dir jemand schickt.",
        ] {
            assert!(h.query_by_label(label).is_some(), "{label}");
        }
        assert_eq!(sent.lock()[0].1, json!({"device_code": "ABCD2345"}));

        // Without the account's code nothing is sent.
        assert!(!pressable(&h, "Anmelden"));
        input(&h, TWO_FACTOR).focus();
        h.step();
        h.key_press(egui::Key::Enter);
        wait_for_painted(&mut h, "Code: Angabe fehlt.");
        assert_eq!(sent.lock().len(), 1);
        type_into(&mut h, TWO_FACTOR, "000000");
        click_last(&mut h, Role::Button, "Anmelden");
        wait_for(&mut h, "the wrong code", |h| {
            input(h, TWO_FACTOR)
                .accesskit_node()
                .description()
                .as_deref()
                == Some("Der Code stimmt nicht.")
        });
        type_over(&mut h, TWO_FACTOR, "123456");
        click_last(&mut h, Role::Button, "Anmelden");
        wait_for_label(&mut h, "Das Gerät ist angemeldet.");
        assert_eq!(
            sent.lock().last().expect("sent").1,
            json!({"device_code": "ABCD2345", "code": "123456"})
        );
        let read = api
            .seen
            .lock()
            .iter()
            .filter(|r| *r == "GET /auth/sessions")
            .count();
        click_last(&mut h, Role::Button, "Schließen");
        // The list is read again for the new device.
        wait_for(&mut h, "the devices read again", |_| {
            api.seen
                .lock()
                .iter()
                .filter(|r| *r == "GET /auth/sessions")
                .count()
                > read
        });
        wait_for(&mut h, "the dialog closed", |h| {
            h.query_by_label("Das Gerät ist angemeldet.").is_none()
        });
    }

    /// Without two-factor sign-in the approval asks for no code.
    #[test]
    fn without_two_factor_no_code_is_asked() {
        let _config = TempConfig::new("security-device-approve-plain");
        let (api, sent) = server(false);
        let mut h = devices(&api);
        open(&mut h);
        type_into(&mut h, FIELD, "ABCD-2345");
        h.key_press(egui::Key::Enter);
        wait_for_label(&mut h, "Dieses Gerät anmelden?");
        assert!(h.query_by_label(TWO_FACTOR).is_none());
        click_last(&mut h, Role::Button, "Anmelden");
        wait_for_label(&mut h, "Das Gerät ist angemeldet.");
        assert_eq!(
            sent.lock().last().expect("sent").1,
            json!({"device_code": "ABCD2345"})
        );
    }

    /// The age of the code counts on while the question waits (the test
    /// kit's `asleep` looks at the page a test ends on).
    #[test]
    fn the_question_stays_open_with_its_age() {
        let _config = TempConfig::new("security-device-approve-age");
        let (api, _sent) = server_with_code(false, chrono::Duration::seconds(90));
        let mut h = devices(&api);
        open(&mut h);
        type_into(&mut h, FIELD, "ABCD-2345");
        h.key_press(egui::Key::Enter);
        wait_for_label(&mut h, "Dieses Gerät anmelden?");
        wait_until_idle(&mut h);
    }

    /// A code that cannot be one is said at once; one the server does not
    /// know is said under the field.
    #[test]
    fn wrong_codes_are_said_at_the_field() {
        let _config = TempConfig::new("security-device-approve-wrong");
        let (api, sent) = server(false);
        let mut h = devices(&api);
        open(&mut h);
        let field_says = |h: &mut App, message: &str| {
            wait_for(h, message, |h| {
                input(h, FIELD).accesskit_node().description().as_deref() == Some(message)
            });
        };
        type_into(&mut h, FIELD, "ABC-0O1");
        click_last(&mut h, Role::Button, "Weiter");
        field_says(&mut h, "Ein Code hat 8 Zeichen, zum Beispiel ABCD-2345.");
        assert!(sent.lock().is_empty());

        type_over(&mut h, FIELD, "zzzz-2345");
        click_last(&mut h, Role::Button, "Weiter");
        field_says(&mut h, "Dieser Code ist falsch oder abgelaufen.");
        assert_eq!(sent.lock().len(), 1);
    }

    /// Five wrong codes: the server makes the account wait, and so does the
    /// button.
    #[test]
    fn too_many_wrong_codes_wait() {
        let _config = TempConfig::new("security-device-approve-limit");
        let api = FakeApi::start(true, |method, at, _| match (method, at) {
            ("POST", "/auth/device-sign-in/lookup") => {
                Some(Reply::error(429, "rate_limited").header("Retry-After", "900"))
            }
            ("GET", "/auth/sessions") => Some(Reply::json(json!({"sessions": []}))),
            _ => None,
        });
        let mut h = devices(&api);
        open(&mut h);
        type_into(&mut h, FIELD, "ABCD2345");
        click_last(&mut h, Role::Button, "Weiter");
        wait_for_label(&mut h, "Zu viele Versuche. Warte 15 Minuten.");
        let button = h.get_by_label_contains("Erneut versuchen in");
        assert!(button.accesskit_node().is_disabled());
    }
}
