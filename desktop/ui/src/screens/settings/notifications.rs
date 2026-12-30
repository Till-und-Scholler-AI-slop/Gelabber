//! "Benachrichtigungen": what the system shows and what plays a sound, per
//! kind of message in a small table, then what happens in the app itself and
//! the servers with settings of their own.

use egui::{Rect, Role, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{NotificationPrivacy, OpState, ReactionNotices};
use gelabber_i18n::{notifications as texts, server_settings, settings};

use super::controls::{self, Named, RowButton};
use super::pages::Page;
use super::{op_pending, prefs, search, settled};
use crate::app::AppCtx;
use crate::platform::notify::rules::Kind;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, Switch, load_error, unfold};

/// The account's settings that `PUT /api/notification-privacy` saves, here
/// and under "Privatsphäre".
#[derive(Default)]
pub struct State {
    /// The setting whose save failed last: its note shows under it.
    failed: Option<Part>,
    saving: bool,
    /// The choice for reactions on its way to the server: shown until it
    /// answers.
    reactions: Option<ReactionNotices>,
    /// The setting being saved.
    part: Part,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Part {
    Reactions,
    Live,
    #[default]
    HideContent,
}

impl State {
    /// Takes the answer to the last save.
    pub(super) fn poll(&mut self, app: &AppCtx) {
        if self.saving
            && let Some(result) = settled(app, "privacy")
        {
            self.saving = false;
            self.reactions = None;
            self.failed = result.is_err().then_some(self.part);
        }
    }

    /// What the server said the settings are, the default until then; and
    /// whether they can be changed now: each save carries all of them.
    pub(super) fn stored(&self, app: &AppCtx) -> (NotificationPrivacy, bool) {
        let known = app.client.with_state(|st| st.notification_privacy);
        let busy = known.is_none() || self.saving || op_pending(app, "privacy");
        (known.unwrap_or_default(), busy)
    }

    pub(super) fn save(&mut self, app: &AppCtx, part: Part, next: NotificationPrivacy) {
        self.saving = true;
        self.failed = None;
        self.part = part;
        app.client.set_notification_privacy(next);
    }

    /// Says under `part` that its save failed.
    pub(super) fn failed_note(&self, ui: &mut Ui, part: Part) {
        if self.failed == Some(part) {
            controls::failed(ui, "gelabber-notices-failed", texts::privacy_failed());
        }
    }
}

/// The operation of [`gelabber_client::Client::load_notification_privacy`].
const LOAD: &str = "privacy-load";

/// The choices for reactions to my messages (GEL-231), in their order.
const REACTIONS: [ReactionNotices; 3] = [
    ReactionNotices::Off,
    ReactionNotices::Dms,
    ReactionNotices::All,
];

/// The page; the address a row on it leads to, once it was pressed.
pub fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut State) -> Option<String> {
    let ctx = ui.ctx().clone();
    s.poll(app);
    if app
        .client
        .with_state(|st| st.notification_privacy.is_none())
    {
        unknown(ui, app);
    }
    let mut to = None;
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    let info = crate::platform::desktop_info(&ctx);
    // Without a notification service the switch reads off and cannot be
    // turned on; the stored choice stays.
    let service = info.as_ref().is_none_or(|d| d.system_notifications);
    // Closed without a tray to run in, the app ends and nothing arrives
    // (GEL-247).
    let ends = info
        .as_ref()
        .is_some_and(|d| d.can_hide_in_tray() && !d.close_to_tray);
    let name = Named::new(texts::alerts_desktop_app());
    if service {
        controls::switch_row(
            ui,
            "desktop-notify",
            name.hint(ends.then(texts::alerts_tray_hint))
                .tip(texts::alerts_desktop_app_note()),
            &mut p.desktop_notify,
            false,
        );
    } else {
        let name = name.hint(texts::alerts_desktop_app_none());
        controls::switch_row(ui, "desktop-notify", name, &mut false, true);
    }
    let shows = service && p.desktop_notify;
    let id = ui.scope_id().with("tray");
    unfold(ui, id, shows && ends, |ui| {
        if controls::page_row(ui, settings::app_close_to_tray(), None) {
            to = Some(search::href(Page::App, "close-to-tray"));
        }
    });
    kinds(ui, &mut p, shows);
    let listen = RowButton::new(texts::alerts_sound_listen())
        .disabled(p.call_sound_volume == 0.0 || p.output_volume == 0.0);
    if controls::action_row(ui, texts::alerts_sound(), "", None, Some(listen)) {
        app.call.preview_sound(gelabber_call::Sound::Message);
    }
    if controls::page_row(ui, texts::alerts_call_sounds_link(), None) {
        to = Some(search::href(Page::Media, "call-sounds"));
    }
    account(ui, app, s);

    controls::group_gap(ui);
    controls::group_legend(ui, texts::in_app_title());
    controls::switch_row(
        ui,
        "message-toasts",
        texts::alerts_toasts(),
        &mut p.message_toasts,
        false,
    );
    controls::switch_row(
        ui,
        "voice-chat-preview",
        texts::alerts_voice_chat(),
        &mut p.voice_chat_preview,
        false,
    );
    let silent = !p.sound_kinds.any();
    controls::switch_row(
        ui,
        "open-conversation-sound",
        texts::alerts_open_sound(),
        &mut p.open_conversation_sound,
        silent,
    );
    controls::switch_row(
        ui,
        "unread-dot",
        Named::new(texts::alerts_unread_dot()).hint(texts::alerts_unread_dot_hint_app()),
        &mut p.unread_dot,
        false,
    );
    controls::switch_row(
        ui,
        "taskbar-flash",
        texts::alerts_flash(),
        &mut p.taskbar_flash,
        false,
    );
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
    servers(ui, app);
    to
}

