//! Einstellungen → Sicherheit (pages/SecurityArea.tsx): "Angemeldet als"
//! (email.rs, GEL-273), the section "Anmeldung" (sign_in.rs, #518),
//! "Angemeldete Geräte" with one row per signed-in device and "Alle anderen
//! Geräte abmelden" (GEL-139) and "Gerät anmelden" (device_approval.rs,
//! GEL-266), "Uploads" with today's uploads against the
//! daily limit (GEL-227), and "Kontodaten" with the data export and
//! deleting the account (#519). Every row is a settings action row
//! (controls.rs `action_row`).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Local, Utc};
use egui::{Sense, Ui, Vec2, vec2};
use gelabber_client::{
    AccountClosed, ApiError, AuthProvider, DeleteConfirmation, Deletion, DeletionTerms,
    DeviceClient, DeviceOs, DeviceSession, DownloadError, EXPORT_POLL, ExportFailure,
    ExportOptions, ExportState, ExportStatus, ExportView, OpState, OwnedServer, Role, User,
};
use gelabber_i18n::{
    account as texts, common, intl, server_settings as server_texts, settings as settings_texts,
};
use uuid::Uuid;

use super::controls::{self, RowButton, Status, action_row, action_row_badged, action_row_buttons};
use super::sign_in::{
    self, SignInState, confirm_flow, dialog_error, reauth_note, signed_in_afresh,
};
use super::two_factor::StepUpCode;
use super::{op_pending, settled};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, failure_message, field_message, format_day};
use crate::screens::auth::oidc::{self, Flow, poll_flow};
use crate::screens::server_settings::transfer;
use crate::screens::shell::overlays::confirm::check_row;
use crate::screens::shell::overlays::notify;
use crate::task::Pending;
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, ButtonVariant, Modal, TextField};

/// The area's state, per signed-in account and visit.
#[derive(Default)]
pub struct SecurityState {
    /// "Anmeldung": the password and the providers (#518).
    pub sign_in: SignInState,
    /// "Angemeldet als" and changing the address (GEL-273).
    email: super::email::EmailRow,
    started: bool,
    /// The error line of this device's row when signing out here failed.
    here_status: Status,
    /// The password dialog before other devices are signed out.
    sign_out: Option<SignOutDialog>,
    /// Sign-outs that failed for another reason than the confirmation, with
    /// what they sent: the row says the devices are still signed in, and
    /// "Erneut versuchen" sends it again.
    failed: HashMap<SignOutTarget, String>,
    /// Retries on their way.
    retrying: HashSet<SignOutTarget>,
    export: ExportRow,
    /// The open dialog of "Konto deaktivieren" or "Konto löschen".
    closing: Option<CloseDialog>,
    /// "Gerät anmelden" (GEL-266).
    device_approval: super::device_approval::DeviceApproval,
}

#[derive(Default)]
struct ExportRow {
    status: Status,
    requesting: bool,
    /// When the export was last asked for (egui time), for the polling.
    read_at: f64,
    /// The dialog's choice while it is open (GEL-331).
    choosing: Option<ExportOptions>,
}

/// Settings area "Sicherheit".
pub fn area(ui: &mut Ui, app: &mut AppCtx, user: &User, s: &mut SecurityState) {
    if !s.started {
        s.started = true;
        app.client.load_devices();
        app.client.load_export();
        app.client.load_upload_quota();
        s.export.read_at = ui.input(|i| i.time);
    }
    if super::email::line(ui, app, &mut s.email, user, s.sign_in.methods.as_ref()) {
        s.sign_in.reload(app);
    }
    sign_in::section(ui, app, &mut s.sign_in);
    devices(ui, app, s);
    upload_quota(ui, app);
    account_data(ui, app, s);
}

/// A `.settings-hint` paragraph that screen readers read out.
fn announced_hint(ui: &mut Ui, s: &str, color: egui::Color32) {
    let width = ui.available_width();
    let rect = controls::paragraph(ui, s, controls::HINT, color, width);
    let response = ui.interact(rect, ui.make_persistent_id(("hint", s)), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, s);
}

/// `.settings-action-section`: 24px above, the title, 4px, a hint with
/// 8px under it if there is one, the list's top hairline.
fn section_heading(ui: &mut Ui, title: &str, hint: Option<&str>, id: &str) {
    let theme = Theme::of(ui.ctx());
    ui.add_space(24.0);
    let top = ui.cursor().min;
    controls::paint(ui, top, title, text::TITLE_SM, theme.c.text);
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), text::TITLE_SM.line_px()),
        Sense::hover(),
    );
    let heading = ui.interact(rect, ui.scope_id().with(id), Sense::hover());
    crate::widgets::announce(&heading, egui::Role::Heading, title);
    ui.add_space(4.0);
    if let Some(hint) = hint {
        announced_hint(ui, hint, theme.c.muted);
        ui.add_space(8.0);
    }
    let width = ui.available_width();
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        ui.cursor().min.x..=ui.cursor().min.x + width,
        ui.cursor().min.y,
    );
    ui.add_space(1.0);
}

/// `.settings-action-list__state`: a load error or skeleton rows in a
/// row's place, padding 8 and the hairline under it.
fn state_cell(ui: &mut Ui, message: &str, failed: bool, pending: bool, rows: usize) -> bool {
    let theme = Theme::of(ui.ctx());
    ui.add_space(8.0);
    let retry = if failed {
        crate::widgets::load_error(ui, message, pending) && !pending
    } else {
        crate::widgets::skeleton::rows(ui, rows);
        false
    };
    ui.add_space(8.0);
    let width = ui.available_width();
    let y = ui.cursor().min.y;
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        ui.cursor().min.x..=ui.cursor().min.x + width,
        y,
    );
    ui.add_space(1.0);
    retry
}

// -------------------------------------------------------------- devices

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

/// `sessionLine`: "Angemeldet am 3. Mai 2026 · Zuletzt aktiv: gestern". Two
/// sessions of one browser differ in the first date.
pub fn session_line(session: &DeviceSession, now: DateTime<Utc>) -> String {
    format!(
        "{} · {}",
        texts::devices_signed_in(&format_day(session.created_at)),
        last_active(session, now)
    )
}

