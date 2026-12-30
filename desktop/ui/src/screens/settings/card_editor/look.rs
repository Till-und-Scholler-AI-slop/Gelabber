//! "Aussehen der Karte": its colours, frames and effect, and how the name
//! is written. Folded away: the card says who one is without them.

use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_client::{NameFont, RoleColor, ServerTagChoice, User};
use gelabber_i18n::settings as texts;
use uuid::Uuid;

use super::super::card::{DECORATIONS, decoration_label, safe_color};
use super::super::card_style;
use super::super::color_field::Panel;
use super::super::controls::{self, Named};
use super::form::Form;
use super::{State as Page, part};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::server_settings::roles::swatches;
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, mix, space};
use crate::widgets::{
    AvatarFrame, AvatarSize, IconButton, Popover, eased, focus_ring, framed, keyboard_focus,
};

/// The open colour picker, and whose colour it picks.
#[derive(Default)]
pub(super) struct State {
    picker: Option<(&'static str, Panel)>,
}

pub(super) fn show(ui: &mut Ui, app: &mut AppCtx, user: &User, s: &mut Page, form: &mut Form) {
    let c = Theme::of(ui.ctx()).c;
    decorations(ui, app, user, s, form);
    let now = ui.input(|i| i.time);
    let mut chosen = choice(
        ui,
        "card-frame",
        (texts::card_frame(), texts::card_frame_none()),
        &card_style::FRAMES,
        &mut form.card.card_frame,
    );
    chosen |= choice(
        ui,
        "profile-effect",
        (texts::card_effect(), texts::card_effect_none()),
        &card_style::EFFECTS,
        &mut form.card.profile_effect,
    );
    if chosen {
        s.played = Some(now);
    }
    let accent = safe_color(Some(&form.accent_color));
    color_row(
        ui,
        &mut s.look,
        "banner_color",
        (
            texts::card_banner_color(),
            texts::card_banner_color_reset_label(),
        ),
        &mut form.banner_color,
        accent.unwrap_or_else(|| mix(c.panel, c.accent, 0.65)),
    );
    color_row(
        ui,
        &mut s.look,
        "accent_color",
        (
            texts::card_accent_color(),
            texts::card_accent_color_reset_label(),
        ),
        &mut form.accent_color,
        c.accent,
    );
    let tint = Named::new(texts::card_tint())
        .hint(accent.is_none().then_some(texts::card_tint_no_accent()));
    let tinted = &mut form.card.card_tinted;
    controls::switch_row(ui, "card-tint", tint, tinted, accent.is_none() && !*tinted);
    name_style(ui, form);
    tag(ui, app, s);
}

/// A row of choices, "Keiner" first; true when another was chosen.
fn choice(
    ui: &mut Ui,
    id: &str,
    (label, none): (&str, &'static str),
    known: &[card_style::Choice],
    value: &mut Option<String>,
) -> bool {
    let labels: Vec<&str> = std::iter::once(none)
        .chain(known.iter().map(|(_, label)| label()))
        .collect();
    // One of a newer server shows as none.
    let at = known
        .iter()
        .position(|(name, _)| Some(*name) == value.as_deref())
        .map_or(0, |i| i + 1);
    let Some(i) = controls::choice_row(ui, id, label, &labels, at).filter(|i| *i != at) else {
        return false;
    };
    *value = i.checked_sub(1).map(|i| known[i].0.to_owned());
    true
}

/// A setting whose choices take the whole width under its name.
fn under(ui: &mut Ui, named: Named<'_>, content: impl FnOnce(&mut Ui)) {
    ui.add_space(space::S3);
    let c = Theme::of(ui.ctx()).c;
    let name = Block::single(ui, named.label, text::UI, c.text);
    let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), name.height()));
    part(ui, rect, named.label);
    name.paint(ui.painter(), rect.min);
    if let Some(tip) = named.tip {
        let at = Rect::from_min_size(rect.min, name.size());
        let id = Id::unique(("gelabber-look-tip", named.label));
        let response = ui.interact(at, id, Sense::hover());
        crate::widgets::Tooltip::new(tip).on_hover(&response, crate::widgets::tooltip::Side::Above);
    }
    ui.advance_cursor_after_rect(rect);
    ui.add_space(space::S2);
    content(ui);
    ui.add_space(space::S3);
}

