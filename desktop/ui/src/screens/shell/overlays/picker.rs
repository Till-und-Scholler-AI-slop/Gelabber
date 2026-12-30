//! `Picker` (components/Picker.tsx, shell.css `.shell-picker`): a search
//! field over a list to pick from. ↑ and ↓ move the highlight, Enter picks
//! it, a click picks any row; the caller filters the rows by the query.

use egui::{Color32, Key, Modifiers, Rect, Sense, Ui, Vec2, pos2};
use gelabber_i18n::shell;
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::shell::common::{self, line};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::tooltip::Side;
use crate::widgets::{self, TextField, Tooltip, count_badge};

/// What sits in a row's 28px icon box.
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

/// `.shell-picker-list`: `min(360px, 55vh)`.
const LIST_MAX: f32 = 360.0;
const ROW_MIN: f32 = 44.0;

/// How the list looks: in a dialog, or as the quick switcher.
#[derive(Clone, Copy)]
struct Look {
    row: f32,
    /// How far a row reaches out of the contents on both sides.
    bleed: f32,
    max: f32,
    /// The name and the detail in one line, and the key that opens the
    /// highlighted row on it.
    quick: bool,
}

/// What the keys did while the field has the focus.
struct Moves {
    step: i32,
    enter: bool,
}

/// The field keeps ↑, ↓ and Enter for the list.
fn moves(ctx: &egui::Context, field: egui::Id) -> Moves {
    let (mut step, mut enter) = (0, false);
    if ctx.memory(|m| m.has_focus(field)) {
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
    Moves { step, enter }
}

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
    let field_id = widgets::field::field_id(id);
    let moves = moves(ui.ctx(), field_id);
    let before = state.query.clone();
    let field = TextField::new(id, &mut state.query)
        .placeholder(placeholder)
        .autofocus(true)
        .show(ui);
    field.response.widget_info(|| {
        egui::WidgetInfo::text_edit(true, before.clone(), state.query.clone(), label)
    });
    // No ✕ in the field (`.shell-picker` hides Chromium's): next to the
    // dialog's close button a second ✕ read as another way out.
    let look = Look {
        row: ROW_MIN,
        bleed: 8.0,
        max: state.list_max.unwrap_or(LIST_MAX),
        quick: false,
    };
    let typed = state.query != before;
    list(
        ui,
        images,
        field_id,
        state,
        moves,
        typed,
        rows,
        &[],
        look,
        empty,
        busy,
    )
}

/// A kind the quick switcher can be narrowed to: the character that does it
/// at the start of what is typed, and its name.
pub type Filter = (char, &'static str);

const QUICK_FIELD: f32 = 48.0;
const TOGGLE: f32 = control::XS;

/// The quick switcher's field and list: the characters that narrow it are
/// small toggles in the field. `headings` stand over the row they name.
#[allow(clippy::too_many_arguments)]
pub fn show_quick(
    ui: &mut Ui,
    images: &Images,
    id: &str,
    state: &mut PickerState,
    label: &str,
    filters: &[Filter],
    rows: &[Row],
    headings: &[(usize, &'static str)],
    empty: &str,
    busy: bool,
) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let field_id = widgets::field::field_id(id);
    let moves = moves(&ctx, field_id);
    let before = state.query.clone();
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), QUICK_FIELD), Sense::hover());
    let glass = Rect::from_center_size(
        pos2(rect.left() + icons::LG / 2.0, rect.center().y),
        Vec2::splat(icons::LG),
    );
    icons::paint_centered(ui.painter(), Icon::Search, glass, icons::MD, c.muted);
    let toggles = filters.len() as f32 * TOGGLE;
    let edit = Rect::from_min_max(
        pos2(glass.right() + space::S2, rect.top()),
        pos2(rect.right() - toggles - space::S2, rect.bottom()),
    );
    let opened = widgets::field::mounted(&ctx, field_id.with("autofocus"));
    if opened {
        ctx.memory_mut(|m| m.request_focus(field_id));
    }
    let style = text::TITLE_SM.weight(400.0);
    let mut layouter = |ui: &Ui, typed: &dyn egui::TextBuffer, _wrap: f32| {
        let mut job =
            egui::text::LayoutJob::single_section(typed.as_str().to_owned(), style.format(c.text));
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let typed = ui
        .put(
            edit,
            egui::TextEdit::singleline(&mut state.query)
                .id(field_id)
                .frame(egui::Frame::NONE)
                .align(egui::Align2::LEFT_CENTER)
                .layouter(&mut layouter)
                .hint_text(egui::text::LayoutJob::single_section(
                    shell::switcher_placeholder().to_owned(),
                    style.format(c.subtle),
                ))
                .desired_width(edit.width()),
        )
        .accessible_name(label);
    // As in a `TextField`: the click that opened it takes the focus.
    if opened && !typed.has_focus() {
        typed.request_focus();
    }
    typed.widget_info(|| {
        egui::WidgetInfo::text_edit(true, before.clone(), state.query.clone(), label)
    });
    for (n, (sign, name)) in filters.iter().enumerate() {
        let at = Rect::from_center_size(
            pos2(
                rect.right() - toggles + (n as f32 + 0.5) * TOGGLE,
                rect.center().y,
            ),
            Vec2::splat(TOGGLE),
        );
        let on = state.query.starts_with(*sign);
        let toggle = ui.interact(at, field_id.with(sign), Sense::click());
        toggle.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, *name));
        ui.painter().rect_filled(
            at.shrink(1.0),
            corner(theme.radius.sm),
            widgets::row_fill(&toggle, on),
        );
        let color = if on || toggle.hovered() {
            c.text
        } else {
            c.muted
        };
        let block = Block::single(ui, &sign.to_string(), text::BODY, color);
        common::paint_mid(
            ui.painter(),
            &block,
            at.center().x - block.width() / 2.0,
            at.center().y,
        );
        common::focus_visible(ui, &toggle, at.shrink(1.0), theme.radius.sm);
        if toggle.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        Tooltip::new(name).on_hover_or_focus(&toggle, Side::Below);
        if toggle.clicked() {
            let word = state
                .query
                .strip_prefix(|c| filters.iter().any(|(sign, _)| *sign == c))
                .unwrap_or(&state.query);
            state.query = if on {
                word.to_owned()
            } else {
                format!("{sign}{word}")
            };
            // On with typing, behind the sign.
            let end = egui::text::CCursor::new(state.query.chars().count());
            let mut edit = egui::text_edit::TextEditState::load(&ctx, field_id).unwrap_or_default();
            edit.cursor
                .set_char_range(Some(egui::text::CCursorRange::one(end)));
            edit.store(&ctx, field_id);
            ctx.memory_mut(|m| m.request_focus(field_id));
        }
    }
    widgets::hairline_h(
        ui.painter(),
        &theme,
        rect.left()..=rect.right(),
        rect.bottom(),
    );
    let look = Look {
        row: control::LG - space::S1,
        bleed: 12.0,
        max: widgets::quick_height(&ctx) - QUICK_FIELD - 2.0 * space::S2 - 2.0,
        quick: true,
    };
    let typed = state.query != before;
    list(
        ui, images, field_id, state, moves, typed, rows, headings, look, empty, busy,
    )
}

