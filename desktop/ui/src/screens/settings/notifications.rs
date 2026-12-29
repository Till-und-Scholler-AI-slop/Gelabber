//! "Benachrichtigungen" (components/MessageAlertSettings.tsx,
//! NotificationPrivacy.tsx, NotificationPermission.tsx).

use egui::{Role, Sense, Ui};
use gelabber_client::{NotificationPrivacy, OpState, ReactionNotices};
use gelabber_i18n::{notifications as texts, server_settings};

use super::controls::{self, Scope};
use super::{Section, op_pending, prefs, settled};
use crate::app::AppCtx;
use crate::platform::notify::rules::Kind;
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, announce, load_error};

#[derive(Default)]
pub struct State {
    /// The account setting whose save failed last: its note shows under it.
    failed: Option<Part>,
    saving: bool,
    /// The choice for reactions on its way to the server: shown until it
    /// answers.
    reactions: Option<ReactionNotices>,
    /// The account setting being saved.
    part: Part,
}

/// The account settings `PUT /api/notification-privacy` saves.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Part {
    Reactions,
    Live,
    #[default]
    HideContent,
}

/// The operation of [`gelabber_client::Client::load_notification_privacy`].
const LOAD: &str = "privacy-load";

/// The choices for reactions to my messages (GEL-231), in their order.
const REACTIONS: [ReactionNotices; 3] = [
    ReactionNotices::Off,
    ReactionNotices::Dms,
    ReactionNotices::All,
];

