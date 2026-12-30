//! `Picker` (components/Picker.tsx, shell.css `.shell-picker`): a search
//! field over a list to pick from. ↑ and ↓ move the highlight, Enter picks
//! it, a click picks any row; the caller filters the rows by the query.

use egui::{Color32, Key, Modifiers, Rect, Response, Sense, Ui, Vec2, pos2};
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::shell::common;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::field::SEARCH_SIDE;
use crate::widgets::float::{self, Lead, TALL};
use crate::widgets::{TextField, count_width};

/// What stands before a row's label.
pub enum RowIcon {
    /// A person: picture or initials (11px) on their tint, with their
    /// presence dot when known.
    Avatar {
        /// `None` for a group, whose initials go by its name.
        id: Option<Uuid>,
        name: String,
        url: Option<String>,
        presence: Option<crate::widgets::Presence>,
    },
    /// An 18px icon in muted.
    Glyph(Icon),
    /// A server tile: radius 5, tint, 600 12px initials (or its icon).
    Tile {
        initials: String,
        tint: Color32,
        url: Option<String>,
    },
}

pub struct Row {
    pub label: String,
    pub detail: Option<String>,
    /// A word at the row's end ("Angefragt").
    pub trailing: Option<String>,
    pub icon: RowIcon,
    /// The unread mark after the name: a count pill or a dot.
    pub badge: gelabber_client::Badge,
    /// In a list where several can be picked: whether this one is. Picking
    /// it again takes it back.
    pub checked: Option<bool>,
    pub disabled: bool,
}

#[derive(Default)]
pub struct PickerState {
    pub query: String,
    active: usize,
    list_max: Option<f32>,
}

impl PickerState {
    /// For a dialog with more under the list: it is `list_max` high at most.
    pub fn with_list_max(list_max: f32) -> Self {
        Self {
            list_max: Some(list_max),
            ..Self::default()
        }
    }
}

/// Ten rows and a half: that it goes on is in sight.
const LIST_MAX: f32 = 10.5 * TALL;
/// A picture, a server's tile, the box of an icon.
const LEAD: f32 = 20.0;

/// Draws the field and the list (or `empty`); returns the row picked.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    images: &Images,
    id: &str,
    state: &mut PickerState,
    label: &str,
    placeholder: &str,
    rows: &[Row],
    empty: &str,
    busy: bool,
) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let field_id = crate::widgets::field::field_id(id);
    let focused = ctx.memory(|m| m.has_focus(field_id));
    let current = state.active.min(rows.len().saturating_sub(1));
    // The field keeps ↑, ↓ and Enter for the list.
    let (mut step, mut enter) = (0i32, false);
    if focused {
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                step += 1;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                step -= 1;
            }
            enter = i.consume_key(Modifiers::NONE, Key::Enter);
        });
    }
    let mut picked = None;
    let mut active = current;
    if step != 0 && !rows.is_empty() {
        active = (current as i32 + step).clamp(0, rows.len() as i32 - 1) as usize;
    }
    if enter && !busy && rows.get(current).is_some_and(|row| !row.disabled) {
        picked = Some(current);
    }

    let before = state.query.clone();
    let field = TextField::new(id, &mut state.query)
        .placeholder(placeholder)
        .search()
        .autofocus(true)
        .show(ui);
    field.response.widget_info(|| {
        egui::WidgetInfo::text_edit(true, before.clone(), state.query.clone(), label)
    });
    if state.query != before {
        active = 0;
    }
    // No ✕ in the field (`.shell-picker` hides Chromium's): next to the
    // dialog's close button a second ✕ read as another way out.

    if rows.is_empty() {
        let side = SEARCH_SIDE - (ui.max_rect().left() - float::span(ui, ui.max_rect()).left());
        let width = ui.available_width() - 2.0 * side.max(0.0);
        let block = Block::wrapped(ui, empty, text::UI, c.muted, width);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, block.height() + 24.0), Sense::hover());
        // `role="status"`: read out as the list changes, why none matches.
        crate::widgets::announce(&response, egui::Role::Status, empty);
        polite(ui, response.id);
        block.paint(
            ui.painter(),
            pos2(rect.left() + side.max(0.0), rect.top() + 14.0),
        );
        state.active = 0;
        return None;
    }

    ui.add_space(4.0);
    let total = rows.len() as f32 * TALL;
    let height = total.min(state.list_max.unwrap_or(LIST_MAX));
    let (list, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let list = float::span(ui, list);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let moved = ctx.input(|i| i.pointer.delta() != Vec2::ZERO);
    let row_id = |i: usize| field_id.with(("row", i));
    if moved
        && let Some(at) = (0..rows.len()).find(|i| {
            !rows[*i].disabled && ctx.read_response(row_id(*i)).is_some_and(|r| r.hovered())
        })
    {
        active = at;
    }
    let area = egui::ScrollArea::vertical()
        .id_salt((id, "list"))
        .max_height(height)
        .auto_shrink([false, true]);
    crate::widgets::scroll::soft(&mut child, area, c.elevated, 0.0, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, row) in rows.iter().enumerate() {
            let response = show_row(ui, images, &theme, row_id(i), row, i == active);
            if response.clicked() && !busy && !row.disabled {
                picked = Some(i);
            }
            if step != 0 && i == active {
                ui.scroll_to_rect(response.rect, None);
            }
        }
    });
    // The web's sr-only `role="status"` after the list: how many match.
    let count = ui.interact(
        Rect::from_min_size(
            pos2(list.left(), list.bottom()),
            Vec2::new(list.width(), 0.0),
        ),
        field_id.with("matches"),
        Sense::hover(),
    );
    crate::widgets::announce(
        &count,
        egui::Role::Status,
        &gelabber_i18n::shell::picker_matches(rows.len() as u64),
    );
    polite(ui, count.id);
    state.active = active;
    picked
}

