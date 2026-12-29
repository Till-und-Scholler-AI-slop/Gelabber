//! "Darstellung" (pages/AppearanceSettings.tsx): the account's language and
//! time format, light, dark or system, text size, how messages stand and
//! their own text size, density, colour saturation, reduced motion, the DM list's message
//! preview and the app icon.

use egui::{Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_i18n::{Text, common, settings as texts};

use super::controls::{self, Named, Status};
use super::prefs::{self, Density, MessageDisplay, MessageScale, Motion, UiScale};
use super::themes::{self, preset};
use crate::app::AppCtx;
use crate::app_icon::{self, AppIcon};
use crate::text::{self, Block};
use crate::theme::{BaseColors, Definition, Saturation, Theme, corner, space};
use crate::widgets::{eased, focus_ring, keyboard_focus};

/// Each mode: id, label, hint. Light and dark name their Gelabber preset.
const MODES: [(&str, Text, Option<Text>); 3] = [
    (
        "light",
        texts::appearance_mode_light,
        Some(gelabber_i18n::themes::preset_light),
    ),
    (
        "dark",
        texts::appearance_mode_dark,
        Some(gelabber_i18n::themes::preset_dark),
    ),
    ("system", texts::appearance_mode_system, None),
];

/// The client's op keys of the two account choices here.

#[derive(Default)]
pub struct State {
    status: Status,
    waiting: bool,
    /// "Weitere Themes" was chosen; the page navigates after the draw.
    pub(super) navigate: Option<&'static str>,
    pub(super) messages: super::messages::State,
}

/// `ModeSwatch`: page, panel strip, a text bar and an accent bar.
fn swatch(ui: &Ui, rect: Rect, colors: &BaseColors, radius: egui::CornerRadius, edges: [bool; 4]) {
    let painter = ui.painter();
    painter.rect_filled(rect, radius, colors.background);
    let inner = Rect::from_min_max(
        pos2(
            rect.left() + if edges[3] { 1.0 } else { 0.0 },
            rect.top() + 1.0,
        ),
        pos2(
            rect.right() - if edges[1] { 1.0 } else { 0.0 },
            rect.bottom() - 1.0,
        ),
    );
    let strip = Rect::from_min_size(inner.min, vec2(inner.width() * 0.3, inner.height()));
    painter
        .with_clip_rect(rect)
        .rect_filled(strip, egui::CornerRadius::ZERO, colors.panel);
    let bar = Rect::from_min_size(
        pos2(inner.left() + inner.width() * 0.4, inner.top() + 14.0),
        vec2(inner.width() * 0.4, 6.0),
    );
    painter.rect_filled(bar, corner(3.0), colors.text.gamma_multiply(0.8));
    let accent = Rect::from_min_size(
        pos2(
            inner.left() + inner.width() * 0.4,
            inner.bottom() - 12.0 - 10.0,
        ),
        vec2(inner.width() * 0.24, 10.0),
    );
    painter.rect_filled(accent, corner(3.0), colors.accent);
    // The border, only on the sides that keep it.
    let border = colors.border;
    if edges[0] {
        crate::widgets::rule_h(painter, border, rect.x_range(), rect.top());
    }
    if edges[2] {
        crate::widgets::rule_h(painter, border, rect.x_range(), rect.bottom() - 1.0);
    }
    if edges[1] {
        crate::widgets::rule_v(painter, border, rect.right() - 1.0, rect.y_range());
    }
    if edges[3] {
        crate::widgets::rule_v(painter, border, rect.left(), rect.y_range());
    }
}

/// Under this a third of the group leaves a card's text no room.
const CARD_MIN: f32 = 150.0;

/// The cards' grid in a group `width` wide: three columns 12 apart, as the
/// web's, or where a third is too narrow one card per row as wide as the
/// group (a narrow window at a large text size, GEL-259).
#[derive(Clone, Copy)]
struct Cards {
    w: f32,
    per_row: usize,
}

impl Cards {
    const GAP: f32 = 12.0;

    fn new(width: f32) -> Self {
        let third = (width - 2.0 * Self::GAP) / 3.0;
        if third >= CARD_MIN {
            Self {
                w: third,
                per_row: 3,
            }
        } else {
            Self {
                w: width,
                per_row: 1,
            }
        }
    }

    /// Card `i`, `h` high, of a grid whose top left is `top`.
    fn rect(self, top: egui::Pos2, i: usize, h: f32) -> Rect {
        let (row, col) = (i / self.per_row, i % self.per_row);
        Rect::from_min_size(
            pos2(
                top.x + col as f32 * (self.w + Self::GAP),
                top.y + row as f32 * (h + Self::GAP),
            ),
            vec2(self.w, h),
        )
    }

    /// The height of `n` cards `h` high.
    fn height(self, n: usize, h: f32) -> f32 {
        let rows = n.div_ceil(self.per_row) as f32;
        rows * h + (rows - 1.0).max(0.0) * Self::GAP
    }
}

pub fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let sync = themes::sync_state(ui.ctx(), app);
    if s.waiting && !sync.saving {
        s.waiting = false;
        match &sync.error {
            None => s.status.success(ui, common::saved()),
            Some(_) => s.status.error(ui, common::not_saved()),
        }
    }
    // This device's own theme, chosen in Themes, else the account's.
    let own = themes::own_theme(ui.ctx(), &sync.doc);
    let active = own.unwrap_or_else(|| sync.doc.active.clone());
    // Not loaded yet, or stuck on a change the server did not take: the
    // cards cannot be chosen and say so (GEL-447), as the web's disabled
    // radios. Not while a choice saves: that would drop the keyboard focus
    // that just picked it, and the click waits for the save instead.
    let unavailable = !sync.ready && !sync.saving;
    let cards = Cards::new(ui.available_width());
    controls::group_legend(ui, texts::appearance_color_scheme());
    ui.add_space(4.0);
    let top = ui.cursor().min;
    let card_h = 126.3;
    let mut arrowed = None;
    let [light, dark] = themes::system_themes(&sync.doc);
    let saturation = prefs::saturation(ui.ctx());
    let faded = |theme: Definition| theme.faded(saturation).colors;
    for (i, (id, label, hint)) in MODES.iter().enumerate() {
        let label = label();
        let rect = cards.rect(top, i, card_h);
        let wid = Id::unique(("gelabber-mode", *id));
        let checked = active == *id;
        // Radios of one name: the checked one is the group's Tab stop
        // (all of them while none is), the arrows choose the next.
        let none_checked = !MODES.iter().any(|m| m.0 == active);
        let stop = checked || none_checked || ui.memory(|m| m.has_focus(wid));
        let sense = if stop { Sense::click() } else { Sense::CLICK };
        // Disabled, the card still takes the pointer (and drops its click),
        // as the web's disabled radio inside its label does.
        let response = ui
            .scope(|ui| {
                if unavailable {
                    ui.disable();
                }
                ui.interact(rect, wid, sense)
            })
            .inner;
        if response.has_focus() {
            // The arrows are the group's, not egui's spatial focus moves.
            let arrows = egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(wid, arrows));
            let step = ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowDown) {
                    1
                } else if i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowUp) {
                    MODES.len() - 1
                } else {
                    0
                }
            });
            if step > 0 {
                arrowed = Some((i + step) % MODES.len());
            }
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, !unavailable, checked, label)
        });
        // egui says no hover for a disabled widget; the web's card keeps its
        // `:hover` and shows `cursor: not-allowed`.
        let pointed = response.hovered() || (unavailable && response.contains_pointer());
        let fill = eased(ui.ctx(), wid, pointed, c.panel, c.hover);
        let painter = ui.painter();
        if response.has_focus() && keyboard_focus(ui.ctx()) {
            focus_ring(painter, rect, theme.radius.sm, &theme);
        }
        painter.rect(
            rect,
            corner(theme.radius.sm),
            fill,
            Stroke::new(1.0, if checked { c.text } else { c.border_strong }),
            StrokeKind::Inside,
        );
        if checked {
            painter.rect_stroke(
                rect.shrink(1.0),
                corner(theme.radius.sm - 1.0),
                Stroke::new(1.0, c.text),
                StrokeKind::Inside,
            );
        }
        let sw = Rect::from_min_size(
            pos2(rect.left() + 13.0, rect.top() + 11.0),
            vec2(rect.width() - 26.0, 56.0),
        );
        let r = theme.radius.sm.round() as u8;
        if *id == "system" {
            let half = sw.width() / 2.0;
            let left = Rect::from_min_size(sw.min, vec2(half, sw.height()));
            let right =
                Rect::from_min_size(pos2(sw.left() + half, sw.top()), vec2(half, sw.height()));
            swatch(
                ui,
                left,
                &faded(light.clone()),
                egui::CornerRadius {
                    nw: r,
                    sw: r,
                    ne: 0,
                    se: 0,
                },
                [true, false, true, true],
            );
            swatch(
                ui,
                right,
                &faded(dark.clone()),
                egui::CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: r,
                    se: r,
                },
                [true, true, true, false],
            );
        } else {
            swatch(
                ui,
                sw,
                &faded(preset(id)),
                corner(theme.radius.sm),
                [true; 4],
            );
        }
        controls::radio_mark_of(
            ui,
            pos2(rect.left() + 13.0, rect.top() + 78.0),
            checked,
            unavailable,
        );
        let x = rect.left() + 43.0;
        let y = rect.top() + if hint.is_some() { 77.0 } else { 79.0 };
        Block::single(ui, label, text::UI, c.text).paint(ui.painter(), pos2(x, y));
        if let Some(hint) = hint {
            Block::single(ui, hint(), text::META, c.muted)
                .paint(ui.painter(), pos2(x, y + text::UI.line_px() + 2.0));
        }
        if pointed {
            ui.ctx().set_cursor_icon(if unavailable {
                egui::CursorIcon::NotAllowed
            } else {
                egui::CursorIcon::PointingHand
            });
        }
        if response.clicked() && !sync.saving && sync.ready {
            themes::pick_theme(ui.ctx(), app, &sync.doc, id);
            s.waiting |= !checked;
        }
    }
    if let Some(next) = arrowed {
        let id = MODES[next].0;
        ui.memory_mut(|m| m.request_focus(Id::unique(("gelabber-mode", id))));
        if active != id && !sync.saving && sync.ready {
            themes::pick_theme(ui.ctx(), app, &sync.doc, id);
            s.waiting = true;
        }
    }
    ui.allocate_exact_size(
        vec2(ui.available_width(), cards.height(MODES.len(), card_h)),
        Sense::hover(),
    );
    if let Some(error) = sync.error.as_deref().filter(|_| !sync.ready) {
        ui.add_space(6.0);
        let w = ui.available_width();
        controls::paragraph(ui, error, text::META, c.danger, w);
        // The retry the Themes area offers, here too.
        if !sync.saving {
            ui.add_space(8.0);
            let label = if sync.pending {
                texts::appearance_retry_apply()
            } else {
                common::try_again()
            };
            if ui.add(crate::widgets::Button::new(label).small()).clicked() {
                themes::retry(ui.ctx(), app);
            }
        }
    }
    ui.add_space(space::S1);
    // A theme chosen from the gallery has no card here.
    let other =
        (!MODES.iter().any(|m| m.0 == active)).then(|| themes::theme_name(&sync.doc, &active));
    let more = Named::new(texts::appearance_more_themes()).hint(other.as_deref());
    if controls::page_row(ui, more, None) {
        s.navigate = Some("/settings/themes");
    }
    let w = ui.available_width();
    s.status.ui(ui, w);
    controls::group_gap(ui);
    view(ui);
}

