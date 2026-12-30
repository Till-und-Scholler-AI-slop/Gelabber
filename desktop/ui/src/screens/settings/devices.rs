//! "Geräte": what this account is signed in on, first the device in use,
//! which signs out in the account menu and not here; the others each with
//! "Abmelden" (GEL-139), and a new one signed in by its code
//! (device_approval.rs, GEL-266).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Local, Utc};
use egui::Ui;
use gelabber_client::{DeviceClient, DeviceOs, DeviceSession, OpState};
use gelabber_i18n::{account as texts, common, settings as settings_texts};

use super::controls::{self, RowButton, action_row_badged};
use super::sign_in::{
    self, SignInState, confirm_flow, dialog_error, reauth_note, signed_in_afresh,
};
use super::{op_pending, settled};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message, format_day};
use crate::screens::auth::oidc::{self, Flow, poll_flow};
use crate::widgets::{Button, Modal, StatusTone, TextField, filled};

/// The page's state for one visit.
#[derive(Default)]
pub struct State {
    started: bool,
    /// What the account signs in with, for the question before a sign-out.
    sign_in: SignInState,
    /// The password dialog before other devices are signed out.
    sign_out: Option<SignOutDialog>,
    /// Sign-outs that failed for another reason than the confirmation, with
    /// what they sent: the row says the devices are still signed in, and
    /// "Erneut versuchen" sends it again.
    failed: HashMap<SignOutTarget, String>,
    /// Retries on their way.
    retrying: HashSet<SignOutTarget>,
    approval: super::device_approval::DeviceApproval,
}

/// Product and system names are the same in every language.
pub(crate) fn os_name(os: DeviceOs) -> Option<&'static str> {
    match os {
        DeviceOs::Linux => Some("Linux"),
        DeviceOs::Windows => Some("Windows"),
        DeviceOs::Macos => Some("macOS"),
        DeviceOs::Android => Some("Android"),
        DeviceOs::Ios => Some("iOS"),
        DeviceOs::Other => None,
    }
}

/// `deviceLabel`: "Gelabber 0.22 für Linux", "Firefox 133 unter Windows",
/// "Browser unter Android"; without a known version or system it leaves
/// that out, and "Unbekanntes Gerät" for a client the server could not tell.
pub fn device_label(client: DeviceClient, os: DeviceOs, version: Option<&str>) -> String {
    let name = match client {
        DeviceClient::Unknown => return texts::devices_unknown().to_owned(),
        DeviceClient::Desktop => "Gelabber",
        DeviceClient::Firefox => "Firefox",
        DeviceClient::Chrome => "Chrome",
        DeviceClient::Edge => "Edge",
        DeviceClient::Safari => "Safari",
        DeviceClient::Browser => texts::devices_browser(),
    };
    let app = match version {
        Some(version) => format!("{name} {version}"),
        None => name.to_owned(),
    };
    match os_name(os) {
        Some(os) if client == DeviceClient::Desktop => texts::devices_desktop(&app, os),
        Some(os) => texts::devices_browser_on(&app, os),
        None => app,
    }
}

fn session_label(session: &DeviceSession) -> String {
    device_label(session.client, session.os, session.version.as_deref())
}

/// When a device was last active and signed in. Two sessions of one browser
/// differ in the second date.
pub fn session_line(session: &DeviceSession, now: DateTime<Utc>) -> String {
    let signed_in = format_day(session.created_at);
    if session.current {
        return texts::devices_signed_in(&signed_in);
    }
    texts::devices_line(&last_active(session, now), &signed_in)
}

/// The API's time is right to an hour at most, so only the local calendar
/// day is named.
fn last_active(session: &DeviceSession, now: DateTime<Utc>) -> String {
    let day = |at: DateTime<Utc>| at.with_timezone(&Local).date_naive();
    match (day(now) - day(session.last_used_at)).num_days() {
        ..=0 => texts::devices_last_active_today().to_owned(),
        1 => texts::devices_last_active_yesterday().to_owned(),
        n => texts::devices_last_active_days_ago(n as u64),
    }
}

/// What a sign-out from the device list ends: one other device, or all
/// but this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SignOutTarget {
    Device(uuid::Uuid),
    Others,
}

impl SignOutTarget {
    /// The client's op key (`revoke_device:<id>`, `revoke_others`).
    fn op_key(self) -> String {
        match self {
            Self::Device(id) => format!("revoke_device:{id}"),
            Self::Others => "revoke_others".to_owned(),
        }
    }

