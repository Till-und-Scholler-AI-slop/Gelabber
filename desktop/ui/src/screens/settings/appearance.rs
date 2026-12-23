//! "Darstellung" (pages/AppearanceSettings.tsx): the account's language and
//! time format, light, dark or system, text size, how messages stand and
//! their own text size, density, colour saturation, reduced motion, the DM list's message
//! preview and the app icon.

use egui::{Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_client::OpState;
use gelabber_i18n::intl::{self, TimeFormat};
use gelabber_i18n::{Locale, Text, common, language, settings as texts};

use super::Section;
use super::controls::{self, Scope, Status};
use super::prefs::{self, Density, MessageDisplay, MessageScale, Motion, UiScale};
use super::themes::{self, preset};
use crate::app::AppCtx;
use crate::app_icon::{self, AppIcon};
use crate::text::{self, Block};
use crate::theme::{BaseColors, Definition, Saturation, Theme, corner};
use crate::widgets::{Link, eased, focus_ring, keyboard_focus, link};

/// Each mode: id, label, hint. Light and dark name their Gelabber preset.
const MODES: [(&str, Text, Text); 3] = [
    (
        "light",
        texts::appearance_mode_light,
        gelabber_i18n::themes::preset_light,
    ),
    (
        "dark",
        texts::appearance_mode_dark,
        gelabber_i18n::themes::preset_dark,
    ),
    (
        "system",
        texts::appearance_mode_system,
        texts::appearance_mode_system_hint,
    ),
];

/// The client's op keys of the two account choices here.
const LANGUAGE_OP: &str = "locale";
const TIME_FORMAT_OP: &str = "time-format";

#[derive(Default)]
pub struct State {
    status: Status,
    waiting: bool,
    /// "Weitere Themes" was chosen; the page navigates after the draw.
    pub(super) navigate: Option<&'static str>,
    /// The language section's own status line.
    language_status: Status,
    /// The language or time format chosen last, until the server answers, by
    /// op key: for the status line only; [`settle_language`] and
    /// [`show_time_format`] go back on a failure.
    language_saving: Vec<&'static str>,
    messages: super::messages::State,
}

impl State {
    /// Waits for the answer to the save `op` for the status line.
    fn saves(&mut self, op: &'static str) {
        self.language_saving.retain(|key| *key != op);
        self.language_saving.push(op);
        self.language_status.clear();
    }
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
    let scope = if own.is_some() {
        Scope::Device
    } else {
        Scope::Account
    };
    let active = own.unwrap_or_else(|| sync.doc.active.clone());
    // Not loaded yet, or stuck on a change the server did not take: the
    // cards cannot be chosen and say so (GEL-447), as the web's disabled
    // radios. Not while a choice saves: that would drop the keyboard focus
    // that just picked it, and the click waits for the save instead.
    let unavailable = !sync.ready && !sync.saving;
    let cards = Cards::new(ui.available_width().min(640.0));
    language_section(ui, app, s, cards);
    controls::section_legend(
        ui,
        Section::ColorScheme,
        texts::appearance_color_scheme(),
        scope,
    );
    ui.add_space(4.0);
    let top = ui.cursor().min;
    let card_h = 126.3;
    let mut arrowed = None;
    let [light, dark] = themes::system_themes(&sync.doc);
    let saturation = prefs::saturation(ui.ctx());
    let faded = |theme: Definition| theme.faded(saturation).colors;
    for (i, (id, label, hint)) in MODES.iter().enumerate() {
        let (label, hint) = (label(), hint());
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
            focus_ring(painter, rect, theme.radius.md, &theme);
        }
        painter.rect(
            rect,
            corner(theme.radius.md),
            fill,
            Stroke::new(1.0, if checked { c.accent } else { c.border_strong }),
            StrokeKind::Inside,
        );
        if checked {
            painter.rect_stroke(
                rect.shrink(1.0),
                corner(theme.radius.md - 1.0),
                Stroke::new(1.0, c.accent),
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
        Block::single(ui, label, text::UI, c.text).paint(ui.painter(), pos2(x, rect.top() + 77.0));
        Block::single(ui, hint, text::META, c.muted).paint(
            ui.painter(),
            pos2(x, rect.top() + 77.0 + text::UI.line_px() + 2.0),
        );
        if pointed {
            ui.ctx().set_cursor_icon(if unavailable {
                egui::CursorIcon::NotAllowed
            } else {
                egui::CursorIcon::PointingHand
            });
        }
        if response.clicked() && !checked && !sync.saving && sync.ready {
            themes::choose_theme(ui.ctx(), app, &sync.doc, id);
            s.waiting = true;
        }
    }
    if let Some(next) = arrowed {
        let id = MODES[next].0;
        ui.memory_mut(|m| m.request_focus(Id::unique(("gelabber-mode", id))));
        if active != id && !sync.saving && sync.ready {
            themes::choose_theme(ui.ctx(), app, &sync.doc, id);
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
    ui.add_space(10.0);
    // "Gerade aktiv: …" + the link to Themes.
    let other =
        (!MODES.iter().any(|m| m.0 == active)).then(|| themes::theme_name(&sync.doc, &active));
    let lead = other
        .map(|n| format!("{} ", texts::appearance_active_theme(&n)))
        .unwrap_or_default();
    let rich = text::Rich::new(controls::HINT)
        .push(&lead, controls::HINT, c.muted)
        .push(
            texts::appearance_more_themes(),
            controls::HINT,
            c.accent_text,
        )
        .layout(ui);
    let link_top = ui.cursor().min;
    text::show(ui, &rich);
    if let Some(r) = rich.section_rect(link_top, 1) {
        // `.settings-link`: underline 2px under the baseline, not at the line box.
        link::underline(
            ui.painter(),
            controls::HINT,
            r.top(),
            r.left(),
            r.right(),
            c.accent_text,
        );
        let id = Id::unique("gelabber-more-themes");
        if Link::interact(ui, r, id, texts::appearance_more_themes()).clicked() {
            s.navigate = Some("/settings/themes");
        }
    }
    let w = ui.available_width();
    s.status.ui(ui, w);
    ui.add_space(24.0 + 32.0);

    let mut p = prefs::get(ui.ctx());
    let before = p.clone();
    controls::section_legend(ui, Section::View, texts::appearance_view(), Scope::Device);
    // In a narrow window the row also says which size it draws meanwhile.
    let name = texts::appearance_text_size();
    let hint = texts::appearance_text_size_hint();
    stacked_row(ui, "text-size-hint", name, hint, |ui| {
        let options = UiScale::ALL.map(|s| (s.key().to_owned(), s.label().to_owned()));
        let mut key = p.ui_scale.key().to_owned();
        if stacked_select(ui, "ui-scale", name, &options, &mut key) {
            p.ui_scale = UiScale::parse(&key);
        }
        let drawn = prefs::drawn_scale(ui.ctx(), &p);
        if drawn != p.ui_scale {
            ui.add_space(10.0);
            let said = super::text_size::said(p.ui_scale, drawn);
            let w = ui.available_width();
            let id = "gelabber-text-size-narrow";
            controls::read_paragraph(
                ui,
                id,
                egui::Role::Status,
                &said,
                controls::HINT,
                c.muted,
                w,
            );
        }
    });
    let name = texts::appearance_message_display();
    let hint = p.message_display.hint();
    stacked_row(ui, "message-display-hint", name, hint, |ui| {
        let options = MessageDisplay::ALL.map(|d| (d.key().to_owned(), d.label().to_owned()));
        let mut key = p.message_display.key().to_owned();
        if stacked_select(ui, "message-display", name, &options, &mut key) {
            p.message_display = MessageDisplay::parse(&key);
        }
    });
    let name = texts::appearance_message_scale();
    let hint = texts::appearance_message_scale_hint();
    stacked_row(ui, "message-text-size-hint", name, hint, |ui| {
        let options = MessageScale::ALL.map(|s| (s.key().to_owned(), s.label().to_owned()));
        let mut key = p.message_scale.key().to_owned();
        if stacked_select(ui, "message-text-size", name, &options, &mut key) {
            p.message_scale = MessageScale::parse(&key);
        }
    });
    let name = texts::appearance_density();
    let hint = texts::appearance_density_hint();
    stacked_row(ui, "density-hint", name, hint, |ui| {
        let labels = Density::ALL.map(Density::label);
        let chosen = Density::ALL.iter().position(|d| *d == p.density);
        if let Some(i) = controls::chips_wrapped(ui, "density", &labels, chosen.unwrap_or(1), 32.0)
        {
            p.density = Density::ALL[i];
        }
    });
    controls::switch_row(
        ui,
        "participant-names",
        texts::appearance_participant_names(),
        Some(texts::appearance_participant_names_hint()),
        &mut p.participant_names,
        false,
    );
    let name = texts::appearance_saturation();
    let hint = texts::appearance_saturation_hint();
    stacked_row(ui, "saturation-hint", name, hint, |ui| {
        let options = Saturation::ALL.map(|s| (s.key().to_owned(), s.label().to_owned()));
        let mut key = p.saturation.key().to_owned();
        if stacked_select(ui, "saturation", name, &options, &mut key) {
            p.saturation = Saturation::from_key(&key).unwrap_or_default();
        }
    });
    let name = texts::appearance_reduced_motion();
    let hint = p.motion.hint(ui.ctx());
    stacked_row(ui, "reduced-motion-hint", name, hint, |ui| {
        let options = Motion::ALL.map(|m| (m.key().to_owned(), m.label().to_owned()));
        let mut key = p.motion.key().to_owned();
        if stacked_select(ui, "reduced-motion", name, &options, &mut key) {
            p.motion = Motion::parse(&key);
        }
    });
    controls::switch_row(
        ui,
        "dm-preview",
        texts::appearance_dm_preview(),
        Some(texts::appearance_dm_preview_hint()),
        &mut p.dm_preview,
        false,
    );
    let name = texts::appearance_app_icon();
    let hint = texts::appearance_app_icon_hint();
    stacked_row(ui, "app-icon-hint", name, hint, |ui| {
        controls::row(ui, 10.0, 37.0, |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(37.0), Sense::hover());
            app_icon::paint(ui, rect, corner(Theme::of(ui.ctx()).radius.md));
            let options = AppIcon::ALL.map(|i| (i.key().to_owned(), i.label().to_owned()));
            let mut key = p.app_icon.key().to_owned();
            if stacked_select(ui, "app-icon", name, &options, &mut key) {
                p.app_icon = AppIcon::parse(&key);
            }
        });
    });
    if p != before {
        prefs::update(ui.ctx(), |x| *x = p);
    }
    super::messages::group(ui, app, &mut s.messages);
}

/// `.settings-row--stacked`: the name, its hint, the control below and the
/// hairline.
fn stacked_row(
    ui: &mut Ui,
    hint_id: &'static str,
    name: &str,
    hint: &str,
    control: impl FnOnce(&mut Ui),
) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let left = ui.cursor().left();
    ui.add_space(12.0);
    controls::paint(ui, ui.cursor().min, name, text::UI, c.text);
    ui.add_space(text::UI.line_px() + 4.0);
    controls::read_paragraph(
        ui,
        hint_id,
        egui::Role::Label,
        hint,
        controls::HINT,
        c.muted,
        width,
    );
    ui.add_space(10.0);
    control(ui);
    ui.add_space(12.0);
    let bottom = ui.cursor().min.y;
    crate::widgets::rule_h(ui.painter(), c.border, left..=left + width, bottom);
    ui.add_space(1.0);
}

/// The select of a [`stacked_row`], as wide as its longest option, as on the
/// web.
fn stacked_select(
    ui: &mut Ui,
    id: &str,
    name: &str,
    options: &[(String, String)],
    key: &mut String,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let widest = options
        .iter()
        .map(|(_, label)| Block::single(ui, label, text::BODY, c.text).width())
        .fold(0.0, f32::max);
    controls::column(ui, widest + 12.0 + 34.0, |ui| {
        controls::select_named(ui, id, Some(name), options, key)
    })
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

/// "Sprache" (`LanguageSettings`): the account's language. Each option is
/// named in its own language, with its name in the interface's language
/// below when that differs. A choice shows at once and is saved with the
/// account; a failed save goes back to the saved language
/// ([`settle_language`]).
fn language_section(ui: &mut Ui, app: &mut AppCtx, s: &mut State, cards: Cards) {
    let Some((_, confirmed)) = crate::app::account_locale(app.session, app.client) else {
        return;
    };
    // Again here, on the same reading as the status line: an answer that
    // came after the app's call this frame goes back before the status line
    // takes its words.
    let [language, clock] = app
        .client
        .with_state(|st| [LANGUAGE_OP, TIME_FORMAT_OP].map(|key| st.op(key).cloned()));
    settle_on(ui.ctx(), language.as_ref(), || Some(confirmed));
    s.language_saving.retain(|key| {
        let op = if *key == LANGUAGE_OP {
            &language
        } else {
            &clock
        };
        match op {
            Some(OpState::Done) => s.language_status.success(ui, common::saved()),
            Some(OpState::Failed(_)) => s.language_status.error(ui, common::not_saved()),
            _ => return true,
        }
        false
    });
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    controls::section_legend(
        ui,
        Section::Language,
        language::section_title(),
        Scope::Account,
    );
    ui.add_space(4.0);
    let top = ui.cursor().min;
    // RadioCard: 1px border and 12px padding around the taller option, a
    // label with its name below (`gap: 2px`); the grid row gives both cards
    // that height.
    let card_h = 2.0 * 13.0 + text::UI.line_px() + 2.0 + text::META.line_px();
    let current = gelabber_i18n::get();
    let mut chosen = None;
    let mut arrowed = None;
    for (i, locale) in Locale::ALL.iter().copied().enumerate() {
        let rect = cards.rect(top, i, card_h);
        let wid = Id::unique(("gelabber-language", locale.as_str()));
        let checked = current == locale;
        // One Tab stop for the group, the checked radio; the arrows choose.
        let stop = checked || ui.memory(|m| m.has_focus(wid));
        let response = ui.interact(rect, wid, if stop { Sense::click() } else { Sense::CLICK });
        if response.has_focus() {
            let arrows = egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(wid, arrows));
            let step = ui.input(|i| {
                [
                    egui::Key::ArrowRight,
                    egui::Key::ArrowDown,
                    egui::Key::ArrowLeft,
                    egui::Key::ArrowUp,
                ]
                .iter()
                .any(|k| i.key_pressed(*k))
            });
            if step {
                // Two options: every arrow moves to the other one.
                arrowed = Some(Locale::ALL[(i + 1) % Locale::ALL.len()]);
            }
        }
        let label = language::option(locale);
        let name = language::name(locale);
        let description = (name != label).then_some(name);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, checked, label)
        });
        let fill = eased(ui.ctx(), wid, response.hovered(), c.panel, c.hover);
        let painter = ui.painter();
        if response.has_focus() && keyboard_focus(ui.ctx()) {
            focus_ring(painter, rect, theme.radius.md, &theme);
        }
        painter.rect(
            rect,
            corner(theme.radius.md),
            fill,
            Stroke::new(1.0, if checked { c.accent } else { c.border_strong }),
            StrokeKind::Inside,
        );
        if checked {
            painter.rect_stroke(
                rect.shrink(1.0),
                corner(theme.radius.md - 1.0),
                Stroke::new(1.0, c.accent),
                StrokeKind::Inside,
            );
        }
        // Radio and text centred in the card (`align-items: center`).
        let text_h = text::UI.line_px() + description.map_or(0.0, |_| 2.0 + text::META.line_px());
        controls::radio_mark(
            ui,
            pos2(rect.left() + 13.0, rect.center().y - 10.0),
            checked,
        );
        // Border, padding, the 20px radio and the 12px gap.
        let x = rect.left() + 45.0;
        let y = rect.center().y - text_h / 2.0;
        Block::single(ui, label, text::UI, c.text).paint(ui.painter(), pos2(x, y));
        if let Some(description) = description {
            Block::single(ui, description, text::META, c.muted)
                .paint(ui.painter(), pos2(x, y + text::UI.line_px() + 2.0));
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() && !checked {
            chosen = Some(locale);
        }
    }
    if let Some(next) = arrowed {
        ui.memory_mut(|m| m.request_focus(Id::unique(("gelabber-language", next.as_str()))));
        if next != current {
            chosen = Some(next);
        }
    }
    ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            cards.height(Locale::ALL.len(), card_h),
        ),
        Sense::hover(),
    );
    // Not held back while a choice saves: the newest choice is the one kept.
    if let Some(next) = chosen {
        choose_language(ui.ctx(), app.client, next);
        s.saves(LANGUAGE_OP);
    }
    ui.add_space(10.0);
    controls::hint(ui, language::hint());
    if crate::app::account_time_format(app.session, app.client).is_some() {
        time_format_row(ui, app.client, s);
    }
    let w = ui.available_width();
    s.language_status.ui(ui, w);
    ui.add_space(24.0 + 32.0);
}

