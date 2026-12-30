//! The way out of personal and server settings (web pages/SettingsClose.tsx):
//! the button at the right end of their headers, and Esc.

use egui::{Key, Modifiers, Rect, Ui, Vec2, pos2};
use gelabber_i18n::settings as texts;
use uuid::Uuid;

use super::controls;
use crate::app::{AppCtx, Nav};
use crate::icons::Icon;
use crate::screens::layout;
use crate::widgets::IconButton;

/// `.settings-close`: 36px, 12px from the page's right edge, centred in the
/// 52px header bar over its hairline. True when clicked.
pub(crate) fn button(ui: &mut Ui, page: Rect) -> bool {
    let at = Rect::from_center_size(
        pos2(page.right() - 12.0 - 18.0, page.top() + 25.5),
        Vec2::splat(36.0),
    );
    ui.add(
        IconButton::new(Icon::Close, texts::close_label())
            .icon_size(20.0)
            .at(at),
    )
    .clicked()
}

/// Whether an Esc press of this frame is the settings page's, and consumes
/// it: a question, a dialog, a popover, "Taste festlegen", a theme tried on
/// and a whole profile beside the page have it first.
/// To close settings, ask at the end of the page's frame: an area that used
/// the key keeps it.
pub(crate) fn escape(ctx: &egui::Context) -> bool {
    let person = matches!(layout::asked(ctx), Some(layout::Right::Person { .. }));
    esc_is_free(ctx)
        && !person
        && !super::themes::escape_preview(ctx)
        // `consume_key` would take Shift+Esc too.
        && ctx.input_mut(|i| {
            i.modifiers.is_none() && i.consume_key(Modifiers::NONE, Key::Escape)
        })
}

/// Whether nothing open over the page waits for Esc.
pub(super) fn esc_is_free(ctx: &egui::Context) -> bool {
    !controls::asking(ctx)
        && !crate::widgets::modal::any_open(ctx)
        && !crate::widgets::popover::any_open(ctx)
        && !super::shortcuts::recording_key(ctx)
}

/// Where closing leads: to where settings were opened from, else `fallback`.
pub(crate) fn target(nav: &Nav, fallback: &str) -> String {
    nav.settings_origin().unwrap_or_else(|| fallback.to_owned())
}

/// Closes server settings. Unsaved forms there are asked about first
/// ([`Nav::set_unsaved`]).
pub(crate) fn server_settings(ctx: &egui::Context, app: &mut AppCtx, server: Uuid) {
    let to = target(app.nav, &server_fallback(ctx, app, server));
    app.nav.navigate(&to);
}