pub fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    controls::section_legend(ui, Section::Messages, texts::alerts_title(), Scope::Device);
    controls::switch_row(
        ui,
        "message-toasts",
        texts::alerts_toasts(),
        None,
        &mut p.message_toasts,
        false,
    );
    controls::switch_row(
        ui,
        "voice-chat-preview",
        texts::alerts_voice_chat(),
        Some(texts::alerts_voice_chat_hint()),
        &mut p.voice_chat_preview,
        false,
    );
    // The desktop app's notifications come from its window, not a tab.
    // The permission note under its switch (NotificationPermission.tsx).
    // The system shows the desktop app's notifications: there is no
    // browser permission to ask for. Without a notification service the
    // switch reads off and cannot be turned on, as the web's does where the
    // browser blocks them; the stored choice stays.
    let service = crate::platform::desktop_info(&ctx).is_none_or(|d| d.system_notifications);
    if service {
        controls::switch_row_noted(
            ui,
            "desktop-notify",
            texts::alerts_desktop_app(),
            &mut p.desktop_notify,
            false,
            texts::alerts_desktop_app_note(),
        );
        // The kinds it shows (GEL-235), set in under the switch they hang on.
        let off = !p.desktop_notify;
        controls::indented(ui, 24.0, |ui| {
            for kind in Kind::ALL {
                let mut on = p.notify_kinds.shows(kind);
                if controls::switch_row(
                    ui,
                    ("notify-kind", kind.key()),
                    kind.label(),
                    None,
                    &mut on,
                    off,
                ) {
                    p.notify_kinds.set(kind, on);
                }
            }
        });
    } else {
        controls::switch_row_noted(
            ui,
            "desktop-notify",
            texts::alerts_desktop_app(),
            &mut false,
            true,
            texts::alerts_desktop_app_none(),
        );
    }
    // Closed without a tray to run in, the app ends and nothing arrives
    // (GEL-247); the switch for it is in "App".
    if crate::platform::desktop_info(&ctx).is_some_and(|d| d.can_hide_in_tray()) {
        ui.add_space(10.0);
        let w = ui.available_width();
        controls::paragraph(ui, texts::alerts_tray_hint(), controls::HINT, c.muted, w);
        if controls::link_line(
            ui,
            "close-to-tray",
            gelabber_i18n::settings::app_close_to_tray(),
        ) {
            app.nav.navigate("/settings/app");
        }
        ui.add_space(12.0);
    }
    // The cue goes with the popup too (GEL-201), so it does not hang on the
    // system notifications.
    // The sound, a way to hear it, and the switch that hangs on it, drawn
    // under it rather than as its peer (GEL-514).
    controls::switch_row_open(
        ui,
        "message-sound",
        texts::alerts_sound(),
        Some(texts::alerts_sound_hint()),
        &mut p.message_sound,
        false,
    );
    let quiet = !p.message_sound || p.call_sound_volume == 0.0 || p.output_volume == 0.0;
    if controls::row(ui, 0.0, 36.0, |ui| {
        super::media::button(ui, texts::alerts_sound_listen(), false, quiet)
    }) {
        app.call.play_sound(gelabber_call::Sound::Message);
    }
    let silent = !p.message_sound;
    controls::indented(ui, 24.0, |ui| {
        controls::switch_row_open(
            ui,
            "open-conversation-sound",
            texts::alerts_open_sound(),
            Some(texts::alerts_open_sound_hint()),
            &mut p.open_conversation_sound,
            silent,
        )
    });
    // Volume and the call sounds are under "Audio" (GEL-247).
    if controls::link_line(ui, "call-sounds", texts::alerts_call_sounds_link()) {
        app.nav.navigate("/settings/audio");
    }
    ui.add_space(12.0);
    controls::group_end(ui);
    controls::switch_row(
        ui,
        "unread-dot",
        texts::alerts_unread_dot(),
        Some(texts::alerts_unread_dot_hint_app()),
        &mut p.unread_dot,
        false,
    );
    controls::switch_row(
        ui,
        "taskbar-flash",
        texts::alerts_flash(),
        Some(texts::alerts_flash_hint()),
        &mut p.taskbar_flash,
        false,
    );
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
    // Closing into the tray (CloseToTray.tsx) is in "App".

    if s.saving
        && let Some(result) = settled(app, "privacy")
    {
        s.saving = false;
        s.reactions = None;
        s.failed = result.is_err().then_some(s.part);
    }
    let known = app.client.with_state(|st| st.notification_privacy);
    // Each PUT carries every setting: none before the server said what the
    // others are.
    let busy = known.is_none() || s.saving || op_pending(app, "privacy");
    // Until the server answered, the default.
    let stored = known.unwrap_or_default();

    ui.add_space(32.0);
    if known.is_none() {
        unknown(ui, app);
    }
    controls::section_legend(
        ui,
        Section::Reactions,
        texts::reactions_title(),
        Scope::Account,
    );
    let labels = [
        texts::reactions_off(),
        texts::reactions_dms(),
        texts::reactions_all(),
    ];
    let shown = s.reactions.unwrap_or(stored.reactions);
    let current = REACTIONS.iter().position(|r| *r == shown).unwrap_or(1);
    let chips = |ui: &mut Ui| controls::chips(ui, "reaction-notices", &labels, current, 36.0, None);
    if let Some(i) = ui.add_enabled_ui(known.is_some(), chips).inner
        && !busy
    {
        s.saving = true;
        s.failed = None;
        s.part = Part::Reactions;
        s.reactions = Some(REACTIONS[i]);
        app.client.set_notification_privacy(NotificationPrivacy {
            reactions: REACTIONS[i],
            ..stored
        });
    }
    failed_note(ui, s, Part::Reactions);

    // Lives announced whatever the message level (GEL-235): this switch
    // for the servers without a choice of their own, at the level "all".
    ui.add_space(32.0);
    controls::section_legend(
        ui,
        Section::LiveNotices,
        texts::live_title(),
        Scope::Account,
    );
    let mut live = stored.live_notices;
    if controls::switch_row(
        ui,
        "live-notices",
        texts::live_notices(),
        Some(texts::live_notices_hint_account()),
        &mut live,
        busy,
    ) {
        s.saving = true;
        s.failed = None;
        s.part = Part::Live;
        app.client.set_notification_privacy(NotificationPrivacy {
            live_notices: live,
            ..stored
        });
    }
    failed_note(ui, s, Part::Live);
    servers(ui, app);

    ui.add_space(32.0);
    controls::section_legend(
        ui,
        Section::LockScreen,
        texts::privacy_title(),
        Scope::Account,
    );
    let mut hide = stored.hide_content;
    if controls::switch_row(
        ui,
        "hide-content",
        texts::privacy_hide_content(),
        Some(texts::privacy_hide_content_hint()),
        &mut hide,
        busy,
    ) {
        s.saving = true;
        s.failed = None;
        s.part = Part::HideContent;
        app.client.set_notification_privacy(NotificationPrivacy {
            hide_content: hide,
            ..stored
        });
    }
    failed_note(ui, s, Part::HideContent);
}

