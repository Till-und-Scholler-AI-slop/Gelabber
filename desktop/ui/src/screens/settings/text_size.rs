//! Strg+Plus, Strg+Minus and Strg+0 (GEL-259): the text size of
//! Darstellung a step up, a step down or back to 100 %, on every page of
//! the window, also in a text field or a dialog. egui's own zoom keys are
//! off ([`super::prefs::apply`]).

use egui::{Context, Event, Key, Modifiers};
use gelabber_i18n::settings as texts;

use super::prefs::{self, UiScale};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Larger,
    Smaller,
    Normal,
}

/// The step of one key press: Strg (⌘ on a Mac) with + or =, − or 0, on
/// the number pad too. Umschalt makes no difference; with Alt (AltGr) the
/// key types a character.
pub fn step_of(event: &Event) -> Option<Step> {
    let Event::Key {
        key,
        physical_key,
        pressed: true,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    if modifiers.alt || !modifiers.matches_logically(Modifiers::COMMAND) {
        return None;
    }
    match key {
        Key::Plus | Key::Equals => Some(Step::Larger),
        Key::Minus => Some(Step::Smaller),
        Key::Num0 => Some(Step::Normal),
        // The number pad's 0 without Num Lock is Einfg.
        _ if *physical_key == Some(Key::Num0) => Some(Step::Normal),
        _ => None,
    }
}

/// Takes the keys from this pass's input and changes the text size; at
/// the smallest or largest step a key does nothing. Returns what screen
/// readers hear about the new size. While a call shortcut is recorded, the
/// keys are the recorder's.
pub fn keys(ctx: &Context) -> Option<String> {
    if super::shortcuts::recording_key(ctx) {
        return None;
    }
    let steps = ctx.input_mut(|i| {
        let mut steps = Vec::new();
        i.events.retain(|event| match step_of(event) {
            Some(step) => {
                steps.push(step);
                false
            }
            None => true,
        });
        steps
    });
    let before = prefs::get(ctx).ui_scale;
    let chosen = steps.into_iter().fold(before, |scale, step| match step {
        Step::Larger => scale.larger().unwrap_or(scale),
        Step::Smaller => scale.smaller().unwrap_or(scale),
        Step::Normal => UiScale::Compact,
    });
    if chosen == before {
        return None;
    }
    prefs::update(ctx, |p| p.ui_scale = chosen);
    Some(said(chosen, chosen.drawn(prefs::window_width(ctx))))
}

/// The size, or why the window draws a smaller one.
pub fn said(chosen: UiScale, drawn: UiScale) -> String {
    if drawn == chosen {
        texts::appearance_text_size_now(chosen.label())
    } else {
        texts::appearance_text_size_narrow(chosen.label(), drawn.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, physical: Option<Key>, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: physical,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// The keys as egui-winit reports them: the main keyboard's, the number
    /// pad's (+ and − as characters, 0 as Einfg without Num Lock), and + as
    /// Umschalt with = on an English keyboard.
    #[test]
    fn the_keys_of_both_keyboards_step_the_text_size() {
        let ctrl = Modifiers::COMMAND;
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        for (event, step) in [
            (
                press(Key::Plus, Some(Key::CloseBracket), ctrl),
                Some(Step::Larger),
            ),
            (press(Key::Plus, Some(Key::Plus), ctrl), Some(Step::Larger)),
            (
                press(Key::Equals, Some(Key::Equals), ctrl),
                Some(Step::Larger),
            ),
            (
                press(Key::Plus, Some(Key::Equals), ctrl_shift),
                Some(Step::Larger),
            ),
            (
                press(Key::Minus, Some(Key::Minus), ctrl),
                Some(Step::Smaller),
            ),
            (press(Key::Num0, Some(Key::Num0), ctrl), Some(Step::Normal)),
            (
                press(Key::Insert, Some(Key::Num0), ctrl),
                Some(Step::Normal),
            ),
            // Without Strg they are the page's: the viewer's zoom, a reaction.
            (press(Key::Plus, None, Modifiers::NONE), None),
            (press(Key::Num0, None, Modifiers::SHIFT), None),
            // AltGr types a character.
            (
                press(Key::Num0, Some(Key::Num0), ctrl | Modifiers::ALT),
                None,
            ),
            (press(Key::Insert, Some(Key::Insert), ctrl), None),
        ] {
            assert_eq!(step_of(&event), step, "{event:?}");
        }
        let released = Event::Key {
            key: Key::Plus,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: ctrl,
        };
        assert_eq!(step_of(&released), None);
    }
}

/// The keys in the running app, against the stand-in API.
#[cfg(test)]
mod app_tests {
    use egui::accesskit::Role;
    use egui::{Key, Modifiers};
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::super::prefs::{self, UiScale};
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, click_node, launcher, wait_for, wait_for_label, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    type Harness = egui_kittest::Harness<'static, Launcher>;

    fn scale(h: &Harness) -> UiScale {
        prefs::get(&h.ctx).ui_scale
    }

    fn strg(h: &mut Harness, key: Key) {
        h.key_press_modifiers(Modifiers::COMMAND, key);
        h.run_steps(3);
    }

    /// The window `width` by `height` at 100 %: the test kit takes its
    /// size in points at the zoom of the moment, as egui-winit reports a
    /// window's.
    fn resize(h: &mut Harness, width: f32, height: f32) {
        let zoom = h.ctx.zoom_factor();
        h.set_size(egui::vec2(width, height) / zoom);
    }

    fn toasts(h: &mut Harness) -> Vec<String> {
        let app = h.state_mut().app().expect("the app");
        app.toast_texts().into_iter().map(str::to_owned).collect()
    }

    /// What has the focus: its role and what it holds.
    fn focused(h: &egui_kittest::Harness<'_, Launcher>) -> Option<(Role, String)> {
        let by = egui_kittest::kittest::By::new().predicate(|n| n.is_focused());
        let node = h.query_all(by).next()?;
        let node = node.accesskit_node();
        Some((node.role(), node.value().unwrap_or_default()))
    }

    /// In the quick switcher's field, a dialog: the keys step the setting,
    /// the window's zoom follows, one toast says the size, and the field
    /// gets no character.
    #[test]
    fn strg_plus_minus_and_0_step_the_text_size_in_a_text_field() {
        let _config = TempConfig::new("text-size-keys");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the channel", |h| {
            h.query_all_by_label("allgemein").next().is_some()
        });
        h.key_press_modifiers(Modifiers::COMMAND, Key::K);
        wait_for_label(&mut h, "Wechseln zu");
        let in_field = Some((Role::TextInput, String::new()));
        wait_for(&mut h, "the field's focus", |h| focused(h) == in_field);
        strg(&mut h, Key::Plus);
        assert_eq!(scale(&h), UiScale::Standard);
        assert_eq!(h.ctx.zoom_factor(), 1.125);
        strg(&mut h, Key::Equals);
        assert_eq!(scale(&h), UiScale::Large);
        assert_eq!(toasts(&mut h), ["Textgröße: 125 %"]);
        strg(&mut h, Key::Minus);
        strg(&mut h, Key::Minus);
        strg(&mut h, Key::Minus);
        assert_eq!(scale(&h), UiScale::Percent90);
        assert_eq!(h.ctx.zoom_factor(), 0.9);
        // The number pad's 0 without Num Lock.
        h.event(egui::Event::Key {
            key: Key::Insert,
            physical_key: Some(Key::Num0),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        });
        h.run_steps(3);
        assert_eq!(scale(&h), UiScale::Compact);
        assert_eq!(h.ctx.zoom_factor(), 1.0);
        // At the smallest step the key does nothing.
        strg(&mut h, Key::Minus);
        strg(&mut h, Key::Minus);
        assert_eq!(scale(&h), UiScale::Percent75);
        let said = toasts(&mut h);
        strg(&mut h, Key::Minus);
        assert_eq!(scale(&h), UiScale::Percent75);
        assert_eq!(toasts(&mut h), said);
        assert!(h.query_by_label("Wechseln zu").is_some());
        assert_eq!(focused(&h), in_field);
    }

    /// The value the select "Textgröße" shows.
    fn select(h: &egui_kittest::Harness<'_, Launcher>) -> Option<String> {
        h.query_by_role_and_label(Role::ComboBox, "Textgröße")
            .and_then(|n| n.accesskit_node().value())
    }

    /// Darstellung shows what the keys chose, and in a window too narrow
    /// for it which size it draws meanwhile.
    #[test]
    fn the_settings_show_the_keys_choice_and_a_narrow_windows_size() {
        let _config = TempConfig::new("text-size-settings");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut h = launcher(&api, "/settings/appearance");
        wait_for(&mut h, "the text size", |h| select(h).is_some());
        assert_eq!(select(&h).as_deref(), Some("Normal (100 %)"));
        prefs::update(&h.ctx, |p| p.ui_scale = UiScale::Percent175);
        strg(&mut h, Key::Plus);
        assert_eq!(select(&h).as_deref(), Some("200 %"));
        let narrow = "Dieses Fenster ist zu schmal für 200 %. Bis es breiter ist, gilt 150 %.";
        assert!(h.query_by_label(narrow).is_none());
        resize(&mut h, 480.0, 360.0);
        wait_for(&mut h, "the narrow window's size", |h| {
            h.ctx.zoom_factor() == 1.5
        });
        wait_for_label(&mut h, narrow);
        assert_eq!(scale(&h), UiScale::Percent200);
        resize(&mut h, 1280.0, 800.0);
        wait_for(&mut h, "the chosen size again", |h| {
            h.ctx.zoom_factor() == 2.0
        });
        assert!(h.query_by_label(narrow).is_none());
    }

    /// While "Belegen" records a call shortcut (GEL-256), Strg+Plus is the
    /// recorder's: neither the setting nor egui's own zoom moves, not even
    /// for a frame.
    #[test]
    fn recording_a_key_leaves_the_text_size_alone() {
        let _config = TempConfig::new("text-size-recording");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut h = launcher(&api, "/settings/shortcuts");
        wait_for(&mut h, "the shortcuts", |h| {
            h.query_all_by_label("Belegen").next().is_some()
        });
        // Push-to-talk's row is the first.
        click_node(&mut h, "Belegen", |h| {
            h.query_all_by_label("Belegen")
                .next()
                .map(|n| n.accesskit_node().locate().0)
        });
        wait_for(&mut h, "the recorder", |h| {
            super::super::shortcuts::recording_key(&h.ctx)
        });
        h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
        for _ in 0..4 {
            h.step();
            assert_eq!(h.ctx.zoom_factor(), 1.0);
        }
        assert_eq!(scale(&h), UiScale::Compact);
    }
}
