//! The card itself, with every part of it the control that changes it.

use egui::{Color32, Id, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::badges::BadgeFacts;
use gelabber_client::{NameStyle, ServerTag, User};
use gelabber_i18n::{server_settings as cards, settings as texts, shell};

use super::super::card::{self, safe_color};
use super::super::in_place::{FIELD_INSET, InPlace, Lines, cover, label_over, remove_button};
use super::super::{badges, card_style, controls};
use super::form::Form;
use super::pictures::{Picture, Which};
use super::{State, part};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::server_settings::lead_to;
use crate::screens::shell::status_editor::{self, EmojiButton};
use crate::server_tag::{self as chip, Chip};
use crate::text::{self, Block};
use crate::theme::{Theme, contrast, control, corner, mix, space};
use crate::widgets::field::field_id;
use crate::widgets::{AvatarFrame, AvatarSize, focus_ring_inset, framed, keyboard_focus};

/// Wider than where others see it (320), for the texts typed on it.
const WIDTH: f32 = 400.0;
/// The status is one unit: an error of its emoji or end shows at its text.
const STATUS: [&str; 3] = ["status_text", "status_emoji", "status_until"];
/// How close to its limit "Über mich" says how long it is.
const COUNT_FROM: usize = card::BIO_MAX - 60;

/// The card in the middle of `ui`; true once Enter in one of its fields asks
/// to save.
pub(super) fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    user: &User,
    s: &mut State,
    form: &mut Form,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let full = ui.available_width();
    let width = full.min(WIDTH);
    let top = ui.cursor().min + vec2(((full - width) / 2.0).round(), 0.0);
    let accent = safe_color(Some(&form.accent_color));
    let decor = accent.unwrap_or(c.accent);
    let name_style = NameStyle::personal(&form.style);
    let ink = theme.name_fill(name_style.paint);
    let tint = accent.filter(|_| form.card.card_tinted);
    let surface = card_style::surface(&theme, tint, ink);
    let frame = form.card.card_frame.clone();
    let has_frame = card_style::has_frame(frame.as_deref());

    let background = ui.painter().add(Shape::Noop);
    let mut card = ui
        .new_child(UiBuilder::new().max_rect(Rect::from_min_size(top, vec2(width, f32::INFINITY))));
    card.multiply_opacity(s.shown(ui));
    let ui_card = &mut card;

    let banner = Rect::from_min_size(top, vec2(width, 1.0 + card::BANNER));
    let fill = safe_color(Some(&form.banner_color))
        .or(accent)
        .unwrap_or_else(|| mix(surface.background, c.accent, 0.65));
    banner_button(ui_card, app, user, s, banner, fill);

    // The effect rests on the banner and beside the picture, over which it
    // runs once when it is chosen.
    let head = Rect::from_min_size(
        top + vec2(1.0, 1.0),
        vec2(width - 2.0, card::BANNER + card::HEAD),
    );
    let effect = form.card.profile_effect.as_deref();
    let now = ui_card.input(|i| i.time);
    let still = crate::theme::motion::reduced(ui_card.ctx());
    let since = s.played.filter(|_| !still).map(|at| (now - at) as f32);
    if card_style::paint_effect(ui_card.painter(), head, effect, decor, since) {
        ui_card.ctx().request_repaint();
    }

    let left = top.x + 1.0 + card::PAD;
    let disc = Rect::from_min_size(
        pos2(left, top.y + 1.0 + card::DISC_TOP),
        egui::Vec2::splat(card::DISC),
    );
    avatar_button(ui_card, app, user, s, form, disc, surface.background);

    let inner = Rect::from_min_max(
        pos2(left, top.y + 1.0 + card::BANNER + card::HEAD - 4.0),
        pos2(top.x + width - 1.0 - card::PAD, f32::INFINITY),
    );
    let mut col = ui_card.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    col.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let mut submitted = name_field(&mut col, app, s, form, &name_style);
    submitted |= pronouns_field(&mut col, s, form);
    badge_row(&mut col, app, user);
    col.add_space(space::S3);
    submitted |= status_box(&mut col, app, user, s, form, decor);
    col.add_space(space::S3);
    bio_field(&mut col, app, user, s, form);

    let bottom = col.min_rect().bottom() + card::PAD;
    let rect = Rect::from_min_max(top, pos2(top.x + width, bottom));
    let round = corner(f32::from(card::ROUND));
    let shape = egui::epaint::RectShape::filled(rect, round, surface.background);
    ui.painter().set(background, shape);
    if has_frame {
        // A new frame comes in with the effect's first moment.
        let shown = since.map_or(1.0, |at| (at / crate::theme::motion::SMALL).min(1.0));
        if shown < 1.0 {
            ui.ctx().request_repaint();
        }
        let color = decor.gamma_multiply(shown);
        let inside = rect.shrink(1.0);
        let frame = frame.as_deref();
        card_style::paint_frame(ui_card.painter(), inside, frame, color, surface.background);
    } else {
        ui_card.painter().rect_stroke(
            rect,
            round,
            Stroke::new(1.0, surface.border),
            StrokeKind::Inside,
        );
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(
        pos2(top.x - (full - width) / 2.0, top.y),
        pos2(top.x + width, bottom),
    ));
    submitted
}

