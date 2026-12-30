//! "Darstellung" (GEL-911): how the app looks, on a piece of the chat, then
//! how large and how dense things are, what messages show, and folded away
//! what only few people change.

use egui::{Rect, Sense, Ui, pos2, vec2};
use gelabber_i18n::{common, settings as texts};

use super::controls::{self, Named};
use super::prefs::{self, Density, MessageDisplay, MessageScale, Motion, UiScale};
use super::themes;
use crate::app::AppCtx;
use crate::app_icon::{self, AppIcon};
use crate::theme::{Saturation, Theme, corner, space};

#[derive(Default)]
pub struct State {
    choice: themes::Choice,
    pub(super) messages: super::messages::State,
}

/// The theme, "Lesen" and "Listen"; true when all themes are asked for.
pub fn area(ui: &mut Ui, app: &AppCtx, s: &mut State) -> bool {
    let all = themes::choice(ui, app, &mut s.choice);
    themes::wanted_more_contrast(ui, app);
    let mut p = prefs::get(ui.ctx());
    let before = p.clone();
    controls::group_gap(ui);
    reading(ui, &mut p);
    controls::group_gap(ui);
    lists(ui, &mut p);
    if p != before {
        prefs::update(ui.ctx(), |x| *x = p);
    }
    all
}

/// "Lesen": how large the text is, how messages stand, and what moves.
fn reading(ui: &mut Ui, p: &mut prefs::Prefs) {
    controls::group_legend(ui, texts::appearance_reading());
    // In a narrow window the row says which size it draws meanwhile.
    let drawn = prefs::drawn_scale(ui.ctx(), p);
    let narrow = (drawn != p.ui_scale).then(|| super::text_size::said(p.ui_scale, drawn));
    let options = UiScale::ALL.map(|s| (s.key().to_owned(), s.label().to_owned()));
    let mut key = p.ui_scale.key().to_owned();
    let named = Named::new(texts::appearance_text_size())
        .hint(narrow.as_deref())
        .tip(common::scope_device());
    if controls::select_row(ui, "ui-scale", named, &options, &mut key) {
        p.ui_scale = UiScale::parse(&key);
    }
    let options = MessageScale::ALL.map(|s| (s.key().to_owned(), s.label().to_owned()));
    let mut key = p.message_scale.key().to_owned();
    let name = texts::appearance_message_scale();
    if controls::select_row(ui, "message-text-size", name, &options, &mut key) {
        p.message_scale = MessageScale::parse(&key);
    }
    let labels = MessageDisplay::ALL.map(MessageDisplay::label);
    let at = MessageDisplay::ALL
        .iter()
        .position(|d| *d == p.message_display);
    let name = texts::appearance_message_display();
    if let Some(i) = controls::choice_row(ui, "message-display", name, &labels, at.unwrap_or(0)) {
        p.message_display = MessageDisplay::ALL[i];
    }
    // "System" only where the system tells.
    let choices: &[Motion] = match crate::platform::motion::system(ui.ctx()) {
        Some(_) => &[Motion::System, Motion::Reduce, Motion::Full],
        None => &[Motion::Reduce, Motion::Full],
    };
    let labels: Vec<&str> = choices.iter().map(|m| m.label()).collect();
    let at = choices.iter().position(|m| *m == p.motion);
    // Following a system that does not tell, everything moves.
    let at = at.unwrap_or(choices.len() - 1);
    let name = texts::appearance_reduced_motion();
    if let Some(i) = controls::choice_row(ui, "reduced-motion", name, &labels, at) {
        p.motion = choices[i];
    }
}

/// "Listen": how dense they are and what stands in them.
fn lists(ui: &mut Ui, p: &mut prefs::Prefs) {
    controls::group_legend(ui, texts::appearance_lists());
    let labels = Density::ALL.map(Density::label);
    let at = Density::ALL.iter().position(|d| *d == p.density);
    let name = texts::appearance_density();
    if let Some(i) = controls::choice_row(ui, "density", name, &labels, at.unwrap_or(1)) {
        p.density = Density::ALL[i];
    }
    let named = Named::new(texts::appearance_participant_names())
        .tip(texts::appearance_participant_names_hint());
    let names = &mut p.participant_names;
    controls::switch_row(ui, "participant-names", named, names, false);
    let name = texts::appearance_dm_preview();
    controls::switch_row(ui, "dm-preview", name, &mut p.dm_preview, false);
}

/// The key of the folded part, for the search.
pub(super) const ADVANCED: &str = "appearance-advanced";

/// "Erweitert", under everything else on the page.
pub fn advanced(ui: &mut Ui, app: &AppCtx) {
    controls::group_gap(ui);
    controls::fold(ui, ADVANCED, texts::area_advanced_label(), |ui| {
        let mut p = prefs::get(ui.ctx());
        let before = p.clone();
        let options = Saturation::ALL.map(|s| (s.key().to_owned(), s.label().to_owned()));
        let mut key = p.saturation.key().to_owned();
        let name = texts::appearance_saturation();
        if controls::select_row(ui, "saturation", name, &options, &mut key) {
            p.saturation = Saturation::from_key(&key).unwrap_or_default();
        }
        icon_row(ui, &mut p);
        if p != before {
            prefs::update(ui.ctx(), |x| *x = p);
        }
        themes::device_rows(ui, app);
    });
}

