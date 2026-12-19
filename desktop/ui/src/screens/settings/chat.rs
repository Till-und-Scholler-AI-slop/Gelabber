//! "Chat" (GEL-344; pages/ChatSettings.tsx): what happens to a message
//! being written, how others see that it is (GEL-81), and when spoilers show
//! (GEL-112).

use egui::{Ui, vec2};
use gelabber_client::{OpState, TypingStyle, User};
use gelabber_i18n::{common, settings as texts, shell};

use super::controls::{self, Scope, Status};
use super::prefs::Spoilers;
use super::{op_pending, prefs, settled};
use crate::app::AppCtx;

#[derive(Default)]
pub struct State {
    started: bool,
    /// The typing style chosen last, until the server answered.
    saving: Option<TypingStyle>,
    status: Status,
}

pub fn area(ui: &mut Ui, app: &AppCtx, user: &User, s: &mut State) {
    if !s.started {
        s.started = true;
        app.client.load_typing_style();
    }
    writing(ui);
    typing_style(ui, app, user, s);
    spoilers(ui);
}

fn writing(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    controls::group_legend(ui, texts::chat_writing(), Some(Scope::Device));
    let mut emoticons = prefs::get(&ctx).emoticons;
    controls::switch_row(
        ui,
        "emoticons",
        texts::chat_emoticons(),
        Some(texts::chat_emoticons_hint()),
        &mut emoticons,
        false,
    );
    prefs::update(&ctx, |p| p.emoticons = emoticons);
}

fn spoilers(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    ui.add_space(32.0);
    controls::group_legend(ui, texts::chat_spoilers(), Some(Scope::Device));
    let current = prefs::get(&ctx).spoilers;
    let chosen = Spoilers::ALL.iter().position(|choice| *choice == current);
    let labels = Spoilers::ALL.map(Spoilers::label);
    if let Some(i) = controls::chips(ui, "spoilers", &labels, chosen.unwrap_or(0), 36.0, None) {
        prefs::update(&ctx, |p| p.spoilers = Spoilers::ALL[i]);
    }
    ui.add_space(10.0);
    controls::hint(ui, texts::chat_spoilers_hint());
}