/// "Avatar-Rahmen": the own picture in each of them.
fn decorations(ui: &mut Ui, app: &AppCtx, user: &User, s: &Page, form: &mut Form) {
    const CELL: egui::Vec2 = vec2(84.0, 84.0);
    under(ui, Named::new(texts::card_decoration()), |ui| {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let width = ui.available_width();
        let gap = space::S2;
        let cols = ((width + gap) / (CELL.x + gap)).floor().max(1.0);
        let top = ui.cursor().min;
        // One of a newer server shows as none, and stays until another is
        // picked.
        let picked = DECORATIONS
            .into_iter()
            .find(|known| *known == form.avatar_decoration)
            .unwrap_or_default();
        let mut rows = 1.0_f32;
        for (i, decoration) in std::iter::once("").chain(DECORATIONS).enumerate() {
            let (col, row) = (i as f32 % cols, (i as f32 / cols).floor());
            rows = rows.max(row + 1.0);
            let at = vec2(col * (CELL.x + gap), row * (CELL.y + gap));
            let rect = Rect::from_min_size(top + at, CELL);
            let frame = crate::widgets::snap(ui.ctx(), rect);
            let id = Id::unique(("gelabber-deco", decoration));
            let response = ui.interact(rect, id, Sense::click());
            let checked = picked == decoration;
            let label = decoration_label(decoration);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, checked, label)
            });
            let over = response.hovered();
            let fill = eased(ui.ctx(), id, over || checked, Color32::TRANSPARENT, c.hover);
            let line = if checked { c.text } else { c.border };
            let round = corner(theme.radius.sm);
            let stroke = Stroke::new(if checked { 1.5 } else { 1.0 }, line);
            ui.painter()
                .rect(frame, round, fill, stroke, StrokeKind::Inside);
            if response.has_focus() && keyboard_focus(ui.ctx()) {
                focus_ring(ui.painter(), frame, theme.radius.sm, &theme);
            }
            let picture = Rect::from_center_size(
                pos2(rect.center().x, rect.top() + 31.0),
                egui::Vec2::splat(36.0),
            );
            let avatar = s
                .pictures
                .avatar(user, &user.name, app.images)
                .size(AvatarSize::Md);
            let around = AvatarFrame::of(Some(decoration), Some(&form.accent_color));
            framed(ui, picture, around, c.bg, || avatar.paint(ui, picture));
            let name = Block::single(ui, label, text::META, c.text);
            let at = pos2(rect.center().x - name.width() / 2.0, rect.top() + 58.0);
            name.paint(ui.painter(), at);
            if response.clicked() && !checked {
                form.avatar_decoration = decoration.to_owned();
            }
            if over {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        let size = vec2(width, rows * CELL.y + (rows - 1.0) * gap);
        ui.advance_cursor_after_rect(Rect::from_min_size(top, size));
    });
}

/// A colour of the card: its swatch opens the picker; `unset` is what stands
/// there without one.
fn color_row(
    ui: &mut Ui,
    state: &mut State,
    field: &'static str,
    (label, reset): (&str, &str),
    value: &mut String,
    unset: Color32,
) {
    let size = vec2(160.0, control::MD);
    controls::setting_row(ui, label, size, |ui| {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let area = ui.max_rect();
        let swatch = Rect::from_min_size(
            pos2(area.right() - 48.0, area.top()),
            vec2(48.0, area.height()),
        );
        let id = Id::unique(("gelabber-color-swatch", field));
        let response = ui.interact(swatch, id, Sense::click());
        let current = safe_color(Some(value));
        let said = match current {
            Some(_) => value.as_str(),
            None => texts::card_color_unset(),
        };
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::Button, true, label);
            info.current_text_value = Some(said.to_owned());
            info
        });
        let focused = response.has_focus() && keyboard_focus(ui.ctx());
        crate::widgets::field_box(ui.painter(), swatch, &theme, focused, false);
        let well = corner((theme.field.radius - 3.0).max(0.0));
        ui.painter()
            .rect_filled(swatch.shrink(4.0), well, current.unwrap_or(unset));
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let words = Block::single(ui, said, text::UI, c.muted);
        let mut x = swatch.left() - space::S2;
        if current.is_some() {
            x -= control::SM;
            let at = Rect::from_min_size(
                pos2(x, area.center().y - control::SM / 2.0),
                egui::Vec2::splat(control::SM),
            );
            let clear = IconButton::new(Icon::Close, reset).size(control::SM).at(at);
            if ui.add(clear).clicked() {
                value.clear();
            }
            x -= space::S1;
        }
        let at = pos2(x - words.width(), area.center().y - words.height() / 2.0);
        words.paint(ui.painter(), at);

        let open = matches!(&state.picker, Some((of, _)) if *of == field);
        if response.clicked() {
            state.picker = (!open).then(|| (field, Panel::default()));
        }
        if let Some((of, panel)) = &mut state.picker
            && *of == field
        {
            let popover = Popover::new(("card-color", field), swatch)
                .padding(12.0)
                .align_end();
            let shown = popover.show(ui.ctx(), |ui| panel.show(ui, label, value, unset));
            if shown.is_none() {
                state.picker = None;
            }
        }
    });
}