    fn send(self, app: &AppCtx, confirmation: String) {
        match self {
            Self::Device(id) => app.client.revoke_device(id, confirmation),
            Self::Others => app.client.revoke_other_devices(confirmation),
        }
    }
}

/// `failsInDialog`: a missing or wrong password, a needed fresh sign-in or
/// too many guesses belong in the password dialog; any other failure on
/// the row, where the devices are still signed in.
pub fn fails_in_dialog(code: &str) -> bool {
    matches!(
        code,
        "validation_failed" | "reauth_required" | "rate_limited"
    )
}

pub(super) fn page(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    if !s.started {
        s.started = true;
        app.client.load_devices();
    }
    s.sign_in.follow(app);
    let (list, op) = app
        .client
        .with_state(|st| (st.devices.clone(), st.op("devices").cloned()));
    answers(app, s, &list);
    let Some(list) = list else {
        let failed = matches!(op, Some(OpState::Failed(_)));
        let pending = matches!(op, Some(OpState::Pending));
        if controls::loading(ui, texts::devices_load_failed(), failed, pending, 3) {
            app.client.load_devices();
        }
        return;
    };
    let now = Utc::now();
    let (here, others): (Vec<_>, Vec<_>) = list.iter().partition(|session| session.current);
    controls::group_legend(ui, texts::devices_current());
    for session in here {
        let (label, line) = (session_label(session), session_line(session, now));
        action_row_badged(ui, &label, &badges(session), &line, None, None);
    }
    controls::group_gap(ui);
    controls::group_legend(ui, texts::devices_other_title());
    if !others.is_empty() {
        controls::hint(ui, texts::devices_unknown_hint());
    }
    for session in &others {
        ui.push_id(("device", session.id), |ui| {
            let target = SignOutTarget::Device(session.id);
            let (label, line) = (session_label(session), session_line(session, now));
            sign_out_row(ui, app, s, target, &label, &badges(session), &line);
        });
    }
    if others.len() > 1 {
        let title = texts::devices_others();
        sign_out_row(ui, app, s, SignOutTarget::Others, title, &[], "");
    }
    super::device_approval::row(ui, app, &mut s.approval);
    sign_out_dialog(ui, app, s);
}

/// The answers of the retries from a row.
fn answers(app: &AppCtx, s: &mut State, list: &Option<Vec<DeviceSession>>) {
    for target in s.retrying.clone() {
        let Some(result) = settled(app, &target.op_key()) else {
            continue;
        };
        s.retrying.remove(&target);
        match result {
            Ok(()) => {
                s.failed.remove(&target);
            }
            // The password no longer holds (or a fresh sign-in is due): ask
            // again.
            Err(e) if fails_in_dialog(&Failure::from_api(&e).code) => {
                s.failed.remove(&target);
                s.sign_out = Some(SignOutDialog::new(target, dialog_title(target, list)));
            }
            Err(_) => {}
        }
    }
}

/// "Neu": the sign-in the owner was mailed about (GEL-254), of another
/// device: the one in use is known.
fn badges(session: &DeviceSession) -> Vec<&'static str> {
    (session.new && !session.current)
        .then(texts::devices_new)
        .into_iter()
        .collect()
}

fn dialog_title(target: SignOutTarget, list: &Option<Vec<DeviceSession>>) -> String {
    match target {
        SignOutTarget::Others => texts::devices_others_title().to_owned(),
        SignOutTarget::Device(id) => {
            let label = list
                .iter()
                .flatten()
                .find(|session| session.id == id)
                .map(session_label)
                .unwrap_or_else(|| texts::devices_unknown().to_owned());
            texts::devices_one_title(&label)
        }
    }
}

/// Another device, or all of them. The button opens the password dialog;
/// after a failure on the row it is "Erneut versuchen" and sends the same
/// confirmation again.
fn sign_out_row(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut State,
    target: SignOutTarget,
    title: &str,
    badges: &[&str],
    hint: &str,
) {
    let failed = s.failed.contains_key(&target);
    let pending = s.retrying.contains(&target) && op_pending(app, &target.op_key());
    let label = if failed {
        common::try_again()
    } else {
        texts::devices_sign_out()
    };
    let failure = match target {
        SignOutTarget::Device(_) => texts::devices_one_failed(),
        SignOutTarget::Others => texts::devices_others_failed(),
    };
    let button = RowButton::new(label).pending(pending.then_some(texts::devices_signing_out()));
    let status = failed.then_some((failure, StatusTone::Error));
    if !action_row_badged(ui, title, badges, hint, status, Some(button)) || pending {
        return;
    }
    if let Some(confirmation) = s.failed.get(&target).cloned() {
        s.retrying.insert(target);
        target.send(app, confirmation);
    } else {
        let title = match target {
            SignOutTarget::Device(_) => texts::devices_one_title(title),
            SignOutTarget::Others => texts::devices_others_title().to_owned(),
        };
        s.sign_out = Some(SignOutDialog::new(target, title));
    }
}

