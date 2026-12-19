//! The suggestions of the composer and the message editor
//! (components/useSuggestions.tsx): `@…` for a mention and `@time` for a
//! time, `#…` for a channel (GEL-338), `:…` for an emoji by name (GEL-344).

use std::collections::HashMap;

use egui::{Context, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::RoleColor;
use gelabber_i18n::{Locale, chat as texts};
use uuid::Uuid;

use super::mentions::{self, Kind, Member};
use super::{emoji, emoji_codes, emoji_tone, emoji_usage};
use crate::icons::{self, Icon};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};

/// One row (`.lr-mention-list li`).
pub const ROW: f32 = 33.0;

/// What is typed at the caret: where it starts, in chars (its `@`, `#` or
/// `:`), and what follows that so far.
pub type Typed = (usize, String);

/// Who the `@…` and which channels the `#…` suggestions offer, and to whom.
pub struct Source<'a> {
    pub mentionable: &'a [Member],
    pub me: Uuid,
    pub keywords: bool,
}

/// A character that opens the list.
struct Trigger {
    /// What is typed after it at the caret (char index), if anything.
    typed: fn(&str, usize) -> Option<Typed>,
    options: fn(&Context, &str, &Source) -> Vec<Suggestion>,
}

/// The first with something typed at the caret has the list.
const TRIGGERS: [Trigger; 3] = [
    Trigger {
        typed: mentions::mention_at,
        options: mention_options,
    },
    Trigger {
        typed: mentions::channel_at,
        options: channel_options,
    },
    Trigger {
        typed: emoji_codes::emoji_at,
        options: emoji_options,
    },
];

/// One row of the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    /// What takes the place of the typed text, a space behind it; `None`
    /// for a time, which its dialog asks for.
    inserts: Option<String>,
    label: String,
    /// Drawn before the label.
    icon: Option<Icon>,
    /// Drawn before the label; its pick counts as a use (emoji_usage.rs).
    emoji: Option<String>,
    /// A role's dot after its name (GEL-107).
    role: Option<RoleColor>,
    /// Muted, after the label.
    note: Option<String>,
    /// What the inserted `@Name` or `#name` names (`to_wire`'s `picked`).
    names: Option<(String, Uuid)>,
}

/// Whether `query` starts a word that inserts a time (`TIME_WORDS`).
fn asks_time(query: &str) -> bool {
    let words: &[&str] = match gelabber_i18n::get() {
        Locale::De => &["zeit", "time"],
        Locale::En => &["time"],
    };
    let query = query.to_lowercase();
    !query.is_empty() && words.iter().any(|word| word.starts_with(&query))
}

fn mention_options(_: &Context, query: &str, source: &Source) -> Vec<Suggestion> {
    let mut time = asks_time(query).then(|| Suggestion {
        label: texts::time_insert().to_owned(),
        icon: Some(Icon::Clock),
        ..Default::default()
    });
    mentions::suggestions(query, source.mentionable, Some(source.me), source.keywords)
        .into_iter()
        .take(if time.is_some() { 7 } else { 8 })
        .map(|suggestion| {
            let label = format!("@{}", suggestion.word());
            let (role, note, names) = match suggestion {
                mentions::Suggestion::Everyone => (None, Some(texts::mention_everyone()), None),
                mentions::Suggestion::Here => (None, Some(texts::mention_here()), None),
                mentions::Suggestion::Named(member) => {
                    let role = match member.kind {
                        Kind::Role(color) => Some(color),
                        Kind::Person | Kind::Channel { .. } => None,
                    };
                    (role, None, Some(member.pick()))
                }
            };
            Suggestion {
                inserts: Some(label.clone()),
                label,
                role,
                note: note.map(str::to_owned),
                names,
                ..Default::default()
            }
        })
        .chain(std::iter::from_fn(|| time.take()))
        .collect()
}

