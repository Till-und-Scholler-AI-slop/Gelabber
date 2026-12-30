//! "Sprache" in "App & Hilfe": the account's language and the clock times
//! are written on.

use egui::{Id, Ui};
use gelabber_client::OpState;
use gelabber_i18n::intl::{self, TimeFormat};
use gelabber_i18n::{Locale, common, language};

use super::controls::{self, Named, Status};
use super::prefs;
use crate::app::AppCtx;

const LANGUAGE_OP: &str = "locale";
const TIME_FORMAT_OP: &str = "time-format";

#[derive(Default)]
pub struct State {
    status: Status,
    /// The language or time format chosen last, until the server answers, by
    /// op key: for the status line only; [`settle_language`] and
    /// [`show_time_format`] go back on a failure.
    saving: Vec<&'static str>,
}

impl State {
    /// Waits for the answer to the save `op` for the status line.
    fn saves(&mut self, op: &'static str) {
        self.saving.retain(|key| *key != op);
        self.saving.push(op);
        self.status.clear();
    }
}

/// The language a save is under way for (`changeAccountLocale`'s `next`).
/// It lives beside the app, not in the page's state, so a failure goes
/// back even after the page was left.
fn language_saving_id() -> Id {
    Id::unique("gelabber-language-saving")
}

/// Shows `next` at once and saves it with the account.
pub(crate) fn choose_language(ctx: &egui::Context, client: &gelabber_client::Client, next: Locale) {
    prefs::show_locale(ctx, next);
    client.set_locale(next.as_str());
    ctx.data_mut(|d| d.insert_temp(language_saving_id(), next));
}

/// Run by the app each frame, whatever it shows: once the newest language
/// save failed, shows the language the server last confirmed (`confirmed`),
/// only while nothing else chose a language meanwhile.
pub fn settle_language(
    ctx: &egui::Context,
    client: &gelabber_client::Client,
    confirmed: impl FnOnce() -> Option<String>,
) {
    let op = client.with_state(|st| st.op(LANGUAGE_OP).cloned());
    settle_on(ctx, op.as_ref(), confirmed);
}

/// [`settle_language`] for the save's state `op`, read once by the caller.
fn settle_on(
    ctx: &egui::Context,
    op: Option<&OpState>,
    confirmed: impl FnOnce() -> Option<String>,
) {
    let Some(chosen) = ctx.data(|d| d.get_temp::<Locale>(language_saving_id())) else {
        return;
    };
    let failed = match op {
        Some(OpState::Pending) => return,
        Some(OpState::Failed(_)) => true,
        Some(OpState::Done) | None => false,
    };
    ctx.data_mut(|d| d.remove::<Locale>(language_saving_id()));
    if failed
        && gelabber_i18n::get() == chosen
        && let Some(saved) = confirmed().as_deref().and_then(Locale::parse)
    {
        prefs::show_locale(ctx, saved);
    }
}

/// The two choices, in the interface's language, each language named in its
/// own. A choice shows at once and is saved with the account; a failed save
/// goes back to the saved one ([`settle_language`]).
pub(super) fn group(ui: &mut Ui, app: &AppCtx, s: &mut State) {
    let Some((_, confirmed)) = crate::app::account_locale(app.session, app.client) else {
        return;
    };
    // Again here, on the same reading as the status line: an answer that
    // came after the app's call this frame goes back before the status line
    // takes its words.
    let [locale, clock] = app
        .client
        .with_state(|st| [LANGUAGE_OP, TIME_FORMAT_OP].map(|key| st.op(key).cloned()));
    settle_on(ui.ctx(), locale.as_ref(), || Some(confirmed));
    s.saving.retain(|key| {
        let op = if *key == LANGUAGE_OP { &locale } else { &clock };
        match op {
            Some(OpState::Done) => s.status.success(ui, common::saved()),
            Some(OpState::Failed(_)) => s.status.error(ui, common::not_saved()),
            _ => return true,
        }
        false
    });
    controls::group_legend(ui, language::section_title());
    let options = Locale::ALL.map(|l| (l.as_str().to_owned(), language::option(l).to_owned()));
    let mut key = gelabber_i18n::get().as_str().to_owned();
    let name = language::choice();
    if controls::select_row(ui, "language", name, &options, &mut key)
        && let Some(next) = Locale::parse(&key)
    {
        // Not held back while a choice saves: the newest choice is the one
        // kept.
        choose_language(ui.ctx(), app.client, next);
        s.saves(LANGUAGE_OP);
    }
    let example = intl::format_time(&AFTERNOON);
    let options =
        TimeFormat::ALL.map(|f| (f.as_str().to_owned(), language::time_format(f).to_owned()));
    let mut key = intl::time_format().as_str().to_owned();
    let named = Named::new(language::time_label()).hint(&*example);
    if controls::select_row(ui, "time-format", named, &options, &mut key)
        && let Some(next) = TimeFormat::parse(&key)
    {
        intl::set_time_format(next);
        app.client.set_time_format(next.as_str());
        ui.data_mut(|d| d.insert_temp(time_format_saving_id(), next));
        s.saves(TIME_FORMAT_OP);
    }
    let width = ui.available_width();
    s.status.ui(ui, width);
}