/// "Ansicht": how large and how dense things are, on this device.
fn view(ui: &mut Ui) {
    let mut p = prefs::get(ui.ctx());
    let before = p.clone();
    controls::group_legend(ui, texts::appearance_view());
    // In a narrow window the row says which size it draws meanwhile.
    let drawn = prefs::drawn_scale(ui.ctx(), &p);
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
    let options = MessageDisplay::ALL.map(|d| (d.key().to_owned(), d.label().to_owned()));
    let mut key = p.message_display.key().to_owned();
    let name = texts::appearance_message_display();
    if controls::select_row(ui, "message-display", name, &options, &mut key) {
        p.message_display = MessageDisplay::parse(&key);
    }
    let labels = Density::ALL.map(Density::label);
    let chosen = Density::ALL.iter().position(|d| *d == p.density);
    let name = texts::appearance_density();
    if let Some(i) = controls::chips_row(ui, "density", name, &labels, chosen.unwrap_or(1)) {
        p.density = Density::ALL[i];
    }
    let named = Named::new(texts::appearance_participant_names())
        .tip(texts::appearance_participant_names_hint());
    controls::switch_row(
        ui,
        "participant-names",
        named,
        &mut p.participant_names,
        false,
    );
    controls::switch_row(
        ui,
        "dm-preview",
        texts::appearance_dm_preview(),
        &mut p.dm_preview,
        false,
    );
    let options = Saturation::ALL.map(|s| (s.key().to_owned(), s.label().to_owned()));
    let mut key = p.saturation.key().to_owned();
    let name = texts::appearance_saturation();
    if controls::select_row(ui, "saturation", name, &options, &mut key) {
        p.saturation = Saturation::from_key(&key).unwrap_or_default();
    }
    let options = Motion::ALL.map(|m| (m.key().to_owned(), m.label().to_owned()));
    let mut key = p.motion.key().to_owned();
    let named = Named::new(texts::appearance_reduced_motion()).hint(p.motion.hint(ui.ctx()));
    if controls::select_row(ui, "reduced-motion", named, &options, &mut key) {
        p.motion = Motion::parse(&key);
    }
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
    if p != before {
        prefs::update(ui.ctx(), |x| *x = p);
    }
}