/// Over the first row of a group.
const HEADING: f32 = 28.0;

/// The list under the field (or `empty`); returns the row picked.
#[allow(clippy::too_many_arguments)]
fn list(
    ui: &mut Ui,
    images: &Images,
    field_id: egui::Id,
    state: &mut PickerState,
    Moves { step, enter }: Moves,
    typed: bool,
    rows: &[Row],
    headings: &[(usize, &'static str)],
    look: Look,
    empty: &str,
    busy: bool,
) -> Option<usize> {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let current = state.active.min(rows.len().saturating_sub(1));
    let mut picked = None;
    let mut active = current;
    if step != 0 && !rows.is_empty() {
        active = (current as i32 + step).clamp(0, rows.len() as i32 - 1) as usize;
    }
    if enter && !busy && rows.get(current).is_some_and(|row| !row.disabled) {
        picked = Some(current);
    }
    if typed {
        active = 0;
    }

    if rows.is_empty() {
        ui.add_space(8.0);
        let width = ui.available_width();
        let block = Block::wrapped(ui, empty, text::UI, c.muted, width);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, block.height() + 32.0), Sense::hover());
        // `role="status"`: read out as the list changes, why none matches.
        crate::widgets::announce(&response, egui::Role::Status, empty);
        polite(ui, response.id);
        block.paint(
            ui.painter(),
            pos2(rect.center().x - block.width() / 2.0, rect.top() + 16.0),
        );
        state.active = 0;
        return None;
    }

    ui.add_space(8.0);
    // The list bleeds into the dialog's padding on both sides.
    let outer = ui.available_rect_before_wrap();
    let width = outer.width() + 2.0 * look.bleed;
    let total = rows.len() as f32 * look.row + headings.len() as f32 * HEADING;
    let mut height = total.min(look.max);
    if look.quick && height < total {
        // Half a row at the end shows that it goes on.
        let named = |at: usize| headings.iter().filter(|(row, _)| *row <= at).count() as f32;
        let half = |at: usize| (at as f32 + 0.5) * look.row + named(at) * HEADING;
        let most = (0..rows.len()).map(half).take_while(|end| *end <= height);
        height = most.last().unwrap_or(height);
    }
    let (list, _) = ui.allocate_exact_size(Vec2::new(outer.width(), height), Sense::hover());
    let list = Rect::from_min_size(
        pos2(list.left() - look.bleed, list.top()),
        Vec2::new(width, height),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let moved = ctx.input(|i| i.pointer.delta() != Vec2::ZERO);
    egui::ScrollArea::vertical()
        .id_salt((field_id, "list"))
        .max_height(height)
        .auto_shrink([false, true])
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Less than the list's where a scroll bar takes room.
            let width = ui.available_width();
            for (i, row) in rows.iter().enumerate() {
                let mut top = ui.cursor().top();
                if let Some((_, name)) = headings.iter().find(|(at, _)| *at == i) {
                    let (head, response) =
                        ui.allocate_exact_size(Vec2::new(width, HEADING), Sense::hover());
                    widgets::announce(&response, egui::Role::Heading, name);
                    let name = Block::single(ui, name, text::GROUP, c.muted);
                    let at = pos2(
                        head.left() + look.bleed,
                        head.bottom() - 6.0 - name.height(),
                    );
                    name.paint(ui.painter(), at);
                    top = head.top();
                }
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, look.row), Sense::click());
                let said = match &row.trailing {
                    Some(trailing) => format!("{} {trailing}", row.label),
                    None => row.label.clone(),
                };
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::ListBoxOption,
                        !row.disabled,
                        row.checked.unwrap_or(i == active),
                        &said,
                    )
                });
                if response.hovered() && !row.disabled {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    if moved {
                        active = i;
                    }
                }
                if response.clicked() && !busy && !row.disabled {
                    picked = Some(i);
                }
                if step != 0 && i == active {
                    // The first of a group brings its heading along.
                    ui.scroll_to_rect(rect.with_min_y(top), None);
                }
                ui.scope(|ui| {
                    if row.disabled {
                        ui.set_opacity(0.5);
                    }
                    paint_row(ui, images, &theme, rect, row, i == active, look);
                });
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

