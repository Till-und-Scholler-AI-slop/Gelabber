//! The suggestions of the composer and the message editor
//! (components/useSuggestions.tsx): `@…` for a mention and `@time` for a
//! time, `#…` for a channel (GEL-338), `:…` for an emoji by name (GEL-344),
//! the server's own first (GEL-349); in the composer also `/…` for a command
//! (GEL-85).

use std::collections::HashMap;

use egui::{Color32, Context, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::RoleColor;
use gelabber_i18n::{Locale, chat as texts};
use uuid::Uuid;

use super::commands::{self, CommandContext};
use super::mentions::{self, Face, Kind, Member};
use super::{emoji, emoji_codes, emoji_tone, emoji_usage, own_emoji};
use crate::bot_label::BotLabel;
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::text::Block;
use crate::theme::{Theme, corner};
use crate::widgets::scroll;

/// One row (`.lr-mention-list li`).
pub const ROW: f32 = 33.0;

/// What is typed at the caret: where it starts, in chars (its `@`, `#` or
/// `:`), and what follows that so far.
pub type Typed = (usize, String);

/// Who the `@…`, which channels the `#…` and which of the server's emoji the
/// `:…` suggestions offer, and to whom.
pub struct Source<'a> {
    pub mentionable: &'a [Member],
    pub me: Uuid,
    pub keywords: bool,
    /// The composer's commands; none in the message editor.
    pub commands: Option<CommandContext>,
}

/// A character that opens the list.
struct Trigger {
    /// What is typed after it at the caret (char index), if anything.
    typed: fn(&str, usize, &Source) -> Option<Typed>,
    options: fn(&Context, &str, &Source) -> Vec<Suggestion>,
}

/// The first with something typed at the caret has the list.
const TRIGGERS: [Trigger; 5] = [
    Trigger {
        typed: command_at,
        options: command_options,
    },
    Trigger {
        typed: unknown_command_at,
        options: unknown_note,
    },
    Trigger {
        typed: |draft, caret, _| mentions::mention_at(draft, caret),
        options: mention_options,
    },
    Trigger {
        typed: |draft, caret, _| mentions::channel_at(draft, caret),
        options: channel_options,
    },
    Trigger {
        typed: |draft, caret, _| emoji_codes::emoji_at(draft, caret),
        options: emoji_options,
    },
];

/// What picking a row does.
#[derive(Clone, Debug, Default, PartialEq)]
enum Pick {
    /// It is a note.
    #[default]
    Nothing,
    /// This takes the place of the typed text, a space behind it.
    Inserts(String),
    /// As `Inserts`, a command: Enter also runs the draft.
    Runs(String),
    /// A dialog asks for the time to insert.
    AsksTime,
}

/// One row of the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    pick: Pick,
    label: String,
    /// Drawn before the label.
    icon: Option<Icon>,
    /// A person's picture, drawn before the label; without one, the
    /// initials of `name`.
    avatar: Option<Avatar>,
    /// "Bot" after the label (GEL-292).
    bot: bool,
    /// Drawn before the label; its pick counts as a use (emoji_usage.rs).
    emoji: Option<String>,
    /// Where the picture of a server's emoji is, drawn before the label.
    picture: Option<String>,
    /// A role's dot after its name (GEL-107).
    role: Option<RoleColor>,
    /// Muted, after the label.
    note: Option<String>,
    /// What the inserted `@Name` or `#name` names (`to_wire`'s `picked`).
    names: Option<(String, Uuid)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Avatar {
    id: Uuid,
    name: String,
    url: Option<String>,
}

impl Suggestion {
    /// For another list than the composer's, which picks by itself.
    pub fn noted(label: &str, note: String) -> Self {
        Self {
            label: label.to_owned(),
            note: Some(note),
            ..Self::default()
        }
    }