/// A browser reads a `role="status"` out by itself (an implicit polite live
/// region); AccessKit only announces a node whose `live` is set.
fn polite(ui: &Ui, id: egui::Id) {
    ui.ctx()
        .accesskit_node_builder(id, |n| n.set_live(egui::accesskit::Live::Polite));
}

fn show_row(
    ui: &mut Ui,
    images: &Images,
    theme: &Theme,
    id: egui::Id,
    row: &Row,
    active: bool,
) -> Response {
    let c = &theme.c;
    let badge = row.badge;
    let count = badge.count.min(u32::MAX as i64) as u32;
    let end = match (count, badge.dot) {
        (0, false) => 0.0,
        (0, true) => 8.0,
        _ => count_width(ui, count),
    };
    let said = match &row.trailing {
        Some(trailing) => format!("{} {trailing}", row.label),
        None => row.label.clone(),
    };
    // Its sign stands before the name of a channel already.
    let label = match row.icon {
        RowIcon::Glyph(Icon::Hash) => row.label.strip_prefix('#').unwrap_or(&row.label),
        _ => &row.label,
    };
    let mut entry = float::Row::new(label)
        .name(&said)
        .lead(Lead::Own(LEAD))
        .side(SEARCH_SIDE)
        .height(TALL)
        .note(row.trailing.as_deref().or(row.detail.as_deref()))
        .disabled(row.disabled)
        .end(end);
    if let Some(checked) = row.checked {
        entry = entry.checked(checked);
    }
    let entry = entry.hit(active);
    let response = entry.show_as(ui, id);
    let rect = response.rect;
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let icon = entry.lead_rect(rect);
    let painter = ui.painter();
    match &row.icon {
        RowIcon::Avatar {
            id,
            name,
            url,
            presence,
        } => {
            let ground = if active { c.selected } else { c.elevated };
            common::avatar(
                ui,
                images,
                icon,
                *id,
                name,
                url.as_deref(),
                9.0,
                1.0,
                ground,
            );
            if let Some(presence) = presence {
                let at = icon.max - Vec2::splat(3.0);
                presence.paint(painter, theme, at, 8.0, ground);
            }
        }
        RowIcon::Glyph(glyph) => {
            let ink = if active { c.text } else { c.muted };
            icons::paint_centered(painter, *glyph, icon, icons::MD, ink);
        }
        RowIcon::Tile {
            initials,
            tint,
            url,
        } => common::server_icon(ui, images, icon, url.as_deref(), initials, *tint, 9.0),
    }
    let right = rect.right() - SEARCH_SIDE;
    if count > 0 {
        let at = pos2(right, rect.center().y + 9.0);
        crate::widgets::count_badge(painter, ui, at, count, None);
    } else if badge.dot {
        painter.circle_filled(pos2(right - 4.0, rect.center().y), 4.0, c.accent);
    }
    response
}