/// "Schrift des Namens" and "Farbe des Namens" (GEL-82).
fn name_style(ui: &mut Ui, form: &mut Form) {
    const FONTS: [Option<NameFont>; 4] = [
        None,
        Some(NameFont::Italic),
        Some(NameFont::Bold),
        Some(NameFont::Light),
    ];
    let labels = [
        texts::card_name_font_standard(),
        texts::card_name_font_italic(),
        texts::card_name_font_bold(),
        texts::card_name_font_light(),
    ];
    let style = &mut form.style;
    let at = FONTS.iter().position(|font| *font == style.name_font);
    let at = at.unwrap_or(0);
    if let Some(i) = controls::choice_row(ui, "name-font", texts::card_name_font(), &labels, at) {
        style.name_font = FONTS[i];
    }
    let named = Named::new(texts::card_name_color()).tip(texts::card_name_color_hint());
    under(ui, named, |ui| {
        // "Keine" first, then the roles' twelve colours.
        let mut colors = vec![RoleColor::NoColor];
        colors.extend(RoleColor::PALETTE);
        let current = style.name_color.unwrap_or(RoleColor::NoColor);
        let none = texts::card_name_color_none();
        if let Some(color) = swatches(ui, "name-color", &colors, current, false, none) {
            style.name_color = Some(color).filter(|color| *color != RoleColor::NoColor);
        }
    });
}

/// The tags the account can wear, once one of its servers has one or while
/// the one it chose does not show.
pub(in crate::screens::settings) fn tag_choices(
    app: &AppCtx,
) -> Option<gelabber_client::ServerTagChoices> {
    let choices = app.client.with_state(|state| state.server_tags.clone())?;
    (!choices.tags.is_empty() || choices.server_id.is_some()).then_some(choices)
}

/// "Server-Tag" (GEL-98): which tag of the account's servers shows after its
/// name.
fn tag(ui: &mut Ui, app: &AppCtx, s: &mut Page) {
    let Some(choices) = tag_choices(app) else {
        return;
    };
    let chosen = s.tag.unwrap_or(choices.server_id);
    let hidden = chosen.filter(|server| choices.tags.iter().all(|c| c.tag.server_id != *server));
    let gone = hidden.map(|server| (server.to_string(), texts::card_tag_hidden().to_owned()));
    let shown = choices
        .tags
        .iter()
        .map(|choice| (choice.tag.server_id.to_string(), tag_label(choice)));
    let options: Vec<(String, String)> =
        std::iter::once((String::new(), texts::card_tag_none().to_owned()))
            .chain(gone)
            .chain(shown)
            .collect();
    let named = Named::new(texts::card_tag_title()).hint(if hidden.is_some() {
        texts::card_tag_hidden_hint()
    } else {
        texts::card_tag_hint()
    });
    let mut value = chosen.map(|server| server.to_string()).unwrap_or_default();
    if controls::select_row(ui, "server-tag", named, &options, &mut value) {
        let server = Uuid::parse_str(&value).ok();
        s.tag = Some(server).filter(|server| *server != choices.server_id);
    }
}

/// "🎬 FILM (Filmclub)".
fn tag_label(choice: &ServerTagChoice) -> String {
    let tag = &choice.tag;
    let emoji = tag.emoji.as_ref().map(|emoji| format!("{emoji} "));
    let server = &choice.name;
    format!("{}{} ({server})", emoji.unwrap_or_default(), tag.text) // i18n-ok
}