fn channel_options(_: &Context, query: &str, source: &Source) -> Vec<Suggestion> {
    mentions::channel_suggestions(query, source.mentionable)
        .into_iter()
        .filter_map(|channel| {
            let Kind::Channel { voice, category } = &channel.kind else {
                return None;
            };
            Some(Suggestion {
                inserts: Some(format!("#{}", channel.name)),
                label: channel.name.clone(),
                icon: Some(if *voice { Icon::Speaker } else { Icon::Hash }),
                note: category.clone(),
                names: Some(channel.pick()),
                ..Default::default()
            })
        })
        .collect()
}

fn emoji_options(ctx: &Context, query: &str, source: &Source) -> Vec<Suggestion> {
    let used = emoji_usage::ranked(ctx, source.me, None, emoji_usage::MAX_TRACKED);
    let tone = emoji_tone::get(ctx, source.me);
    let drawable = |emoji: &str| emoji::drawable(ctx, emoji);
    emoji_codes::search(query, &used, drawable)
        .into_iter()
        .map(|entry| {
            let emoji = entry.in_tone(tone, drawable).to_owned();
            Suggestion {
                inserts: Some(emoji.clone()),
                label: entry.label().to_owned(),
                emoji: Some(emoji),
                ..Default::default()
            }
        })
        .collect()
}

/// `replaceTyped`: the draft with `inserted` and a space in place of what
/// was typed, and the caret behind them.
pub fn replace_typed(text: &str, (start, query): &Typed, inserted: &str) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let end = (start + 1 + query.chars().count()).min(chars.len());
    let head: String = chars[..*start].iter().collect();
    let rest: String = chars[end..].iter().collect();
    let rest = rest.strip_prefix(' ').unwrap_or(&rest);
    (
        format!("{head}{inserted} {rest}"),
        start + inserted.chars().count() + 1,
    )
}

/// The list's height for `n` rows with its 1px rule; 0 for none.
pub fn list_height(n: usize) -> f32 {
    if n == 0 {
        return 0.0;
    }
    8.0 + n as f32 * ROW + 1.0
}

/// What a frame of the list did; the field keeps the keyboard, but for a
/// dialog.
pub enum Took {
    /// Closed with Esc.
    Dismissed,
    /// The draft holds the pick; its caret goes here.
    Picked(usize),
    /// The time dialog opens for what is typed.
    AsksTime(Typed),
}

/// The list's state beside its field.
#[derive(Default)]
pub struct List {
    active: usize,
    /// Esc closed the list for this.
    dismissed: Option<Typed>,
}

impl List {
    fn typed(&self, draft: &str, caret: Option<usize>) -> Option<(&'static Trigger, Typed)> {
        let caret = caret?;
        TRIGGERS
            .iter()
            .find_map(|trigger| Some((trigger, (trigger.typed)(draft, caret)?)))
            .filter(|(_, typed)| self.dismissed.as_ref() != Some(typed))
    }

    /// The rows for what is typed at `caret` in `draft`; none after Esc
    /// closed them for this.
    pub fn suggestions(
        &self,
        ctx: &Context,
        draft: &str,
        caret: Option<usize>,
        source: &Source,
    ) -> Vec<Suggestion> {
        self.typed(draft, caret)
            .map_or_else(Vec::new, |(trigger, (_, query))| {
                (trigger.options)(ctx, &query, source)
            })
    }

    /// The caret moved: the first row is lit again.
    pub fn reset(&mut self) {
        self.active = 0;
    }