/// How wide a column of the table is.
const CELL: f32 = 72.0;

/// The table: per kind whether the system shows it and whether it plays the
/// message sound. The sound goes with the popup too (GEL-201), so it does
/// not hang on the system's notifications.
fn kinds(ui: &mut Ui, p: &mut prefs::Prefs, shows: bool) {
    let c = Theme::of(ui.ctx()).c;
    let columns = [texts::column_notice(), texts::column_sound()];
    let width = ui.available_width();
    ui.add_space(space::S2);
    let (head, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    let cell = |row: Rect, i: usize| {
        let left = row.right() - CELL * (columns.len() - i) as f32;
        Rect::from_min_size(pos2(left, row.top()), vec2(CELL, row.height()))
    };
    for (i, column) in columns.iter().enumerate() {
        let block = Block::single(ui, column, text::GROUP, c.muted);
        let at = cell(head, i).center() - block.size() / 2.0;
        block.paint(ui.painter(), at);
    }
    for kind in Kind::ALL {
        let size = vec2(CELL * columns.len() as f32, 22.0);
        controls::setting_row(ui, kind.label(), size, |ui| {
            let row = ui.max_rect();
            for (i, column) in columns.iter().enumerate() {
                let (kinds, enabled) = if i == 0 {
                    (&mut p.notify_kinds, shows)
                } else {
                    (&mut p.sound_kinds, true)
                };
                let mut on = kinds.shows(kind);
                let at = Rect::from_center_size(cell(row, i).center(), vec2(38.0, 22.0));
                let builder = UiBuilder::new().max_rect(at).id_salt((kind.key(), i));
                let switch = controls::place(ui, builder, |ui| {
                    ui.add(Switch::new(&mut on).disabled(!enabled))
                });
                let name = format!("{}: {column}", kind.label());
                switch.widget_info(|| egui::WidgetInfo::selected(Role::Switch, enabled, on, &name));
                if switch.changed() {
                    kinds.set(kind, on);
                }
            }
        });
    }
}

/// What the account decides for all its devices: who is told of reactions
/// (GEL-231), and of a Live on the servers without a choice of their own
/// (GEL-235).
fn account(ui: &mut Ui, app: &AppCtx, s: &mut State) {
    let (stored, busy) = s.stored(app);
    let labels = [
        texts::reactions_off(),
        texts::reactions_dms(),
        texts::reactions_all(),
    ];
    let options: Vec<(String, String)> = labels
        .iter()
        .enumerate()
        .map(|(i, label)| (i.to_string(), (*label).to_owned()))
        .collect();
    let shown = s.reactions.unwrap_or(stored.reactions);
    let current = REACTIONS.iter().position(|r| *r == shown).unwrap_or(1);
    let mut key = current.to_string();
    let name = texts::reactions_title();
    let row = |ui: &mut Ui| controls::select_row(ui, "reaction-notices", name, &options, &mut key);
    let known = app
        .client
        .with_state(|st| st.notification_privacy.is_some());
    let changed = ui.add_enabled_ui(known, row).inner;
    if changed
        && !busy
        && let Some(reactions) = key.parse().ok().and_then(|i: usize| REACTIONS.get(i))
    {
        s.reactions = Some(*reactions);
        let next = NotificationPrivacy {
            reactions: *reactions,
            ..stored
        };
        s.save(app, Part::Reactions, next);
    }
    s.failed_note(ui, Part::Reactions);
    let mut live = stored.live_notices;
    let named = Named::new(texts::live_notices()).tip(texts::live_notices_hint_account());
    if controls::switch_row(ui, "live-notices", named, &mut live, busy) {
        let next = NotificationPrivacy {
            live_notices: live,
            ..stored
        };
        s.save(app, Part::Live, next);
    }
    s.failed_note(ui, Part::Live);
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

/// The servers with a setting of their own, each with the way to its dialog,
/// which links back here (GEL-210).
fn servers(ui: &mut Ui, app: &AppCtx) {
    use crate::screens::shell::overlays::{notify, open_notifications};
    controls::group_gap(ui);
    controls::group_legend(ui, texts::servers_title());
    let rows = app.client.with_state(notify::own_server_settings);
    if rows.is_empty() {
        controls::empty(ui, texts::servers_none());
    }
    let now = app.client.http().server_now();
    for row in &rows {
        let name = texts::servers_change_label(&row.name);
        let change = Button::new(texts::servers_change()).name(&name);
        if notify::own_setting_row(ui, row, now, change) {
            open_notifications(ui.ctx(), notify::Target::server(row.id, &row.name));
        }
        ui.add_space(space::S2);
    }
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

    const SWITCH: &str = "Benachrichtigungen vom System";
    const NONE: &str = "Dein System zeigt keine Benachrichtigungen.";

    const REACTIONS: &str = "Reaktionen auf deine Nachrichten";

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
        let dot = "Punkt für Ungelesenes";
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
            "Server: Meldung",
            "Direktnachrichten: Meldung",
            "Anfragen: Meldung",
            "Anrufe und Live: Meldung",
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
        let reactions = harness.get_by_role_and_label(Role::ComboBox, REACTIONS);
        assert!(
            reactions.accesskit_node().is_disabled(),
            "nor the reactions"
        );

        harness
            .get_by_role_and_label(Role::Button, "Erneut versuchen")
            .scroll_to_me();
        harness.run_steps(3);
        up.store(true, Ordering::SeqCst);
        crate::app::testkit::click_role_now(&mut harness, Role::Button, "Erneut versuchen");
        wait_for(&mut harness, "the stored settings", |h| {
            state(h, live) == (Some(Toggled::True), false)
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

    /// GEL-514, GEL-910: the cue can be heard from its row, each kind has a
    /// sound of its own beside its notice, and the sound of the open
    /// conversation rests once no kind has one.
    #[test]
    fn the_cue_can_be_heard_and_switched_off_per_kind() {
        use crate::platform::notify::rules::Kind;
        let _config = TempConfig::new("settings-notify-listen");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/notifications");
        let open = "Ton für die geöffnete Unterhaltung";
        let node = |h: &Harness, label: &str| {
            let node = h.get_by_role_and_label(Role::Switch, label);
            let node = node.accesskit_node();
            (node.toggled(), node.is_disabled())
        };
        wait_for(&mut harness, open, |h| {
            h.query_by_role_and_label(Role::Switch, open).is_some()
        });
        assert!(!node(&harness, open).1);
        let listen = harness.get_by_role_and_label(Role::Button, "Anhören");
        assert!(!listen.accesskit_node().is_disabled());
        for kind in Kind::ALL {
            click_role(
                &mut harness,
                Role::Switch,
                &format!("{}: Ton", kind.label()),
            );
            harness.run_steps(3);
            let p = super::prefs::get(&harness.ctx);
            assert!(!p.sound_kinds.shows(kind) && p.notify_kinds.shows(kind));
        }
        assert!(node(&harness, open).1);
        // The notices have nothing to do with it.
        assert_eq!(
            node(&harness, "Direktnachrichten: Meldung"),
            (Some(Toggled::True), false)
        );
    }

    /// GEL-231: "Reaktionen auf deine Nachrichten" shows the stored choice,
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
        let chosen = |h: &egui_kittest::Harness<'_, Launcher>| {
            h.query_by_role_and_label(Role::ComboBox, REACTIONS)
                .and_then(|n| n.accesskit_node().value())
        };
        wait_for(&mut harness, "the stored choice", |h| {
            chosen(h).as_deref() == Some("In Direktnachrichten")
                && api.saw("GET /notification-privacy")
        });
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::ComboBox, REACTIONS);
        click_role(&mut harness, Role::ListBoxOption, "Überall");
        wait_for(&mut harness, "the save", |_| !puts.lock().is_empty());
        assert_eq!(
            *puts.lock(),
            [json!({"hide_content": true, "reactions": "all", "live_notices": true})]
        );
        wait_for(&mut harness, "the saved choice", |h| {
            chosen(h).as_deref() == Some("Überall")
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
                Some("„Nicht stören“ stellst du im System ein.".into())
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
        click(&mut harness, "Mehr");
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
        wait_for_label(&mut harness, "Noch keine Ausnahmen.");
    }
}