/// "App-Symbol", with the chosen one beside the list.
fn icon_row(ui: &mut Ui, p: &mut prefs::Prefs) {
    let options = AppIcon::ALL.map(|i| (i.key().to_owned(), i.label().to_owned()));
    let mut key = p.app_icon.key().to_owned();
    let name = texts::appearance_app_icon();
    const ICON: f32 = 37.0;
    let size = vec2(controls::SELECT + ICON + space::S2, ICON);
    controls::setting_row(ui, name, size, |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(ICON), Sense::hover());
        let field = Rect::from_min_max(
            pos2(rect.right() + space::S2, rect.top()),
            ui.max_rect().max,
        );
        app_icon::paint(ui, rect, corner(Theme::of(ui.ctx()).radius.sm));
        controls::place(ui, egui::UiBuilder::new().max_rect(field), |ui| {
            if controls::select_named(ui, "app-icon", Some(name), &options, &mut key) {
                p.app_icon = AppIcon::parse(&key);
            }
        });
    });
}

#[cfg(test)]
mod tab_tests {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_i18n::Locale;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::app::testkit::{
        FakeApi, Reply, click_role, focused_label, launcher, wait_for, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::app_icon::AppIcon;
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::settings::prefs::{self, MessageDisplay, MessageScale, Motion};
    use crate::theme::{Saturation, Theme};