fn paint_row(
    ui: &Ui,
    images: &Images,
    theme: &Theme,
    rect: Rect,
    row: &Row,
    active: bool,
    look: Look,
) {
    let c = &theme.c;
    let painter = ui.painter();
    if active {
        common::fill(painter, rect, theme.radius.sm, c.selected);
    }
    let icon = Rect::from_min_size(
        pos2(rect.left() + look.bleed, rect.center().y - 14.0),
        Vec2::splat(28.0),
    );
    match &row.icon {
        RowIcon::Avatar {
            id,
            name,
            url,
            presence,
        } => {
            common::avatar(
                ui,
                images,
                icon,
                *id,
                name,
                url.as_deref(),
                11.0,
                1.0,
                c.elevated,
            );
            if let Some(presence) = presence {
                common::presence_dot(painter, theme, icon, *presence);
            }
        }
        RowIcon::Glyph(glyph) => icons::paint_centered(painter, *glyph, icon, 18.0, c.muted),
        RowIcon::Tile {
            initials,
            tint,
            url,
        } => common::server_icon(ui, images, icon, url.as_deref(), initials, *tint, 12.0),
    }
    // The trailing badge first: the text column ends before it.
    let mut right = rect.right() - look.bleed;
    if look.quick && active {
        let enter = shell::keys_enter();
        right = common::kbd(ui, painter, enter, right, rect.center().y, theme).left() - 10.0;
    }
    let badge = row.badge;
    if badge.count > 0 {
        let pill = count_badge(
            painter,
            ui,
            pos2(right, rect.center().y + 9.0),
            badge.count.min(u32::MAX as i64) as u32,
            None,
        );
        right = pill.left() - 10.0;
    } else if badge.dot {
        painter.circle_filled(pos2(right - 4.0, rect.center().y), 4.0, c.accent);
        right -= 8.0 + 10.0;
    }
    if row.checked == Some(true) {
        let mark = pos2(right - 16.0, rect.center().y - 8.0);
        icons::paint(painter, Icon::Check, mark, 16.0, c.text);
        right -= 16.0 + 10.0;
    }
    if let Some(trailing) = &row.trailing {
        let block = Block::single(ui, trailing, text::UI, c.text);
        right -= block.width();
        common::paint_mid(painter, &block, right, rect.center().y);
        right -= 10.0;
    }
    let left = icon.right() + 10.0;
    let width = (right - left).max(0.0);
    if look.quick {
        // The name first: the detail gets what is left.
        let mid = rect.center().y;
        let label = line(ui, &row.label, text::BODY, c.text, width);
        common::paint_mid(painter, &label, left, mid);
        let after = label.width() + space::S2;
        if let Some(detail) = row.detail.as_deref().filter(|_| width - after > 40.0) {
            let detail = line(ui, detail, text::META, c.muted, width - after);
            common::paint_mid(painter, &detail, left + after, mid);
        }
        return;
    }
    let label = line(ui, &row.label, text::UI, c.text, width);
    let detail = row
        .detail
        .as_deref()
        .map(|d| line(ui, d, text::META, c.muted, width));
    let h = label.height() + detail.as_ref().map_or(0.0, Block::height);
    let mut top = rect.center().y - h / 2.0;
    for block in std::iter::once(label).chain(detail) {
        block.paint(painter, pos2(left, top));
        top += block.height();
    }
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
