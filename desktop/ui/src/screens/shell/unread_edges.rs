//! The bars at the channel list's edges (GEL-213, the web's
//! unreadEdges.ts and `.sidebar-edge-bar`): unread channels out of view
//! above or below, "Neue Erwähnungen" when one of them has a mention, else
//! "Neue Nachrichten". A click scrolls the nearest one into view.

use egui::{Id, Rangef, Rect, Ui, Vec2, pos2};
use gelabber_i18n::shell;
use uuid::Uuid;

use super::common;
use crate::icons::{self, Icon};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, brightness, corner};

/// An unread channel's row, in the scroller's coordinates.
#[derive(Clone, Copy, Debug)]
pub struct UnreadRow {
    pub id: Uuid,
    pub mention: bool,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mention,
    Unread,
}

/// What a bar says and the row it leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hint {
    pub kind: Kind,
    pub id: Uuid,
}

/// The bars above and below the visible span `view` for the unread
/// `rows`, in list order. A row is out of view once it is wholly beyond an
/// edge; one cut by it counts as visible. A side with a mention leads to
/// its nearest mention, else to its nearest unread row.
pub fn edge_hints(rows: &[UnreadRow], view: Rangef) -> (Option<Hint>, Option<Hint>) {
    let above = rows.iter().rev().filter(|r| r.bottom <= view.min);
    let below = rows.iter().filter(|r| r.top >= view.max);
    (nearest(above), nearest(below))
}

/// The first of `rows` (nearest first) with a mention, else the first.
fn nearest<'a>(mut rows: impl Iterator<Item = &'a UnreadRow> + Clone) -> Option<Hint> {
    match rows.clone().find(|r| r.mention) {
        Some(row) => Some(Hint {
            kind: Kind::Mention,
            id: row.id,
        }),
        None => rows.next().map(|row| Hint {
            kind: Kind::Unread,
            id: row.id,
        }),
    }
}

/// The bar over the top (`up`) or bottom edge of `list`: 8px in from its
/// sides and 4px from the edge, 26px high and round, an arrow and the text
/// in 600 12px; a mention's in the accent. Whether it was clicked.
pub fn bar(ui: &Ui, list: Rect, hint: Hint, up: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let size = Vec2::new(list.width() - 16.0, 26.0);
    let top = if up {
        list.top() + 4.0
    } else {
        list.bottom() - 4.0 - size.y
    };
    let rect = Rect::from_min_size(pos2(list.left() + 8.0, top), size);
    let response = common::click(ui, rect, Id::unique(("channel-edge-bar", up)));
    let (label, fill, ink) = match hint.kind {
        Kind::Mention => (
            shell::channels_new_mentions(),
            theme.accent_fill(),
            c.accent_ink,
        ),
        Kind::Unread => (shell::channels_new_messages(), c.elevated.into(), c.text),
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = if response.hovered() {
        fill.map(|c| brightness(c, 1.08))
    } else {
        fill
    };
    let radius = size.y / 2.0;
    let painter = ui.painter();
    painter.add(theme.shadow_1.as_shape(rect, corner(radius)));
    fill.paint(painter, rect, corner(radius), egui::Stroke::NONE);
    let text = Block::single(ui, label, TextStyle::new(12.0, 600.0, 1.0), ink);
    let width = 12.0 + 6.0 + text.width();
    let left = rect.center().x - width / 2.0;
    let arrow = pos2(left, rect.center().y - 6.0);
    if up {
        icons::paint_rotated(painter, Icon::ArrowDown, arrow, 12.0, ink);
    } else {
        icons::paint(painter, Icon::ArrowDown, arrow, 12.0, ink);
    }
    common::paint_mid(painter, &text, left + 18.0, rect.center().y);
    common::focus_visible(ui, &response, rect, radius);
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(n: u128, mention: bool, top: f32) -> UnreadRow {
        UnreadRow {
            id: Uuid::from_u128(n),
            mention,
            top,
            bottom: top + 34.0,
        }
    }

    fn hint(kind: Kind, n: u128) -> Option<Hint> {
        Some(Hint {
            kind,
            id: Uuid::from_u128(n),
        })
    }

    /// Rows wholly beyond an edge count; one the edge cuts is visible.
    #[test]
    fn a_row_is_out_of_view_once_wholly_beyond_an_edge() {
        let view = Rangef::new(100.0, 300.0);
        assert_eq!(
            edge_hints(&[row(1, false, 66.0)], view),
            (hint(Kind::Unread, 1), None)
        );
        assert_eq!(edge_hints(&[row(1, false, 67.0)], view), (None, None));
        assert_eq!(edge_hints(&[row(1, false, 299.0)], view), (None, None));
        assert_eq!(
            edge_hints(&[row(1, false, 300.0)], view),
            (None, hint(Kind::Unread, 1))
        );
    }

    /// A side says "mention" when any row there has one and leads to the
    /// nearest of them; without, to the nearest unread row.
    #[test]
    fn a_mention_leads_past_nearer_unread_rows() {
        let rows = [
            row(1, true, 0.0),
            row(2, true, 40.0),
            row(3, false, 80.0),
            row(4, false, 150.0),
            row(5, false, 400.0),
            row(6, true, 440.0),
            row(7, true, 480.0),
        ];
        let view = Rangef::new(120.0, 380.0);
        assert_eq!(
            edge_hints(&rows, view),
            (hint(Kind::Mention, 2), hint(Kind::Mention, 6))
        );
        let quiet: Vec<UnreadRow> = rows
            .iter()
            .map(|r| UnreadRow {
                mention: false,
                ..*r
            })
            .collect();
        assert_eq!(
            edge_hints(&quiet, view),
            (hint(Kind::Unread, 3), hint(Kind::Unread, 5))
        );
    }
}
