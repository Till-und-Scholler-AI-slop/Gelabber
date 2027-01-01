//! The badges of a profile card (GEL-106); what one stands for is in its
//! tooltip.

use egui::{Pos2, Rect, Response, Sense, Ui, pos2, vec2};
use gelabber_client::badges::Badge;
use gelabber_i18n::members as texts;

use crate::icons::{self, Icon};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};

/// A badge's height, and its width without a number.
pub const SIZE: f32 = 24.0;
const GAP: f32 = 6.0;
const ICON: f32 = 14.0;
const NUMBER: TextStyle = text::GROUP;

fn name(badge: Badge) -> String {
    match badge {
        Badge::Operator => texts::badge_operator().to_owned(),
        Badge::Owner => texts::badge_owner().to_owned(),
        Badge::Age(years) => texts::badge_age(years.into()),
    }
}

/// What the name leaves open; an age says all of it.
fn meaning(badge: Badge) -> Option<&'static str> {
    match badge {
        Badge::Operator => Some(texts::badge_operator_meaning()),
        Badge::Owner => Some(texts::badge_owner_meaning()),
        Badge::Age(_) => None,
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
    let said = meaning.map_or_else(|| name.clone(), |meaning| format!("{name}: {meaning}"));
    crate::widgets::announce(response, egui::Role::Image, &said);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring(ui.painter(), response.rect, theme.radius.sm, &theme);
    }
    Tooltip::new(&name)
        .detail(meaning)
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
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let (icon, color) = match badge {
        Badge::Operator => (Icon::Shield, c.accent_text),
        // As in the member list (GEL-321).
        Badge::Owner => (Icon::Crown, c.warning),
        Badge::Age(_) => (Icon::Star, c.text),
    };
    let number = number(ui, badge);
    let content = content_width(number.as_ref());
    let rect = Rect::from_min_size(min, vec2(width(ui, badge), SIZE));
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), c.surface);
    let left = rect.center().x - content / 2.0;
    let top = rect.center().y - ICON / 2.0;
    icons::paint(ui.painter(), icon, pos2(left, top), ICON, color);
    if let Some(number) = number {
        let at = pos2(left + ICON + 3.0, rect.center().y - number.height() / 2.0);
        number.paint(ui.painter(), at);
    }
    rect
}