/// The workspace loaded without the account's settings: reads them once
/// more, then says so and offers to try again.
fn unknown(ui: &mut Ui, app: &AppCtx) {
    let (bootstrapped, last) = app
        .client
        .with_state(|st| (st.bootstrapped, st.op(LOAD).cloned()));
    let retry = match last {
        Some(OpState::Failed(_)) => {
            let pressed = load_error(ui, server_settings::safety_load_failed(), false);
            ui.add_space(20.0);
            pressed
        }
        Some(_) => false,
        None => bootstrapped,
    };
    if retry {
        app.client.load_notification_privacy();
    }
}

/// `ServerNotificationLevels`: the servers with a setting of their own, each
/// with the way to its dialog, which links back here (GEL-210).
fn servers(ui: &mut Ui, app: &AppCtx) {
    use crate::screens::shell::overlays::{notify, open_notifications};
    ui.add_space(32.0);
    controls::section_legend(ui, Section::Servers, texts::servers_title(), Scope::Account);
    let rows = app.client.with_state(notify::own_server_settings);
    if rows.is_empty() {
        let none = texts::servers_none();
        let rect = controls::hint(ui, none);
        let shown = ui.interact(rect, ui.scope_id().with("servers-none"), Sense::hover());
        announce(&shown, Role::Label, none);
    }
    let now = app.client.http().server_now();
    for row in &rows {
        let name = texts::servers_change_label(&row.name);
        let change = Button::new(texts::servers_change()).name(&name);
        if notify::own_setting_row(ui, row, now, change) {
            open_notifications(ui.ctx(), notify::Target::server(row.id, &row.name));
        }
        ui.add_space(8.0);
    }
}