/// What the clocks are shown with: one that differs on both.
const AFTERNOON: intl::DateTime = intl::DateTime {
    year: 2026,
    month: 1,
    day: 1,
    weekday: 3,
    hour: 14,
    minute: 30,
};

/// The time format a save is under way for, beside the app as
/// [`language_saving_id`] is.
fn time_format_saving_id() -> Id {
    Id::unique("gelabber-time-format-saving")
}

/// Run by the app each frame: writes times on the clock being saved, else on
/// the one the server last confirmed. Signing out keeps the last one.
pub fn show_time_format(
    ctx: &egui::Context,
    client: &gelabber_client::Client,
    session: &crate::app::Session,
) {
    if session.user().is_none() {
        return;
    }
    let saving = client.with_state(|st| matches!(st.op(TIME_FORMAT_OP), Some(OpState::Pending)));
    let chosen = ctx
        .data(|d| d.get_temp(time_format_saving_id()))
        .filter(|_| saving);
    let format = chosen.or_else(|| crate::app::account_time_format(session, client));
    intl::set_time_format(format.unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use super::*;
    use crate::app::testkit::{
        FakeApi, Reply, click_role, launcher, lena, wait_for, wait_for_label, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    fn choose_english(harness: &mut egui_kittest::Harness<'static, Launcher>) {
        click_role(harness, Role::ComboBox, "Sprache der App");
        click_role(harness, Role::ListBoxOption, "English");
    }

    /// Lena, German; `PUT /me/locale` saves or fails.
    fn language_api(saves: bool) -> FakeApi {
        let user = lena();
        FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(
                json!({"user": user, "csrf_token": "csrf", "operator": false}),
            )),
            ("GET", "/me") => Some(Reply::json(user.clone())),
            ("PUT", "/me/locale") if saves => {
                let body: serde_json::Value = serde_json::from_str(body).unwrap();
                Some(Reply::json(json!({"locale": body["locale"]})))
            }
            ("PUT", "/me/locale") => Some(Reply::error(500, "internal")),
            _ => workspace(method, path),
        })
    }

    /// English shows at once and is saved with the account and this device.
    #[test]
    fn a_language_shows_at_once_and_is_saved() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("language-saved");
        let api = language_api(true);
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, "Sprache");
        choose_english(&mut harness);
        harness.run_steps(2);
        assert_eq!(gelabber_i18n::get(), Locale::En);
        wait_for_label(&mut harness, "Saved.");
        assert!(api.saw("PUT /me/locale"));
        assert!(harness.query_by_label("Language").is_some());
        // The list of areas is in English too.
        assert!(harness.query_by_label("Appearance").is_some());
        assert!(harness.query_by_label("Darstellung").is_none());
        assert_eq!(gelabber_i18n::get(), Locale::En);
        assert_eq!(
            super::prefs::get(&harness.ctx).locale,
            Some(Locale::En),
            "the next start shows it too"
        );
    }

    /// GEL-260: Lena, German, with a time format; `PUT /me/locale` waits for
    /// `answer`, then saves or fails.
    fn clock_api(saves: bool, answer: Arc<AtomicBool>) -> FakeApi {
        let mut user = lena();
        user["time_format"] = "auto".into();
        FakeApi::with_gateway(true, move |method, path, body| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(
                json!({"user": user, "csrf_token": "csrf", "operator": false}),
            )),
            ("GET", "/me") => Some(Reply::json(user.clone())),
            ("PUT", "/me/locale") => {
                while !answer.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                if !saves {
                    return Some(Reply::error(500, "internal"));
                }
                assert_eq!(body, r#"{"time_format":"h12"}"#);
                Some(Reply::json(json!({"locale": "de", "time_format": "h12"})))
            }
            _ => workspace(method, path),
        })
    }

    const EXAMPLE_24: &str = "14:30";
    const EXAMPLE_12: &str = "2:30 PM";

    /// A time format shows at once, before the server answers, and is saved
    /// with the account; another device's choice shows without a reload.
    #[test]
    fn a_time_format_shows_at_once_is_saved_and_follows_other_devices() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _clock = intl::clock_on_this_thread(TimeFormat::Auto);
        let _config = TempConfig::new("time-format-saved");
        let answer = Arc::new(AtomicBool::new(false));
        let api = clock_api(true, answer.clone());
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, EXAMPLE_24);
        click_role(&mut harness, Role::ComboBox, "Zeitformat");
        click_role(&mut harness, Role::ListBoxOption, "12 Stunden");
        wait_for_label(&mut harness, EXAMPLE_12);
        answer.store(true, Ordering::Relaxed);
        wait_for_label(&mut harness, "Gespeichert.");
        assert_eq!(intl::time_format(), TimeFormat::H12);
        api.gateway.push(json!({"op": "tf", "f": "h23"}));
        wait_for_label(&mut harness, EXAMPLE_24);
        assert_eq!(intl::time_format(), TimeFormat::H23);
    }

    #[test]
    fn a_failed_time_format_save_goes_back() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _clock = intl::clock_on_this_thread(TimeFormat::Auto);
        let _config = TempConfig::new("time-format-failed");
        let answer = Arc::new(AtomicBool::new(false));
        let api = clock_api(false, answer.clone());
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, EXAMPLE_24);
        click_role(&mut harness, Role::ComboBox, "Zeitformat");
        click_role(&mut harness, Role::ListBoxOption, "12 Stunden");
        wait_for_label(&mut harness, EXAMPLE_12);
        answer.store(true, Ordering::Relaxed);
        wait_for_label(&mut harness, "Nicht gespeichert. Versuche es noch einmal.");
        assert!(harness.query_by_label(EXAMPLE_24).is_some());
        assert_eq!(intl::time_format(), TimeFormat::Auto);
    }

    /// A failed save goes back to the account's language and says so.
    #[test]
    fn a_failed_language_save_goes_back() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("language-failed");
        let api = language_api(false);
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, "Sprache");
        choose_english(&mut harness);
        // The fake server may answer within the click's frames, so the
        // switch itself is not asserted here (see the test above).
        wait_for(&mut harness, "the save", |_| api.saw("PUT /me/locale"));
        wait_for_label(&mut harness, "Nicht gespeichert. Versuche es noch einmal.");
        assert_eq!(gelabber_i18n::get(), Locale::De);
        assert!(harness.query_by_label("Sprache").is_some());
    }

    /// A save that fails after the page was left still goes back, as the
    /// web's `changeAccountLocale` does in its own catch.
    #[test]
    fn a_language_save_that_fails_elsewhere_goes_back() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("language-failed-elsewhere");
        let mut user = lena();
        user["locale"] = "de".into();
        let release = Arc::new(AtomicBool::new(false));
        let held = release.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(
                json!({"user": user, "csrf_token": "csrf", "operator": false}),
            )),
            ("GET", "/me") => Some(Reply::json(user.clone())),
            ("PUT", "/me/locale") => {
                while !held.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Some(Reply::error(500, "internal"))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, "Sprache");
        choose_english(&mut harness);
        wait_for(&mut harness, "the save", |_| api.saw("PUT /me/locale"));
        assert_eq!(gelabber_i18n::get(), Locale::En);
        // Another area, in English, while the save is under way.
        crate::app::testkit::click_now(&mut harness, "Shortcuts", |h| {
            h.query_by_label("Shortcuts")
                .map(crate::app::testkit::id_of)
        });
        wait_for(&mut harness, "the shortcuts", |h| {
            h.query_by_label("Language").is_none()
        });
        release.store(true, Ordering::Relaxed);
        wait_for(&mut harness, "German again", |_| {
            gelabber_i18n::get() == Locale::De
        });
        assert_eq!(super::prefs::get(&harness.ctx).locale, Some(Locale::De));
    }
}