/// `lastActiveLabel`: the API's time is right to an hour at most, so only
/// the local calendar day is named; this device is "gerade eben".
pub fn last_active(session: &DeviceSession, now: DateTime<Utc>) -> String {
    let when = if session.current {
        texts::devices_last_active_now().to_owned()
    } else {
        let day = |at: DateTime<Utc>| at.with_timezone(&Local).date_naive();
        match (day(now) - day(session.last_used_at)).num_days() {
            ..=0 => texts::devices_last_active_today().to_owned(),
            1 => texts::devices_last_active_yesterday().to_owned(),
            n => texts::devices_last_active_days_ago(n as u64),
        }
    };
    texts::devices_last_active(&when)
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

/// `DevicesSection`: a hint for a device nobody knows, one row per session
/// in the API's order, then "Alle anderen Geräte abmelden" once the list
/// has another device.
fn devices(ui: &mut Ui, app: &mut AppCtx, s: &mut SecurityState) {
    section_heading(
        ui,
        texts::devices_title(),
        Some(texts::devices_unknown_hint()),
        "devices-heading",
    );
    let (list, op) = app
        .client
        .with_state(|st| (st.devices.clone(), st.op("devices").cloned()));
    // Answers of the retries from a row.
    for target in s.retrying.clone() {
        if let Some(result) = settled(app, &target.op_key()) {
            s.retrying.remove(&target);
            match result {
                Ok(()) => {
                    s.failed.remove(&target);
                }
                // The password no longer holds (or a fresh sign-in is due):
                // ask again.
                Err(e) if fails_in_dialog(&Failure::from_api(&e).code) => {
                    s.failed.remove(&target);
                    s.sign_out = Some(SignOutDialog::new(target, dialog_title(target, &list)));
                }
                Err(_) => {}
            }
        }
    }
    match &list {
        Some(list) => {
            let now = Utc::now();
            for session in list {
                device_row(ui, app, s, session, now);
            }
            if list.iter().any(|session| !session.current) {
                sign_out_row(
                    ui,
                    app,
                    s,
                    SignOutTarget::Others,
                    texts::devices_others(),
                    &[],
                    texts::devices_others_hint(),
                );
            }
        }
        None => {
            let failed = matches!(op, Some(OpState::Failed(_)));
            let pending = matches!(op, Some(OpState::Pending));
            if state_cell(ui, texts::devices_load_failed(), failed, pending, 3) {
                app.client.load_devices();
            }
        }
    }
    super::device_approval::row(ui, app, &mut s.device_approval);
    sign_out_dialog(ui, app, s);
}

fn dialog_title(target: SignOutTarget, list: &Option<Vec<DeviceSession>>) -> String {
    match target {
        SignOutTarget::Others => texts::devices_others().to_owned(),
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

fn device_row(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut SecurityState,
    session: &DeviceSession,
    now: DateTime<Utc>,
) {
    let label = session_label(session);
    let hint = session_line(session, now);
    // "Neu": the sign-in the owner was mailed about (GEL-254).
    let mut badges = Vec::new();
    if session.current {
        badges.push(texts::devices_current());
    }
    if session.new {
        badges.push(texts::devices_new());
    }
    if !session.current {
        ui.push_id(("device", session.id), |ui| {
            sign_out_row(
                ui,
                app,
                s,
                SignOutTarget::Device(session.id),
                &label,
                &badges,
                &hint,
            );
        });
        return;
    }
    let status = s.here_status.current(ui);
    let clicked = ui
        .push_id(("device", session.id), |ui| {
            action_row_badged(
                ui,
                &label,
                &badges,
                &hint,
                status.as_ref().map(|(m, t)| (m.as_str(), *t)),
                Some(RowButton::new(texts::devices_sign_out())),
            )
        })
        .inner;
    if clicked {
        s.here_status.clear();
        // As the user panel does, question included.
        crate::screens::shell::user_panel::log_out(ui.ctx(), app);
    }
}

/// `SignOutRow`: another device, or "Alle anderen Geräte abmelden". The
/// button opens the password dialog; after a failure on the row it is
/// "Erneut versuchen" and sends the same confirmation again.
fn sign_out_row(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut SecurityState,
    target: SignOutTarget,
    title: &str,
    badges: &[&str],
    hint: &str,
) {
    let failed = s.failed.contains_key(&target);
    let pending = s.retrying.contains(&target) && op_pending(app, &target.op_key());
    let (label, failure) = match target {
        SignOutTarget::Device(_) => (texts::devices_sign_out(), texts::devices_one_failed()),
        SignOutTarget::Others => (texts::devices_others(), texts::devices_others_failed()),
    };
    let mut button = RowButton::new(if failed { common::try_again() } else { label })
        .pending(pending.then_some(texts::devices_signing_out()));
    if target == SignOutTarget::Others {
        button = button.variant(ButtonVariant::DangerOutline);
    }
    let status = failed.then_some((failure, crate::widgets::StatusTone::Error));
    if !action_row_badged(ui, title, badges, hint, status, Some(button)) || pending {
        return;
    }
    if let Some(confirmation) = s.failed.get(&target).cloned() {
        s.retrying.insert(target);
        target.send(app, confirmation);
    } else {
        let title = match target {
            SignOutTarget::Device(_) => texts::devices_one_title(title),
            SignOutTarget::Others => title.to_owned(),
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
fn sign_out_dialog(ui: &mut Ui, app: &mut AppCtx, s: &mut SecurityState) {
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
    let submit_label = match dialog.target {
        SignOutTarget::Device(_) => texts::devices_sign_out(),
        SignOutTarget::Others => texts::devices_others(),
    };
    let lead = (dialog.target == SignOutTarget::Others).then(texts::devices_others_hint);
    let title = dialog.title.clone();
    let mut confirm = false;
    let output = Modal::new("sign-out-devices", &title)
        .dirty(!dialog.value.is_empty())
        .show(
            &ctx,
            |ui| {
                let theme = Theme::of(ui.ctx());
                if let Some(lead) = lead {
                    announced_hint(ui, lead, theme.c.muted);
                    ui.add_space(20.0);
                }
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
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 36.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        out.1 = ui
                            .add(
                                Button::new(submit_label)
                                    .danger()
                                    .pending(pending.then_some(texts::devices_signing_out())),
                            )
                            .clicked();
                        out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
                    },
                );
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

// ---------------------------------------------------------- upload quota

/// `UploadQuotaSection` (GEL-227): today's uploads against the daily limit,
/// and that deleting files does not give any of it back.
fn upload_quota(ui: &mut Ui, app: &mut AppCtx) {
    let (quota, op) = app
        .client
        .with_state(|st| (st.upload_quota.clone(), st.op("upload_quota").cloned()));
    section_heading(
        ui,
        settings_texts::upload_quota_title(),
        None,
        "upload-quota-heading",
    );
    let Some(quota) = quota else {
        let failed = matches!(op, Some(OpState::Failed(_)));
        let pending = matches!(op, Some(OpState::Pending));
        if state_cell(
            ui,
            settings_texts::upload_quota_load_failed(),
            failed,
            pending,
            1,
        ) {
            app.client.load_upload_quota();
        }
        return;
    };
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    ui.add_space(8.0);
    let line = crate::rules::upload_quota_line(&quota);
    let rect = controls::paragraph(ui, &line, text::UI, theme.c.text, width);
    let response = ui.interact(rect, ui.scope_id().with("upload-quota"), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, &line);
    announced_hint(ui, settings_texts::upload_quota_kept(), theme.c.muted);
    ui.add_space(8.0);
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        ui.cursor().min.x..=ui.cursor().min.x + width,
        ui.cursor().min.y,
    );
    ui.add_space(1.0);
}

// --------------------------------------------------------- account data

/// `AccountDataSection`: the data export, deactivating (GEL-287) and
/// deleting the account.
fn account_data(ui: &mut Ui, app: &mut AppCtx, s: &mut SecurityState) {
    section_heading(ui, texts::data_title(), None, "account-data-heading");
    export_row(ui, app, &mut s.export);
    close_rows(ui, app, s);
}

/// The button that asks for an export, or `Building` while one is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportAsk {
    Request,
    Retry,
    New,
    Building,
}

/// The export row's hint and buttons (`ExportRowState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRowView {
    pub hint: String,
    /// `None` while the ready export is too young to be replaced.
    pub ask: Option<ExportAsk>,
    pub download: bool,
}

/// `exportRow`: the row for an export state at `now`, the server's time.
pub fn export_row_for(status: &ExportStatus, now: DateTime<Utc>) -> ExportRowView {
    let asks = |hint: String, ask: ExportAsk| ExportRowView {
        hint,
        ask: Some(ask),
        download: false,
    };
    let mail = texts::export_hint_mail();
    let Some(view) = status.export.as_ref() else {
        let second = if status.mail {
            mail
        } else {
            texts::export_hint_no_mail()
        };
        let hint = format!("{} {second}", texts::export_hint_none());
        return asks(hint, ExportAsk::Request);
    };
    match view.state {
        ExportState::Pending | ExportState::Running => {
            let building = texts::export_hint_building();
            let hint = if status.mail {
                format!("{building} {mail}")
            } else {
                building.to_owned()
            };
            asks(hint, ExportAsk::Building)
        }
        ExportState::Ready => {
            let date = view.expires_at.map(format_day).unwrap_or_default();
            let size = crate::rules::format_size(view.size_bytes.unwrap_or(0));
            let ready = texts::export_hint_ready(&date, &size);
            let (hint, ask) = match view.can_request_at {
                Some(at) if at <= now => (ready, Some(ExportAsk::New)),
                Some(at) => {
                    let next = texts::export_hint_next(
                        &format_day(at),
                        &crate::screens::chat::time::format_clock(at),
                    );
                    (format!("{ready} {next}"), None)
                }
                // A server before v0.22 does not say when (remove in v0.23).
                None => (ready, None),
            };
            ExportRowView {
                hint,
                ask,
                download: true,
            }
        }
        ExportState::Failed => asks(failure_hint(status, view), ExportAsk::Retry),
    }
}

/// `failureHint`: why the export failed, with the way out.
fn failure_hint(status: &ExportStatus, view: &ExportView) -> String {
    match (view.failure, status.max_bytes) {
        (Some(ExportFailure::TooLarge), Some(max)) => {
            let size = crate::rules::format_quota_bytes(max);
            if view.options.files {
                texts::export_hint_too_large(&size)
            } else {
                texts::export_hint_too_large_without_files(&size)
            }
        }
        _ => texts::export_hint_failed().to_owned(),
    }
}

/// `exportRequestError`: a younger ready export (429) says when the next
/// one can be asked for; anything else is the standard error line.
pub fn export_request_error(error: &ApiError) -> String {
    let failure = Failure::from_api(error);
    if failure.code == "rate_limited"
        && let Some(seconds) = failure.retry_after
    {
        let when = if seconds < 60.0 {
            intl::format_relative(seconds.ceil() as i64, intl::Unit::Second)
        } else if seconds < 3600.0 {
            intl::format_relative((seconds / 60.0).ceil() as i64, intl::Unit::Minute)
        } else {
            intl::format_relative((seconds / 3600.0).ceil() as i64, intl::Unit::Hour)
        };
        return texts::export_too_soon(&when);
    }
    failure_message(&failure, chrono::Utc::now())
}

/// The outcome of "Herunterladen" as a toast, wherever the person is by
/// then: saved, the server's or the connection's failure, or the file on
/// this device that could not be written (as `files::save` words it).
fn export_saved(ctx: &egui::Context, path: &str, result: Result<(), DownloadError>) {
    match result {
        Ok(()) => {
            crate::platform::files::notice(ctx, gelabber_i18n::app::file_saved_to(path), false)
        }
        Err(DownloadError::File(e)) => {
            tracing::warn!("export download: {e}");
            crate::platform::files::notice(ctx, gelabber_i18n::app::file_not_saved(&e), true);
        }
        Err(DownloadError::Api(e)) => {
            tracing::warn!("export download: {e}");
            if let Some(text) = crate::toasts::error_text(&e) {
                crate::platform::files::notice(
                    ctx,
                    gelabber_i18n::chat::attachment_download_failed(&text),
                    true,
                );
            }
        }
    }
}

/// "Daten exportieren": its hint and buttons follow the export's state.
fn export_row(ui: &mut Ui, app: &mut AppCtx, row: &mut ExportRow) {
    let ctx = ui.ctx().clone();
    let now = ui.input(|i| i.time);
    let (export, op) = app
        .client
        .with_state(|st| (st.export.clone(), st.op("export").cloned()));
    if row.requesting
        && let Some(result) = settled(app, "request_export")
    {
        row.requesting = false;
        row.choosing = None;
        if let Err(e) = result {
            // Another device asked already, or the archive is younger than
            // a day: the row is out of date.
            if matches!(e.code(), "export_pending" | "rate_limited") {
                app.client.load_export();
                row.read_at = now;
            }
            row.status.error(ui, export_request_error(&e));
        } else {
            row.read_at = now;
        }
    }
    let Some(export) = export else {
        let failed = matches!(op, Some(OpState::Failed(_)));
        let pending = matches!(op, Some(OpState::Pending));
        if state_cell(ui, texts::export_load_failed(), failed, pending, 1) {
            app.client.load_export();
            row.read_at = now;
        }
        return;
    };
    // While it is being built it is read again every 10 s, while shown.
    if export.building() {
        let due = row.read_at + EXPORT_POLL.as_secs_f64();
        if now >= due {
            if !matches!(op, Some(OpState::Pending)) {
                app.client.load_export();
            }
            row.read_at = now;
            ctx.request_repaint_after(EXPORT_POLL);
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(due - now));
        }
    }
    let clock = app.client.http().server_now();
    let view = export_row_for(&export, clock);
    // An open page offers the next export once the day is over.
    if let Some(at) = export.export.as_ref().and_then(|e| e.can_request_at)
        && let Ok(wait) = (at - clock).to_std()
    {
        ctx.request_repaint_after(wait);
    }
    let mut buttons = Vec::new();
    if let Some(ask) = view.ask {
        let label = match ask {
            ExportAsk::Request => texts::export_request(),
            ExportAsk::Retry => texts::export_retry(),
            ExportAsk::New => texts::export_new(),
            ExportAsk::Building => texts::export_building(),
        };
        buttons.push(
            RowButton::new(label)
                .disabled(ask == ExportAsk::Building)
                .pending(row.requesting.then_some(texts::export_building())),
        );
    }
    if view.download {
        // One download at a time: its outcome comes as a toast.
        buttons.push(
            RowButton::new(texts::export_download())
                .variant(ButtonVariant::Primary)
                .disabled(op_pending(app, "export_download")),
        );
    }
    let status = row.status.current(ui);
    let clicked = action_row_buttons(
        ui,
        texts::export_title(),
        &[],
        &view.hint,
        status.as_ref().map(|(m, t)| (m.as_str(), *t)),
        &buttons,
    );
    match clicked {
        // The download is the last button.
        Some(index) if view.download && index + 1 == buttons.len() => download(&ctx, app, &export),
        Some(_) if !row.requesting => {
            row.status.clear();
            if export.takes_options() {
                row.choosing = Some(ExportOptions::default());
            } else {
                row.requesting = true;
                app.client.request_export(ExportOptions::default());
            }
        }
        _ => {}
    }
    export_dialog(&ctx, app, row, view.download);
}

/// "Herunterladen": asks where to, then streams the archive there.
fn download(ctx: &egui::Context, app: &AppCtx, export: &ExportStatus) {
    let name = export
        .export
        .as_ref()
        .map(|v| v.file_name())
        .unwrap_or_default();
    let client = app.client.clone();
    let toast = ctx.clone();
    crate::platform::files::save_to(
        ctx,
        gelabber_i18n::chat::attachment_save_title(),
        &name,
        move |path| {
            let shown = path.display().to_string();
            client.download_export(path, move |result| {
                export_saved(&toast, &shown, result);
            });
        },
    );
}

/// `ExportDialog` (GEL-331): what the archive contains, everything at
/// first. `replaces` says that the ready archive goes with the request.
fn export_dialog(ctx: &egui::Context, app: &AppCtx, row: &mut ExportRow, replaces: bool) {
    let Some(options) = &mut row.choosing else {
        return;
    };
    let pending = row.requesting;
    let output = Modal::new("request-export", texts::export_request()).show(
        ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let c = Theme::of(ui.ctx()).c;
            announced_hint(ui, texts::export_dialog_lead(), c.muted);
            for (id, label, value) in [
                (
                    "export-account",
                    texts::export_part_account(),
                    &mut options.account,
                ),
                (
                    "export-messages",
                    texts::export_part_messages(),
                    &mut options.messages,
                ),
                (
                    "export-files",
                    texts::export_part_files(),
                    &mut options.files,
                ),
                (
                    "export-servers",
                    texts::export_part_servers(),
                    &mut options.servers,
                ),
            ] {
                // `.ui-choice-row`: 36px tall.
                ui.add_space(7.5);
                check_row(ui, id, label, value, false);
                ui.add_space(7.5);
            }
            if replaces {
                ui.add_space(20.0);
                announced_hint(ui, texts::export_dialog_replaces(), c.muted);
            }
            ui.add_space(20.0);
            let mut out = (false, false);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    out.1 = ui
                        .add(
                            Button::new(texts::export_request())
                                .primary()
                                .disabled(options.is_empty())
                                .pending(pending.then_some(texts::export_building())),
                        )
                        .clicked();
                    out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
                },
            );
            out
        },
        None,
    );
    let (cancel, submit) = output.inner;
    if submit && !pending && !options.is_empty() {
        row.requesting = true;
        app.client.request_export(*options);
    } else if cancel || output.close_requested {
        row.choosing = None;
    }
    // An answer arrives without input; the window looks again.
    if row.requesting {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

// ---------------------------------------------------- deactivate, delete

/// The texts of deactivating or deleting the account; the password, the
/// address and a fresh sign-in read the same for both.
struct Closing {
    title: &'static str,
    hint: &'static str,
    owned_lead: &'static str,
    confirm_title: &'static str,
    /// "Exportiere deine Daten vorher …": deleting only.
    export_hint: Option<&'static str>,
    submit: &'static str,
    submitting: &'static str,
}

impl Closing {
    fn of(closed: AccountClosed) -> Self {
        match closed {
            AccountClosed::Deactivated => Self {
                title: texts::deactivate_title(),
                hint: texts::deactivate_hint(),
                owned_lead: texts::deactivate_owned_lead(),
                confirm_title: texts::deactivate_confirm_title(),
                export_hint: None,
                submit: texts::deactivate_submit(),
                submitting: texts::deactivate_deactivating(),
            },
            AccountClosed::Deleted => Self {
                title: texts::delete_title(),
                hint: texts::delete_hint(),
                owned_lead: texts::delete_owned_lead(),
                confirm_title: texts::delete_confirm_title(),
                export_hint: Some(texts::delete_confirm_export_hint()),
                submit: texts::delete_title(),
                submitting: texts::delete_deleting(),
            },
        }
    }
}

/// What `GET /api/me/deletion` said, for a deletion (GEL-291).
enum Grace {
    Asking(Pending<Result<DeletionTerms, ApiError>>),
    Known(DeletionTerms),
    /// No answer: a v0.21 server, which has no grace period and keeps no
    /// messages (remove in v0.23), or a failed read; the dialog says
    /// everything goes at once, as such a server does.
    Unknown,
}

impl Grace {
    fn ask(app: &AppCtx) -> Self {
        let http = app.client.http().clone();
        Self::Asking(Pending::spawn(app.client, async move {
            http.deletion_terms().await
        }))
    }

    /// Takes the answer once it is in.
    fn poll(&mut self) {
        if let Self::Asking(pending) = self
            && let Some(answer) = pending.take()
        {
            *self = answer.map_or(Self::Unknown, Self::Known);
        }
    }

    /// The confirmation's lead; `None` until the terms are known.
    fn lead(&self) -> Option<String> {
        match self {
            Self::Asking(_) => None,
            Self::Known(terms) => Some(match terms.due_at.filter(|_| terms.grace_days > 0) {
                Some(due) => texts::delete_confirm_lead_grace(&format_day(due)),
                None => texts::delete_confirm_lead_now().to_owned(),
            }),
            Self::Unknown => Some(texts::delete_confirm_lead().to_owned()),
        }
    }

    /// The deletion as sent with `keep_messages` chosen; a server without
    /// the choice deletes the messages, and the dialog said so.
    fn deletion(&self, keep_messages: bool) -> Deletion {
        match self {
            Self::Known(terms) => Deletion {
                keep_messages,
                due: terms.due_at.filter(|_| terms.grace_days > 0),
            },
            Self::Asking(_) | Self::Unknown => Deletion {
                keep_messages: false,
                due: None,
            },
        }
    }
}

/// A step on one of the servers in the way of a deletion (GEL-291), drawn
/// in place of their list, which shows again without the server once it
/// is handed on or gone.
enum ServerStep {
    /// "Server übergeben", as in the server's settings.
    Transfer(Uuid, transfer::Dialog),
    /// "Server löschen" once its name is typed.
    Delete {
        server: OwnedServer,
        name: String,
        errors: FormErrors,
    },
}

struct CloseDialog {
    closed: AccountClosed,
    value: String,
    code: StepUpCode,
    errors: FormErrors,
    /// The servers of a `409 owns_servers`, which outranks the list.
    refused: Option<Vec<OwnedServer>>,
    /// The API wants a fresh sign-in first: "Mit … bestätigen".
    reauth: bool,
    confirm: Option<Flow>,
    /// Servers whose detail was asked for, for their member count.
    asked: HashSet<Uuid>,
    /// A deletion's grace period (GEL-291); `None` when deactivating.
    grace: Option<Grace>,
    /// A deletion keeps the messages for the others, without the name
    /// (GEL-291): the default.
    keep_messages: bool,
    /// The server a deletion's dialog is handing on or deleting.
    step: Option<ServerStep>,
    /// Servers handed on or deleted from this dialog.
    resolved: HashSet<Uuid>,
}

/// "Konto deaktivieren" above "Konto löschen", and the dialog of the one
/// clicked.
fn close_rows(ui: &mut Ui, app: &mut AppCtx, s: &mut SecurityState) {
    for closed in [AccountClosed::Deactivated, AccountClosed::Deleted] {
        let texts = Closing::of(closed);
        let clicked = ui
            .push_id(closed.op_key(), |ui| {
                action_row(
                    ui,
                    texts.title,
                    texts.hint,
                    None,
                    Some(RowButton::new(texts.title).variant(ButtonVariant::DangerOutline)),
                )
            })
            .inner;
        if clicked {
            s.closing = Some(CloseDialog {
                closed,
                value: String::new(),
                code: StepUpCode::new(s.sign_in.methods.as_ref()),
                errors: FormErrors::default(),
                refused: None,
                reauth: false,
                confirm: None,
                asked: HashSet::new(),
                grace: (closed == AccountClosed::Deleted).then(|| Grace::ask(app)),
                keep_messages: true,
                step: None,
                resolved: HashSet::new(),
            });
        }
    }
    let Some(dialog) = &mut s.closing else {
        return;
    };
    if let Some(grace) = &mut dialog.grace {
        grace.poll();
    }
    // Until the methods are known, ask for the password as before sign-in.
    let methods = s.sign_in.methods.as_ref();
    let has_password = methods.is_none_or(|m| m.password);
    let provider = methods.and_then(sign_in::sign_in_provider);
    let listed: Vec<OwnedServer> = app.client.with_state(|st| {
        st.servers
            .iter()
            .filter(|v| v.role == Role::Owner)
            .map(|v| OwnedServer {
                id: v.id,
                name: v.name.clone(),
                member_count: None,
            })
            .collect()
    });
    // Without the servers handed on or deleted here; once none is left,
    // on to the confirmation.
    let owned = dialog
        .refused
        .clone()
        .or_else(|| (!listed.is_empty()).then_some(listed))
        .map(|mut list| {
            list.retain(|server| !dialog.resolved.contains(&server.id));
            list
        })
        .filter(|list| !list.is_empty() || dialog.resolved.is_empty());
    let open = match (&mut dialog.step, owned) {
        (Some(_), _) => {
            server_step(ui, app, dialog);
            true
        }
        (None, Some(servers)) => owned_dialog(ui, app, dialog, &servers),
        (None, None) => confirm_dialog(ui, app, dialog, has_password, provider.as_ref()),
    };
    if !open {
        s.closing = None;
    }
}

/// While the account owns servers: them, and "Schließen". Deactivating
/// leads to each one's settings; deleting hands it on or deletes it here
/// (GEL-291). False once it closes.
fn owned_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    dialog: &mut CloseDialog,
    servers: &[OwnedServer],
) -> bool {
    let ctx = ui.ctx().clone();
    let deleting = dialog.closed == AccountClosed::Deleted;
    let mut go = None;
    let mut step = None;
    let mut close = false;
    let wording = Closing::of(dialog.closed);
    let output = Modal::new(("account-owned", dialog.closed.op_key()), wording.title).show(
        &ctx,
        |ui| {
            let theme = Theme::of(ui.ctx());
            let width = ui.available_width();
            controls::paragraph(ui, wording.owned_lead, controls::HINT, theme.c.muted, width);
            ui.add_space(20.0);
            crate::widgets::rule_h(
                ui.painter(),
                theme.c.border,
                ui.cursor().min.x..=ui.cursor().min.x + width,
                ui.cursor().min.y,
            );
            ui.add_space(1.0);
            for server in servers {
                // The list has no member count, and the transfer needs the
                // members; the server's own detail has both.
                // Its members, and whether anyone of them could take it.
                let detail = app.client.with_state(|st| {
                    st.detail(server.id)
                        .map(|d| (d.members.len() as u64, transfer::candidates(d).is_empty()))
                });
                let count = server
                    .member_count
                    .map(|n| n.max(0) as u64)
                    .or(detail.map(|(members, _)| members));
                if (count.is_none() || (deleting && detail.is_none()))
                    && dialog.asked.insert(server.id)
                {
                    app.client.refresh_server(server.id);
                }
                let hint = count.map(texts::delete_owned_members).unwrap_or_default();
                if !deleting {
                    let clicked = ui
                        .push_id(("owned", server.id), |ui| {
                            action_row(
                                ui,
                                &server.name,
                                &hint,
                                None,
                                Some(RowButton::new(texts::delete_owned_settings())),
                            )
                        })
                        .inner;
                    if clicked {
                        go = Some(server.id);
                    }
                    continue;
                }
                let nobody = detail.is_some_and(|(_, nobody)| nobody);
                let buttons = [
                    RowButton::new(server_texts::transfer_open())
                        .disabled_because(nobody.then(server_texts::transfer_no_member))
                        .disabled(detail.is_none() || nobody),
                    RowButton::new(server_texts::danger_delete())
                        .variant(ButtonVariant::DangerOutline),
                ];
                let clicked = ui
                    .push_id(("owned", server.id), |ui| {
                        controls::action_row_buttons(ui, &server.name, &[], &hint, None, &buttons)
                    })
                    .inner;
                match clicked {
                    Some(0) => {
                        step = Some(ServerStep::Transfer(server.id, transfer::Dialog::default()));
                    }
                    Some(_) => {
                        step = Some(ServerStep::Delete {
                            server: server.clone(),
                            name: String::new(),
                            errors: FormErrors::default(),
                        });
                    }
                    None => {}
                }
            }
            ui.add_space(20.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    close = ui.add(Button::new(common::close())).clicked();
                },
            );
        },
        None,
    );
    if let Some(id) = go {
        // The settings page goes to the section itself.
        app.nav
            .navigate(&format!("/s/{id}/settings#server-settings-gefahrenzone"));
        return false;
    }
    if step.is_some() {
        dialog.step = step;
        return true;
    }
    !(close || output.close_requested)
}

