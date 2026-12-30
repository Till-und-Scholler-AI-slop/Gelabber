//! "Anmeldung & Sicherheit": first what is needed often, the ways to sign in
//! (email.rs, sign_in.rs) and the way to the devices; then the account's
//! data, with today's uploads against the daily limit (GEL-227) and the
//! export; and last leaving (leaving.rs).

use chrono::{DateTime, Utc};
use egui::{Ui, Vec2};
use gelabber_client::{
    ApiError, DownloadError, EXPORT_POLL, ExportFailure, ExportOptions, ExportState, ExportStatus,
    ExportView, OpState, User,
};
use gelabber_i18n::{account as texts, common, intl, settings as settings_texts};

use super::controls::{self, Named, RowButton, Status, action_row_buttons};
use super::sign_in::{self, SignInState};
use super::{Page, leaving, op_pending, settled};
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message, format_day};
use crate::screens::shell::overlays::confirm::check_row;
use crate::widgets::{Button, ButtonVariant, Modal};

/// The page's state, per signed-in account and visit.
#[derive(Default)]
pub struct SecurityState {
    pub sign_in: SignInState,
    /// The address and changing it (GEL-273).
    email: super::email::EmailRow,
    started: bool,
    export: ExportRow,
    leaving: leaving::State,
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

/// The page; the address of the page under it that was asked for.
pub fn area(ui: &mut Ui, app: &mut AppCtx, user: &User, s: &mut SecurityState) -> Option<String> {
    if !s.started {
        s.started = true;
        app.client.load_devices();
        app.client.load_export();
        app.client.load_upload_quota();
        s.export.read_at = ui.input(|i| i.time);
    }
    s.sign_in.follow(app);
    controls::group_legend(ui, settings_texts::security_sign_in_title());
    if super::email::line(ui, app, &mut s.email, user, s.sign_in.methods.as_ref()) {
        s.sign_in.reload(app);
    }
    sign_in::rows(ui, app, &mut s.sign_in);
    // "Neu" on a device is worth a look.
    let new = app
        .client
        .with_state(|st| st.devices.iter().flatten().any(|d| d.new && !d.current));
    let dot = new.then(texts::devices_new);
    let to = controls::page_row(ui, Page::Devices.label(), dot).then(|| Page::Devices.href());
    controls::group_gap(ui);
    controls::group_legend(ui, texts::data_title());
    upload_quota(ui, app);
    export_row(ui, app, &mut s.export);
    controls::group_gap(ui);
    if leaving::group(ui, app, &mut s.leaving, s.sign_in.methods.as_ref()) {
        s.export.choosing = Some(ExportOptions::default());
    }
    to
}

/// Today's uploads against the daily limit.
fn upload_quota(ui: &mut Ui, app: &mut AppCtx) {
    let (quota, op) = app
        .client
        .with_state(|st| (st.upload_quota.clone(), st.op("upload_quota").cloned()));
    let Some(quota) = quota else {
        let failed = matches!(op, Some(OpState::Failed(_)));
        let pending = matches!(op, Some(OpState::Pending));
        let words = settings_texts::upload_quota_load_failed();
        if controls::loading(ui, words, failed, pending, 1) {
            app.client.load_upload_quota();
        }
        return;
    };
    let line = crate::rules::upload_quota_line(&quota);
    let named = Named::new(settings_texts::upload_quota_title())
        .hint(&*line)
        .tip(settings_texts::upload_quota_kept());
    controls::setting_row(ui, named, Vec2::ZERO, |_| {});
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
        let what = texts::export_hint_none();
        let hint = if status.mail {
            format!("{what} {mail}")
        } else {
            what.to_owned()
        };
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
                        &crate::screens::chat::time::format_o_clock(at),
                    );
                    (format!("{ready} {next}"), None)
                }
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
    match view.failure {
        Some(ExportFailure::TooLarge) => {
            let size = crate::rules::format_quota_bytes(status.max_bytes);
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
fn export_saved(ctx: &egui::Context, path: std::path::PathBuf, result: Result<(), DownloadError>) {
    use crate::platform::files::{Notice, notice};
    match result {
        Ok(()) => notice(ctx, Notice::Saved(path)),
        Err(DownloadError::File(e)) => {
            tracing::warn!("export download: {e}");
            notice(ctx, Notice::Failed(gelabber_i18n::app::file_not_saved(&e)));
        }
        Err(DownloadError::Api(e)) => {
            tracing::warn!("export download: {e}");
            if let Some(text) = crate::toasts::error_text(&e) {
                let text = gelabber_i18n::chat::attachment_download_failed(&text);
                notice(ctx, Notice::Failed(text));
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
        if controls::loading(ui, texts::export_load_failed(), failed, pending, 1) {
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
            ExportAsk::Request => texts::export_ask(),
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
            row.choosing = Some(ExportOptions::default());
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
            let saved = path.clone();
            client.download_export(path, move |result| {
                export_saved(&toast, saved, result);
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
                controls::note(
                    ui,
                    texts::export_dialog_replaces(),
                    crate::widgets::StatusTone::Neutral,
                );
            }
            let mut out = (false, false);
            crate::widgets::modal::footer(ui, |ui| {
                out.1 = ui
                    .add(
                        Button::new(texts::export_request())
                            .primary()
                            .disabled(options.is_empty())
                            .pending(pending.then_some(texts::export_building())),
                    )
                    .clicked();
                out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
            });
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

#[cfg(test)]
mod tests {
    use super::*;
    use gelabber_i18n::{Locale, on_this_thread};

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
            max_bytes: 10 << 30,
        }
    }

    /// Local time, so the test reads the same in every zone.
    fn next_export() -> DateTime<Utc> {
        chrono::NaiveDate::from_ymd_opt(2036, 11, 12)
            .and_then(|day| day.and_hms_opt(13, 0, 0))
            .and_then(|at| at.and_local_timezone(chrono::Local).single())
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
            asks("Nachrichten, Dateien und Kontodaten.", ExportAsk::Request)
        );
        assert_eq!(
            row(None, true).hint,
            "Nachrichten, Dateien und Kontodaten. E-Mail folgt, sobald er fertig ist."
        );
        assert_eq!(
            row(Some(ExportState::Running), true),
            asks(
                "Wird erstellt. Das kann eine Weile dauern. E-Mail folgt, sobald er fertig ist.",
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
                "Export fehlgeschlagen. Versuche es noch einmal.",
                ExportAsk::Retry
            )
        );
    }

    /// Within a day of its request a ready export offers only its download
    /// and says when the next one can be asked for; then both.
    #[test]
    fn a_ready_export_is_joined_by_a_new_one_after_a_day() {
        let _de = on_this_thread(Locale::De);
        let ready = status(Some(ExportState::Ready), true);
        let before = next_export() - chrono::Duration::seconds(1);
        assert_eq!(
            export_row_for(&ready, before),
            ExportRowView {
                hint: "Bereit bis 18. November 2036, 46,0 MB. Wieder möglich ab 12. November 2036, 13:00 Uhr".to_owned(),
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
            "Ready until 18 November 2036, 46.0 MB. Possible again from 12 November 2036, 13:00"
        );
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
            "Larger than 10 GB. Leave out files."
        );
        // Its files were left out already: that is no way out.
        assert_eq!(
            hint(Some(ExportFailure::TooLarge), false),
            "Larger than 10 GB. Choose less."
        );
        for failure in [Some(ExportFailure::Internal), None] {
            assert_eq!(
                hint(failure, true),
                gelabber_i18n::account::export_hint_failed()
            );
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
            "Wieder möglich in 5 Stunden"
        );
        assert_eq!(
            export_request_error(&refusal("rate_limited", Some(90.0))),
            "Wieder möglich in 2 Minuten"
        );
        assert_eq!(
            export_request_error(&refusal("export_pending", None)),
            crate::rules::error_message("export_pending")
        );
    }
}
