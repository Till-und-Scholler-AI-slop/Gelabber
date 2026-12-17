//! "Benachrichtigungen" (components/MessageAlertSettings.tsx,
//! NotificationPrivacy.tsx, NotificationPermission.tsx).

use egui::Ui;
use gelabber_i18n::notifications as texts;

use super::controls::{self, Scope};
use super::{op_pending, prefs, settled};
use crate::app::AppCtx;
use crate::text;
use crate::theme::Theme;

#[derive(Default)]
pub struct State {
    failed: bool,
    saving: bool,
}

pub fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    controls::group_legend(ui, texts::alerts_title(), Some(Scope::Device));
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
    if crate::platform::desktop_info(&ctx).is_some_and(|d| d.tray) {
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

    ui.add_space(32.0);
    controls::group_legend(ui, texts::privacy_title(), Some(Scope::Account));
    if s.saving
        && let Some(result) = settled(app, "privacy")
    {
        s.saving = false;
        s.failed = result.is_err();
    }
    let known = app.client.with_state(|st| st.notification_privacy);
    let mut hide = known.is_some_and(|p| p.hide_content);
    let busy = known.is_none() && !app.client.with_state(|st| st.bootstrapped)
        || s.saving
        || op_pending(app, "privacy");
    if controls::switch_row(
        ui,
        "hide-content",
        texts::privacy_hide_content(),
        Some(texts::privacy_hide_content_hint()),
        &mut hide,
        busy,
    ) {
        s.saving = true;
        s.failed = false;
        app.client.set_notification_privacy(hide);
    }
    if s.failed {
        ui.add_space(6.0);
        let w = ui.available_width();
        controls::paragraph(ui, texts::privacy_failed(), text::META, c.danger, w);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{FakeApi, click_node, id_of, launcher, wait_for, workspace};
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
        click_node(&mut harness, dot, |h| row(h, dot));
        harness.run_steps(3);
        assert_eq!(chosen(&harness), (false, true));
        click_node(&mut harness, flash, |h| row(h, flash));
        harness.run_steps(3);
        assert_eq!(chosen(&harness), (false, false));
        assert_eq!(shown(&harness), [false, false]);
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
            tray: false,
            close_to_tray: false,
            system_notifications: service,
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
}