/// "Zeitformat" (GEL-260): the clock every time of day is written on, with
/// what it makes of an afternoon's.
fn time_format_row(ui: &mut Ui, client: &gelabber_client::Client, s: &mut State) {
    let afternoon = intl::DateTime {
        year: 2026,
        month: 1,
        day: 1,
        weekday: 3,
        hour: 14,
        minute: 30,
    };
    let name = language::time_label();
    let example = language::time_example(&intl::format_time(&afternoon));
    stacked_row(ui, "time-format-hint", name, &example, |ui| {
        let options =
            TimeFormat::ALL.map(|f| (f.as_str().to_owned(), language::time_format(f).to_owned()));
        let mut key = intl::time_format().as_str().to_owned();
        if stacked_select(ui, "time-format", name, &options, &mut key)
            && let Some(next) = TimeFormat::parse(&key)
        {
            intl::set_time_format(next);
            client.set_time_format(next.as_str());
            ui.data_mut(|d| d.insert_temp(time_format_saving_id(), next));
            s.saves(TIME_FORMAT_OP);
        }
    });
}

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
mod tab_tests {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_i18n::intl::{self, TimeFormat};
    use gelabber_i18n::{Locale, settings as texts};
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::app::testkit::{
        FakeApi, Reply, click, click_role, focused_label, launcher, lena, wait_for, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::app_icon::AppIcon;
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::settings::prefs::{self, MessageDisplay, MessageScale, Motion};
    use crate::theme::{Saturation, Theme};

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
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Sprache");
        click(&mut harness, "English");
        harness.run_steps(2);
        assert_eq!(gelabber_i18n::get(), Locale::En);
        wait_for_label(&mut harness, "Saved.");
        assert!(api.saw("PUT /me/locale"));
        assert!(harness.query_by_label("Language").is_some());
        // The settings navigation names the area in English too.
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

    const EXAMPLE_24: &str = "Uhrzeiten sehen so aus: 14:30";
    const EXAMPLE_12: &str = "Uhrzeiten sehen so aus: 2:30 PM";

    /// A time format shows at once, before the server answers, and is saved
    /// with the account; another device's choice shows without a reload.
    #[test]
    fn a_time_format_shows_at_once_is_saved_and_follows_other_devices() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _clock = intl::clock_on_this_thread(TimeFormat::Auto);
        let _config = TempConfig::new("time-format-saved");
        let answer = Arc::new(AtomicBool::new(false));
        let api = clock_api(true, answer.clone());
        let mut harness = launcher(&api, "/settings/appearance");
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
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, EXAMPLE_24);
        click_role(&mut harness, Role::ComboBox, "Zeitformat");
        click_role(&mut harness, Role::ListBoxOption, "12 Stunden");
        wait_for_label(&mut harness, EXAMPLE_12);
        answer.store(true, Ordering::Relaxed);
        wait_for_label(&mut harness, "Nicht gespeichert – erneut versuchen");
        assert!(harness.query_by_label(EXAMPLE_24).is_some());
        assert_eq!(intl::time_format(), TimeFormat::Auto);
    }

    /// A v0.31 server knows no time format (remove in v0.33).
    #[test]
    fn a_server_without_time_formats_offers_none() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("time-format-unknown");
        let api = language_api(true);
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Sprache");
        wait_until_idle(&mut harness);
        assert!(harness.query_by_label("Zeitformat").is_none());
    }

    /// A failed save goes back to the account's language and says so.
    #[test]
    fn a_failed_language_save_goes_back() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("language-failed");
        let api = language_api(false);
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Sprache");
        click(&mut harness, "English");
        // The fake server may answer within the click's frames, so the
        // switch itself is not asserted here (see the test above).
        wait_for(&mut harness, "the save", |_| api.saw("PUT /me/locale"));
        wait_for_label(&mut harness, "Nicht gespeichert – erneut versuchen");
        assert_eq!(gelabber_i18n::get(), Locale::De);
        assert!(harness.query_by_label("Sprache").is_some());
    }

    /// A save that fails after the page was left still goes back, as the
    /// web's `changeAccountLocale` does in its own catch.
    #[test]
    fn a_language_save_that_fails_elsewhere_goes_back() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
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
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Sprache");
        click(&mut harness, "English");
        wait_for(&mut harness, "the save", |_| api.saw("PUT /me/locale"));
        assert_eq!(gelabber_i18n::get(), Locale::En);
        // Another area, in English, while the save is under way.
        crate::app::testkit::click_now(&mut harness, "Audio", |h| {
            h.query_by_label("Audio").map(crate::app::testkit::id_of)
        });
        wait_for(&mut harness, "the Audio area", |h| {
            h.query_by_label("Language").is_none() && h.query_by_label("Audio").is_some()
        });
        release.store(true, Ordering::Relaxed);
        wait_for(&mut harness, "German again", |_| {
            gelabber_i18n::get() == Locale::De
        });
        assert_eq!(super::prefs::get(&harness.ctx).locale, Some(Locale::De));
    }

    /// While the account's theme document is not loaded, the cards say they
    /// cannot be chosen, and a click on one does nothing; once it loaded, a
    /// click chooses (GEL-447). The document fails with the workspace, and
    /// its reload waits until the test lets it answer.
    #[test]
    fn the_cards_cannot_be_chosen_until_the_themes_load() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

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

    /// GEL-252: the hint under "Bewegung reduzieren" follows the choice, and
    /// says when the system's own setting cannot be read.
    #[test]
    fn the_motion_setting_says_what_the_choice_does() {
        use crate::platform::motion::set_system;
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-motion");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance");
        // Nothing tells the system's setting here yet.
        wait_for_label(&mut harness, texts::appearance_motion_system_unknown_hint());
        set_system(&harness.ctx, Some(true));
        wait_for_label(&mut harness, texts::appearance_motion_system_hint());
        let below = harness.query_all_by_label("Nachrichtenvorschau in der DM-Liste");
        below.last().expect("the row below").scroll_to_me();
        wait_until_idle(&mut harness);
        for (choice, label, hint) in [
            (
                Motion::Reduce,
                "Reduzieren",
                "Animationen stehen still, auch wenn dein Gerät sie erlaubt.",
            ),
            (
                Motion::Full,
                "Nicht reduzieren",
                "Animationen laufen, auch wenn dein Gerät sie reduziert.",
            ),
        ] {
            click_role(&mut harness, Role::ComboBox, "Bewegung reduzieren");
            click_role(&mut harness, Role::ListBoxOption, label);
            wait_for_label(&mut harness, hint);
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
        wait_for_label(&mut harness, texts::appearance_app_icon_hint());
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
        wait_for_label(&mut harness, texts::appearance_saturation_hint());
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

    /// GEL-240: both are kept, and the hint says what the display does.
    #[test]
    fn the_message_display_and_text_size_are_chosen_here() {
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        let _config = TempConfig::new("appearance-messages");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Mit Avatar, Name und Zeit über dem Text.");
        let below = harness.query_all_by_label("Textgröße der Nachrichten");
        below.last().expect("the row below").scroll_to_me();
        wait_until_idle(&mut harness);
        click_role(&mut harness, Role::ComboBox, "Nachrichtenanzeige");
        click_role(&mut harness, Role::ListBoxOption, "Kompakt");
        wait_for_label(
            &mut harness,
            "Zeit, Name und Text in einer Zeile, ohne Avatare.",
        );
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
                "Deutsch",
                "Dunkel",
                "Weitere Themes",
                "Textgröße",
                "Nachrichtenanzeige",
                "Textgröße der Nachrichten",
                "Komfortabel",
                "Teilnehmernamen immer anzeigen",
                "Farbsättigung",
                "Bewegung reduzieren",
                "Nachrichtenvorschau in der DM-Liste",
                "App-Symbol"
            ]
        );
    }
}