/// Where server settings close without an origin: the channel last open in
/// the server, else its overview.
fn server_fallback(ctx: &egui::Context, app: &AppCtx, server: Uuid) -> String {
    let channel = super::me(app)
        .and_then(|user| crate::screens::shell::memory_of(ctx, user.id))
        .and_then(|memory| memory.channels.get(&server).copied());
    match channel {
        Some(channel) => format!("/s/{server}/c/{channel}"),
        None => format!("/s/{server}"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, LENA, SPIELE, click_last, click_role, launcher, open_account,
        wait_for_label, wait_for_path, wait_until, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::route::Route;
    use crate::screens::shell::{Memory, restore_memory};
    use crate::setup::Launcher;

    type Harness = egui_kittest::Harness<'static, Launcher>;

    fn path(harness: &mut Harness) -> String {
        let app = harness.state_mut().app().expect("app");
        app.nav().route().path()
    }

    /// The app in "allgemein", its settings opened with the panel's gear.
    fn opened_from_allgemein(api: &FakeApi) -> (Harness, String) {
        let channel = format!("/s/{HOME}/c/{ALLGEMEIN}");
        let mut harness = launcher(api, &channel);
        wait_for_label(&mut harness, "Einstellungen");
        open_settings(&mut harness);
        (harness, channel)
    }

    fn open_settings(harness: &mut Harness) {
        click_role(harness, Role::Button, "Einstellungen");
        wait_for_path(harness, "/settings/appearance");
        wait_until_idle(harness);
    }

    #[test]
    fn esc_and_the_close_button_return_to_the_channel_settings_were_opened_from() {
        let _config = TempConfig::new("settings-close-origin");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let (mut harness, channel) = opened_from_allgemein(&api);
        harness.key_press(Key::Escape);
        wait_for_path(&mut harness, &channel);

        open_settings(&mut harness);
        click_role(&mut harness, Role::Link, "Ton & Video");
        wait_for_path(&mut harness, "/settings/media");
        click_last(&mut harness, Role::Button, "Einstellungen schließen");
        wait_for_path(&mut harness, &channel);
    }

    #[test]
    fn server_settings_close_to_the_last_channel_without_an_origin() {
        let _config = TempConfig::new("settings-close-fallback");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let remembered = Memory {
            channels: HashMap::from([(HOME.parse().expect("id"), SPIELE.parse().expect("id"))]),
            ..Memory::default()
        };
        for (memory, expected) in [
            (Some(remembered), format!("/s/{HOME}/c/{SPIELE}")),
            (None, format!("/s/{HOME}")),
        ] {
            let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
            if let Some(memory) = memory {
                restore_memory(&harness.ctx, LENA.parse().expect("id"), memory);
            }
            wait_for_label(&mut harness, "Zurück zum Server");
            wait_for_label(&mut harness, "Einstellungen schließen");
            harness.key_press(Key::Escape);
            wait_for_path(&mut harness, &expected);
        }
    }

    #[test]
    fn esc_yields_to_an_open_question() {
        let _config = TempConfig::new("settings-close-question");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let (mut harness, channel) = opened_from_allgemein(&api);
        controls::ask(
            &harness.ctx.clone(),
            controls::Confirm::danger("probe", "Wirklich?", None, "Ja"),
        );
        wait_for_label(&mut harness, "Wirklich?");
        harness.key_press(Key::Escape);
        harness.run_steps(4);
        assert_eq!(path(&mut harness), "/settings/appearance");
        assert!(harness.query_by_label("Wirklich?").is_none());
        harness.key_press(Key::Escape);
        wait_for_path(&mut harness, &channel);
    }

    /// Shift+Esc is no "close": it marks a server read elsewhere.
    #[test]
    fn only_a_plain_esc_closes() {
        let _config = TempConfig::new("settings-close-shift");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let (mut harness, _) = opened_from_allgemein(&api);
        harness.key_press_modifiers(Modifiers::SHIFT, Key::Escape);
        harness.run_steps(4);
        assert_eq!(path(&mut harness), "/settings/appearance");
    }

    #[test]
    fn a_dirty_profile_asks_before_closing() {
        let _config = TempConfig::new("settings-close-dirty");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for_label(&mut harness, "Name");
        crate::screens::auth::tests::type_into(&mut harness, "Name", " Marie");
        wait_for_label(&mut harness, "Speichern");
        harness.key_press(Key::Escape);
        wait_for_label(&mut harness, "Ungespeicherte Änderungen verwerfen?");
        assert_eq!(path(&mut harness), "/settings/profile");
        controls::answer_for_test(&harness.ctx.clone(), "card-leave", true);
        wait_until(&mut harness, "settings to close", |h| {
            let app = h.state_mut().app().expect("app");
            !matches!(app.nav().route(), Route::Settings(_))
        });
    }

    #[test]
    fn esc_ends_a_theme_preview_before_it_closes() {
        let _config = TempConfig::new("settings-close-preview");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let (mut harness, channel) = opened_from_allgemein(&api);
        click_role(&mut harness, Role::Link, "Alle Themes");
        wait_for_path(&mut harness, "/settings/themes");
        // A theme is chosen in the gallery at once, and tried on only from
        // the editor's menu.
        click_role(&mut harness, Role::Button, "Eigenes Theme erstellen");
        click_role(&mut harness, Role::RadioButton, "Hell");
        click_role(&mut harness, Role::Button, "Weitere Aktionen");
        click_role(&mut harness, Role::MenuItem, "Anprobieren");
        wait_until(&mut harness, "the preview", |h| {
            !crate::theme::Theme::of(&h.ctx).is_dark()
        });
        // A popover over the page has the key first.
        open_account(&mut harness, "Lena");
        harness.key_press(Key::Escape);
        wait_until(&mut harness, "the popover to close", |h| {
            h.query_by_label("Abmelden").is_none()
        });
        harness.run_steps(2);
        assert!(!crate::theme::Theme::of(&harness.ctx).is_dark());
        harness.key_press(Key::Escape);
        wait_until(&mut harness, "the preview to end", |h| {
            crate::theme::Theme::of(&h.ctx).is_dark()
        });
        assert_eq!(path(&mut harness), "/settings/themes");
        // Then the editor, which asks about what it would lose, then the
        // settings.
        harness.key_press(Key::Escape);
        wait_for_label(&mut harness, "Ungespeicherten Theme-Entwurf verwerfen?");
        controls::answer_for_test(&harness.ctx.clone(), "theme-discard", true);
        wait_until(&mut harness, "the gallery", |h| {
            h.query_by_label("Eigenes Theme erstellen").is_some()
        });
        assert_eq!(path(&mut harness), "/settings/themes");
        harness.key_press(Key::Escape);
        wait_for_path(&mut harness, &channel);
    }
}