/// The password dialog of a sign-out from the device list.
struct SignOutDialog {
    target: SignOutTarget,
    title: String,
    value: String,
    errors: FormErrors,
    /// The API wants a fresh sign-in first: "Mit … bestätigen".
    reauth: bool,
    confirm: Option<Flow>,
    /// What the request on its way sent.
    sent: Option<String>,
}

impl SignOutDialog {
    fn new(target: SignOutTarget, title: String) -> Self {
        Self {
            target,
            title,
            value: String::new(),
            errors: FormErrors::default(),
            reauth: false,
            confirm: None,
            sent: None,
        }
    }
}

/// `SignOutDialog`: the current password, or for an account without one
/// nothing to type, but the API may first want a fresh sign-in through the
/// provider. A wrong password stays here; any other failure closes it and
/// goes to the row.
fn sign_out_dialog(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let Some(dialog) = &mut s.sign_out else {
        return;
    };
    let ctx = ui.ctx().clone();
    // Until the methods are known, ask for the password as before sign-in.
    let methods = s.sign_in.methods.as_ref();
    let has_password = methods.is_none_or(|m| m.password);
    let provider = methods.and_then(sign_in::sign_in_provider);
    let key = dialog.target.op_key();
    let pending = dialog.sent.is_some() && op_pending(app, &key);
    // Answers.
    if dialog.sent.is_some()
        && let Some(result) = settled(app, &key)
    {
        let sent = dialog.sent.take().unwrap_or_default();
        match result {
            Ok(()) => {
                s.sign_out = None;
                return;
            }
            Err(e) => {
                let failure = Failure::from_api(&e);
                if failure.code == "reauth_required" {
                    dialog.errors = FormErrors::default();
                    dialog.reauth = true;
                } else if fails_in_dialog(&failure.code) {
                    dialog.errors.from_failure(&failure, &["current_password"]);
                } else {
                    s.failed.insert(dialog.target, sent);
                    s.sign_out = None;
                    return;
                }
            }
        }
    }
    if let Some(result) = poll_flow(&mut dialog.confirm) {
        match result {
            Ok(done) => {
                if signed_in_afresh(app, done) {
                    dialog.reauth = false;
                    dialog.errors = FormErrors::default();
                }
            }
            Err(error) => oidc::fail(&mut dialog.errors, &error, &["current_password"]),
        }
    }
    let confirm_label = dialog.confirm.as_ref().map(Flow::label);
    let title = dialog.title.clone();
    let mut confirm = false;
    let output = Modal::new("sign-out-devices", &title)
        .dirty(!dialog.value.is_empty())
        .show(
            &ctx,
            |ui| {
                let mut submitted = false;
                if has_password {
                    let input = TextField::new("sign_out_current_password", &mut dialog.value)
                        .label(settings_texts::security_current_password())
                        .hint(Some(texts::devices_confirm_password()))
                        .password()
                        .autofocus(true)
                        .error(dialog.errors.field("current_password"))
                        .show(ui);
                    if input.response.changed() {
                        dialog.errors.clear_field("current_password");
                    }
                    submitted = input.submitted;
                    ui.add_space(20.0);
                }
                if dialog.reauth {
                    confirm = reauth_note(ui, provider.as_ref(), confirm_label.as_deref());
                    ui.add_space(20.0);
                }
                dialog_error(ui, &dialog.errors);
                let mut out = (false, false);
                crate::widgets::modal::footer(ui, |ui| {
                    out.1 = ui
                        .add(
                            Button::new(texts::devices_sign_out())
                                .danger()
                                .needs(!has_password || filled(&[&dialog.value]))
                                .pending(pending.then_some(texts::devices_signing_out())),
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
        s.sign_out = None;
        return;
    }
    if confirm && dialog.confirm.is_none() && provider.is_some() {
        dialog.errors = FormErrors::default();
        dialog.confirm = confirm_flow(&ctx, app, provider.as_ref());
    }
    if submit && !pending {
        if has_password && dialog.value.is_empty() {
            dialog.errors.set_fields(vec![(
                "current_password",
                field_message("current_password", "required"),
            )]);
        } else {
            dialog.errors = FormErrors::default();
            let confirmation = if has_password {
                dialog.value.clone()
            } else {
                String::new()
            };
            dialog.sent = Some(confirmation.clone());
            dialog.target.send(app, confirmation);
        }
    }
    dialog.errors.focus = None;
    // An answer arrives without input; the window looks again.
    if pending || dialog.sent.is_some() || dialog.confirm.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use gelabber_i18n::{Locale, on_this_thread};

    fn session(client: DeviceClient, os: DeviceOs, current: bool, days: i64) -> DeviceSession {
        let now = Utc::now();
        DeviceSession {
            id: uuid::Uuid::from_u128(1),
            client,
            os,
            version: None,
            created_at: now,
            last_used_at: now - chrono::Duration::days(days),
            current,
            new: false,
        }
    }

    #[test]
    fn device_labels_in_both_languages() {
        let _de = on_this_thread(Locale::De);
        let label = device_label;
        use {DeviceClient as Client, DeviceOs as Os};
        for (client, os, version, text) in [
            (
                Client::Desktop,
                Os::Linux,
                Some("0.22"),
                "Gelabber 0.22 für Linux",
            ),
            (
                Client::Firefox,
                Os::Windows,
                Some("133"),
                "Firefox 133 unter Windows",
            ),
            (Client::Firefox, Os::Windows, None, "Firefox unter Windows"),
            (Client::Browser, Os::Android, None, "Browser unter Android"),
            (Client::Safari, Os::Other, Some("18"), "Safari 18"),
            (Client::Desktop, Os::Other, None, "Gelabber"),
            (Client::Unknown, Os::Linux, None, "Unbekanntes Gerät"),
        ] {
            assert_eq!(label(client, os, version), text);
        }
        drop(_de);
        let _en = on_this_thread(Locale::En);
        for (client, os, version, text) in [
            (Client::Edge, Os::Macos, Some("131"), "Edge 131 on macOS"),
            (
                Client::Desktop,
                Os::Windows,
                Some("0.22"),
                "Gelabber 0.22 for Windows",
            ),
            (Client::Unknown, Os::Ios, None, "Unknown device"),
        ] {
            assert_eq!(label(client, os, version), text);
        }
    }

    /// The last use before the date of the sign-in, the local day; the
    /// device in use has only that.
    #[test]
    fn a_devices_line_says_when_it_signed_in() {
        let noon = |day| {
            Local
                .with_ymd_and_hms(2026, 5, day, 12, 0, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        let mut s = session(DeviceClient::Firefox, DeviceOs::Linux, false, 0);
        (s.created_at, s.last_used_at) = (noon(3), noon(10));
        let _de = on_this_thread(Locale::De);
        assert_eq!(
            session_line(&s, noon(11)),
            "Zuletzt aktiv: gestern, angemeldet am 3. Mai 2026"
        );
        s.current = true;
        assert_eq!(session_line(&s, noon(11)), "Angemeldet am 3. Mai 2026");
        s.current = false;
        drop(_de);
        let _en = on_this_thread(Locale::En);
        assert_eq!(
            session_line(&s, noon(11)),
            "Last active: yesterday, signed in 3 May 2026"
        );
    }

    #[test]
    fn last_active_names_the_day() {
        let _de = on_this_thread(Locale::De);
        // Noon keeps a day's distance a calendar day in any zone.
        let now = Local::now()
            .date_naive()
            .and_hms_opt(12, 0, 0)
            .and_then(|t| t.and_local_timezone(Local).single())
            .map(|t| t.with_timezone(&Utc))
            .unwrap_or_else(Utc::now);
        let at = |days| {
            let mut s = session(DeviceClient::Chrome, DeviceOs::Linux, false, 0);
            s.last_used_at = now - chrono::Duration::days(days);
            last_active(&s, now)
        };
        assert_eq!(at(0), "heute");
        assert_eq!(at(1), "gestern");
        assert_eq!(at(12), "vor 12 Tagen");
        drop(_de);
        let _en = on_this_thread(Locale::En);
        assert_eq!(at(1), "yesterday");
        assert_eq!(at(2), "2 days ago");
    }
}
