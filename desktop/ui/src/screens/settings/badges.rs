//! The badges of a profile card and their overview at the end of the area
//! "Profil" (components/ProfileBadges.tsx, profileBadges.css; GEL-106).

use egui::{Id, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use gelabber_client::badges::{ALL, Badge};
use gelabber_i18n::members as texts;

use super::controls;
use crate::icons::{self, Icon};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};

/// A badge's height, and its width without a number.
pub const SIZE: f32 = 24.0;
const GAP: f32 = 6.0;
const ICON: f32 = 14.0;
const RADIUS: f32 = 7.0;
const NUMBER: TextStyle = TextStyle::new(12.0, 600.0, 1.0);
const NAME: TextStyle = TextStyle::new(14.0, 600.0, 24.0 / 14.0);
const HOW: TextStyle = TextStyle::new(13.0, 400.0, 1.5);

fn name(badge: Badge) -> String {
    match badge {
        Badge::Operator => texts::badge_operator().to_owned(),
        Badge::Owner => texts::badge_owner().to_owned(),
        Badge::Age(years) => texts::badge_age(years.into()),
    }
}

fn meaning(badge: Badge) -> String {
    match badge {
        Badge::Operator => texts::badge_operator_meaning().to_owned(),
        Badge::Owner => texts::badge_owner_meaning().to_owned(),
        Badge::Age(years) => texts::badge_age_meaning(years.into()),
    }
}

fn how(badge: Badge) -> String {
    match badge {
        Badge::Operator => texts::badge_operator_how().to_owned(),
        Badge::Owner => texts::badge_owner_how().to_owned(),
        Badge::Age(years) => texts::badge_age_how(years.into()),
    }
}

/// The badges side by side from `min`, each with its tooltip.
pub fn row(ui: &Ui, badges: &[Badge], min: Pos2) {
    let mut at = min;
    for badge in badges {
        let rect = mark(ui, *badge, at);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("card-badge", *badge)),
            Sense::focusable_noninteractive(),
        );
        describe(ui, &response, *badge);
        at.x = rect.right() + GAP;
    }
}

fn describe(ui: &Ui, response: &Response, badge: Badge) {
    let (name, meaning) = (name(badge), meaning(badge));
    crate::widgets::announce(response, egui::Role::Image, &format!("{name}: {meaning}"));
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), response.rect, RADIUS, &Theme::of(ui.ctx()));
    }
    Tooltip::new(&name)
        .detail(Some(&meaning))
        .on_hover_or_focus(response, Side::Above);
}

/// The years beside the star of an account's age.
fn number(ui: &Ui, badge: Badge) -> Option<Block> {
    let Badge::Age(years) = badge else {
        return None;
    };
    let color = Theme::of(ui.ctx()).c.text;
    Some(Block::single(ui, &years.to_string(), NUMBER, color))
}

/// The icon, and the number 3 after it.
fn content_width(number: Option<&Block>) -> f32 {
    ICON + number.map_or(0.0, |n| 3.0 + n.width())
}

fn width(ui: &Ui, badge: Badge) -> f32 {
    (content_width(number(ui, badge).as_ref()) + 10.0).max(SIZE)
}

/// Paints the badge with its top-left at `min`. Where it is.
fn mark(ui: &Ui, badge: Badge, min: Pos2) -> Rect {
    let c = Theme::of(ui.ctx()).c;
    let (icon, color) = match badge {
        Badge::Operator => (Icon::Shield, c.accent_text),
        // As in the member list (GEL-321).
        Badge::Owner => (Icon::Crown, c.warning),
        Badge::Age(_) => (Icon::Star, c.text),
    };
    let number = number(ui, badge);
    let content = content_width(number.as_ref());
    let rect = Rect::from_min_size(min, vec2(width(ui, badge), SIZE));
    ui.painter().rect_filled(rect, corner(RADIUS), c.surface);
    let left = rect.center().x - content / 2.0;
    let top = rect.center().y - ICON / 2.0;
    icons::paint(ui.painter(), icon, pos2(left, top), ICON, color);
    if let Some(number) = number {
        let at = pos2(left + ICON + 3.0, rect.center().y - number.height() / 2.0);
        number.paint(ui.painter(), at);
    }
    rect
}

/// "Abzeichen": every badge there is, also those the person does not have.
pub fn overview(ui: &mut Ui) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let read = |ui: &mut Ui, id: Id, role, s: &str, style, color| {
        let width = ui.available_width();
        let rect = controls::paragraph(ui, s, style, color, width);
        crate::widgets::announce(&ui.interact(rect, id, Sense::hover()), role, s);
    };
    let id = Id::unique("gelabber-badge-overview");
    let label = egui::Role::Label;
    egui::Frame::NONE
        .inner_margin(egui::Margin::same(16))
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(corner(theme.radius.md))
        .show(ui, |ui| {
            let title = texts::badge_title();
            read(ui, id, egui::Role::Heading, title, text::TITLE_SM, c.text);
            ui.add_space(8.0);
            let hint = texts::badge_hint();
            read(ui, id.with("hint"), label, hint, text::BODY, c.muted);
            for badge in ALL {
                ui.add_space(12.0);
                // Centred in a column of 36, the texts 12 after it.
                let at = ui.cursor().min;
                mark(
                    ui,
                    badge,
                    pos2(at.x + (36.0 - width(ui, badge)) / 2.0, at.y),
                );
                controls::indented(ui, 48.0, |ui| {
                    let id = id.with(badge);
                    read(ui, id, label, &name(badge), NAME, c.text);
                    read(ui, id.with("how"), label, &how(badge), HOW, c.muted);
                });
            }
        });
}