/// The open [`ServerStep`]; back to the list once it closes, without the
/// server when it was handed on or deleted.
fn server_step(ui: &mut Ui, app: &mut AppCtx, dialog: &mut CloseDialog) {
    let ctx = ui.ctx().clone();
    let open = match &mut dialog.step {
        None => return,
        Some(ServerStep::Transfer(id, transfer)) => {
            let detail = app.client.with_state(|st| st.detail(*id).cloned());
            // The row's button waits for the detail; a server gone since
            // has nothing to hand on.
            let open = detail.is_some_and(|detail| transfer.show(&ctx, app, &detail));
            if !open && transfer.transferred() {
                dialog.resolved.insert(*id);
            }
            open
        }
        Some(ServerStep::Delete {
            server,
            name,
            errors,
        }) => {
            let key = format!("delete_server:{}", server.id);
            let pending = op_pending(app, &key);
            match app.client.with_state(|st| st.op(&key).cloned()) {
                // A refusal is the toast's ("Server nicht gelöscht."); the
                // step stays for another try.
                Some(OpState::Done) => {
                    app.client.clear_op(&key);
                    dialog.resolved.insert(server.id);
                    dialog.step = None;
                    return;
                }
                _ => delete_server_dialog(&ctx, app, server, name, errors, pending),
            }
        }
    };
    if !open {
        dialog.step = None;
    }
}