    /// Paints `rows` into `rect` (`list_height` tall; rows 4px in, the rule
    /// on its last pixel row). With `keys`, takes ↑ ↓ (move, wrapping),
    /// plain Enter and Tab (pick the lit row) and Esc from the input. A
    /// click picks; a pointer moving over a row lights it. A pick goes into
    /// `draft`, whom it names into `picked`, and an emoji counts as a use
    /// of `me`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        id: egui::Id,
        rows: &[Suggestion],
        keys: bool,
        draft: &mut String,
        caret: Option<usize>,
        picked: &mut HashMap<String, Uuid>,
        me: Uuid,
    ) -> Option<Took> {
        if rows.is_empty() {
            return None;
        }
        let current = self.active.min(rows.len() - 1);
        let mut pick = None;
        // A list that opens under a resting pointer lights no row for it.
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        for (i, row) in rows.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(rect.left() + 4.0, rect.top() + 4.0 + i as f32 * ROW),
                vec2(rect.width() - 8.0, ROW),
            );
            let resp = ui.interact(r, id.with(("mention", i)), Sense::click());
            if moved && resp.hovered() {
                self.active = i;
            }
            paint_row(ui, r, row, i == current);
            if resp.clicked() {
                pick = Some(i);
            }
        }
        let rule = Theme::of(ui.ctx()).c.border;
        crate::widgets::rule_h(ui.painter(), rule, rect.x_range(), rect.bottom() - 1.0);
        let mut dismissed = false;
        if keys {
            let (down, up, enter, tab, esc) = ui.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    super::consume_plain(i, egui::Key::Enter),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            });
            if tab {
                // egui read the Tab before the pass: the field keeps the
                // keyboard.
                ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
            if down {
                self.active = (current + 1) % rows.len();
            }
            if up {
                self.active = (current + rows.len() - 1) % rows.len();
            }
            if enter || tab {
                pick = Some(current);
            }
            dismissed = esc;
        }
        let (_, typed) = self.typed(draft, caret)?;
        if let Some(row) = pick.map(|i| &rows[i]) {
            let Some(inserts) = &row.inserts else {
                // Cancelled, the list does not open again for the same text.
                self.dismissed = Some(typed.clone());
                return Some(Took::AsksTime(typed));
            };
            let (text, caret) = replace_typed(draft, &typed, inserts);
            if let Some((name, id)) = &row.names {
                picked.insert(name.clone(), *id);
            }
            if let Some(emoji) = &row.emoji {
                emoji_usage::record(ui.ctx(), me, emoji, emoji_usage::Use::Insert);
            }
            *draft = text;
            self.active = 0;
            return Some(Took::Picked(caret));
        }
        dismissed.then(|| {
            self.dismissed = Some(typed);
            Took::Dismissed
        })
    }
}

fn paint_row(ui: &Ui, r: Rect, row: &Suggestion, lit: bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    if lit {
        ui.painter().rect_filled(r, corner(5.0), c.hover);
    }
    let style = TextStyle::new(14.0, 400.0, 1.5);
    let mut left = r.left() + 10.0;
    if let Some(emoji) = &row.emoji {
        // `.lr-mention-emoji`: 16px in a box 20 wide, then the gap of 8.
        let glyph = Block::single(ui, emoji, TextStyle::new(16.0, 400.0, 1.0), c.text);
        let center = pos2(left + 10.0, r.center().y);
        glyph.paint(ui.painter(), center - glyph.size() / 2.0);
        left += 20.0 + 8.0;
    }
    if let Some(icon) = row.icon {
        let at = pos2(left, r.center().y - 7.0);
        icons::paint(ui.painter(), icon, at, 14.0, c.muted);
        left += 14.0 + 8.0;
    }
    let label = Block::single(ui, &row.label, style, c.text);
    label.paint(
        &ui.painter().with_clip_rect(r.shrink2(vec2(10.0, 0.0))),
        pos2(left, r.top() + 6.0),
    );
    let after = left + label.width();
    if let Some(color) = row.role {
        // As a name's role dot.
        let center = pos2(after + 6.0 + 4.0, r.top() + 6.0 + style.line_px() / 2.0);
        crate::screens::shell::common::role_name_dot(ui.painter(), &theme, center, color);
    }
    if let Some(note) = &row.note {
        Block::single(ui, note, TextStyle::new(12.0, 400.0, 1.5), c.muted)
            .paint(ui.painter(), pos2(after + 8.0, r.top() + 6.0 + 2.0));
    }
}