    /// While the account's theme document is not loaded, the cards say they
    /// cannot be chosen, and a click on one does nothing; once it loaded, a
    /// click chooses (GEL-447). The document fails with the workspace, and
    /// its reload waits until the test lets it answer.
    #[test]
    fn the_cards_cannot_be_chosen_until_the_themes_load() {
        use std::sync::atomic::AtomicUsize;

        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-themes-load");
        let release = Arc::new(AtomicBool::new(false));
        let (held, loads) = (release.clone(), Arc::new(AtomicUsize::new(0)));
        let counted = loads.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/me/themes/v2") if counted.fetch_add(1, Ordering::SeqCst) == 0 => {
                Some(Reply::error(500, "internal"))
            }
            ("GET", "/me/themes/v2") => {
                while !held.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                workspace(method, path)
            }
            ("PUT", "/me/themes/v2") => Some(Reply::json(serde_json::from_str(body).unwrap())),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/settings/appearance");
        let light = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.get_by_role_and_label(Role::RadioButton, "Hell")
                .accesskit_node()
                .is_disabled()
        };
        // The workspace came without the document.
        wait_for_label(&mut harness, "Erneut versuchen");
        assert!(
            light(&harness),
            "a card looks choosable without the document"
        );
        // Its reload is on its way: a click on a card does nothing.
        crate::app::testkit::click_now(&mut harness, "Erneut versuchen", |h| {
            h.query_by_label("Erneut versuchen")
                .map(crate::app::testkit::id_of)
        });
        wait_for(&mut harness, "the reload", |_| {
            loads.load(Ordering::SeqCst) >= 2
        });
        assert!(
            light(&harness),
            "a card looks choosable while the document loads"
        );
        // The pointer presses on it, as a user's does: a disabled card is
        // no click target for the test kit's click.
        let centre = harness
            .get_by_role_and_label(Role::RadioButton, "Hell")
            .rect()
            .center();
        harness.hover_at(centre);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: centre,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run_steps(2);
        }
        // A choice would check the card in the frame of the click.
        let checked = harness
            .get_by_role_and_label(Role::RadioButton, "Hell")
            .accesskit_node()
            .toggled();
        assert_eq!(checked, Some(egui::accesskit::Toggled::False));
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::NotAllowed
        );
        // Loaded: the card can be chosen, and the choice is saved.
        release.store(true, Ordering::Relaxed);
        wait_for(&mut harness, "the document", |h| !light(h));
        click_role(&mut harness, Role::RadioButton, "Hell");
        wait_for(&mut harness, "the change on the server", |_| {
            api.saw("PUT /me/themes/v2")
        });
    }

    /// GEL-252: the choice is kept. A system whose own setting cannot be
    /// read is no choice (GEL-911): only "An" and "Aus" are there.
    #[test]
    fn the_motion_setting_offers_the_system_only_where_it_answers() {
        use crate::platform::motion::set_system;
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-motion");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance#motion");
        type Window<'a> = egui_kittest::Harness<'a, crate::setup::Launcher>;
        // "System" is also a choice of the colours.
        let systems = |h: &Window<'_>| {
            h.query_all_by_role_and_label(Role::RadioButton, "System")
                .count()
        };
        let chosen = |h: &Window<'_>, label: &str| {
            let node = h.get_by_role_and_label(Role::RadioButton, label);
            node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
        };
        wait_for(&mut harness, "the choice", |h| {
            h.query_by_role_and_label(Role::RadioButton, "Aus")
                .is_some()
        });
        assert_eq!(systems(&harness), 1);
        assert!(chosen(&harness, "Aus"), "what an unknown system means");
        set_system(&harness.ctx, Some(true));
        wait_for(&mut harness, "the system", |h| systems(h) == 2);
        for (choice, label) in [(Motion::Reduce, "An"), (Motion::Full, "Aus")] {
            click_role(&mut harness, Role::RadioButton, label);
            wait_until_idle(&mut harness);
            assert_eq!(prefs::get(&harness.ctx).motion, choice);
            assert!(chosen(&harness, label));
        }
    }

    /// GEL-214: the choice is kept on this device.
    #[test]
    fn the_app_icon_is_chosen_from_its_variants() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-app-icon");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance#app-icon");
        wait_for(&mut harness, "App-Symbol", |h| {
            h.query_by_role_and_label(Role::ComboBox, "App-Symbol")
                .is_some()
        });
        harness
            .get_by_role_and_label(Role::ComboBox, "App-Symbol")
            .scroll_to_me();
        wait_until_idle(&mut harness);
        for (label, icon) in [("Hell", AppIcon::Light), ("Dunkel", AppIcon::Dark)] {
            click_role(&mut harness, Role::ComboBox, "App-Symbol");
            click_role(&mut harness, Role::ListBoxOption, label);
            assert_eq!(prefs::app_icon(&harness.ctx), icon);
        }
    }

    /// GEL-248: the choice shows at once and is kept on this device.
    #[test]
    fn the_colour_saturation_is_chosen_here() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-saturation");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance#saturation");
        wait_for(&mut harness, "Farbsättigung", |h| {
            h.query_by_role_and_label(Role::ComboBox, "Farbsättigung")
                .is_some()
        });
        harness
            .get_by_role_and_label(Role::ComboBox, "Farbsättigung")
            .scroll_to_me();
        wait_until_idle(&mut harness);
        let grey = |color: egui::Color32| color.r() == color.g() && color.g() == color.b();
        assert!(!grey(Theme::of(&harness.ctx).c.accent));
        click_role(&mut harness, Role::ComboBox, "Farbsättigung");
        click_role(&mut harness, Role::ListBoxOption, "0 % (Graustufen)");
        wait_for(&mut harness, "the grey theme", |h| {
            grey(Theme::of(&h.ctx).c.accent)
        });
        assert_eq!(prefs::saturation(&harness.ctx), Saturation::None);
    }

    /// GEL-240: both are kept.
    #[test]
    fn the_message_display_and_text_size_are_chosen_here() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-messages");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Nachrichtenanzeige");
        harness.get_by_label("Nachrichtenanzeige").scroll_to_me();
        wait_until_idle(&mut harness);
        // "Kompakt" is also a density, further down.
        let row = harness.get_by_label("Nachrichtenanzeige").rect();
        let compact = harness.query_all_by_role_and_label(Role::RadioButton, "Kompakt");
        let at = compact.map(|n| n.rect()).find(|at| row.contains_rect(*at));
        crate::app::testkit::press_at(&mut harness, at.expect("the message display").center());
        harness.run_steps(2);
        click_role(&mut harness, Role::ComboBox, "Textgröße der Nachrichten");
        click_role(&mut harness, Role::ListBoxOption, "87,5 %");
        harness.run_steps(4);
        let kept = prefs::get(&harness.ctx);
        assert_eq!(kept.message_display, MessageDisplay::Compact);
        assert_eq!(kept.message_scale, MessageScale::Percent87);
        assert_eq!(harness.ctx.zoom_factor(), 1.0);
    }

    /// The area's heading holds the focus on arrival, then the controls
    /// are named Tab stops, each radio group once (the checked radio), as
    /// the browser has them; the radio marks inside the cards used to
    /// swallow the Tab after the first card.
    #[test]
    fn tab_reaches_every_control_once() {
        let _config = TempConfig::new("appearance-tab");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance");
        // The account's document decides which radio is checked, and the
        // cards take no focus before it is there.
        wait_for(&mut harness, "the theme document", |h| {
            h.query_by_role_and_label(Role::RadioButton, "Dunkel")
                .is_some_and(|n| !n.accesskit_node().is_disabled())
        });
        let mut order = Vec::new();
        for _ in 0..30 {
            harness.key_press(egui::Key::Tab);
            harness.run_steps(2);
            let label = focused_label(&harness).unwrap_or_default();
            if label == "Zum Inhalt springen" && !order.is_empty() {
                break;
            }
            order.push(label);
        }
        assert_eq!(
            order,
            [
                "Einstellungen schließen",
                "Dunkel",
                "Gelabber Dunkel",
                "Alle Themes",
                "Textgröße",
                "Textgröße der Nachrichten",
                "Gemütlich",
                "Aus",
                "Komfortabel",
                "Teilnehmernamen immer anzeigen",
                "Nachrichtenvorschau in der DM-Liste",
                "Emoticons wie :) in Emojis umwandeln",
                "Spoiler anzeigen",
                "Punkte",
                "Erweitert",
            ]
        );
    }
}