/// "Server „…“ endgültig löschen?" with its name typed to confirm, as it
/// is the last step before a server and everything in it goes. False once
/// it closes without deleting.
fn delete_server_dialog(
    ctx: &egui::Context,
    app: &mut AppCtx,
    server: &OwnedServer,
    name: &mut String,
    errors: &mut FormErrors,
    pending: bool,
) -> bool {
    let title = server_texts::danger_delete_title(&server.name);
    let hint = texts::delete_owned_name_hint(&server.name);
    let output = Modal::new(("account-owned-delete", server.id), &title)
        .dirty(!name.is_empty())
        .show(
            ctx,
            |ui| {
                let theme = Theme::of(ui.ctx());
                let width = ui.available_width();
                controls::paragraph(
                    ui,
                    server_texts::danger_delete_message(),
                    controls::HINT,
                    theme.c.muted,
                    width,
                );
                ui.add_space(20.0);
                let input = TextField::new("delete_server_name", name)
                    .label(texts::delete_owned_name())
                    .hint(Some(&hint))
                    .autofocus(true)
                    .error(errors.field("name"))
                    .show(ui);
                if input.response.changed() {
                    errors.clear_field("name");
                }
                ui.add_space(20.0);
                let mut out = (false, false);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 36.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        out.1 = ui
                            .add(
                                Button::new(server_texts::danger_delete())
                                    .danger()
                                    .pending(pending.then_some(texts::delete_deleting())),
                            )
                            .clicked();
                        out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
                    },
                );
                (out.0, out.1 || input.submitted)
            },
            None,
        );
    let (cancel, submit) = output.inner;
    if (cancel || output.close_requested) && !pending {
        return false;
    }
    if submit && !pending {
        if name.trim() == server.name.trim() {
            *errors = FormErrors::default();
            crate::screens::shell::leave_server(ctx, app.client, server.id);
            app.client.delete_server(server.id);
        } else {
            errors.set_fields(vec![("name", texts::delete_owned_name_wrong().to_owned())]);
        }
    }
    errors.focus = None;
    if pending {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    true
}

/// "Konto deaktivieren?" or "Konto endgültig löschen?": the password, or
/// the address of an account without one; that path may first want a
/// fresh sign-in. A deletion says how long it waits and asks what becomes
/// of the messages (GEL-291). False once it closes.
fn confirm_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    dialog: &mut CloseDialog,
    has_password: bool,
    provider: Option<&AuthProvider>,
) -> bool {
    let ctx = ui.ctx().clone();
    let field = if has_password { "password" } else { "email" };
    let wording = Closing::of(dialog.closed);
    let key = dialog.closed.op_key();
    let pending = op_pending(app, key);
    // Answers.
    if let Some(Err(e)) = settled(app, key) {
        let failure = Failure::from_api(&e);
        dialog.code.note(&failure);
        if failure.code == "owns_servers" {
            dialog.errors = FormErrors::default();
            let servers = app.client.with_state(|st| st.owned_servers.clone());
            dialog.refused = Some(servers.unwrap_or_default());
            dialog.resolved.clear();
            return true;
        } else if failure.code == "reauth_required" {
            dialog.errors = FormErrors::default();
            dialog.reauth = true;
        } else if failure
            .fields
            .get("email")
            .is_some_and(|code| code != "required")
        {
            // Any refusal of the address but "required": not this one.
            dialog
                .errors
                .set_fields(vec![("email", texts::delete_email_wrong().to_owned())]);
        } else {
            dialog.errors.from_failure(&failure, &[field, "code"]);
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
            Err(error) => oidc::fail(&mut dialog.errors, &error, &[field]),
        }
    }
    let lead = match &dialog.grace {
        Some(grace) => grace.lead(),
        None => Some(texts::deactivate_confirm_lead().to_owned()),
    };
    // The terms first: the lead and the choice depend on them.
    let waiting = lead.is_none();
    let choose = matches!(dialog.grace, Some(Grace::Known(_)));
    let confirm_label = dialog.confirm.as_ref().map(Flow::label);
    let mut confirm = false;
    let output = Modal::new(("close-account", key), wording.confirm_title)
        .dirty(!dialog.value.is_empty() || dialog.code.is_dirty())
        .show(
            &ctx,
            |ui| {
                let theme = Theme::of(ui.ctx());
                let width = ui.available_width();
                if let Some(lead) = &lead {
                    controls::paragraph(ui, lead, controls::HINT, theme.c.muted, width);
                    ui.add_space(20.0);
                }
                if choose {
                    messages_choice(ui, &mut dialog.keep_messages);
                    ui.add_space(20.0);
                }
                if let Some(hint) = wording.export_hint {
                    controls::paragraph(ui, hint, controls::HINT, theme.c.muted, width);
                    ui.add_space(20.0);
                }
                let input = if has_password {
                    TextField::new("delete_password", &mut dialog.value)
                        .label(texts::delete_password())
                        .password()
                } else {
                    TextField::new("delete_email", &mut dialog.value)
                        .label(texts::delete_email())
                        .hint(Some(texts::delete_email_hint()))
                }
                .autofocus(true)
                .error(dialog.errors.field(field))
                .show(ui);
                if input.response.changed() {
                    dialog.errors.clear_field(field);
                }
                ui.add_space(20.0);
                let code = dialog.code.show(ui, &mut dialog.errors);
                if dialog.reauth {
                    confirm = reauth_note(ui, provider, confirm_label.as_deref());
                    ui.add_space(20.0);
                }
                dialog_error(ui, &dialog.errors);
                let mut out = (false, false);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 36.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        out.1 = ui
                            .add(
                                Button::new(wording.submit)
                                    .danger()
                                    .disabled(waiting)
                                    .pending(pending.then_some(wording.submitting)),
                            )
                            .clicked();
                        out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
                    },
                );
                (out.0, out.1 || input.submitted || code)
            },
            None,
        );
    let (cancel, submit) = output.inner;
    if cancel || output.close_requested {
        return false;
    }
    if confirm && dialog.confirm.is_none() && provider.is_some() {
        dialog.errors = FormErrors::default();
        dialog.confirm = confirm_flow(&ctx, app, provider);
    }
    // `submitDeletion`: an empty field sends nothing, a deletion on its
    // way is not sent twice; a password as typed, an address trimmed.
    if submit && !pending && !waiting {
        let email = dialog.value.trim();
        let empty = if has_password {
            dialog.value.is_empty()
        } else {
            email.is_empty()
        };
        let mut fields = Vec::new();
        if empty {
            fields.push((field, field_message(field, "required")));
        }
        fields.extend(dialog.code.missing());
        if !fields.is_empty() {
            dialog.errors.set_fields(fields);
        } else {
            dialog.errors = FormErrors::default();
            let confirmation = if has_password {
                DeleteConfirmation::Password(dialog.value.clone())
            } else {
                DeleteConfirmation::Email(email.to_owned())
            };
            let code = dialog.code.sent();
            match &dialog.grace {
                Some(grace) => {
                    let deletion = grace.deletion(dialog.keep_messages);
                    app.client.delete_account(confirmation, code, deletion);
                }
                None => app.client.deactivate_account(confirmation, code),
            }
        }
    }
    dialog.errors.focus = None;
    // An answer arrives without input; the window looks again.
    if pending || waiting || dialog.confirm.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    true
}