/// `normalise` of quickSwitch.ts: lower case, accents off, without a
/// leading "#" or "@".
pub fn normalise(text: &str) -> String {
    let folded: String = text
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ä' | 'á' | 'à' | 'â' | 'ã' | 'å' => 'a',
            'ö' | 'ó' | 'ò' | 'ô' | 'õ' => 'o',
            'ü' | 'ú' | 'ù' | 'û' => 'u',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect();
    let trimmed = folded
        .strip_prefix('#')
        .or_else(|| folded.strip_prefix('@'))
        .unwrap_or(&folded);
    trimmed.trim().to_owned()
}

/// `matchScore`: the start of the name 4, the start of a word 3, inside
/// 2, the letters in order 1, else `None`.
pub fn match_score(query: &str, label: &str) -> Option<u8> {
    let q = normalise(query);
    let text = normalise(label);
    if q.is_empty() {
        return Some(0);
    }
    if text.starts_with(&q) {
        return Some(4);
    }
    let word_start = text.match_indices(&q).any(|(at, _)| {
        text[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_whitespace() || matches!(c, '_' | '-' | '.'))
    });
    if word_start {
        return Some(3);
    }
    if text.contains(&q) {
        return Some(2);
    }
    let mut rest = text.as_str();
    for ch in q.chars() {
        let at = rest.find(ch)?;
        rest = &rest[at + ch.len_utf8()..];
    }
    Some(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn rows(n: usize) -> Vec<Row> {
        (0..n)
            .map(|i| Row {
                label: format!("#kanal-{i}"),
                detail: None,
                trailing: None,
                icon: RowIcon::Glyph(Icon::Hash),
                badge: gelabber_client::Badge::default(),
                checked: None,
                disabled: false,
            })
            .collect()
    }

    fn harness(n: usize, query: &str) -> egui_kittest::Harness<'static> {
        let client = gelabber_client::Client::new("http://127.0.0.1:9").expect("client");
        let images = Images::new(client);
        let mut state = PickerState {
            query: query.to_owned(),
            ..PickerState::default()
        };
        let rows = rows(n);
        let empty = gelabber_i18n::shell::switcher_empty(query);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(600.0, 500.0))
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), Theme::dark());
                show(
                    ui,
                    &images,
                    "picker",
                    &mut state,
                    "Wechseln zu",
                    "Suchen",
                    &rows,
                    &empty,
                    false,
                );
            });
        harness.run_steps(2);
        harness
    }

    /// The count is read out as the web picker's `role="status"` does, in
    /// the interface's language and with the singular (GEL-93).
    #[test]
    fn says_how_many_match() {
        let status = |h: &egui_kittest::Harness<'static>, label: &str| {
            let node = h.get_by_label(label);
            assert_eq!(node.accesskit_node().role(), egui::Role::Status, "{label}");
            // Without `live` a screen reader never hears it.
            assert_eq!(
                node.accesskit_node().live(),
                egui::accesskit::Live::Polite,
                "{label}"
            );
        };
        {
            let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
            status(&harness(3, ""), "3 Treffer");
            status(&harness(1, "k"), "1 Treffer");
            status(&harness(0, "zzz"), "Nichts gefunden für „zzz“.");
        }
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        status(&harness(3, ""), "3 matches");
        status(&harness(1, "k"), "1 match");
        status(&harness(0, "zzz"), "Nothing found for “zzz”.");
    }

    #[test]
    fn scores_like_the_web() {
        assert_eq!(match_score("", "x"), Some(0));
        assert_eq!(match_score("all", "#allgemein"), Some(4));
        assert_eq!(match_score("abend", "Spiele abend"), Some(3));
        assert_eq!(match_score("ge", "allgemein"), Some(2));
        assert_eq!(match_score("agm", "allgemein"), Some(1));
        assert_eq!(match_score("zz", "allgemein"), None);
        assert_eq!(match_score("ub", "Über"), Some(4));
    }
}