    pub fn person(id: Uuid, name: &str, face: &Face) -> Self {
        Self {
            label: name.to_owned(),
            avatar: Some(Avatar {
                id,
                name: name.to_owned(),
                url: face.avatar.clone(),
            }),
            bot: face.bot,
            note: face.username.as_ref().map(|name| format!("@{name}")),
            ..Self::default()
        }
    }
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

/// The list's rows for what is typed at the caret; none while it is closed.
#[derive(Default)]
pub struct Suggestions {
    typed: Typed,
    rows: Vec<Suggestion>,
}

pub static NONE: Suggestions = Suggestions {
    typed: (0, String::new()),
    rows: Vec::new(),
};

impl Suggestions {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// The command name in `draft` while the caret is in it and commands start
/// with it.
fn command_at(draft: &str, caret: usize, source: &Source) -> Option<Typed> {
    let name = commands::command_name(draft)?;
    let inside = (1..=1 + name.chars().count()).contains(&caret);
    commands::suggestions(name, source.commands?).next()?;
    inside.then(|| (0, name.to_owned()))
}

/// The name of a command there is not, wherever the caret is.
fn unknown_command_at(draft: &str, _: usize, source: &Source) -> Option<Typed> {
    let name = commands::command_name(draft)?;
    commands::is_unknown(name, source.commands?).then(|| (0, name.to_owned()))
}

fn command_options(_: &Context, query: &str, source: &Source) -> Vec<Suggestion> {
    let commands = source.commands.into_iter();
    commands
        .flat_map(|context| commands::suggestions(query, context))
        .map(|command| {
            let label = format!("/{}", command.name);
            Suggestion {
                pick: Pick::Runs(label.clone()),
                label,
                note: Some((command.about)().to_owned()),
                ..Default::default()
            }
        })
        .collect()
}

fn unknown_note(_: &Context, _: &str, _: &Source) -> Vec<Suggestion> {
    vec![Suggestion {
        label: texts::commands_unknown().to_owned(),
        note: Some(texts::commands_literal().to_owned()),
        ..Default::default()
    }]
}

fn mention_options(_: &Context, query: &str, source: &Source) -> Vec<Suggestion> {
    let mut time = asks_time(query).then(|| Suggestion {
        pick: Pick::AsksTime,
        label: texts::time_insert().to_owned(),
        icon: Some(Icon::Clock),
        ..Default::default()
    });
    let shared = |member: &Member| {
        source
            .mentionable
            .iter()
            .any(|m| m.is_person() && m.id != member.id && m.name == member.name)
    };
    mentions::suggestions(query, source.mentionable, Some(source.me), source.keywords)
        .into_iter()
        .take(if time.is_some() { 7 } else { 8 })
        .map(|suggestion| {
            let label = format!("@{}", suggestion.word());
            let mut row = Suggestion {
                pick: Pick::Inserts(label.clone()),
                label,
                ..Default::default()
            };
            match suggestion {
                mentions::Suggestion::Everyone => {
                    row.note = Some(texts::mention_everyone().to_owned());
                }
                mentions::Suggestion::Here => row.note = Some(texts::mention_here().to_owned()),
                mentions::Suggestion::Named(member) => {
                    row.names = Some(member.pick());
                    let twin = shared(&member);
                    let initials = member.account_name().to_owned();
                    match member.kind {
                        Kind::Person(Face {
                            username,
                            avatar,
                            bot,
                            ..
                        }) => {
                            row.bot = bot;
                            row.note = username.filter(|_| twin).map(|name| format!("@{name}"));
                            row.avatar = Some(Avatar {
                                id: member.id,
                                name: initials,
                                url: avatar,
                            });
                        }
                        Kind::Role(color) => row.role = Some(color),
                        Kind::Channel { .. } | Kind::Emoji { .. } => {}
                    }
                }
            }
            row
        })
        .chain(std::iter::from_fn(|| time.take()))
        .collect()
}

fn channel_options(_: &Context, query: &str, source: &Source) -> Vec<Suggestion> {
    mentions::channel_suggestions(query, source.mentionable)
        .into_iter()
        .filter_map(|channel| {
            let Kind::Channel {
                channel: kind,
                category,
            } = &channel.kind
            else {
                return None;
            };
            Some(Suggestion {
                pick: Pick::Inserts(format!("#{}", channel.name)),
                label: channel.name.clone(),
                icon: Some(crate::screens::shell::common::channel_icon(*kind)),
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
    let own = mentions::emoji_suggestions(query, source.mentionable)
        .into_iter()
        .filter_map(|member| {
            let Kind::Emoji { url } = &member.kind else {
                return None;
            };
            Some(Suggestion {
                pick: Pick::Inserts(member.shown()),
                label: member.shown(),
                picture: Some(url.clone()),
                ..Default::default()
            })
        });
    let unicode = emoji_codes::search(query, &used, drawable)
        .into_iter()
        .map(|entry| {
            let emoji = entry.in_tone(tone, drawable).to_owned();
            Suggestion {
                pick: Pick::Inserts(emoji.clone()),
                label: entry.label().to_owned(),
                emoji: Some(emoji),
                ..Default::default()
            }
        });
    own.chain(unicode)
        .take(emoji_codes::SUGGESTED_MAX)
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

/// Rows seen at once at most; the others scroll.
const SHOWN: usize = 5;

/// The list's height for `n` rows with its 1px rule; 0 for none. It takes
/// no more than two fifths of the page or window `room` high.
pub fn list_height(n: usize, room: f32) -> f32 {
    if n == 0 {
        return 0.0;
    }
    let fits = ((room * 0.4 - 9.0) / ROW).floor().max(2.0) as usize;
    8.0 + n.min(SHOWN).min(fits) as f32 * ROW + 1.0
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
    /// As `Picked`, a command picked with Enter: it runs if it can.
    Run(usize),
}

/// The list's state beside its field.
#[derive(Default)]
pub struct List {
    active: usize,
    /// A key moved to a row that may be out of sight.
    reveal: bool,
    /// Esc closed the list for this.
    dismissed: Option<Typed>,
}

impl List {
    /// The rows for what is typed at `caret` in `draft`; none after Esc
    /// closed them for this.
    pub fn suggestions(
        &self,
        ctx: &Context,
        draft: &str,
        caret: Option<usize>,
        source: &Source,
    ) -> Suggestions {
        let typed = caret.and_then(|caret| {
            TRIGGERS
                .iter()
                .find_map(|trigger| Some((trigger, (trigger.typed)(draft, caret, source)?)))
        });
        match typed {
            Some((trigger, typed)) if self.dismissed.as_ref() != Some(&typed) => Suggestions {
                rows: (trigger.options)(ctx, &typed.1, source),
                typed,
            },
            _ => Suggestions::default(),
        }
    }

    /// Shows the rows again where Esc had closed them.
    pub fn reopen(&mut self) {
        self.dismissed = None;
    }

    /// The caret moved: the first row is lit again.
    pub fn reset(&mut self) {
        self.active = 0;
    }

    /// Paints `list` into `rect` (`list_height` tall; rows 4px in, the rule
    /// on its last pixel row) on a surface in `ground`. With `keys`, takes ↑ ↓ (move, wrapping),
    /// plain Enter and Tab (pick the lit row) and Esc from the input. A
    /// click picks; a pointer moving over a row lights it. A pick goes into
    /// `draft`, whom it names into `picked`, and an emoji counts as a use
    /// of `me`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        images: &Images,
        rect: Rect,
        ground: Color32,
        id: egui::Id,
        list: &Suggestions,
        keys: bool,
        draft: &mut String,
        picked: &mut HashMap<String, Uuid>,
        me: Uuid,
    ) -> Option<Took> {
        let Suggestions { typed, rows } = list;
        if rows.is_empty() {
            return None;
        }
        let current = self.active.min(rows.len() - 1);
        let pickable = rows[current].pick != Pick::Nothing;
        let mut pick = None;
        // A list that opens under a resting pointer lights no row for it.
        let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        let mut entered = false;
        let reveal = std::mem::take(&mut self.reveal);
        let view = rect.shrink(4.0).with_max_y(rect.bottom() - 5.0);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(view));
        let area = egui::ScrollArea::vertical()
            .id_salt((id, "rows", typed))
            .max_height(view.height())
            .auto_shrink(false);
        scroll::soft(&mut inner, area, ground, 4.0, |ui| {
            let size = vec2(view.width(), rows.len() as f32 * ROW);
            let (all, _) = ui.allocate_exact_size(size, Sense::hover());
            for (i, row) in rows.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(all.left(), all.top() + i as f32 * ROW),
                    vec2(all.width(), ROW),
                );
                if reveal && i == current {
                    ui.scroll_to_rect(r, None);
                }
                let resp = ui.interact(r, id.with(("mention", i)), Sense::click());
                if moved && resp.hovered() {
                    self.active = i;
                }
                paint_row(ui, images, r, row, i == current && pickable);
                if !pickable {
                    let note = row.note.as_deref().unwrap_or_default();
                    let text = format!("{}. {note}", row.label);
                    crate::widgets::announce(&resp, egui::Role::Status, &text);
                } else if resp.clicked() {
                    pick = Some(i);
                }
            }
        });
        let rule = Theme::of(ui.ctx()).c.border;
        crate::widgets::rule_h(ui.painter(), rule, rect.x_range(), rect.bottom() - 1.0);
        let mut dismissed = false;
        if keys {
            let (down, up, enter, tab, esc) = ui.input_mut(|i| {
                (
                    pickable && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    pickable && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    pickable && super::consume_plain(i, egui::Key::Enter),
                    pickable && i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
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
            if up || down {
                self.reveal = true;
                ui.ctx().request_repaint();
            }
            if enter || tab {
                pick = Some(current);
                entered = enter;
            }
            dismissed = esc;
        }
        if let Some(row) = pick.map(|i| &rows[i]) {
            let inserts = match &row.pick {
                Pick::Nothing => return None,
                Pick::Inserts(text) | Pick::Runs(text) => text,
                Pick::AsksTime => {
                    // Cancelled, the list does not open again for the same text.
                    self.dismissed = Some(typed.clone());
                    return Some(Took::AsksTime(typed.clone()));
                }
            };
            let (text, caret) = replace_typed(draft, typed, inserts);
            if let Some((name, id)) = &row.names {
                picked.insert(name.clone(), *id);
            }
            if let Some(emoji) = &row.emoji {
                emoji_usage::record(ui.ctx(), me, emoji, emoji_usage::Use::Insert);
            }
            *draft = text;
            self.active = 0;
            return Some(if entered && matches!(row.pick, Pick::Runs(_)) {
                Took::Run(caret)
            } else {
                Took::Picked(caret)
            });
        }
        dismissed.then(|| {
            self.dismissed = Some(typed.clone());
            Took::Dismissed
        })
    }
}

pub fn paint_row(ui: &Ui, images: &Images, r: Rect, row: &Suggestion, lit: bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    if lit {
        ui.painter()
            .rect_filled(r, corner(theme.radius.sm), c.hover);
    }
    let style = crate::text::BODY;
    let mut left = r.left() + 10.0;
    if let Some(Avatar { id, name, url }) = &row.avatar {
        // `.lr-mention-list .gel-avatar`: 21px, then the gap of 8.
        let face = Rect::from_center_size(pos2(left + 10.5, r.center().y), Vec2::splat(21.0));
        let under = if lit { c.hover } else { c.panel };
        crate::screens::shell::common::avatar(
            ui,
            images,
            face,
            Some(*id),
            name,
            url.as_deref(),
            9.0,
            1.0,
            under,
        );
        left += 21.0 + 8.0;
    }
    if let Some(emoji) = &row.emoji {
        // `.lr-mention-emoji`: 16px in a box 20 wide, then the gap of 8.
        let glyph = Block::single(ui, emoji, crate::text::glyph(16.0), c.text);
        let center = pos2(left + 10.0, r.center().y);
        glyph.paint(ui.painter(), center - glyph.size() / 2.0);
        left += 20.0 + 8.0;
    }
    if let Some(url) = &row.picture {
        let place = Rect::from_center_size(pos2(left + 10.0, r.center().y), Vec2::splat(20.0));
        own_emoji::paint(ui.painter(), images, url, place);
        left += 20.0 + 8.0;
    }
    if let Some(icon) = row.icon {
        let at = pos2(left, r.center().y - 7.0);
        icons::paint(ui.painter(), icon, at, 14.0, c.muted);
        left += 14.0 + 8.0;
    }
    // A role in its own colour.
    let ink = row.role.and_then(|role| theme.role_name(role));
    let label = Block::single(ui, &row.label, style, ink.unwrap_or(c.text));
    label.paint(
        &ui.painter().with_clip_rect(r.shrink2(vec2(10.0, 0.0))),
        pos2(left, r.top() + 6.0),
    );
    let mut after = left + label.width();
    if let Some(bot) = BotLabel::of(ui, row.bot) {
        bot.paint(ui, pos2(after, r.top() + 6.0 + style.line_px() / 2.0));
        after += bot.width();
    }
    if let Some(note) = &row.note {
        let style = crate::text::META;
        let width = r.right() - 10.0 - (after + 8.0);
        crate::screens::shell::common::line(ui, note, style, c.muted, width)
            .paint(ui.painter(), pos2(after + 8.0, r.top() + 6.0 + 2.0));
    }
}