/// "Meine Nachrichten für andere behalten, ohne meinen Namen" or "Meine
/// Nachrichten auch löschen" (GEL-291).
fn messages_choice(ui: &mut Ui, keep: &mut bool) {
    let choices = [
        (true, texts::delete_messages_keep()),
        (false, texts::delete_messages_delete()),
    ];
    for (i, (value, label)) in choices.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(crate::theme::space::S2);
        }
        if notify::radio_card(ui, label, None, *keep == value, false) {
            *keep = value;
        }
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

    /// The date of the sign-in, the local day, before the last use.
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
            "Angemeldet am 3. Mai 2026 · Zuletzt aktiv: gestern"
        );
        drop(_de);
        let _en = on_this_thread(Locale::En);
        assert_eq!(
            session_line(&s, noon(11)),
            "Signed in 3 May 2026 · Last active: yesterday"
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
        let at = |current, days| {
            let mut s = session(DeviceClient::Chrome, DeviceOs::Linux, current, 0);
            s.last_used_at = now - chrono::Duration::days(days);
            last_active(&s, now)
        };
        assert_eq!(at(true, 3), "Zuletzt aktiv: gerade eben");
        assert_eq!(at(false, 0), "Zuletzt aktiv: heute");
        assert_eq!(at(false, 1), "Zuletzt aktiv: gestern");
        assert_eq!(at(false, 12), "Zuletzt aktiv: vor 12 Tagen");
        drop(_de);
        let _en = on_this_thread(Locale::En);
        assert_eq!(at(false, 1), "Last active: yesterday");
        assert_eq!(at(false, 2), "Last active: 2 days ago");
    }

    fn status(state: Option<ExportState>, mail: bool) -> ExportStatus {
        let at = "2036-11-11T12:00:00Z".parse().expect("time");
        ExportStatus {
            export: state.map(|state| ExportView {
                state,
                requested_at: at,
                finished_at: Some(at),
                expires_at: Some("2036-11-18T12:00:00Z".parse().expect("time")),
                size_bytes: Some(48_234_496),
                options: ExportOptions::default(),
                failure: None,
                can_request_at: Some(next_export()),
            }),
            mail,
            max_bytes: Some(10 << 30),
        }
    }

    /// Local time, so the test reads the same in every zone.
    fn next_export() -> DateTime<Utc> {
        chrono::NaiveDate::from_ymd_opt(2036, 11, 12)
            .and_then(|day| day.and_hms_opt(13, 0, 0))
            .and_then(|at| at.and_local_timezone(Local).single())
            .expect("time")
            .with_timezone(&Utc)
    }

    #[test]
    fn the_export_row_follows_the_state() {
        let _de = on_this_thread(Locale::De);
        let now = next_export();
        let row = |state, mail| export_row_for(&status(state, mail), now);
        let asks = |hint: &str, ask| ExportRowView {
            hint: hint.to_owned(),
            ask: Some(ask),
            download: false,
        };
        assert_eq!(
            row(None, false),
            asks(
                "Deine Nachrichten, Dateien und Kontodaten als Archiv. Du kannst es hier herunterladen, sobald es bereitsteht.",
                ExportAsk::Request
            )
        );
        assert_eq!(
            row(None, true).hint,
            "Deine Nachrichten, Dateien und Kontodaten als Archiv. Du bekommst eine E-Mail, sobald es bereitsteht."
        );
        assert_eq!(
            row(Some(ExportState::Running), true),
            asks(
                "Wird erstellt. Das kann eine Weile dauern. Du bekommst eine E-Mail, sobald es bereitsteht.",
                ExportAsk::Building
            )
        );
        assert_eq!(
            row(Some(ExportState::Pending), false).hint,
            "Wird erstellt. Das kann eine Weile dauern."
        );
        assert_eq!(
            row(Some(ExportState::Failed), true),
            asks(
                "Etwas ist schiefgelaufen. Versuche es erneut.",
                ExportAsk::Retry
            )
        );
    }

    /// Within a day of its request a ready export offers only its download
    /// and says when the next one can be asked for; then both.
    #[test]
    fn a_ready_export_is_joined_by_a_new_one_after_a_day() {
        let _de = on_this_thread(Locale::De);
        let mut ready = status(Some(ExportState::Ready), true);
        let before = next_export() - chrono::Duration::seconds(1);
        assert_eq!(
            export_row_for(&ready, before),
            ExportRowView {
                hint: "Bereit bis 18. November 2036, 46,0 MB. Einen neuen Export kannst du ab 12. November 2036, 13:00 Uhr anfordern.".to_owned(),
                ask: None,
                download: true,
            }
        );
        let after = ExportRowView {
            hint: "Bereit bis 18. November 2036, 46,0 MB.".to_owned(),
            ask: Some(ExportAsk::New),
            download: true,
        };
        assert_eq!(export_row_for(&ready, next_export()), after);
        drop(_de);
        let _en = on_this_thread(Locale::En);
        assert_eq!(
            export_row_for(&ready, before).hint,
            "Ready until 18 November 2036, 46.0 MB. You can request a new export from 12 November 2036, 13:00."
        );
        // A server before v0.22 does not say when: the download alone.
        ready.export.as_mut().expect("export").can_request_at = None;
        let old = export_row_for(&ready, next_export());
        assert_eq!((old.ask, old.download), (None, true));
        assert_eq!(old.hint, "Ready until 18 November 2036, 46.0 MB.");
    }

    #[test]
    fn a_failed_export_says_why() {
        let _en = on_this_thread(Locale::En);
        let mut failed = status(Some(ExportState::Failed), true);
        let mut hint = |failure, files| {
            let view = failed.export.as_mut().expect("export");
            view.failure = failure;
            view.options.files = files;
            export_row_for(&failed, next_export()).hint
        };
        assert_eq!(
            hint(Some(ExportFailure::TooLarge), true),
            "The archive would be larger than 10 GB. Leave out your files and try again."
        );
        // Its files were left out already: that is no way out.
        assert_eq!(
            hint(Some(ExportFailure::TooLarge), false),
            "The archive would be larger than 10 GB. Choose less and try again."
        );
        for failure in [Some(ExportFailure::Internal), None] {
            assert_eq!(hint(failure, true), "Something went wrong. Try again.");
        }
    }

    #[test]
    fn a_refused_request_says_when_to_ask_again() {
        let _de = on_this_thread(Locale::De);
        let refusal = |code: &str, retry_after| ApiError::Api {
            status: 429,
            code: code.into(),
            message: String::new(),
            fields: serde_json::Value::Null,
            retry_after,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        };
        assert_eq!(
            export_request_error(&refusal("rate_limited", Some(5.0 * 3600.0 - 10.0))),
            "Einen neuen Export kannst du in 5 Stunden anfordern."
        );
        assert_eq!(
            export_request_error(&refusal("rate_limited", Some(90.0))),
            "Einen neuen Export kannst du in 2 Minuten anfordern."
        );
        assert_eq!(
            export_request_error(&refusal("export_pending", None)),
            crate::rules::error_message("export_pending")
        );
    }
}

/// Sicherheit drawn whole against the stand-in API (app/testkit.rs).
#[cfg(test)]
mod drawn {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use egui::accesskit::Role as A11y;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::{Value, json};

    use crate::Launcher;
    use crate::app::testkit::{
        FakeApi, HOME, Reply, click_role, launcher, wait_for, wait_for_label, workspace,
    };
    use crate::screens::auth::tests::painted;

    const OTHER: &str = "00000000-0000-4000-8000-0000000000d2";

    fn ago(days: i64) -> String {
        (chrono::Utc::now() - chrono::Duration::days(days)).to_rfc3339()
    }

    /// Lena's devices as the parity scene has them.
    fn sessions(revoked: bool) -> Value {
        let mut list = vec![json!({
            "id": "00000000-0000-4000-8000-0000000000d1", "client": "desktop", "os": "linux",
            "version": "0.22", "created_at": ago(0), "last_used_at": ago(0), "current": true,
            "new": true
        })];
        if !revoked {
            list.push(json!({
                "id": OTHER, "client": "firefox", "os": "windows",
                "version": "133", "created_at": ago(3), "last_used_at": ago(1), "current": false,
                "new": true
            }));
        }
        list.push(json!({
            "id": "00000000-0000-4000-8000-0000000000d3", "client": "desktop", "os": "windows",
            "created_at": ago(20), "last_used_at": ago(12), "current": false
        }));
        json!({ "sessions": list })
    }

    /// The hint of a device signed in `days` ago.
    fn line(days: i64, active: &str) -> String {
        let day = crate::rules::format_day(chrono::Utc::now() - chrono::Duration::days(days));
        format!("Angemeldet am {day} · Zuletzt aktiv: {active}")
    }

    fn methods() -> Value {
        json!({"password": true, "providers": []})
    }

    fn no_export() -> Value {
        json!({"export": null, "mail": false, "max_bytes": 10_737_418_240_u64})
    }

    fn export(state: &str) -> Value {
        let ready = state == "ready";
        json!({"export": {
            "state": state,
            "requested_at": "2036-11-11T10:00:00Z",
            "finished_at": ready.then_some("2036-11-11T10:05:00Z"),
            "expires_at": ready.then_some("2036-11-18T10:05:00Z"),
            "size_bytes": ready.then_some(48_234_496),
            "options": {"account": true, "messages": true, "files": true, "servers": true},
            "failure": null,
            "can_request_at": ready.then(|| ago(1))
        }, "mail": false, "max_bytes": 10_737_418_240_u64})
    }

    /// The page's own reads; `None` for the rest.
    fn page(method: &str, path: &str) -> Option<Reply> {
        match (method, path) {
            ("GET", "/auth/sessions") => Some(Reply::json(sessions(false))),
            ("GET", "/auth/methods") => Some(Reply::json(methods())),
            ("GET", "/me/export") => Some(Reply::json(no_export())),
            ("GET", "/me/upload-quota") => Some(Reply::json(quota())),
            _ => None,
        }
    }

    /// 320 MB of 1 GB, reset at the next UTC midnight.
    fn quota() -> Value {
        json!({"used": 320 * 1024 * 1024, "limit": 1024 * 1024 * 1024,
               "resets_at": "2036-11-12T00:00:00Z",
               "file_max": 100 * 1024 * 1024, "message_max": 100 * 1024 * 1024})
    }

    /// Scrolls the area to its end, where "Konto löschen" is.
    fn to_the_end(h: &mut Harness<'_, Launcher>) {
        h.event(egui::Event::PointerMoved(egui::pos2(800.0, 400.0)));
        for _ in 0..10 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -200.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        h.run_steps(10);
    }