/// "Die Einstellung konnte nicht gespeichert werden." under `part` when
/// its save failed.
fn failed_note(ui: &mut Ui, s: &State, part: Part) {
    if s.failed != Some(part) {
        return;
    }
    let danger = Theme::of(ui.ctx()).c.danger;
    ui.add_space(6.0);
    let w = ui.available_width();
    controls::paragraph(ui, texts::privacy_failed(), text::META, danger, w);
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{
        FakeApi, Reply, click_node, click_role, id_of, launcher, wait_for, wait_until_idle,
        workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::platform::{DesktopInfo, show_desktop_info};
    use crate::setup::Launcher;
    use egui::accesskit::{NodeId, Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};

    type Harness = egui_kittest::Harness<'static, Launcher>;

    const SWITCH: &str = "Benachrichtigung, wenn das Gelabber-Fenster nicht im Vordergrund ist";
    const NONE: &str = "Dein System bietet keinen Benachrichtigungsdienst an. Läuft einer, geht der Schalter nach einem Neustart von Gelabber wieder.";

    /// The switch, whether it is on, whether it can be changed, and its note.
    fn switch(harness: &Harness) -> (Option<Toggled>, bool, Option<String>) {
        let node = harness
            .get_all_by_role_and_label(Role::Switch, SWITCH)
            .next()
            .expect(SWITCH);
        let node = node.accesskit_node();
        (
            node.toggled(),
            node.is_disabled(),
            node.description().map(|d| d.to_string()),
        )
    }

    /// GEL-204: both switches are on until changed, and each changes its own
    /// setting.
    #[test]
    fn the_unread_dot_and_the_taskbar_flash_can_be_switched_off() {
        let _config = TempConfig::new("settings-unread-dot-flash");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/notifications");
        let dot = "Punkt für ungelesene Nachrichten anzeigen";
        let flash = "Taskleiste bei Direktnachrichten blinken lassen";
        let chosen = |harness: &Harness| {
            let p = super::prefs::get(&harness.ctx);
            (p.unread_dot, p.taskbar_flash)
        };
        let shown = |harness: &Harness| {
            [dot, flash].map(|label| {
                let node = harness
                    .get_all_by_role_and_label(Role::Switch, label)
                    .next()
                    .expect(label);
                node.accesskit_node().toggled() == Some(Toggled::True)
            })
        };
        /// The row, which holds the switch of the same name.
        fn row(h: &egui_kittest::Harness<'_, Launcher>, label: &str) -> Option<NodeId> {
            h.query_all_by_role_and_label(Role::Switch, label)
                .next()
                .map(id_of)
        }
        wait_for(&mut harness, dot, |h| row(h, dot).is_some());
        assert_eq!(shown(&harness), [true, true]);
        // Under the kinds of system notification (GEL-235).
        harness
            .get_all_by_role_and_label(Role::Switch, flash)
            .next()
            .expect(flash)
            .scroll_to_me();
        harness.run_steps(3);
        click_node(&mut harness, dot, |h| row(h, dot));
        harness.run_steps(3);
        assert_eq!(chosen(&harness), (false, true));
        click_node(&mut harness, flash, |h| row(h, flash));
        harness.run_steps(3);
        assert_eq!(chosen(&harness), (false, false));
        assert_eq!(shown(&harness), [false, false]);
    }

    /// GEL-235: the four kinds of system notification are on until
    /// switched off, each changes its own, and they rest while the
    /// notifications are off.
    #[test]
    fn the_kinds_of_system_notification_can_be_switched_off() {
        use crate::platform::notify::rules::{Kind, Kinds};
        let _config = TempConfig::new("settings-notify-kinds");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/notifications");
        let labels = [
            "Servernachrichten",
            "Direktnachrichten",
            "Freundschafts- und Nachrichtenanfragen",
            "Anrufe und Live",
        ];
        fn node(h: &egui_kittest::Harness<'_, Launcher>, label: &str) -> (Option<Toggled>, bool) {
            let node = h
                .get_all_by_role_and_label(Role::Switch, label)
                .next()
                .expect(label);
            let node = node.accesskit_node();
            (node.toggled(), node.is_disabled())
        }
        fn row(h: &egui_kittest::Harness<'_, Launcher>, label: &str) -> Option<NodeId> {
            h.query_all_by_role_and_label(Role::Switch, label)
                .next()
                .map(id_of)
        }
        wait_for(&mut harness, labels[3], |h| row(h, labels[3]).is_some());
        for label in labels {
            assert_eq!(
                node(&harness, label),
                (Some(Toggled::True), false),
                "{label}"
            );
        }
        click_node(&mut harness, labels[1], |h| row(h, labels[1]));
        harness.run_steps(3);
        let mut chosen = Kinds::default();
        chosen.set(Kind::Dm, false);
        assert_eq!(super::prefs::get(&harness.ctx).notify_kinds, chosen);
        assert_eq!(node(&harness, labels[1]).0, Some(Toggled::False));
        assert_eq!(node(&harness, labels[0]).0, Some(Toggled::True));
        click_node(&mut harness, SWITCH, |h| row(h, SWITCH));
        harness.run_steps(3);
        for label in labels {
            assert!(node(&harness, label).1, "{label} rests");
        }
    }

    /// GEL-235: the account's "Live-Hinweise" is on until switched off, and
    /// a change is saved with the account's other settings as they were.
    #[test]
    fn the_accounts_live_notices_are_saved_for_the_account() {
        use crate::app::testkit::Reply;
        use std::sync::{Arc, Mutex};
        let _config = TempConfig::new("settings-live-notices");
        let sent = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
        let log = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("PUT", "/notification-privacy") => {
                let patch: serde_json::Value = serde_json::from_str(body).expect("json");
                log.lock().expect("lock").push(patch.clone());
                Some(Reply::json(patch))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/settings/notifications");
        let live = "Live-Hinweise";
        fn state(h: &egui_kittest::Harness<'_, Launcher>, live: &str) -> Option<Toggled> {
            h.get_all_by_role_and_label(Role::Switch, live)
                .next()
                .expect(live)
                .accesskit_node()
                .toggled()
        }
        wait_for(&mut harness, live, |h| {
            h.query_all_by_role_and_label(Role::Switch, live)
                .next()
                .is_some_and(|n| !n.accesskit_node().is_disabled())
        });
        assert_eq!(state(&harness, live), Some(Toggled::True));
        harness
            .get_all_by_role_and_label(Role::Switch, live)
            .next()
            .expect(live)
            .scroll_to_me();
        harness.run_steps(3);
        click_node(&mut harness, live, |h| {
            h.query_all_by_role_and_label(Role::Switch, live)
                .next()
                .map(id_of)
        });
        wait_for(&mut harness, "the answer", |h| {
            state(h, live) == Some(Toggled::False)
        });
        assert_eq!(
            *sent.lock().expect("lock"),
            [serde_json::json!({
                "hide_content": false,
                "reactions": "dms",
                "live_notices": false,
            })]
        );
    }

    /// GEL-838: a PUT carries every setting of the account, so none goes out
    /// while they are unknown: it would switch "hide content" off. Read
    /// again, a switch changes only its own.
    #[test]
    fn unknown_account_settings_are_read_before_they_can_change() {
        use parking_lot::Mutex;
        use serde_json::{Value, json};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let _config = TempConfig::new("settings-privacy-unknown");
        let up = Arc::new(AtomicBool::new(false));
        let puts: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (serve, sent) = (up.clone(), puts.clone());
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/notification-privacy") if !serve.load(Ordering::SeqCst) => {
                Some(Reply::error(503, "unavailable"))
            }
            ("GET", "/notification-privacy") => Some(Reply::json(
                json!({"hide_content": true, "reactions": "all", "live_notices": true}),
            )),
            ("PUT", "/notification-privacy") => {
                let body: Value = serde_json::from_str(body).ok()?;
                sent.lock().push(body.clone());
                Some(Reply::json(body))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/settings/notifications");
        let live = "Live-Hinweise";
        let hide = gelabber_i18n::notifications::privacy_hide_content();
        fn state(h: &egui_kittest::Harness<'_, Launcher>, label: &str) -> (Option<Toggled>, bool) {
            let node = h
                .get_all_by_role_and_label(Role::Switch, label)
                .next()
                .expect(label);
            let node = node.accesskit_node();
            (node.toggled(), node.is_disabled())
        }
        wait_for(&mut harness, live, |h| {
            h.query_all_by_role_and_label(Role::Switch, live)
                .next()
                .is_some()
        });
        wait_until_idle(&mut harness);
        assert!(state(&harness, live).1, "Live notices cannot change yet");
        assert!(state(&harness, hide).1, "nor can the hidden content");
        let everywhere = gelabber_i18n::notifications::reactions_all();
        let chip = harness.get_by_role_and_label(Role::RadioButton, everywhere);
        assert!(chip.accesskit_node().is_disabled(), "nor the reactions");

        harness
            .get_by_role_and_label(Role::Button, "Erneut versuchen")
            .scroll_to_me();
        harness.run_steps(3);
        up.store(true, Ordering::SeqCst);
        crate::app::testkit::click_role_now(&mut harness, Role::Button, "Erneut versuchen");
        wait_for(&mut harness, "the stored settings", |h| {
            state(h, hide) == (Some(Toggled::True), false)
        });
        harness
            .get_all_by_role_and_label(Role::Switch, live)
            .next()
            .expect(live)
            .scroll_to_me();
        harness.run_steps(3);
        click_node(&mut harness, live, |h| {
            h.query_all_by_role_and_label(Role::Switch, live)
                .next()
                .map(id_of)
        });
        wait_for(&mut harness, "the save", |_| !puts.lock().is_empty());
        assert_eq!(
            *puts.lock(),
            [json!({"hide_content": true, "reactions": "all", "live_notices": false})]
        );
    }

    /// GEL-514: the cue can be heard from its row, and the switch that
    /// hangs on it is drawn under it, set in.
    #[test]
    fn the_cue_can_be_heard_and_the_dependent_switch_is_set_in() {
        let _config = TempConfig::new("settings-notify-listen");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/notifications");
        let sound = "Ton bei neuen Nachrichten";
        let open = "Ton für die geöffnete Unterhaltung";
        fn row(h: &egui_kittest::Harness<'_, Launcher>, label: &str) -> Option<NodeId> {
            h.query_all_by_role_and_label(Role::Switch, label)
                .next()
                .map(id_of)
        }
        wait_for(&mut harness, open, |h| row(h, open).is_some());
        let left = |h: &Harness, label: &str| {
            h.get_all_by_role_and_label(Role::Switch, label)
                .next()
                .expect(label)
                .accesskit_node()
                .bounding_box()
                .expect("placed")
                .x0
        };
        assert!(
            left(&harness, open) >= left(&harness, sound) + 23.5,
            "{} {}",
            left(&harness, open),
            left(&harness, sound)
        );
        let listen = |h: &Harness| {
            h.get_by_role_and_label(Role::Button, "Anhören")
                .accesskit_node()
                .is_disabled()
        };
        assert!(!listen(&harness));
        // Without the sound there is nothing to hear.
        click_node(&mut harness, sound, |h| row(h, sound));
        harness.run_steps(3);
        assert!(!super::prefs::get(&harness.ctx).message_sound);
        assert!(listen(&harness));
    }

    /// GEL-231: "Reaktionen auf meine Nachrichten" shows the stored choice,
    /// and a choice is saved with the account's other settings as they were.
    #[test]
    fn the_reactions_choice_is_saved_for_the_account() {
        use parking_lot::Mutex;
        use serde_json::{Value, json};
        use std::sync::Arc;

        let _config = TempConfig::new("settings-reaction-notices");
        let puts: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sent = puts.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/notification-privacy") => Some(Reply::json(
                json!({"hide_content": true, "reactions": "dms", "live_notices": true}),
            )),
            ("PUT", "/notification-privacy") => {
                let body: Value = serde_json::from_str(body).ok()?;
                sent.lock().push(body.clone());
                Some(Reply::json(body))
            }
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/settings/notifications");
        /// The choice the chips show.
        fn chosen(h: &egui_kittest::Harness<'_, Launcher>) -> Vec<&'static str> {
            ["Aus", "In Direktnachrichten", "Überall"]
                .into_iter()
                .filter(|label| {
                    h.query_all_by_role_and_label(Role::RadioButton, label)
                        .any(|n| n.accesskit_node().toggled() == Some(Toggled::True))
                })
                .collect()
        }
        wait_for(&mut harness, "the stored choice", |h| {
            api.saw("GET /notification-privacy")
                && h.query_all_by_role_and_label(Role::RadioButton, "Überall")
                    .next()
                    .is_some()
        });
        wait_until_idle(&mut harness);
        assert_eq!(chosen(&harness), ["In Direktnachrichten"]);
        // Further down the page than the window reaches.
        harness
            .get_by_role_and_label(Role::RadioButton, "Überall")
            .scroll_to_me();
        harness.run_steps(4);
        click_role(&mut harness, Role::RadioButton, "Überall");
        wait_for(&mut harness, "the save", |_| !puts.lock().is_empty());
        assert_eq!(
            *puts.lock(),
            [json!({"hide_content": true, "reactions": "all", "live_notices": true})]
        );
        wait_for(&mut harness, "the saved choice", |h| {
            chosen(h) == ["Überall"]
        });
    }

    /// GEL-201 design pass: a system without a notification service shows
    /// no switch that reads on and promises notifications that never come.
    #[test]
    fn the_switch_is_off_where_the_system_shows_no_notifications() {
        let _config = TempConfig::new("settings-notify-service");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/notifications");
        wait_for(&mut harness, SWITCH, |h| {
            h.query_all_by_role_and_label(Role::Switch, SWITCH)
                .next()
                .is_some()
        });
        let info = |service| DesktopInfo {
            system_notifications: service,
            ..DesktopInfo::default()
        };
        show_desktop_info(&harness.ctx, Some(info(true)));
        harness.run_steps(3);
        assert_eq!(
            switch(&harness),
            (
                Some(Toggled::True),
                false,
                Some(
                    "Benachrichtigungen laufen über dein System. Sperrbildschirm und „Nicht stören“ stellst du dort ein."
                        .into()
                )
            )
        );

        show_desktop_info(&harness.ctx, Some(info(false)));
        harness.run_steps(3);
        assert_eq!(
            switch(&harness),
            (Some(Toggled::False), true, Some(NONE.into()))
        );
        // The stored choice stays for a later start with a service.
        assert!(super::prefs::get(&harness.ctx).desktop_notify);
    }

    /// GEL-210: the servers with a setting of their own, each with the way
    /// to its dialog, which leads back here.
    #[test]
    fn a_servers_level_leads_to_its_dialog_and_back() {
        use crate::app::testkit::{HOME, click, wait_for_label, wait_for_path};
        use crate::screens::shell::overlays::{notify::Target, open_notifications};
        let _config = TempConfig::new("settings-server-levels");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/notification-settings") => Some(Reply::json(serde_json::json!([{
                "scope": "server", "id": HOME, "level": "mentions",
                "muted": true, "muted_until": null, "voice": false, "live": null,
                "suppress_everyone": false
            }]))),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/settings/notifications");
        let change = "Benachrichtigungen von Wohnzimmer ändern";
        wait_for_label(&mut harness, change);
        harness.get_by_label("Nur @Erwähnungen");
        harness.get_by_label("Stumm, bis du es aufhebst");
        harness.get_by_label(change).scroll_to_me();
        wait_until_idle(&mut harness);
        click(&mut harness, change);
        let title = "Benachrichtigungen: Wohnzimmer";
        wait_for_label(&mut harness, title);

        // From the server's own page the link leads here.
        let server = format!("/s/{HOME}");
        harness.state_mut().app().expect("app").navigate(&server);
        wait_for_path(&mut harness, &server);
        let id = HOME.parse().expect("id");
        open_notifications(&harness.ctx.clone(), Target::server(id, "Wohnzimmer"));
        let link = "Alle Benachrichtigungseinstellungen";
        wait_for_label(&mut harness, link);
        harness.get_by_label(link).scroll_to_me();
        wait_until_idle(&mut harness);
        click(&mut harness, link);
        wait_for_path(&mut harness, "/settings/notifications");
        wait_for(&mut harness, "no dialog", |h| {
            h.query_by_label(title).is_none()
        });
    }

    #[test]
    fn without_a_servers_setting_the_page_says_so() {
        use crate::app::testkit::wait_for_label;
        let _config = TempConfig::new("settings-no-server-levels");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/notifications");
        wait_for_label(
            &mut harness,
            "Noch kein Server hat eine eigene Einstellung. Du legst sie im Menü eines Servers fest.",
        );
    }
}
