//! "Chat" (GEL-344; pages/ChatSettings.tsx): what happens to a message
//! being written, how others see that it is (GEL-81), and when spoilers show
//! (GEL-112).

use egui::{Ui, vec2};
use gelabber_client::{TypingStyle, User};
use gelabber_i18n::{common, settings as texts, shell};

use super::controls::{self, Named, Status};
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

/// The rows after those of the messages themselves.
pub(super) fn rows(ui: &mut Ui, app: &AppCtx, user: &User, s: &mut State) {
    if !s.started {
        s.started = true;
        app.client.load_typing_style();
    }
    let ctx = ui.ctx().clone();
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    controls::switch_row(
        ui,
        "emoticons",
        texts::chat_emoticons(),
        &mut p.emoticons,
        false,
    );
    let labels = Spoilers::ALL.map(Spoilers::label);
    let options: Vec<(String, String)> = labels
        .iter()
        .enumerate()
        .map(|(i, label)| (i.to_string(), (*label).to_owned()))
        .collect();
    let chosen = Spoilers::ALL
        .iter()
        .position(|choice| *choice == p.spoilers);
    let mut key = chosen.unwrap_or(0).to_string();
    let named = Named::new(texts::chat_spoilers()).tip(texts::chat_spoilers_hint());
    if controls::select_row(ui, "spoilers", named, &options, &mut key)
        && let Some(choice) = key.parse().ok().and_then(|i: usize| Spoilers::ALL.get(i))
    {
        p.spoilers = *choice;
    }
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
    typing_style(ui, app, user, s);
}

/// "My typing indicator" (TypingStyleSetting.tsx): the style others see
/// while only this account types, with the line they see below.
fn typing_style(ui: &mut Ui, app: &AppCtx, user: &User, s: &mut State) {
    const STYLES: [TypingStyle; 3] = [TypingStyle::Dots, TypingStyle::Pulse, TypingStyle::Still];
    let known = app.client.with_state(|st| st.typing_style);
    if s.saving.is_some()
        && let Some(result) = settled(app, "set_typing_style")
    {
        s.saving = None;
        match result {
            Ok(()) => s.status.success(ui, common::saved()),
            Err(_) => s.status.error(ui, common::not_saved()),
        }
    }
    let labels = [
        texts::chat_typing_style_dots(),
        texts::chat_typing_style_pulse(),
        texts::chat_typing_style_still(),
    ];
    let shown = s.saving.or(known).unwrap_or_default();
    let current = STYLES.iter().position(|style| *style == shown).unwrap_or(0);
    let name = texts::chat_typing_style();
    if let Some(i) = controls::choice_row(ui, "typing-style", name, &labels, current)
        && known.is_some()
        && !op_pending(app, "set_typing_style")
    {
        s.saving = Some(STYLES[i]);
        s.status.clear();
        app.client.set_typing_style(STYLES[i]);
    }
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), egui::Sense::hover());
    crate::screens::chat::paint_typing(ui, line, &shell::typing_one(&user.name), Some(shown));
    let width = ui.available_width();
    s.status.ui(ui, width);
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    use super::*;
    use crate::app::testkit::{
        FakeApi, Reply, click, click_role, launcher, wait_for, wait_for_label, wait_until_idle,
        workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;
    use parking_lot::Mutex;
    use serde_json::json;
    use std::sync::Arc;

    /// GEL-112 and the emoticons: off and on a click until chosen
    /// otherwise, kept on this device.
    #[test]
    fn emoticons_and_spoilers_are_kept_on_this_device() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("chat-rows");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance#emoticons");
        wait_for_label(&mut harness, "Spoiler anzeigen");
        wait_until_idle(&mut harness);
        let kept = |h: &egui_kittest::Harness<'_, Launcher>| {
            let p = prefs::get(&h.ctx);
            (p.emoticons, p.spoilers)
        };
        assert_eq!(kept(&harness), (false, Spoilers::Click));
        click_role(&mut harness, Role::Switch, texts::chat_emoticons());
        click_role(&mut harness, Role::ComboBox, "Spoiler anzeigen");
        click_role(
            &mut harness,
            Role::ListBoxOption,
            "Auf Servern, die ich moderiere",
        );
        wait_until_idle(&mut harness);
        assert_eq!(kept(&harness), (true, Spoilers::Moderated));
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
        let harness = launcher(&api, "/settings/appearance#typing");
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
}