    fn button<'h>(h: &'h Harness<'_, Launcher>, label: &'h str) -> Vec<egui_kittest::Node<'h>> {
        h.query_all_by_label(label)
            .filter(|n| n.accesskit_node().role() == A11y::Button)
            .collect()
    }

    /// Clicks the `nth` button labelled `label` (testkit::click_node).
    fn press(h: &mut Harness<'_, Launcher>, label: &str, nth: usize) {
        crate::app::testkit::click_node(h, label, |h| {
            button(h, label)
                .get(nth)
                .copied()
                .map(crate::app::testkit::id_of)
        });
    }

    /// Clicks the last button labelled `label`.
    fn press_last(h: &mut Harness<'_, Launcher>, label: &str) {
        crate::app::testkit::click_node(h, label, |h| {
            button(h, label)
                .last()
                .copied()
                .map(crate::app::testkit::id_of)
        });
    }

    fn href(h: &mut Harness<'_, Launcher>) -> String {
        h.state_mut().app().expect("app").nav().location().href()
    }

    fn input<'h>(h: &'h Harness<'_, Launcher>, label: &'h str) -> Option<egui_kittest::Node<'h>> {
        h.query_all_by_label(label).find(|n| {
            matches!(
                n.accesskit_node().role(),
                A11y::TextInput | A11y::PasswordInput
            )
        })
    }

    fn type_into(h: &mut Harness<'_, Launcher>, label: &str, text: &str) {
        wait_for(h, label, |h| input(h, label).is_some());
        input(h, label).expect("input").focus();
        h.step();
        input(h, label).expect("input").type_text(text);
        h.step();
    }

    /// The rows of hosted-security.png: the hint for an unknown device, the
    /// devices with "Dieses Gerät" on this one, "Alle anderen Geräte
    /// abmelden" as their last row, then Kontodaten. "Abmelden" on another
    /// device asks for the password, ends it and reads the list again.
    #[test]
    fn the_devices_and_another_one_signed_out() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-devices");
        let revoked = Arc::new(AtomicBool::new(false));
        let gone = revoked.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/auth/sessions") => Some(Reply::json(sessions(gone.load(Ordering::SeqCst)))),
            ("DELETE", p)
                if p == format!("/auth/sessions/{OTHER}")
                    && body.contains(r#""current_password":"geheim""#) =>
            {
                gone.store(true, Ordering::SeqCst);
                Some(Reply::json(json!({})))
            }
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for_label(&mut h, "Gelabber 0.22 für Linux");
        for label in [
            "Angemeldete Geräte",
            "Du erkennst ein Gerät nicht? Melde es ab und ändere dein Passwort.",
            "Dieses Gerät",
            &line(0, "gerade eben"),
            "Firefox 133 unter Windows",
            &line(3, "gestern"),
            "Gelabber für Windows",
            &line(20, "vor 12 Tagen"),
            "Dieses Gerät bleibt angemeldet.",
            "Kontodaten",
            "Daten exportieren",
            "Deine Nachrichten, Dateien und Kontodaten als Archiv. Du kannst es hier herunterladen, sobald es bereitsteht.",
            "Endgültig. Server, die dir gehören, übergibst oder löschst du vorher.",
        ] {
            assert!(h.query_by_label(label).is_some(), "{label}");
        }
        // This device and Firefox are new; the third one is not.
        assert_eq!(h.query_all_by_label("Neu").count(), 2);
        assert!(h.query_by_label("Überall abmelden").is_none());
        assert!(h.query_by_label("Auf allen Geräten abmelden").is_none());
        assert_eq!(button(&h, "Abmelden").len(), 3);
        assert_eq!(button(&h, "Export anfordern").len(), 1);
        assert_eq!(button(&h, "Konto löschen").len(), 1);
        assert_eq!(button(&h, "Alle anderen Geräte abmelden").len(), 1);
        press(&mut h, "Abmelden", 1);
        wait_for_label(&mut h, "Firefox 133 unter Windows abmelden?");
        assert!(!api.saw(&format!("DELETE /auth/sessions/{OTHER}")));
        type_into(&mut h, "Aktuelles Passwort", "geheim");
        press_last(&mut h, "Abmelden");
        wait_for(&mut h, "the device gone", |h| {
            h.query_by_label("Firefox 133 unter Windows").is_none()
        });
        assert!(api.saw(&format!("DELETE /auth/sessions/{OTHER}")));
        assert!(h.query_by_label("Gelabber für Windows").is_some());
        assert_eq!(href(&mut h), "/settings/security");
    }

    /// "Alle anderen Geräte abmelden": one label on the row, its button and
    /// the dialog; with the password every other device ends and this one
    /// stays, and so does the page.
    #[test]
    fn all_other_devices_signed_out_this_one_stays() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-others");
        let revoked = Arc::new(AtomicBool::new(false));
        let gone = revoked.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/auth/sessions") if gone.load(Ordering::SeqCst) => {
                let only_here = json!({"sessions": [sessions(true)["sessions"][0].clone()]});
                Some(Reply::json(only_here))
            }
            ("POST", "/auth/sessions/revoke-others")
                if body.contains(r#""current_password":"geheim""#) =>
            {
                gone.store(true, Ordering::SeqCst);
                Some(Reply::json(json!({})))
            }
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for_label(&mut h, "Gelabber 0.22 für Linux");
        press(&mut h, "Alle anderen Geräte abmelden", 0);
        // The dialog's title, the row's title and its button, and the
        // dialog's own button.
        wait_for(&mut h, "the dialog", |h| {
            input(h, "Aktuelles Passwort").is_some()
        });
        assert_eq!(
            h.query_all_by_label("Alle anderen Geräte abmelden").count(),
            4
        );
        // Nothing typed: the field says so and nothing is sent.
        press_last(&mut h, "Alle anderen Geräte abmelden");
        h.run_steps(2);
        assert!(!api.saw("POST /auth/sessions/revoke-others"));
        type_into(&mut h, "Aktuelles Passwort", "geheim");
        press_last(&mut h, "Alle anderen Geräte abmelden");
        wait_for(&mut h, "the others gone", |h| {
            h.query_by_label("Firefox 133 unter Windows").is_none()
                && h.query_by_label("Gelabber für Windows").is_none()
        });
        assert!(api.saw("POST /auth/sessions/revoke-others"));
        assert!(h.query_by_label("Gelabber 0.22 für Linux").is_some());
        // Alone now: the row is gone too.
        assert!(h.query_by_label("Alle anderen Geräte abmelden").is_none());
        assert_eq!(href(&mut h), "/settings/security");
        assert!(!api.saw("POST /auth/logout"));
    }

    /// "Uploads" between the devices and Kontodaten: today's uploads against
    /// the limit and when it resets, and that deleting files gives nothing
    /// back; a failed read says so and "Erneut versuchen" reads again
    /// (GEL-227).
    #[test]
    fn todays_uploads_against_the_limit() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-quota");
        let down = Arc::new(AtomicBool::new(true));
        let failing = down.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/me/upload-quota") if failing.load(Ordering::SeqCst) => {
                Some(Reply::error(500, "internal"))
            }
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        let failed = "Die heutigen Uploads konnten nicht geladen werden.";
        wait_for_label(&mut h, failed);
        assert!(h.query_by_label("Uploads").is_some());
        assert_eq!(button(&h, "Erneut versuchen").len(), 1);
        down.store(false, Ordering::SeqCst);
        press(&mut h, "Erneut versuchen", 0);
        let time =
            crate::screens::chat::time::format_clock("2036-11-12T00:00:00Z".parse().unwrap());
        let line = format!("Heute hochgeladen: 320 MB von 1 GB, wird um {time} zurückgesetzt");
        wait_for_label(&mut h, &line);
        assert!(h.query_by_label(failed).is_none());
        assert!(
            h.query_by_label("Gelöschte Dateien geben das Kontingent nicht wieder frei.")
                .is_some()
        );
        let y = |label: &str| h.get_by_label(label).rect().top();
        assert!(y("Angemeldete Geräte") < y("Uploads"));
        assert!(y("Uploads") < y("Kontodaten"));
    }

    /// A wrong password stays in the dialog; a failure of the request says
    /// on the row that the other devices are still signed in, and "Erneut
    /// versuchen" sends the same password again.
    #[test]
    fn a_failed_sign_out_says_so_on_the_row_and_is_retried() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-others-failed");
        let down = Arc::new(AtomicBool::new(true));
        let failing = down.clone();
        let bodies: Arc<parking_lot::Mutex<Vec<String>>> = Arc::default();
        let sent = bodies.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("POST", "/auth/sessions/revoke-others") => {
                sent.lock().push(body.to_owned());
                if !body.contains(r#""current_password":"geheim""#) {
                    Some(Reply::status(
                        422,
                        json!({"error": "validation_failed", "message": "x",
                               "fields": {"current_password": "wrong"}}),
                    ))
                } else if failing.load(Ordering::SeqCst) {
                    Some(Reply::error(500, "internal"))
                } else {
                    Some(Reply::json(json!({})))
                }
            }
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for_label(&mut h, "Gelabber 0.22 für Linux");
        press(&mut h, "Alle anderen Geräte abmelden", 0);
        type_into(&mut h, "Aktuelles Passwort", "falsch");
        press_last(&mut h, "Alle anderen Geräte abmelden");
        // The field's description says why.
        wait_for(&mut h, "the wrong password", |h| {
            input(h, "Aktuelles Passwort").is_some_and(|n| {
                n.accesskit_node().description().as_deref() == Some("Das Passwort stimmt nicht.")
            })
        });
        let failed = "Die anderen Geräte sind noch angemeldet. Versuche es erneut.";
        assert!(h.query_by_label(failed).is_none());
        // Still the dialog: the field, typed into afresh.
        input(&h, "Aktuelles Passwort").expect("input").focus();
        h.step();
        for _ in 0.."falsch".len() {
            h.key_press(egui::Key::Backspace);
        }
        h.step();
        input(&h, "Aktuelles Passwort")
            .expect("input")
            .type_text("geheim");
        h.step();
        press_last(&mut h, "Alle anderen Geräte abmelden");
        wait_for_label(&mut h, failed);
        assert!(
            input(&h, "Aktuelles Passwort").is_none(),
            "the dialog closed"
        );
        assert_eq!(button(&h, "Erneut versuchen").len(), 1);
        assert_eq!(href(&mut h), "/settings/security");
        down.store(false, Ordering::SeqCst);
        press(&mut h, "Erneut versuchen", 0);
        wait_for(&mut h, "the failure gone", |h| {
            h.query_by_label(failed).is_none()
        });
        let bodies = bodies.lock().clone();
        assert_eq!(bodies.len(), 3, "{bodies:?}");
        assert_eq!(bodies[1], bodies[2], "the retry sends the same password");
        assert_eq!(href(&mut h), "/settings/security");
    }

    /// "Abmelden" on this device signs out as the user panel does.
    #[test]
    fn this_device_signs_out_here() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-this-device");
        let api = FakeApi::start(true, |method, path, _| page(method, path));
        let mut h = launcher(&api, "/settings/security");
        wait_for_label(&mut h, "Gelabber 0.22 für Linux");
        press(&mut h, "Abmelden", 0);
        wait_for_label(&mut h, "Von Gelabber abmelden?");
        assert!(!api.saw("POST /auth/logout"));
        press_last(&mut h, "Abmelden");
        wait_for(&mut h, "the sign-in page", |h| {
            h.query_by_label("Anmelden").is_some() && h.query_by_label("Dieses Gerät").is_none()
        });
        assert!(api.saw("POST /auth/logout"));
        assert!(!api.saw("DELETE /auth/sessions/00000000-0000-4000-8000-0000000000d1"));
    }

    /// "Export anfordern" asks what the archive contains, everything at
    /// first, and turns the row into "Wird erstellt…"; a request within a
    /// day of the last says when the next one can be.
    #[test]
    fn requesting_the_export() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-export");
        let sent = Arc::new(parking_lot::Mutex::new(None::<Value>));
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/me/export") if log.lock().is_some() => Some(Reply::json(export("pending"))),
            ("POST", "/me/export") => {
                *log.lock() = serde_json::from_str(body).ok();
                Some(Reply::status(202, export("pending")))
            }
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for_label(&mut h, "Export anfordern");
        // Kontodaten lie below the window.
        to_the_end(&mut h);
        press(&mut h, "Export anfordern", 0);
        wait_for_label(&mut h, "Wähle, was das Archiv enthält.");
        const PARTS: [&str; 4] = [
            "Konto und Profil",
            "Nachrichten",
            "Gesendete Dateien",
            "Eigene Server",
        ];
        for part in PARTS {
            click_role(&mut h, A11y::CheckBox, part);
        }
        // Nothing chosen: nothing to ask for.
        h.run_steps(2);
        let submit = |h: &Harness<'_, Launcher>| {
            button(h, "Export anfordern")
                .last()
                .is_some_and(|b| !b.accesskit_node().is_disabled())
        };
        assert!(!submit(&h));
        for part in ["Konto und Profil", "Nachrichten", "Eigene Server"] {
            click_role(&mut h, A11y::CheckBox, part);
        }
        wait_for(&mut h, "the button", submit);
        press_last(&mut h, "Export anfordern");
        wait_for_label(&mut h, "Wird erstellt. Das kann eine Weile dauern.");
        assert_eq!(
            *sent.lock(),
            Some(json!({"account": true, "messages": true, "files": false, "servers": true}))
        );
        assert!(h.query_by_label("Wähle, was das Archiv enthält.").is_none());
        let building = button(&h, "Wird erstellt…");
        assert_eq!(building.len(), 1);
        assert!(building[0].accesskit_node().is_disabled());

        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("POST", "/me/export") => {
                Some(Reply::error(429, "rate_limited").header("retry-after", "17990"))
            }
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for_label(&mut h, "Export anfordern");
        // Kontodaten lie below the window.
        to_the_end(&mut h);
        press(&mut h, "Export anfordern", 0);
        wait_for_label(&mut h, "Wähle, was das Archiv enthält.");
        press_last(&mut h, "Export anfordern");
        crate::app::testkit::wait_for_text(
            &mut h,
            "Einen neuen Export kannst du in 5 Stunden anfordern.",
        );
    }

    /// A server before v0.22 builds everything whatever the request says,
    /// so the app asks nothing (remove in v0.23).
    #[test]
    fn an_older_server_is_asked_for_everything_at_once() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-export-old");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/me/export") => Some(Reply::json(json!({"export": null, "mail": false}))),
            ("POST", "/me/export") => Some(Reply::status(202, export("pending"))),
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for_label(&mut h, "Export anfordern");
        // Kontodaten lie below the window.
        to_the_end(&mut h);
        press(&mut h, "Export anfordern", 0);
        wait_for_label(&mut h, "Wird erstellt. Das kann eine Weile dauern.");
        assert!(api.saw("POST /me/export"));
    }

    /// A day after its request a ready export has both buttons; the dialog
    /// of a new one says that the old archive goes.
    #[test]
    fn a_new_export_beside_the_ready_one() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-export-new");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/me/export") => Some(Reply::json(export("ready"))),
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for_label(&mut h, "Neuer Export");
        // Kontodaten lie below the window.
        to_the_end(&mut h);
        assert_eq!(button(&h, "Herunterladen").len(), 1);
        press(&mut h, "Neuer Export", 0);
        wait_for_label(&mut h, "Das bisherige Archiv wird dabei gelöscht.");
        assert!(!api.saw("GET /me/export/download"));
    }

    /// A ready export: "Herunterladen" streams it into the file the save
    /// dialog chose (here the Downloads folder), named for its day.
    #[test]
    fn downloading_the_ready_export() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-download");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/me/export") => Some(Reply::json(export("ready"))),
            ("GET", "/me/export/download") => Some(Reply::json(json!({"zip": true}))),
            _ => page(method, path),
        });
        let dir = std::env::temp_dir().join(format!("gelabber-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let mut h = launcher(&api, "/settings/security");
        crate::platform::files::set_choosers(
            &h.ctx,
            crate::platform::files::Choosers {
                bus: None,
                portal: false,
                native: false,
                osascript: String::new(),
                zenity: String::new(),
                kdialog: String::new(),
                downloads: Some(dir.clone()),
            },
        );
        wait_for_label(&mut h, "Bereit bis 18. November 2036, 46,0 MB.");
        // Kontodaten lie below the window.
        to_the_end(&mut h);
        press(&mut h, "Herunterladen", 0);
        let saved = dir.join("gelabber-export-2036-11-11.zip");
        crate::app::testkit::wait_for_text(&mut h, "Gespeichert unter");
        assert_eq!(std::fs::read(&saved).expect("saved"), br#"{"zip":true}"#);
        assert!(api.saw("GET /me/export/download"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file this device cannot write is "not saved", with the reason,
    /// not a lost connection; and the toast comes although the person
    /// went on to another area meanwhile.
    #[test]
    fn an_export_that_cannot_be_written_is_not_saved() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-download-io");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/me/export") => Some(Reply::json(export("ready"))),
            ("GET", "/me/export/download") => Some(Reply::json(json!({"zip": true}))),
            _ => page(method, path),
        });
        let dir = std::env::temp_dir()
            .join(format!("gelabber-export-io-{}", std::process::id()))
            .join("not-there");
        let mut h = launcher(&api, "/settings/security");
        crate::platform::files::set_choosers(
            &h.ctx,
            crate::platform::files::Choosers {
                bus: None,
                portal: false,
                native: false,
                osascript: String::new(),
                zenity: String::new(),
                kdialog: String::new(),
                downloads: Some(dir.clone()),
            },
        );
        wait_for_label(&mut h, "Bereit bis 18. November 2036, 46,0 MB.");
        // Kontodaten lie below the window.
        to_the_end(&mut h);
        press(&mut h, "Herunterladen", 0);
        wait_for(&mut h, "the download", |_| {
            api.saw("GET /me/export/download")
        });
        h.state_mut()
            .app()
            .expect("app")
            .navigate("/settings/profile");
        crate::app::testkit::wait_for_text(&mut h, "Datei nicht gespeichert.");
        assert!(h.query_by_label_contains("nicht heruntergeladen").is_none());
        assert!(!dir.exists());
    }

    /// Wohnzimmer with Jonas beside Lena, for a transfer; the bodies of
    /// transfer requests go into `sent`.
    fn with_jonas(method: &str, path: &str) -> Option<Reply> {
        let mut reply = workspace(method, path)?;
        if path == format!("/servers/{HOME}") {
            reply.body["members"].as_array_mut()?.push(json!({
                "user_id": JONAS, "name": "Jonas", "avatar_url": null,
                "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                "accent_color": null, "avatar_decoration": null, "role": "member",
                "role_ids": []
            }));
        }
        Some(reply)
    }

    const JONAS: &str = "00000000-0000-4000-8000-000000000038";

    /// Opens "Konto löschen" on the settings page once the servers are in.
    fn open_deletion(h: &mut Harness<'_, Launcher>, api: &FakeApi) {
        wait_for(h, "the page", |h| !button(h, "Konto löschen").is_empty());
        // The list of servers is in before the dialog decides.
        wait_for(h, "the servers", |_| api.saw("GET /servers"));
        h.run_steps(3);
        to_the_end(h);
        press(h, "Konto löschen", 0);
    }

    /// GEL-291: owning a server, the deletion dialog names it with its
    /// members and hands it on in place: "Übergeben…" asks for the new
    /// owner as the server's settings do, and with no server left the
    /// dialog goes on to the confirmation without being opened again.
    #[test]
    fn deleting_while_owning_a_server_hands_it_on() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-delete-transfer");
        let sent = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
        let seen = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("POST", p) if p == format!("/servers/{HOME}/transfer") => {
                seen.lock().push(body.to_owned());
                let mut row = workspace("GET", "/servers")?.body[0].clone();
                row["role"] = json!("member");
                Some(Reply::json(row))
            }
            _ => page(method, path).or_else(|| with_jonas(method, path)),
        });
        let mut h = launcher(&api, "/settings/security");
        open_deletion(&mut h, &api);
        wait_for_label(&mut h, "2 Mitglieder");
        // Its row, beside the rail's tile.
        assert!(h.query_all_by_label("Wohnzimmer").count() >= 2);
        assert!(h.query_by_label("Konto endgültig löschen?").is_none());
        assert!(h.query_by_label("Servereinstellungen").is_none());
        wait_for(&mut h, "the transfer to be ready", |h| {
            button(h, "Übergeben…")
                .first()
                .is_some_and(|b| !b.accesskit_node().is_disabled())
        });
        press(&mut h, "Übergeben…", 0);
        wait_for_label(&mut h, "Neuer Inhaber");
        press_last(&mut h, "Übergeben");
        wait_for_label(&mut h, "„Wohnzimmer“ an Jonas übergeben?");
        press_last(&mut h, "Übergeben");
        wait_for_label(&mut h, "Konto endgültig löschen?");
        let body: Value = serde_json::from_str(&sent.lock()[0]).expect("json body");
        assert_eq!(body, json!({ "user_id": JONAS }));
        assert!(!api.saw("DELETE /me"));
    }

    /// GEL-291: "Server löschen" in the deletion dialog wants the server's
    /// name typed; another name sends nothing, the right one deletes the
    /// server, and the dialog goes on to the confirmation.
    #[test]
    fn deleting_while_owning_a_server_deletes_it_by_its_name() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-delete-server");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("DELETE", p) if p == format!("/servers/{HOME}") => {
                Some(Reply::status(204, Value::Null))
            }
            _ => page(method, path).or_else(|| workspace(method, path)),
        });
        let mut h = launcher(&api, "/settings/security");
        open_deletion(&mut h, &api);
        wait_for_label(&mut h, "1 Mitglied");
        // Alone on it, there is nobody to hand it to.
        wait_for(&mut h, "the server's members", |_| {
            api.saw(&format!("GET /servers/{HOME}"))
        });
        h.run_steps(3);
        assert!(button(&h, "Übergeben…")[0].accesskit_node().is_disabled());
        press(&mut h, "Server löschen", 0);
        wait_for_label(&mut h, "Server „Wohnzimmer“ endgültig löschen?");
        type_into(&mut h, "Name des Servers", "Wohn");
        press_last(&mut h, "Server löschen");
        wait_for(&mut h, "the wrong name", |h| {
            input(h, "Name des Servers").is_some_and(|n| {
                n.accesskit_node().description().as_deref() == Some("Der Name stimmt nicht.")
            })
        });
        assert!(!api.saw(&format!("DELETE /servers/{HOME}")));
        type_into(&mut h, "Name des Servers", "zimmer");
        press_last(&mut h, "Server löschen");
        wait_for_label(&mut h, "Konto endgültig löschen?");
        assert!(api.saw(&format!("DELETE /servers/{HOME}")));
        assert!(!api.saw("DELETE /me"));
    }

    /// No server of one's own: the password, then `202` leaves for
    /// /login?reason=deleted, which says so. A `409 owns_servers` on the
    /// way shows the servers instead.
    #[test]
    fn deleting_the_account_with_the_password() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-delete");
        let deleted = Arc::new(AtomicBool::new(false));
        let flag = deleted.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("DELETE", "/me") if body.contains(r#""password":"geheim","keep_messages":false"#) => {
                flag.store(true, Ordering::SeqCst);
                Some(Reply::status(202, json!({"csrf_token": "n"})))
            }
            ("DELETE", "/me") => Some(Reply::status(
                409,
                json!({"error": "owns_servers", "message": "x", "servers": [
                    {"id": HOME, "name": "Wohnzimmer", "member_count": 5}
                ]}),
            )),
            ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
                json!({"user": null, "csrf_token": "n", "operator": false}),
            )),
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for(&mut h, "the page", |h| {
            !button(h, "Konto löschen").is_empty()
        });
        wait_for(&mut h, "the servers", |_| api.saw("GET /servers"));
        h.run_steps(3);
        to_the_end(&mut h);
        press(&mut h, "Konto löschen", 0);
        wait_for_label(&mut h, "Konto endgültig löschen?");
        // Empty: nothing is sent.
        press_last(&mut h, "Konto löschen");
        h.run_steps(4);
        assert!(!api.saw("DELETE /me"));
        // The API knows of a server the list did not.
        type_into(&mut h, "Passwort", "anders");
        press_last(&mut h, "Konto löschen");
        wait_for_label(&mut h, "5 Mitglieder");
        press_last(&mut h, "Schließen");
        h.run_steps(4);
        // Once more, now with nothing in the way. This server has no grace
        // period (`GET /me/deletion` is unknown): everything goes, and
        // there is nothing to choose.
        press(&mut h, "Konto löschen", 0);
        wait_for_label(&mut h, "Konto endgültig löschen?");
        assert!(painted(
            &h,
            "Deine Nachrichten, Dateien, Direktnachrichten und Reaktionen werden gelöscht."
        ));
        assert!(h.query_by_label("Meine Nachrichten auch löschen").is_none());
        type_into(&mut h, "Passwort", "geheim");
        press_last(&mut h, "Konto löschen");
        wait_for_label(&mut h, "Dein Konto wurde gelöscht.");
        assert_eq!(href(&mut h), "/login?reason=deleted");
        assert!(deleted.load(Ordering::SeqCst));
    }

    /// GEL-291: the confirmation says until when the account only waits
    /// and that signing in restores it, and offers to keep the messages
    /// for the others (the default) or delete them; the choice goes with
    /// the deletion, and the login page names the day. An instance that
    /// deletes at once says so.
    #[test]
    fn a_deletion_names_its_grace_period_and_the_messages_choice() {
        let due = chrono::DateTime::parse_from_rfc3339("2036-12-01T10:00:00Z")
            .unwrap()
            .to_utc();
        let day = crate::rules::format_day(due);
        for (grace, delete_messages) in [(14, true), (0, false)] {
            let _config = crate::platform::paths::testing::TempConfig::new("security-delete-grace");
            let deleted = Arc::new(parking_lot::Mutex::new(None::<Value>));
            let seen = deleted.clone();
            let api = FakeApi::start(true, move |method, path, body| match (method, path) {
                ("GET", "/me/deletion") => Some(Reply::json(json!({
                    "grace_days": grace,
                    "due_at": (grace > 0).then_some("2036-12-01T10:00:00Z")
                }))),
                ("DELETE", "/me") => {
                    *seen.lock() = serde_json::from_str(body).ok();
                    Some(Reply::status(202, json!({"csrf_token": "n"})))
                }
                ("GET", "/auth/session") if seen.lock().is_some() => Some(Reply::json(
                    json!({"user": null, "csrf_token": "n", "operator": false}),
                )),
                _ => page(method, path),
            });
            let mut h = launcher(&api, "/settings/security");
            open_deletion(&mut h, &api);
            wait_for_label(&mut h, "Konto endgültig löschen?");
            let keep = "Meine Nachrichten für andere behalten, ohne meinen Namen";
            wait_for_label(&mut h, keep);
            if grace > 0 {
                assert!(painted(
                    &h,
                    &format!("Bis zum {day} ist dein Konto nur deaktiviert, und alles bleibt.")
                ));
            } else {
                assert!(painted(&h, "Dein Konto wird sofort gelöscht"));
            }
            let chosen = |h: &Harness<'_, Launcher>, label: &str| {
                h.get_by_role_and_label(A11y::RadioButton, label)
                    .accesskit_node()
                    .toggled()
                    == Some(egui::accesskit::Toggled::True)
            };
            assert!(chosen(&h, keep));
            if delete_messages {
                click_role(&mut h, A11y::RadioButton, "Meine Nachrichten auch löschen");
                h.run_steps(2);
                assert!(chosen(&h, "Meine Nachrichten auch löschen"));
            }
            type_into(&mut h, "Passwort", "geheim");
            press_last(&mut h, "Konto löschen");
            if grace > 0 {
                wait_for_label(
                    &mut h,
                    &format!(
                        "Dein Konto wird am {day} gelöscht. Melde dich bis dahin an, um es wiederherzustellen."
                    ),
                );
                assert_eq!(
                    href(&mut h),
                    "/login?reason=deleted&until=2036-12-01T10%3A00%3A00%2B00%3A00"
                );
            } else {
                wait_for_label(&mut h, "Dein Konto wurde gelöscht.");
                assert_eq!(href(&mut h), "/login?reason=deleted");
            }
            assert_eq!(
                deleted.lock().clone(),
                Some(json!({"password": "geheim", "keep_messages": !delete_messages}))
            );
        }
    }

    /// GEL-287: "Konto deaktivieren" sits above "Konto löschen" and,
    /// while the account owns a server, names it with the deactivation's
    /// own lead instead of asking for the password.
    #[test]
    fn deactivating_while_owning_a_server_leads_to_it() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-deactivate-owned");
        let api = FakeApi::start(true, |method, path, _| {
            page(method, path).or_else(|| workspace(method, path))
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for(&mut h, "the page", |h| {
            !button(h, "Konto deaktivieren").is_empty()
        });
        wait_for(&mut h, "the servers", |_| api.saw("GET /servers"));
        h.run_steps(3);
        to_the_end(&mut h);
        let row = |h: &Harness<'_, Launcher>, label: &str| {
            button(h, label)[0]
                .accesskit_node()
                .bounding_box()
                .unwrap()
                .y0
        };
        assert!(row(&h, "Konto deaktivieren") < row(&h, "Konto löschen"));
        press(&mut h, "Konto deaktivieren", 0);
        wait_for_label(&mut h, "1 Mitglied");
        // The dialog's title, beside the row's button.
        assert!(
            h.query_all_by_label("Konto deaktivieren")
                .any(|n| n.accesskit_node().role() != A11y::Button)
        );
        assert!(h.query_by_label("Konto deaktivieren?").is_none());
        assert!(!api.saw("POST /me/deactivate"));
        // Unchanged by GEL-291: the row leads to the server's Gefahrenzone.
        assert!(h.query_by_label("Übergeben…").is_none());
        press(&mut h, "Servereinstellungen", 0);
        wait_for(&mut h, "server settings", |h| {
            h.query_by_label("Servereinstellungen").is_none()
        });
        let location = h.state_mut().app().expect("app").nav().location().clone();
        assert_eq!(location.path, format!("/s/{HOME}/settings"));
        assert_eq!(location.fragment, "server-settings-gefahrenzone");
    }

    /// GEL-287: with the password, a wrong one is said at its field and a
    /// `409 owns_servers` on the way shows the servers; then the
    /// deactivation leaves for /login?reason=deactivated, which says how to
    /// restore the account.
    #[test]
    fn deactivating_the_account_with_the_password() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-deactivate");
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("POST", "/me/deactivate") if body.contains(r#""password":"geheim""#) => {
                flag.store(true, Ordering::SeqCst);
                Some(Reply::json(json!({"csrf_token": "n"})))
            }
            ("POST", "/me/deactivate") if body.contains(r#""password":"falsch""#) => {
                Some(Reply::status(
                    422,
                    json!({"error": "validation_failed", "message": "x",
                           "fields": {"password": "wrong"}}),
                ))
            }
            ("POST", "/me/deactivate") => Some(Reply::status(
                409,
                json!({"error": "owns_servers", "message": "x", "servers": [
                    {"id": HOME, "name": "Wohnzimmer", "member_count": 5}
                ]}),
            )),
            ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
                json!({"user": null, "csrf_token": "n", "operator": false}),
            )),
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for(&mut h, "the page", |h| {
            !button(h, "Konto deaktivieren").is_empty()
        });
        wait_for(&mut h, "the servers", |_| api.saw("GET /servers"));
        h.run_steps(3);
        to_the_end(&mut h);
        press(&mut h, "Konto deaktivieren", 0);
        wait_for_label(&mut h, "Konto deaktivieren?");
        // Empty: nothing is sent.
        press_last(&mut h, "Deaktivieren");
        h.run_steps(4);
        assert!(!api.saw("POST /me/deactivate"));
        type_into(&mut h, "Passwort", "falsch");
        press_last(&mut h, "Deaktivieren");
        // The field's description says why.
        wait_for(&mut h, "the wrong password", |h| {
            input(h, "Passwort").is_some_and(|n| {
                n.accesskit_node().description().as_deref() == Some("Das Passwort stimmt nicht.")
            })
        });
        assert!(!done.load(Ordering::SeqCst));
        press_last(&mut h, "Abbrechen");
        h.run_steps(4);
        // The API knows of a server the list did not.
        press(&mut h, "Konto deaktivieren", 0);
        type_into(&mut h, "Passwort", "anders");
        press_last(&mut h, "Deaktivieren");
        wait_for_label(&mut h, "5 Mitglieder");
        press_last(&mut h, "Schließen");
        h.run_steps(4);
        press(&mut h, "Konto deaktivieren", 0);
        wait_for_label(&mut h, "Konto deaktivieren?");
        type_into(&mut h, "Passwort", "geheim");
        press_last(&mut h, "Deaktivieren");
        wait_for_label(
            &mut h,
            "Dein Konto ist deaktiviert. Melde dich an, um es wiederherzustellen.",
        );
        assert_eq!(href(&mut h), "/login?reason=deactivated");
        assert!(done.load(Ordering::SeqCst));
    }

    /// GEL-287: an account without a password confirms with its address,
    /// and with two-factor sign-in the code goes along.
    #[test]
    fn deactivating_without_a_password_takes_the_address_and_the_code() {
        let _config = crate::platform::paths::testing::TempConfig::new("security-deactivate-email");
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/auth/methods") => Some(Reply::json(json!({
                "password": false,
                "providers": [],
                "two_factor": {"available": true, "since": "2036-01-01T00:00:00Z",
                               "recovery_codes_left": 10}
            }))),
            ("POST", "/me/deactivate")
                if body.contains(r#""email":"lena@example.test""#)
                    && body.contains(r#""code":"123456""#) =>
            {
                flag.store(true, Ordering::SeqCst);
                Some(Reply::json(json!({"csrf_token": "n"})))
            }
            ("GET", "/auth/session") if flag.load(Ordering::SeqCst) => Some(Reply::json(
                json!({"user": null, "csrf_token": "n", "operator": false}),
            )),
            _ => page(method, path),
        });
        let mut h = launcher(&api, "/settings/security");
        wait_for(&mut h, "the page", |h| {
            !button(h, "Konto deaktivieren").is_empty()
        });
        wait_for(&mut h, "the methods", |_| api.saw("GET /auth/methods"));
        wait_for(&mut h, "the servers", |_| api.saw("GET /servers"));
        h.run_steps(3);
        to_the_end(&mut h);
        press(&mut h, "Konto deaktivieren", 0);
        wait_for_label(&mut h, "Konto deaktivieren?");
        type_into(&mut h, "E-Mail-Adresse", " lena@example.test ");
        type_into(&mut h, "Code aus der Authenticator-App", "123456");
        press_last(&mut h, "Deaktivieren");
        wait_for_label(
            &mut h,
            "Dein Konto ist deaktiviert. Melde dich an, um es wiederherzustellen.",
        );
        assert_eq!(href(&mut h), "/login?reason=deactivated");
        assert!(done.load(Ordering::SeqCst));
    }

    /// `/login?reason=deleted` on its own.
    #[test]
    fn the_sign_in_page_says_the_account_is_gone() {
        let _config = crate::platform::paths::testing::TempConfig::new("login-deleted");
        let api = FakeApi::start(false, |_, _, _| None);
        let mut h = launcher(&api, "/login?reason=deleted");
        wait_for_label(&mut h, "Dein Konto wurde gelöscht.");
        assert!(
            h.query_by_label("Sitzung abgelaufen. Melde dich erneut an.")
                .is_none()
        );
    }
}