/// The mark of the part a dragged file lands on.
fn drop_mark(ui: &Ui, rect: Rect, radius: f32) {
    let theme = Theme::of(ui.ctx());
    ui.painter().rect(
        rect,
        corner(radius),
        theme.c.accent.gamma_multiply(0.16),
        Stroke::new(2.0, theme.c.accent),
        StrokeKind::Inside,
    );
    ui.ctx().request_repaint();
}

fn banner_button(ui: &mut Ui, app: &AppCtx, user: &User, s: &mut State, rect: Rect, fill: Color32) {
    let theme = Theme::of(ui.ctx());
    part(ui, rect, texts::card_banner());
    let id = Id::unique("gelabber-card-banner");
    let response = ui.interact(rect, id, Sense::click());
    let picture = s.pictures.banner(ui, user, app.images);
    let exists = s.pictures.banner.exists(user.banner_url.as_deref());
    let name = if exists {
        cards::banner_change()
    } else {
        cards::banner_add()
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let round = egui::CornerRadius {
        nw: card::ROUND,
        ne: card::ROUND,
        sw: 0,
        se: 0,
    };
    let active = response.hovered() || (response.has_focus() && keyboard_focus(ui.ctx()));
    match &picture {
        Some(texture) => crate::images::paint_cover(ui.painter(), rect, round, texture),
        None => {
            ui.painter().rect_filled(rect, round, fill);
        }
    }
    if exists {
        cover(ui, rect, round, id, active, Icon::Image);
    } else {
        let c = &theme.c;
        let ink = if contrast(c.text, fill) >= contrast(c.bg, fill) {
            c.text
        } else {
            c.bg
        };
        label_over(ui, rect, name, ink);
    }
    if s.pictures.target == Some(Which::Banner) {
        drop_mark(ui, rect, f32::from(card::ROUND));
    }
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring_inset(ui.painter(), rect, f32::from(card::ROUND), &theme);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() && !s.saving() {
        s.pictures.pick(ui.ctx(), Which::Banner);
    }
    s.pictures.banner_at = Some(rect);
    if exists {
        let at = pos2(rect.right() - space::S2, rect.top() + space::S2);
        if remove_button(ui, at, cards::banner_remove()) && !s.saving() {
            s.pictures.banner = match user.banner_url {
                Some(_) => Picture::Removed,
                None => Picture::Saved,
            };
        }
    }
}

fn avatar_button(
    ui: &mut Ui,
    app: &mut AppCtx,
    user: &User,
    s: &mut State,
    form: &Form,
    disc: Rect,
    background: Color32,
) {
    let theme = Theme::of(ui.ctx());
    part(ui, disc, texts::profile_picture());
    let rect = disc.shrink(4.0);
    s.pictures.avatar_at = Some(rect);
    let id = Id::unique("gelabber-card-picture");
    let response = ui.interact(rect, id, Sense::click());
    let name = if s.pictures.avatar.exists(user.avatar_url.as_deref()) {
        cards::icon_change()
    } else {
        cards::icon_add()
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let radius = rect.width() / 2.0;
    ui.painter()
        .circle_filled(disc.center(), disc.width() / 2.0, background);
    let shown = match form.name.trim() {
        "" => &user.name,
        typed => typed,
    };
    let avatar = s
        .pictures
        .avatar(user, shown, app.images)
        .size(AvatarSize::Lg)
        .open(true);
    let around = AvatarFrame::of(Some(&form.avatar_decoration), Some(&form.accent_color));
    framed(ui, rect, around, background, || avatar.paint(ui, rect));
    let active = response.hovered() || (response.has_focus() && keyboard_focus(ui.ctx()));
    cover(ui, rect, corner(radius), id, active, Icon::Camera);
    if s.pictures.target == Some(Which::Avatar) {
        drop_mark(ui, rect, radius);
    }
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, radius, &theme);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() && !s.saving() {
        s.pictures.toggle_menu();
    }
    s.pictures.menu(ui, app, user, rect);
}

/// Where the next text field of the card stands, `style` high.
fn line_rect(ui: &Ui, style: text::TextStyle) -> Rect {
    let size = vec2(ui.available_width(), style.line_px() + 8.0);
    Rect::from_min_size(ui.cursor().min, size)
}

/// The server's tag after the name, as chosen here.
fn worn(app: &AppCtx, s: &State) -> Option<ServerTag> {
    app.client.with_state(|state| {
        let tags = state.server_tags.as_ref()?;
        let server = s.tag.unwrap_or(tags.server_id)?;
        let mut all = tags.tags.iter().map(|choice| &choice.tag);
        all.find(|tag| tag.server_id == server).cloned()
    })
}

fn name_field(
    ui: &mut Ui,
    app: &AppCtx,
    s: &mut State,
    form: &mut Form,
    style: &NameStyle,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let row = line_rect(ui, card::NAME);
    part(ui, row, texts::profile_name());
    let styled = crate::name::Name::new(ui, style, card::NAME);
    let tag = worn(app, s).map(|tag| Chip::new(ui, &tag, chip::CARD));
    let beside = tag
        .as_ref()
        .map_or(0.0, |tag| tag.width() + 2.0 * space::S2);
    let id = field_id("name");
    // Its colours stand on it while nothing is typed: a field has only one.
    let resting = !ui.memory(|m| m.has_focus(id)) && !form.name.is_empty();
    let error = s.errors.field("name").map(str::to_owned);
    let room = row.width() - beside;
    let field = controls::column(ui, room, |ui| {
        InPlace {
            id,
            label: texts::profile_name(),
            placeholder: texts::profile_name(),
            style: styled.text_style(),
            color: if resting {
                Color32::TRANSPARENT
            } else {
                c.text
            },
            limit: Some(crate::rules::NAME_MAX),
            lines: Lines::One,
        }
        .show(ui, &mut form.name, error.as_deref())
    });
    let block = styled.line(ui, &form.name, c.text, room);
    if resting && !field.has_focus() {
        let at = pos2(row.left(), row.center().y - block.height() / 2.0);
        block.paint(ui.painter(), at);
    }
    if let Some(tag) = tag {
        let at = pos2(row.left() + block.width() + space::S2, row.center().y);
        tag.show(ui, ui.scope_id().with("card-tag"), at, Sense::hover());
    }
    lead_to(&mut s.errors, &["name"], &field);
    if field.changed() {
        s.errors.clear_field("name");
    }
    entered(ui, &field)
}

/// Enter in a line of the card asks to save it.
fn entered(ui: &Ui, field: &egui::Response) -> bool {
    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

fn pronouns_field(ui: &mut Ui, s: &mut State, form: &mut Form) -> bool {
    let c = Theme::of(ui.ctx()).c;
    part(ui, line_rect(ui, card::SMALL), texts::card_pronouns());
    let error = s.errors.field("pronouns").map(str::to_owned);
    let field = InPlace {
        id: field_id("pronouns"),
        label: texts::card_pronouns(),
        placeholder: texts::card_pronouns_add(),
        style: card::SMALL,
        color: c.muted,
        limit: Some(card::PRONOUNS_MAX),
        lines: Lines::One,
    }
    .show(ui, &mut form.pronouns, error.as_deref());
    lead_to(&mut s.errors, &["pronouns"], &field);
    if field.changed() {
        s.errors.clear_field("pronouns");
    }
    entered(ui, &field)
}

fn badge_row(ui: &mut Ui, app: &AppCtx, user: &User) {
    let badges = BadgeFacts {
        created_at: Some(user.created_at),
        operator: app.client.with_state(|state| {
            let own = state.profiles.get(&(user.id, None));
            own.is_some_and(|profile| profile.operator)
        }),
        ..BadgeFacts::default()
    }
    .badges(app.client.http().server_now());
    if badges.is_empty() {
        return;
    }
    ui.add_space(space::S1);
    badges::row(ui, &badges, ui.cursor().min);
    ui.add_space(badges::SIZE);
}

/// The status with its emoji before it and, once there is one, when it goes.
fn status_box(
    ui: &mut Ui,
    app: &AppCtx,
    user: &User,
    s: &mut State,
    form: &mut Form,
    bar: Color32,
) -> bool {
    const FIELD: &str = "status_text";
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let top = ui.cursor().min;
    let background = ui.painter().add(Shape::Noop);
    let stripe = ui.painter().add(Shape::Noop);
    let draft = &mut form.status;
    let inside = Rect::from_min_max(
        top + vec2(3.0 + space::S2, space::S1),
        pos2(top.x + width - space::S2, f32::INFINITY),
    );
    part(
        ui,
        Rect::from_min_size(top, vec2(width, control::MD + 2.0 * space::S1)),
        texts::card_status(),
    );
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(inside)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    col.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let button = Rect::from_min_size(inside.min, egui::Vec2::splat(control::MD));
    let looks = EmojiButton::status(FIELD, shell::status_emoji_pick());
    let picked = status_editor::emoji_field(
        &mut col,
        &looks,
        button,
        user.id,
        app.images,
        &mut draft.emoji,
    );
    let line = text::BODY.line_px() + 8.0;
    let words = Rect::from_min_max(
        pos2(
            button.right() + space::S2 + FIELD_INSET,
            button.center().y - line / 2.0,
        ),
        pos2(inside.right() - FIELD_INSET, f32::INFINITY),
    );
    let error = STATUS.iter().find_map(|field| s.errors.field(field));
    let error = error.map(str::to_owned);
    let mut side = col.new_child(
        UiBuilder::new()
            .max_rect(words)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    side.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let field = InPlace {
        id: field_id(FIELD),
        label: texts::card_status(),
        placeholder: texts::card_status_add(),
        style: text::BODY,
        color: c.text,
        limit: Some(card::STATUS_TEXT_MAX),
        lines: Lines::One,
    }
    .show(&mut side, &mut draft.text, error.as_deref());
    lead_to(&mut s.errors, &STATUS, &field);
    let bottom = side.min_rect().bottom().max(button.bottom());
    col.advance_cursor_after_rect(Rect::from_min_max(inside.min, pos2(inside.right(), bottom)));
    let some = !draft.text.trim().is_empty() || !draft.emoji.is_empty();
    let mut changed = picked || field.changed();
    crate::widgets::unfold(
        &mut col,
        Id::unique("gelabber-card-status-end"),
        some,
        |ui| {
            ui.add_space(space::S1);
            let label = Block::single(ui, shell::status_clear_after(), text::UI, c.muted);
            let row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 37.0));
            let at = pos2(row.left(), row.center().y - label.height() / 2.0);
            label.paint(ui.painter(), at);
            let list = row.with_min_x(row.left() + label.width() + space::S3);
            changed |= controls::place(ui, UiBuilder::new().max_rect(list), |ui| {
                status_editor::clear_select(ui, FIELD, draft)
            });
            ui.advance_cursor_after_rect(row);
            ui.add_space(space::S1);
        },
    );
    if changed {
        for field in STATUS {
            s.errors.clear_field(field);
        }
    }
    let rect = Rect::from_min_max(
        top,
        pos2(top.x + width, col.min_rect().bottom() + space::S1),
    );
    let round = corner(theme.radius.sm);
    let shape = |fill| egui::epaint::RectShape::filled(rect, round, fill);
    // The colour shows at the left edge only.
    ui.painter().set(background, shape(bar));
    let over = rect.with_min_x(rect.left() + 3.0);
    ui.painter().set(
        stripe,
        egui::epaint::RectShape::filled(over, round, c.surface),
    );
    ui.advance_cursor_after_rect(rect);
    entered(ui, &field)
}

fn bio_field(ui: &mut Ui, app: &AppCtx, user: &User, s: &mut State, form: &mut Form) {
    let c = Theme::of(ui.ctx()).c;
    let head = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), control::SM));
    part(ui, head, texts::card_bio());
    let title = Block::single(ui, texts::card_bio(), card::ABOUT_HEAD, c.muted);
    let middle = |block: &Block| head.center().y - block.height() / 2.0;
    title.paint(ui.painter(), pos2(head.left(), middle(&title)));
    let button = Rect::from_min_max(pos2(head.right() - control::SM, head.top()), head.max);
    let length = form.bio.replace("\r\n", "\n").trim().chars().count();
    if length >= COUNT_FROM {
        let over = length > card::BIO_MAX;
        let count = texts::card_bio_count(length, card::BIO_MAX);
        let color = if over { c.danger } else { c.muted };
        let count = Block::single(ui, &count, text::META, color);
        let at = pos2(button.left() - space::S2 - count.width(), middle(&count));
        count.paint(ui.painter(), at);
    }
    ui.advance_cursor_after_rect(head);
    let id = field_id("bio");
    let error = s.errors.field("bio").map(str::to_owned);
    let field = InPlace {
        id,
        label: texts::card_bio(),
        placeholder: texts::card_bio_add(),
        style: card::ABOUT,
        color: c.text,
        limit: None,
        lines: Lines::Many,
    }
    .show(ui, &mut form.bio, error.as_deref());
    lead_to(&mut s.errors, &["bio"], &field);
    let picked = s
        .bio
        .emoji(ui, app.images, user.id, id, button, &mut form.bio);
    if field.changed() || picked {
        s.errors.clear_field("bio");
    }
}