/// "My typing indicator" (TypingStyleSetting.tsx): the style others see
/// while only this account types, with the line they see below.
fn typing_style(ui: &mut Ui, app: &AppCtx, user: &User, s: &mut State) {
    const STYLES: [TypingStyle; 3] = [TypingStyle::Dots, TypingStyle::Pulse, TypingStyle::Still];
    let (known, none_here) = app.client.with_state(|st| {
        let failed = match st.op("typing_style") {
            Some(OpState::Failed(error)) => error.code() == "not_found",
            _ => false,
        };
        (st.typing_style, failed)
    });
    // A v0.22 server has no styles; remove in v0.24.
    if none_here {
        return;
    }
    if s.saving.is_some()
        && let Some(result) = settled(app, "set_typing_style")
    {
        s.saving = None;
        match result {
            Ok(()) => s.status.success(ui, common::saved()),
            Err(_) => s.status.error(ui, common::not_saved()),
        }
    }
    ui.add_space(32.0);
    controls::group_legend(ui, texts::chat_typing_style(), Some(Scope::Account));
    let labels = [
        texts::chat_typing_style_dots(),
        texts::chat_typing_style_pulse(),
        texts::chat_typing_style_still(),
    ];
    let shown = s.saving.or(known).unwrap_or_default();
    let current = STYLES.iter().position(|style| *style == shown).unwrap_or(0);
    if let Some(i) = controls::chips(ui, "typing-style", &labels, current, 36.0, None)
        && known.is_some()
        && !op_pending(app, "set_typing_style")
    {
        s.saving = Some(STYLES[i]);
        s.status.clear();
        app.client.set_typing_style(STYLES[i]);
    }
    ui.add_space(14.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), egui::Sense::hover());
    crate::screens::chat::paint_typing(ui, line, &shell::typing_one(&user.name), Some(shown));
    ui.add_space(10.0);
    controls::hint(ui, texts::chat_typing_style_hint());
    let width = ui.available_width();
    s.status.ui(ui, width);
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    use super::*;
    use crate::app::testkit::{
        FakeApi, Reply, click, launcher, wait_for, wait_for_label, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;
    use parking_lot::Mutex;
    use serde_json::json;
    use std::sync::Arc;

    /// Off until switched on, and kept on this device.
    #[test]
    fn the_emoticon_switch_is_off_until_switched_on() {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(600.0, 300.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                writing(ui);
            });
        harness.run_steps(2);
        assert!(!prefs::get(&harness.ctx).emoticons);
        // The row and its knob are both the switch.
        let mut switches = harness.query_all_by_label(texts::chat_emoticons());
        switches.next().expect("switch").click();
        drop(switches);
        harness.run_steps(2);
        assert!(prefs::get(&harness.ctx).emoticons);
    }

    /// GEL-112: on a click until chosen otherwise, kept on this device.
    #[test]
    fn spoilers_show_on_a_click_until_chosen_otherwise() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(700.0, 300.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                spoilers(ui);
            });
        harness.run_steps(2);
        assert_eq!(prefs::get(&harness.ctx).spoilers, Spoilers::Click);
        let moderated = "Auf Servern, die ich moderiere";
        harness.get_by_label(moderated).click();
        harness.run_steps(2);
        assert_eq!(prefs::get(&harness.ctx).spoilers, Spoilers::Moderated);
    }

    /// Lena's settings area on a server whose `/me/typing-style` answers
    /// with `style`.
    fn chat_area(
        style: impl Fn(&str, &str) -> Reply + Send + Sync + 'static,
    ) -> (FakeApi, egui_kittest::Harness<'static, Launcher>) {
        let api = FakeApi::start(true, move |method, path, body| match path {
            "/me/typing-style" => Some(style(method, body)),
            _ => workspace(method, path),
        });
        let harness = launcher(&api, "/settings/chat");
        (api, harness)
    }

    fn chosen(harness: &egui_kittest::Harness<'_, Launcher>, label: &str) -> bool {
        let radio = harness.get_by_role_and_label(egui::accesskit::Role::RadioButton, label);
        radio.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
            || radio.accesskit_node().is_selected() == Some(true)
    }

    /// GEL-81: the account's style shows, and another one is saved.
    #[test]
    fn the_typing_style_is_the_accounts_and_is_saved() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("typing-style");
        let sent = Arc::new(Mutex::new(Vec::new()));
        let bodies = sent.clone();
        let (_api, mut harness) = chat_area(move |method, body| {
            if method == "GET" {
                return Reply::json(json!({"style": "still"}));
            }
            let body: serde_json::Value = serde_json::from_str(body).unwrap();
            bodies.lock().push(body.clone());
            Reply::json(body)
        });
        wait_for(&mut harness, "the account's style", |h| {
            h.query_by_label("Stehende Punkte").is_some() && chosen(h, "Stehende Punkte")
        });
        click(&mut harness, "Pulsieren");
        wait_for_label(&mut harness, "Gespeichert.");
        assert!(chosen(&harness, "Pulsieren") && !chosen(&harness, "Stehende Punkte"));
        assert_eq!(*sent.lock(), [json!({"style": "pulse"})]);
    }

    /// A v0.22 server has no styles: no setting (remove in v0.24).
    #[test]
    fn a_v0_22_server_shows_no_typing_style() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("typing-style-v022");
        let (api, mut harness) = chat_area(|_, _| Reply::error(404, "not_found"));
        wait_for(&mut harness, "the area without the styles", |h| {
            api.saw("GET /me/typing-style")
                && h.query_all_by_label(texts::chat_emoticons())
                    .next()
                    .is_some()
                && h.query_by_label("Pulsieren").is_none()
        });
    }
}