#[cfg(test)]
mod tab_tests {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_i18n::{Locale, settings as texts};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::app::testkit::{
        FakeApi, Reply, click, click_role, focused_label, launcher, wait_for, wait_for_label,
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
            h.get_by_label("Hell").accesskit_node().is_disabled()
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
        let centre = harness.get_by_label("Hell").rect().center();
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
        let checked = harness.get_by_label("Hell").accesskit_node().toggled();
        assert_eq!(checked, Some(egui::accesskit::Toggled::False));
        assert_eq!(
            harness.output().platform_output.cursor_icon,
            egui::CursorIcon::NotAllowed
        );
        // Loaded: the card can be chosen, and the choice is saved.
        release.store(true, Ordering::Relaxed);
        wait_for(&mut harness, "the document", |h| !light(h));
        click(&mut harness, "Hell");
        wait_for_label(&mut harness, "Gespeichert.");
        assert!(api.saw("PUT /me/themes/v2"));
    }

    /// GEL-252: the choice is kept, and only a system whose own setting
    /// cannot be read has a line under it.
    #[test]
    fn the_motion_setting_speaks_up_when_the_system_says_nothing() {
        use crate::platform::motion::set_system;
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-motion");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance#motion");
        let unknown = texts::appearance_motion_system_unknown_hint();
        wait_for_label(&mut harness, unknown);
        set_system(&harness.ctx, Some(true));
        wait_for(&mut harness, "no line", |h| {
            h.query_by_label(unknown).is_none()
        });
        for (choice, label) in [
            (Motion::Reduce, "Reduzieren"),
            (Motion::Full, "Nicht reduzieren"),
        ] {
            click_role(&mut harness, Role::ComboBox, "Bewegung reduzieren");
            click_role(&mut harness, Role::ListBoxOption, label);
            wait_until_idle(&mut harness);
            assert_eq!(prefs::get(&harness.ctx).motion, choice);
        }
    }

    /// GEL-214: the choice is kept on this device.
    #[test]
    fn the_app_icon_is_chosen_from_its_variants() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-app-icon");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "App-Symbol");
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
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Farbsättigung");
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
        let below = harness.query_all_by_label("Textgröße der Nachrichten");
        below.last().expect("the row below").scroll_to_me();
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::ComboBox, "Nachrichtenanzeige");
        click_role(&mut harness, Role::ListBoxOption, "Kompakt");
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
            h.query_by_label("Dunkel")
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
                "Alle Themes",
                "Textgröße",
                "Textgröße der Nachrichten",
                "Nachrichtenanzeige",
                "Komfortabel",
                "Teilnehmernamen immer anzeigen",
                "Nachrichtenvorschau in der DM-Liste",
                "Farbsättigung",
                "Bewegung reduzieren",
                "App-Symbol",
                "Emoticons wie :) in Emojis umwandeln",
                "Spoiler anzeigen",
                "Punkte"
            ]
        );
    }
}
