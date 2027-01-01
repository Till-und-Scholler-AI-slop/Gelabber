//! A message's text with its markdown (messages/MessageContent.tsx,
//! chat.css `.lr-message-text`, `.lr-md-*`): paragraphs, headings, lists,
//! quotes and code blocks laid out as CSS boxes, inline chips (code, mentions,
//! channels, times, spoilers) painted under the glyphs, links and spoilers clickable.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use egui::cache::{ComputerMut, FrameCache};
use egui::text::LayoutJob;
use egui::{
    Color32, CornerRadius, FontFamily, FontId, Galley, Pos2, Rect, Sense, Stroke, TextureHandle,
    Ui, pos2,
};
use gelabber_client::{ChannelKind, RoleColor, ServerDetail};
use gelabber_i18n::{chat as texts, common};
use uuid::Uuid;

use super::code_tokens::{Token, TokenKind, code_tokens};
use super::emoji::{JUMBO_MAX, emoji_len, only_emoji, title_of};
use super::link_text::{is_masked, real_address};
use super::markdown::{Block as MdBlock, Inline, TimeStyle, parse_message, parse_profile_text};
use super::mentions::Channels;
use super::own_emoji::{self, OwnEmoji};
use super::side_scroll;
use crate::icons::{self, Icon};
use crate::images::ImageState;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};

/// What a message says.
pub const BODY: TextStyle = text::BODY;
/// A message of only emoji (web `.lr-md-jumbo`, GEL-177): twice as
/// large.
pub const JUMBO: TextStyle = text::glyph(28.0).weight(400.0).line_height(1.25);
/// The same with a server's emoji in it, whose pictures make its lines taller.
const JUMBO_PICTURES: TextStyle = JUMBO.line_height(PICTURE);
/// `.lr-server-emoji`: 1.35em tall, 0.3em of it below the baseline.
const PICTURE: f32 = 1.35;
const PICTURE_BELOW: f32 = 0.3;
/// Code is 13 in a body of 14.
const MONO: f32 = 13.0 / 14.0;
/// `pre`: its strut × 1.45.
const PRE_HEIGHT: f32 = 1.45;
/// A hit's code line: the 21px strut plus the mono run hanging below it,
/// as Blink measures it (1/64 px).
const HIT_PRE_LINE: f32 = 1374.0 / 64.0;
/// `span.lr-md-codeblock`: `max-height: 8em` of 14px, overflow hidden.
const HIT_CODE_MAX: f32 = 112.0;

/// `.lr-md-quote`: a 3px bar, 10px padding.
const QUOTE_INSET: f32 = 13.0;
/// `.lr-md-list`: the room of its markers, for numbers of two digits.
const LIST_INSET: f32 = 24.0;
/// `.lr-md-list`: what each further digit adds.
const DIGIT: f32 = 9.0;

/// The room of a channel's icon before its name: 1px, 14px wide, 2px.
const CHANNEL_ICON: f32 = 1.0 + 14.0 + 2.0;

/// How the chat's rows show their text (GEL-240).
#[derive(Clone, Copy, Debug)]
pub struct RowText {
    /// "Textgröße der Nachrichten": what every size of the text is times.
    pub scale: f32,
    /// The room at the start of the text's first line, where "Kompakt" has
    /// the name; [`Laid::indented`] tells whether the text begins there.
    pub indent: f32,
}

impl Default for RowText {
    fn default() -> Self {
        Self {
            scale: 1.0,
            indent: 0.0,
        }
    }
}

/// `style` in a row whose text is `scale` times its size.
pub fn scaled(style: TextStyle, scale: f32) -> TextStyle {
    style.size(style.size * scale)
}

/// Who the mentions of one message name and whether they reached me.
pub struct Mentions<'a> {
    /// Lower-cased user id → name.
    pub names: &'a HashMap<String, String>,
    /// The server's roles (GEL-107); none in a DM.
    pub roles: &'a HashMap<Uuid, RoleTag>,
    /// The channels the reader knows (GEL-338).
    pub channels: &'a Channels,
    pub me: Option<Uuid>,
    pub everyone: bool,
    pub mentions: &'a [Uuid],
    /// The roles the message mentioned with effect.
    pub mention_roles: &'a [Uuid],
    /// The author of the message it answers, whom the reply may mention
    /// without a token (GEL-228).
    pub replied: Option<Uuid>,
    /// The server's own emoji (GEL-349); none where no server is at hand.
    pub own: Option<OwnEmoji<'a>>,
    /// Spoilers here need no click (`Spoilers::shown`, GEL-112).
    pub spoilers_shown: bool,
}

/// A role as its mentions show it (GEL-107).
#[derive(Clone, Debug, PartialEq)]
pub struct RoleTag {
    pub name: String,
    pub color: RoleColor,
    /// Who holds it, from the server's member list.
    pub holders: Vec<Uuid>,
}

/// No roles, for tests of places that know none.
#[cfg(test)]
pub fn no_roles() -> &'static HashMap<Uuid, RoleTag> {
    static NONE: std::sync::LazyLock<HashMap<Uuid, RoleTag>> =
        std::sync::LazyLock::new(HashMap::new);
    &NONE
}

/// No channels, as [`no_roles`].
#[cfg(test)]
pub fn no_channels() -> &'static Channels {
    static NONE: std::sync::LazyLock<Channels> = std::sync::LazyLock::new(HashMap::new);
    &NONE
}

/// The roles of `detail` for [`Mentions::roles`]. Goes through the members
/// once, whatever the number of roles: every frame asks.
pub fn role_tags(detail: &ServerDetail) -> HashMap<Uuid, RoleTag> {
    // Side by side and searched from the front: with the usual few roles
    // that is quicker than hashing every ID.
    let ids: Vec<Uuid> = detail.roles.iter().map(|r| r.id).collect();
    let mut holders = vec![Vec::new(); ids.len()];
    for member in &detail.members {
        for (n, role) in member.role_ids.iter().enumerate() {
            // A role listed twice is held once.
            if !member.role_ids[..n].contains(role)
                && let Some(at) = ids.iter().position(|id| id == role)
            {
                holders[at].push(member.user_id);
            }
        }
    }
    detail
        .roles
        .iter()
        .zip(holders)
        .map(|(r, holders)| {
            let tag = RoleTag {
                name: r.name.clone(),
                color: r.color,
                holders,
            };
            (r.id, tag)
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Span {
    Plain,
    /// A searched word in a hit (`<mark class="lr-search-mark">`).
    Match,
    Code,
    Mention {
        me: bool,
        /// Someone known (GEL-313): a click opens their profile. `None`
        /// for `@everyone`, `@here` and someone unknown.
        user: Option<Uuid>,
    },
    /// A role mentioned with effect (GEL-107): a chip in its colour that
    /// opens the role's card.
    Role {
        id: Uuid,
        color: RoleColor,
        me: bool,
    },
    /// Holds the place of a channel's icon, before its name.
    ChannelIcon,
    /// A channel's chip (GEL-338), which opens it.
    Channel {
        server: Uuid,
        id: Uuid,
        kind: ChannelKind,
    },
    /// A channel the reader does not see.
    UnknownChannel,
    /// A time (GEL-338), in Unix seconds.
    Time(i64),
    /// Holds the place of the picture of one of the server's own emoji
    /// (GEL-349), among the part's pictures.
    Picture(usize),
    Link(usize),
    /// "(bearbeitet)", and when.
    Edited(DateTime<Utc>),
}

#[derive(Clone, Copy, Debug)]
struct SectionInfo {
    span: Span,
    /// The spoiler this run is inside, with whether it is revealed.
    spoiler: Option<(usize, bool)>,
    chars: (usize, usize),
}

/// What stands left of a text part, in its inset.
enum Lead {
    None,
    QuoteBar,
    /// A list item's bullet, as Blink draws `disc` and, on the second
    /// level, `circle`.
    Bullet {
        nested: bool,
    },
    Number(Block),
}

/// A link's address and whether its text is its own (`[text](url)`).
struct Link {
    href: String,
    masked: bool,
}

/// One laid-out paragraph, heading, list item or quote.
pub struct TextPart {
    pub block: Block,
    sections: Vec<SectionInfo>,
    links: Vec<Link>,
    lead: Lead,
    inset: f32,
    /// [`RowText::indent`], where this part begins with it.
    indent: f32,
    /// The emoji in this part's plain text: char range in the block and
    /// tooltip (GEL-177).
    emoji: Vec<((usize, usize), String)>,
    /// The pictures of the server's own emoji ([`Span::Picture`]), `None`
    /// while one loads.
    pictures: Vec<Option<TextureHandle>>,
}

pub struct CodePart {
    lang: Option<Block>,
    lines: Block,
    /// Its lines are broken to fit (`true`) or longer than the box.
    wrap: Option<bool>,
    pub text: String,
    /// Index among the message's code blocks (copy feedback).
    pub index: usize,
}

/// A spoiler around a code block (GEL-112).
pub struct SpoilerPart {
    laid: Laid,
    /// Its number among the message's spoilers.
    index: usize,
    shown: bool,
}

pub enum PartKind {
    Text(TextPart),
    Code(CodePart),
    Spoiler(SpoilerPart),
}

pub struct Part {
    /// Top of the border box, relative to the content top.
    pub y: f32,
    pub height: f32,
    pub kind: PartKind,
}

/// A laid-out `.lr-message-text`.
pub struct Laid {
    pub parts: Vec<Part>,
    /// Height of the content box (margins not included).
    pub height: f32,
    /// The collapsed margins at the top and bottom edge (CSS margin collapsing
    /// through the div: its own 1px top, the first/last block's margins).
    pub margin_top: f32,
    pub margin_bottom: f32,
    /// The text column width it was laid out for.
    pub width: f32,
    body: TextStyle,
    /// [`RowText::scale`].
    scale: f32,
    /// A search hit: code blocks without their bar.
    hit: bool,
}

impl Laid {
    /// The style of the first line, if it begins after [`RowText::indent`].
    /// A quote, a heading, a list or a code block begins on a line below.
    pub fn indented(&self) -> Option<TextStyle> {
        match &self.parts.first()?.kind {
            PartKind::Text(t) if t.indent > 0.0 => Some(t.block.style),
            _ => None,
        }
    }

    /// The text as it reads: paragraphs and code blocks on lines of their
    /// own, hidden spoilers left out.
    pub fn visible_text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| match &part.kind {
                PartKind::Text(t) => Some(match &t.lead {
                    Lead::Number(n) => format!("{}{}", n.visible_text(), t.block.visible_text()),
                    _ => t.block.visible_text().into_owned(),
                }),
                PartKind::Code(code) => Some(code.text.clone()),
                PartKind::Spoiler(spoiler) => spoiler.shown.then(|| spoiler.laid.visible_text()),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// How wide its text runs, for a box that shrinks to it; a code block
    /// takes the whole width.
    pub fn used_width(&self) -> f32 {
        let widths = self.parts.iter().map(|part| match &part.kind {
            PartKind::Text(t) => t.inset + t.block.width(),
            PartKind::Code(_) | PartKind::Spoiler(_) => self.width,
        });
        widths.fold(0.0, f32::max)
    }

    /// The emoji under `pos` when the content is painted at `origin`: its
    /// box (one line high per row it spans) and tooltip.
    fn emoji_at(&self, origin: Pos2, pos: Pos2) -> Option<(Rect, &str)> {
        for part in &self.parts {
            // What a spoiler block holds names its own.
            let PartKind::Text(t) = &part.kind else {
                continue;
            };
            let line = t.block.style.line_px();
            let top = origin.y + part.y;
            // Only the part under the pointer is measured.
            if t.emoji.is_empty() || pos.y < top || pos.y >= top + part.height {
                continue;
            }
            let left = origin.x + t.inset;
            for (range, title) in &t.emoji {
                for (r, lo, hi) in extents(&t.block.galley, *range) {
                    let rect = Rect::from_min_max(
                        pos2(left + lo, top + r as f32 * line),
                        pos2(left + hi, top + (r + 1) as f32 * line),
                    );
                    if rect.contains(pos) {
                        return Some((rect, title.as_str()));
                    }
                }
            }
        }
        None
    }
}

/// What a click inside the content asks for.
pub enum ContentAction {
    OpenLink(String),
    /// A role's chip (GEL-107): its card, under the chip.
    RoleCard(Uuid, Rect),
    /// A channel's chip (GEL-338): its server and the channel.
    OpenChannel(Uuid, Uuid),
    /// Someone mentioned (GEL-313): their profile, or with `menu` their
    /// person menu under `anchor`. `name` is the account's.
    Person {
        user: Uuid,
        name: String,
        anchor: Rect,
        menu: bool,
    },
    RevealSpoiler(usize),
    CopyCode(usize, String),
}

/// What [`Laid::paint`] gave back.
pub struct Painted {
    /// What a click on a link, spoiler or copy button asked for.
    pub action: Option<ContentAction>,
    /// All of its selectable text: a click or right click on the text
    /// lands here, not on what lies under it.
    pub text: Option<egui::Response>,
    /// The address of a link that was right-clicked.
    pub link_menu: Option<String>,
}

struct Builder<'a> {
    job: LayoutJob,
    sections: Vec<SectionInfo>,
    links: Vec<Link>,
    chars: usize,
    pending_space: f32,
    spoilers: usize,
    revealed: &'a HashSet<usize>,
    mentions: &'a Mentions<'a>,
    hereish: bool,
    color: Color32,
    theme: &'a Theme,
    body: TextStyle,
    /// Words to mark, lower-cased.
    terms: &'a [String],
    /// Name the emoji of plain text (the chat's rows only).
    titles: bool,
    emoji: Vec<((usize, usize), String)>,
    pictures: Vec<Picture>,
    ctx: &'a egui::Context,
}

/// A server's emoji in the text: the character that keeps its room, what it
/// reads as, and its picture, `None` while that loads.
struct Picture {
    at: usize,
    code: String,
    texture: Option<TextureHandle>,
}

#[derive(Clone, Copy, Default)]
struct Marks {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    spoiler: Option<(usize, bool)>,
}

impl Builder<'_> {
    fn style(&self, marks: Marks) -> TextStyle {
        let mut style = self.body;
        if marks.bold {
            style = style.weight(600.0);
        }
        if marks.italic {
            style = style.italic();
        }
        style
    }

    fn push(&mut self, text: &str, mut format: egui::TextFormat, span: Span, marks: Marks) {
        if text.is_empty() {
            return;
        }
        format.line_height = Some(self.body.line_px());
        if marks.underline {
            format.underline = Stroke::new(1.0, format.color);
        }
        if marks.strike {
            format.strikethrough = Stroke::new(1.0, format.color);
        }
        if marks.spoiler.is_some_and(|(_, shown)| !shown) {
            format.color = Color32::TRANSPARENT;
            format.underline = Stroke::NONE;
            format.strikethrough = Stroke::NONE;
        }
        let pad = match span {
            Span::Code => 5.0,
            Span::Mention { .. } | Span::Role { .. } | Span::ChannelIcon | Span::UnknownChannel => {
                2.0
            }
            Span::Time(_) => 3.0,
            Span::Edited(_) => 4.0,
            _ => 0.0,
        };
        let leading = std::mem::take(&mut self.pending_space) + pad;
        self.pending_space = match span {
            Span::Edited(_) => 0.0,
            Span::ChannelIcon => CHANNEL_ICON,
            Span::Channel { .. } => 2.0,
            _ => pad,
        };
        let len = text.chars().count();
        if self.titles
            && matches!(span, Span::Plain | Span::Match)
            && marks.spoiler.is_none_or(|(_, shown)| shown)
        {
            self.name_emoji(text);
        }
        self.sections.push(SectionInfo {
            span,
            spoiler: marks.spoiler,
            chars: (self.chars, self.chars + len),
        });
        self.chars += len;
        self.job.append(text, leading, format);
    }

    /// Notes the emoji of a run that starts at `self.chars` with their
    /// names (web `MessageContent`'s `lr-emoji` spans).
    fn name_emoji(&mut self, text: &str) {
        let mut at = self.chars;
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let Some(len) = emoji_len(rest) else {
                at += 1;
                rest = &rest[c.len_utf8()..];
                continue;
            };
            let emoji = &rest[..len];
            let chars = emoji.chars().count();
            if let Some(title) = title_of(emoji) {
                self.emoji.push(((at, at + chars), title));
            }
            at += chars;
            rest = &rest[len..];
        }
    }

    /// A server's own emoji: its picture where the server has it and it can
    /// be shown, else `:name:` in the text.
    fn own_emoji(&mut self, id: Uuid, name: &str, marks: Marks) {
        let own = self.mentions.own;
        let Some((emoji, images)) = own.and_then(|own| Some((own.find(id)?, own.images))) else {
            return self.text(&format!(":{name}:"), marks);
        };
        let code = emoji.code();
        let texture = match images.get(self.ctx, &emoji.url) {
            ImageState::Ready(texture) => Some(texture),
            ImageState::Loading => None,
            ImageState::Failed => return self.text(&code, marks),
        };
        let width = own_emoji::width(texture.as_ref(), PICTURE * self.body.size);
        if marks.spoiler.is_none_or(|(_, shown)| shown) {
            self.emoji
                .push(((self.chars, self.chars + 1), code.clone()));
        }
        self.pictures.push(Picture {
            at: self.chars,
            code,
            texture,
        });
        let span = Span::Picture(self.pictures.len() - 1);
        // A tab is one character of any width, and rows break at it.
        let mut format = self.body.format(Color32::TRANSPARENT);
        format.font_id.size *= width / tab_width(self.ctx, format.clone());
        let plain = Marks {
            underline: false,
            strike: false,
            ..marks
        };
        self.push("\t", format, span, plain);
    }

    /// Plain text, its searched words marked.
    fn text(&mut self, t: &str, marks: Marks) {
        let format = self.style(marks).format(self.color);
        if self.terms.is_empty() || marks.spoiler.is_some() {
            return self.push(t, format, Span::Plain, marks);
        }
        for (run, matched) in super::search::mark_matches(t, self.terms) {
            let span = if matched { Span::Match } else { Span::Plain };
            self.push(run, format.clone(), span, marks);
        }
    }

    fn inline(&mut self, nodes: &[Inline], marks: Marks) {
        let c = self.theme.c;
        for node in nodes {
            match node {
                Inline::Text(t) => self.text(t, marks),
                Inline::Emoji { id, name } => self.own_emoji(*id, name, marks),
                Inline::Strong(children) => self.inline(
                    children,
                    Marks {
                        bold: true,
                        ..marks
                    },
                ),
                Inline::Em(children) => self.inline(
                    children,
                    Marks {
                        italic: true,
                        ..marks
                    },
                ),
                Inline::Underline(children) => self.inline(
                    children,
                    Marks {
                        underline: true,
                        ..marks
                    },
                ),
                Inline::Strike(children) => self.inline(
                    children,
                    Marks {
                        strike: true,
                        ..marks
                    },
                ),
                Inline::Spoiler(children) => {
                    let id = self.spoilers;
                    self.spoilers += 1;
                    let shown = self.mentions.spoilers_shown || self.revealed.contains(&id);
                    self.inline(
                        children,
                        Marks {
                            spoiler: Some((id, shown)),
                            ..marks
                        },
                    );
                }
                Inline::Code(code) => {
                    let mut format = self.style(marks).format(self.color);
                    format.font_id = FontId::new(mono_size(self.body), FontFamily::Monospace);
                    format.coords = Default::default();
                    self.push(code, format, Span::Code, marks);
                }
                Inline::Link { href, text, .. } => {
                    let index = self.links.len();
                    self.links.push(Link {
                        href: href.clone(),
                        masked: is_masked(href, text),
                    });
                    let format = self.style(marks).format(c.text);
                    self.push(text, format, Span::Link(index), marks);
                    if let Some(address) = real_address(href, text) {
                        let format = self.style(marks).format(c.muted);
                        self.push(&format!(" ({address})"), format, Span::Plain, marks);
                    }
                }
                Inline::Mention(id) => {
                    let m = self.mentions;
                    let mentions_me = m.me.is_some_and(|me| m.mentions.contains(&me));
                    let own =
                        m.me.is_some_and(|me| me.to_string() == *id) && (m.everyone || mentions_me);
                    let known = m.names.get(id).map(String::as_str);
                    let name = known.unwrap_or(texts::mention_unknown());
                    let user = known.and_then(|_| Uuid::parse_str(id).ok());
                    let format = self.style(marks).weight(600.0).format(c.text);
                    self.push(
                        &format!("@{name}"),
                        format,
                        Span::Mention { me: own, user },
                        marks,
                    );
                }
                Inline::RoleMention(id) => {
                    let m = self.mentions;
                    let role = Uuid::parse_str(id)
                        .ok()
                        .and_then(|id| m.roles.get(&id).map(|r| (id, r)));
                    match role {
                        // With effect: a chip in the role's colour, lit as
                        // mine when I hold it and it reached me.
                        Some((id, r)) if m.mention_roles.contains(&id) => {
                            let own = m.me.is_some_and(|me| {
                                r.holders.contains(&me) && m.mentions.contains(&me)
                            });
                            let tint = self.theme.role_name(r.color).filter(|_| !own);
                            let format = self
                                .style(marks)
                                .weight(600.0)
                                .format(tint.unwrap_or(c.text));
                            let span = Span::Role {
                                id,
                                color: r.color,
                                me: own,
                            };
                            self.push(&format!("@{}", r.name), format, span, marks);
                        }
                        // Known, no effect: its current name as text.
                        Some((_, r)) => {
                            let format = self.style(marks).format(self.color);
                            self.push(&format!("@{}", r.name), format, Span::Plain, marks);
                        }
                        None => {
                            let format = self.style(marks).format(self.color);
                            let text = format!("@{}", texts::mention_unknown_role());
                            self.push(&text, format, Span::Plain, marks);
                        }
                    }
                }
                Inline::Channel(id) => {
                    let known = Uuid::parse_str(id)
                        .ok()
                        .and_then(|id| Some((id, self.mentions.channels.get(&id)?)));
                    let Some((id, channel)) = known else {
                        let format = self.style(marks).weight(600.0).format(c.muted);
                        let text = texts::channel_unknown();
                        self.push(text, format, Span::UnknownChannel, marks);
                        continue;
                    };
                    let format = self.style(marks).weight(600.0).format(c.text);
                    // A letter too small to see keeps the icon's room on the
                    // name's line.
                    let mut icon = format.clone();
                    icon.font_id.size = 1.0;
                    icon.color = Color32::TRANSPARENT;
                    self.push("i", icon, Span::ChannelIcon, marks);
                    let span = Span::Channel {
                        server: channel.server,
                        id,
                        kind: channel.kind,
                    };
                    self.push(&channel.name, format, span, marks);
                    // The chip starts with its icon.
                    if let Some(section) = self.sections.last_mut() {
                        section.chars.0 -= 1;
                    }
                }
                Inline::Time { at, style } => {
                    let format = self.style(marks).format(self.color);
                    let now = Utc::now();
                    let text = match DateTime::from_timestamp(*at, 0) {
                        Some(at) if *style == TimeStyle::Relative => {
                            super::time::show_from_now(self.ctx, at, now)
                        }
                        _ => super::time::format_moment(*at, *style, now),
                    };
                    self.push(&text, format, Span::Time(*at), marks);
                }
                Inline::Everyone | Inline::Here => {
                    let m = self.mentions;
                    let word = if matches!(node, Inline::Everyone) {
                        "@everyone"
                    } else {
                        "@here"
                    };
                    let chip = if matches!(node, Inline::Everyone) {
                        m.everyone
                    } else {
                        self.hereish
                    };
                    if chip {
                        let own = m.everyone || m.me.is_some_and(|me| m.mentions.contains(&me));
                        let format = self.style(marks).weight(600.0).format(c.text);
                        let span = Span::Mention {
                            me: own,
                            user: None,
                        };
                        self.push(word, format, span, marks);
                    } else {
                        let format = self.style(marks).format(self.color);
                        self.push(word, format, Span::Plain, marks);
                    }
                }
            }
        }
    }
}

/// Who the message's tokens name: its people, and the holders of the roles
/// it mentioned with effect.
fn named_tokens(blocks: &[MdBlock], mentions: &Mentions) -> HashSet<String> {
    fn walk(nodes: &[Inline], mentions: &Mentions, out: &mut HashSet<String>) {
        for node in nodes {
            match node {
                Inline::Mention(id) => {
                    out.insert(id.clone());
                }
                Inline::RoleMention(id) => {
                    let role = Uuid::parse_str(id)
                        .ok()
                        .filter(|id| mentions.mention_roles.contains(id))
                        .and_then(|id| mentions.roles.get(&id));
                    if let Some(role) = role {
                        out.extend(role.holders.iter().map(Uuid::to_string));
                    }
                }
                Inline::Strong(c)
                | Inline::Em(c)
                | Inline::Underline(c)
                | Inline::Strike(c)
                | Inline::Spoiler(c) => walk(c, mentions, out),
                _ => {}
            }
        }
    }
    let mut out = HashSet::new();
    for run in blocks.iter().flat_map(MdBlock::inline_runs) {
        walk(&run, mentions, &mut out);
    }
    // Reached by the reply, not by `@here`.
    out.extend(mentions.replied.map(|id| id.to_string()));
    out
}

/// The body text colour: mix(text 90%, muted).
pub fn body_color(theme: &Theme) -> Color32 {
    mix(theme.c.muted, theme.c.text, 0.9)
}

fn mono_size(body: TextStyle) -> f32 {
    body.size * MONO
}

/// Beside a code block's lines, its border too.
const CODE_PAD: f32 = 11.0;

/// The code blocks whose lines the reader had broken, by their text.
#[derive(Clone, Default)]
struct Wrapped(HashSet<egui::Id>);

fn wrapped_id() -> egui::Id {
    egui::Id::unique("gelabber-wrapped-code")
}

fn is_wrapped(ctx: &egui::Context, code: &str) -> bool {
    let key = egui::Id::unique(code);
    ctx.data(|d| {
        d.get_temp::<Wrapped>(wrapped_id())
            .is_some_and(|w| w.0.contains(&key))
    })
}

fn set_wrapped(ctx: &egui::Context, code: &str, on: bool) {
    let key = egui::Id::unique(code);
    ctx.data_mut(|d| {
        let set = &mut d.get_temp_mut_or_default::<Wrapped>(wrapped_id()).0;
        if on {
            set.insert(key)
        } else {
            set.remove(&key)
        }
    });
}

/// A code block's line at `scale`, in Blink's 1/64 px layout units.
fn pre_line(scale: f32) -> f32 {
    (BODY.size * scale * PRE_HEIGHT * 64.0).floor() / 64.0
}

/// How wide a tab of `format` is.
fn tab_width(ctx: &egui::Context, format: egui::TextFormat) -> f32 {
    let mut job = LayoutJob::default();
    job.append("\t", 0.0, format);
    ctx.fonts_mut(|f| f.layout_job(job)).rect.width().max(1.0)
}

/// How a message of only emoji is drawn: one paragraph holding 1 to
/// JUMBO_MAX emoji, those of the server the reader has among them, and
/// nothing else but spaces, tabs and line breaks (web `isJumbo`). Any markup
/// keeps text size.
fn jumbo(blocks: &[MdBlock], own: Option<OwnEmoji>) -> Option<TextStyle> {
    let [MdBlock::Paragraph(nodes)] = blocks else {
        return None;
    };
    let (mut count, mut pictures) = (0, false);
    for node in nodes {
        match node {
            Inline::Text(t) if t.chars().all(char::is_whitespace) => {}
            Inline::Text(t) => count += only_emoji(t)?,
            Inline::Emoji { id, .. } if own.is_some_and(|own| own.find(*id).is_some()) => {
                count += 1;
                pictures = true;
            }
            _ => return None,
        }
    }
    let style = if pictures { JUMBO_PICTURES } else { JUMBO };
    (1..=JUMBO_MAX).contains(&count).then_some(style)
}

/// Lays out `content` for a text column `width` wide. `edited` appends the
/// "(bearbeitet)" marker after the last glyph, which tells the time.
pub fn layout(
    ui: &Ui,
    content: &str,
    width: f32,
    mentions: &Mentions,
    revealed: &HashSet<usize>,
    edited: Option<DateTime<Utc>>,
) -> Laid {
    let look = RowText::default();
    layout_row(ui, content, width, mentions, revealed, edited, look)
}

/// [`layout`] as the chat's rows show it.
pub fn layout_row(
    ui: &Ui,
    content: &str,
    width: f32,
    mentions: &Mentions,
    revealed: &HashSet<usize>,
    edited: Option<DateTime<Utc>>,
    row: RowText,
) -> Laid {
    let blocks = parse_message(content);
    layout_as(
        ui, &blocks, width, mentions, revealed, edited, None, None, row,
    )
}

/// What a message says outside its conversation: its text, or the one plain
/// line of a poll or of the server's.
pub fn blocks_of(message: &gelabber_client::Message) -> Vec<MdBlock> {
    match super::poll::plain_line(message) {
        Some(line) => vec![MdBlock::Paragraph(vec![Inline::Text(line)])],
        None => parse_message(&message.content),
    }
}

/// A search hit's content (`MessageContent interactive={false}` in
/// `.lr-search-hit`): 14px in the text colour, code blocks without their bar.
/// `terms` are the searched words, marked in the text (`highlight`).
pub fn layout_hit(
    ui: &Ui,
    blocks: &[MdBlock],
    width: f32,
    mentions: &Mentions,
    terms: &[String],
) -> Laid {
    layout_as(
        ui,
        blocks,
        width,
        mentions,
        &HashSet::new(),
        None,
        Some(terms),
        None,
        RowText::default(),
    )
}

/// A profile's "About me" (GEL-87): [`parse_profile_text`] laid out as a
/// message's text in `body` and `color`. It names no one, so its links and
/// spoilers are all there is to click.
pub fn layout_profile(
    ui: &Ui,
    src: &str,
    width: f32,
    body: TextStyle,
    color: Color32,
    revealed: &HashSet<usize>,
    spoilers_shown: bool,
) -> Laid {
    let (names, roles, channels) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mentions = Mentions {
        names: &names,
        roles: &roles,
        channels: &channels,
        me: None,
        everyone: false,
        mentions: &[],
        mention_roles: &[],
        replied: None,
        own: None,
        spoilers_shown,
    };
    let theme = Theme::of(ui.ctx());
    let look = Look {
        mentions: &mentions,
        revealed,
        terms: &[],
        hit: false,
        body,
        color,
        hereish: false,
        theme: &theme,
        row: RowText::default(),
    };
    let blocks = parse_profile_text(src);
    layout_blocks(ui, &blocks, width, None, &look, &Counts::default())
}

#[allow(clippy::too_many_arguments)]
fn layout_as(
    ui: &Ui,
    blocks: &[MdBlock],
    width: f32,
    mentions: &Mentions,
    revealed: &HashSet<usize>,
    edited: Option<DateTime<Utc>>,
    // A search hit, with the words to mark.
    hit: Option<&[String]>,
    // The text's colour instead of the hit's or the chat's.
    color: Option<Color32>,
    row: RowText,
) -> Laid {
    let theme = Theme::of(ui.ctx());
    let terms = hit.unwrap_or_default();
    let hit = hit.is_some();
    // A message of only emoji is large in the chat's rows only (GEL-177);
    // hits and the overview's cards keep their size.
    let body = if hit {
        BODY
    } else {
        scaled(jumbo(blocks, mentions.own).unwrap_or(BODY), row.scale)
    };
    let named = named_tokens(blocks, mentions);
    let hereish = mentions.everyone
        || mentions
            .mentions
            .iter()
            .any(|id| !named.contains(&id.to_string()));
    let color = color.unwrap_or(if hit {
        theme.c.text
    } else {
        body_color(&theme)
    });
    let look = Look {
        mentions,
        revealed,
        terms,
        hit,
        body,
        color,
        hereish,
        theme: &theme,
        row,
    };
    layout_blocks(ui, blocks, width, edited, &look, &Counts::default())
}

/// What the parts of one message have in common.
#[derive(Clone, Copy)]
struct Look<'a> {
    mentions: &'a Mentions<'a>,
    revealed: &'a HashSet<usize>,
    terms: &'a [String],
    hit: bool,
    body: TextStyle,
    color: Color32,
    hereish: bool,
    theme: &'a Theme,
    row: RowText,
}

/// How many spoilers and code blocks of the message are laid out so far.
#[derive(Default)]
struct Counts {
    spoilers: Cell<usize>,
    codes: Cell<usize>,
}

/// The room around what a spoiler block holds (`.lr-md-spoiler.is-block`).
const SPOILER_PAD: egui::Vec2 = egui::vec2(8.0, 2.0);

/// `nodes` without the line break they end with, as before a heading: it
/// starts no line of its own, as in the web client's CSS.
fn without_last_break(nodes: &[Inline]) -> Cow<'_, [Inline]> {
    let Some((Inline::Text(last), before)) = nodes.split_last() else {
        return nodes.into();
    };
    let Some(last) = last.strip_suffix('\n') else {
        return nodes.into();
    };
    let mut kept = before.to_vec();
    if !last.is_empty() {
        kept.push(Inline::Text(last.to_owned()));
    }
    kept.into()
}

fn layout_blocks(
    ui: &Ui,
    blocks: &[MdBlock],
    width: f32,
    edited: Option<DateTime<Utc>>,
    look: &Look,
    counts: &Counts,
) -> Laid {
    let Look {
        mentions,
        revealed,
        terms,
        hit,
        body,
        color,
        hereish,
        theme,
        row: RowText { scale, indent },
    } = *look;
    // One text part, as wide as `inset` leaves it; `edited` appends
    // the "(bearbeitet)" marker.
    let text_part_after = |indent: f32,
                           nodes: &[Inline],
                           style: TextStyle,
                           color: Color32,
                           inset: f32,
                           edited: Option<_>| {
        let mut b = Builder {
            job: LayoutJob::default(),
            sections: Vec::new(),
            links: Vec::new(),
            chars: 0,
            pending_space: indent,
            spoilers: counts.spoilers.get(),
            revealed,
            mentions,
            hereish,
            color,
            theme,
            body: style,
            terms,
            titles: !hit,
            emoji: Vec::new(),
            pictures: Vec::new(),
            ctx: ui.ctx(),
        };
        match edited {
            Some(at) => {
                b.inline(nodes, Marks::default());
                push_edited(&mut b, theme, at);
            }
            None => b.inline(&without_last_break(nodes), Marks::default()),
        }
        counts.spoilers.set(b.spoilers);
        b.job.wrap.max_width = (width - inset).max(1.0);
        b.job.wrap.break_anywhere = false;
        let mut block = hide_unread(Block::new(ui, b.job, style), &b.sections);
        let mut pictures = Vec::new();
        for Picture { at, code, texture } in b.pictures {
            block.picture(at, code);
            pictures.push(texture);
        }
        TextPart {
            block,
            sections: b.sections,
            links: b.links,
            lead: Lead::None,
            inset,
            indent,
            emoji: b.emoji,
            pictures,
        }
    };
    let text_part = |nodes: &[Inline], style, color, inset, edited| {
        text_part_after(0.0, nodes, style, color, inset, edited)
    };
    // (height, margin top, margin bottom) per block, stacked with collapsing.
    let mut boxes: Vec<(f32, f32, f32, PartKind)> = Vec::new();
    let boxed = |part: TextPart, above: f32, below: f32| {
        (part.block.height(), above, below, PartKind::Text(part))
    };
    let count = blocks.len();
    for (n, block) in blocks.iter().enumerate() {
        let edited = edited.filter(|_| n + 1 == count);
        match block {
            MdBlock::Paragraph(nodes) => {
                let indent = if n == 0 { indent } else { 0.0 };
                let part = text_part_after(indent, nodes, body, color, 0.0, edited);
                boxes.push(boxed(part, 0.0, 0.0));
            }
            MdBlock::Quote(nodes) => {
                let mut part = text_part(nodes, body, color, QUOTE_INSET, edited);
                part.lead = Lead::QuoteBar;
                boxes.push(boxed(part, 2.0, 2.0));
            }
            MdBlock::Heading(level, nodes) => {
                let style = heading(*level, body, scale, hit);
                boxes.push(boxed(text_part(nodes, style, color, 0.0, None), 4.0, 2.0));
            }
            MdBlock::Subtext(nodes) => {
                let part = text_part(nodes, scaled(text::META, scale), theme.c.muted, 0.0, None);
                boxes.push(boxed(part, 0.0, 0.0));
            }
            MdBlock::List(list) => {
                let mut items: Vec<(&[Inline], Option<u32>, f32, bool)> = Vec::new();
                let inset = scale * list_inset(list.start, list.items.len());
                for (item, number) in list.items.iter().zip(numbers(list.start)) {
                    items.push((&item.children, number, inset, false));
                    for sub in &item.lists {
                        let inset = inset + scale * list_inset(sub.start, sub.items.len());
                        items.extend(
                            sub.items
                                .iter()
                                .zip(numbers(sub.start))
                                .map(|(nodes, number)| (nodes.as_slice(), number, inset, true)),
                        );
                    }
                }
                let last = items.len() - 1;
                for (i, (nodes, number, inset, nested)) in items.into_iter().enumerate() {
                    let mut part = text_part(nodes, body, color, inset, None);
                    part.lead = match number {
                        Some(n) => {
                            Lead::Number(Block::single(ui, &format!("{n}. "), body, theme.c.muted))
                        }
                        None => Lead::Bullet { nested },
                    };
                    let margin = |edge: bool| if edge { 2.0 } else { 0.0 };
                    boxes.push(boxed(part, margin(i == 0), margin(i == last)));
                }
            }
            MdBlock::CodeBlock { lang, text: code } => {
                let lang_block = lang
                    .as_deref()
                    .map(|l| Block::single(ui, l, text::TIME, theme.c.muted));
                let line = if hit { HIT_PRE_LINE } else { pre_line(scale) };
                let format = egui::TextFormat {
                    font_id: FontId::new(mono_size(body), FontFamily::Monospace),
                    line_height: Some(line),
                    color,
                    valign: egui::Align::Center,
                    ..Default::default()
                };
                let tokens = highlighted(ui, lang.as_deref(), code);
                let mut job = code_job(theme, &tokens, &format);
                let room = width - 2.0 * CODE_PAD;
                let wrapped = !hit && is_wrapped(ui.ctx(), code);
                if wrapped {
                    job.wrap.max_width = room;
                }
                let lines = Block::new(ui, job, body.line_height(line / body.size));
                let long = !hit && lines.width() > room;
                let height = if hit {
                    // Border, padding 6 … 6, at most 8em of lines.
                    2.0 + 12.0 + (lines.rows() as f32 * line).min(HIT_CODE_MAX)
                } else {
                    // Border, bar (2 + 20.5 button), pre padding 2 … 8.
                    2.0 + 22.5 + 2.0 + lines.rows() as f32 * line + 8.0
                };
                boxes.push((
                    height,
                    4.0,
                    4.0,
                    PartKind::Code(CodePart {
                        lang: lang_block,
                        lines,
                        wrap: (wrapped || long).then_some(wrapped),
                        text: code.clone(),
                        index: counts.codes.replace(counts.codes.get() + 1),
                    }),
                ));
            }
            MdBlock::Spoiler(inside) => {
                let index = counts.spoilers.replace(counts.spoilers.get() + 1);
                let look = Look {
                    row: RowText { scale, indent: 0.0 },
                    ..*look
                };
                let laid =
                    layout_blocks(ui, inside, width - 2.0 * SPOILER_PAD.x, None, &look, counts);
                let part = SpoilerPart {
                    index,
                    shown: mentions.spoilers_shown || revealed.contains(&index),
                    laid,
                };
                let Laid {
                    height,
                    margin_top,
                    margin_bottom,
                    ..
                } = part.laid;
                let height = margin_top + height + margin_bottom + 2.0 * SPOILER_PAD.y;
                boxes.push((height, 4.0, 4.0, PartKind::Spoiler(part)));
            }
        }
    }
    if edited.is_some()
        && !matches!(
            blocks.last(),
            Some(MdBlock::Paragraph(_) | MdBlock::Quote(_))
        )
    {
        // After any other block (or alone) the marker gets a line of its own.
        let indent = if blocks.is_empty() { indent } else { 0.0 };
        let part = text_part_after(indent, &[], body, color, 0.0, edited);
        boxes.push(boxed(part, 0.0, 0.0));
    }
    // `.lr-message-text` has a 1px top margin, a hit's text paragraph 2px.
    let floor = if hit { 2.0 } else { 1.0 };
    let margin_top = boxes.first().map_or(floor, |b| b.1.max(floor));
    let margin_bottom = boxes.last().map_or(0.0, |b| b.2);
    let mut parts: Vec<Part> = Vec::new();
    let mut y = 0.0;
    let mut previous_bottom: Option<f32> = None;
    for (height, mt, mb, kind) in boxes {
        if let Some(prev) = previous_bottom {
            y += prev.max(mt);
        }
        parts.push(Part { y, height, kind });
        y += height;
        previous_bottom = Some(mb);
    }
    Laid {
        parts,
        height: y,
        margin_top,
        margin_bottom,
        width,
        body,
        scale,
        hit,
    }
}

/// The tokens in their colours, `format`'s where they have none; no line
/// wraps.
pub(super) fn code_job(theme: &Theme, tokens: &[Token], format: &egui::TextFormat) -> LayoutJob {
    let mut job = LayoutJob::default();
    for token in tokens {
        let color = token
            .kind
            .map_or(format.color, |kind| token_color(theme, kind));
        let format = egui::TextFormat {
            color,
            ..format.clone()
        };
        job.append(&token.text, 0.0, format);
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

/// [`code_tokens`] of a block, kept while it is on screen: rows are laid out
/// again in every frame.
pub(super) fn highlighted(ui: &Ui, lang: Option<&str>, code: &str) -> Arc<[Token]> {
    #[derive(Default)]
    struct Highlighter;
    impl ComputerMut<(Option<&str>, &str), Arc<[Token]>> for Highlighter {
        fn compute(&mut self, (lang, code): (Option<&str>, &str)) -> Arc<[Token]> {
            code_tokens(lang, code).into()
        }
    }
    ui.memory_mut(|m| {
        m.caches
            .cache::<FrameCache<Arc<[Token]>, Highlighter>>()
            .get((lang, code))
            .clone()
    })
}

/// `.lr-code-*`.
fn token_color(theme: &Theme, kind: TokenKind) -> Color32 {
    let c = &theme.c;
    match kind {
        TokenKind::Keyword => c.code.keyword,
        TokenKind::String => c.code.string,
        TokenKind::Comment => c.code.comment,
        TokenKind::Number => c.code.number,
        TokenKind::Function => c.code.function,
        TokenKind::Punctuation => c.code.punctuation,
        TokenKind::Inserted => c.online_text,
        TokenKind::Deleted => c.danger,
    }
}

/// `.lr-md-h1` to `.lr-md-h3`; in a search hit only bold.
fn heading(level: u8, body: TextStyle, scale: f32, hit: bool) -> TextStyle {
    match level {
        1 if !hit => scaled(text::PAGE, scale),
        2 if !hit => scaled(text::TITLE_SM, scale),
        _ => body.weight(600.0),
    }
}

/// The numbers of a list's items; None for bullets.
fn numbers(start: Option<u32>) -> impl Iterator<Item = Option<u32>> {
    (0..).map(move |n| start.map(|start| start + n))
}

/// `.lr-md-list`'s padding: wide enough for its last number.
fn list_inset(start: Option<u32>, items: usize) -> f32 {
    let last = start.map_or(0, |start| start as usize + items - 1);
    let digits = last.to_string().len();
    LIST_INSET + DIGIT * digits.saturating_sub(2) as f32
}

fn push_edited(b: &mut Builder, theme: &Theme, at: DateTime<Utc>) {
    let format = text::TIME.format(theme.c.muted);
    b.push(
        texts::row_edited(),
        format,
        Span::Edited(at),
        Marks::default(),
    );
}

/// Per-row x extents of the chars `range` in `galley`, relative to it, with
/// the row index.
pub(super) fn extents(galley: &Galley, range: (usize, usize)) -> Vec<(usize, f32, f32)> {
    let mut out = Vec::new();
    let mut index = 0;
    for (r, row) in galley.rows.iter().enumerate() {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        let within = range.0.max(index)..range.1.min(index + row.glyphs.len());
        for glyph in within.filter_map(|i| row.glyphs.get(i - index)) {
            lo = lo.min(row.pos.x + glyph.pos.x);
            hi = hi.max(row.pos.x + glyph.pos.x + glyph.advance_width);
        }
        index += row.glyphs.len() + usize::from(row.ends_with_newline);
        if lo.is_finite() {
            out.push((r, lo, hi));
        }
    }
    out
}

/// Hidden spoilers stay out of what a selection copies and announces,
/// as the web's `aria-hidden` spoiler text does, and so does the letter
/// under a channel's icon.
fn hide_unread(mut block: Block, sections: &[SectionInfo]) -> Block {
    for section in sections {
        if section.span == Span::ChannelIcon || section.spoiler.is_some_and(|(_, shown)| !shown) {
            block.hide(section.chars);
        }
    }
    block
}

impl Laid {
    /// Paints at `origin` (content box top-left), its text selectable;
    /// returns what a click asked for.
    pub fn paint(
        &self,
        ui: &mut Ui,
        origin: Pos2,
        id: egui::Id,
        interactive: bool,
        copied: Option<(usize, bool)>,
    ) -> Painted {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let mut action = None;
        let mut link_menu = None;
        let mut text: Option<egui::Response> = None;
        let ppp = ui.ctx().pixels_per_point();
        for (p, part) in self.parts.iter().enumerate() {
            let top = origin.y + part.y;
            match &part.kind {
                PartKind::Text(t) => {
                    let left = origin.x + t.inset;
                    // Under the spoilers and links sensed below.
                    let selection =
                        t.block
                            .select_beside(ui, id.with(("text", p)), pos2(left, top), t.indent);
                    crate::text::join(&mut text, selection.clone());
                    let body = t.block.style;
                    match &t.lead {
                        Lead::None => {}
                        Lead::QuoteBar => {
                            ui.painter().rect_filled(
                                crate::widgets::snap(
                                    ui.ctx(),
                                    Rect::from_min_max(
                                        pos2(origin.x, top),
                                        pos2(origin.x + 3.0, top + part.height),
                                    ),
                                ),
                                0.0,
                                Color32::from_rgba_unmultiplied(
                                    c.text.r(),
                                    c.text.g(),
                                    c.text.b(),
                                    64,
                                ),
                            );
                        }
                        Lead::Bullet { nested } => {
                            // 5px wide, 17px before the text, from 7px
                            // above the baseline on.
                            let em = self.scale;
                            let center = pos2(left - 14.5 * em, top + body.baseline() - 4.5 * em);
                            if *nested {
                                let ring = Stroke::new(1.0, c.muted);
                                ui.painter().circle_stroke(center, 2.0 * em, ring);
                            } else {
                                ui.painter().circle_filled(center, 2.5 * em, c.muted);
                            }
                        }
                        Lead::Number(number) => {
                            number.paint(ui.painter(), pos2(left - number.width(), top));
                        }
                    }
                    let line = body.line_px();
                    // The chips' heights are the message text's.
                    let scale = self.scale * body.size / self.body.size;
                    let baseline =
                        |r: usize| ((top + r as f32 * line + body.baseline()) * ppp).round() / ppp;
                    // Chips under the glyphs.
                    for section in &t.sections {
                        let (fill, stroke, radius, up, down, pad) = match section.span {
                            Span::Code => {
                                (c.panel, Stroke::new(1.0, c.border), 5.0, 14.0, 5.0, 5.0)
                            }
                            Span::Mention { .. }
                            | Span::Role { .. }
                            | Span::Channel { .. }
                            | Span::UnknownChannel
                            | Span::Time(_) => {
                                // A role's chip takes its colour at 16 %
                                // (GEL-107), a role without one muted
                                // (GEL-323).
                                let (base, alpha) = match section.span {
                                    Span::Mention { me: true, .. }
                                    | Span::Role { me: true, .. } => (c.warning, 66),
                                    Span::UnknownChannel | Span::Time(_) => (c.muted, 41),
                                    Span::Role { color, .. } => {
                                        (theme.role_color(color).unwrap_or(c.muted), 41)
                                    }
                                    _ => (c.text, 26),
                                };
                                (
                                    Color32::from_rgba_unmultiplied(
                                        base.r(),
                                        base.g(),
                                        base.b(),
                                        alpha,
                                    ),
                                    Stroke::NONE,
                                    4.0,
                                    14.0,
                                    3.5,
                                    if matches!(section.span, Span::Time(_)) {
                                        3.0
                                    } else {
                                        2.0
                                    },
                                )
                            }
                            // `.lr-search-mark`: warning at 30 %.
                            Span::Match => (
                                Color32::from_rgba_unmultiplied(
                                    c.warning.r(),
                                    c.warning.g(),
                                    c.warning.b(),
                                    77,
                                ),
                                Stroke::NONE,
                                3.0,
                                13.5,
                                3.5,
                                0.0,
                            ),
                            _ => continue,
                        };
                        let rows = extents(&t.block.galley, section.chars);
                        let first = rows.first().map(|e| e.0);
                        for (r, lo, hi) in rows {
                            let b = baseline(r);
                            let rect = Rect::from_min_max(
                                pos2(left + lo - pad, b - up * scale),
                                pos2(left + hi + pad, b + down * scale),
                            );
                            let rect = crate::widgets::snap(ui.ctx(), rect);
                            ui.painter().rect(
                                rect,
                                corner(radius),
                                fill,
                                stroke,
                                egui::StrokeKind::Inside,
                            );
                            if let Span::Channel { kind, .. } = section.span
                                && Some(r) == first
                                && section.spoiler.is_none_or(|(_, shown)| shown)
                            {
                                // `vertical-align: -0.13em`.
                                let top = b - 14.0 + 0.13 * body.size;
                                let icon = crate::screens::shell::common::channel_icon(kind);
                                let at = pos2(left + lo + 1.0, top);
                                icons::paint(ui.painter(), icon, at, 14.0, c.text);
                            }
                        }
                    }
                    // Spoilers: one box per spoiler and row.
                    // In spoiler order, as screen readers meet them.
                    let mut spoiler_rects: std::collections::BTreeMap<usize, (bool, Vec<Rect>)> =
                        std::collections::BTreeMap::new();
                    for section in &t.sections {
                        if let Some((sid, shown)) = section.spoiler {
                            for (r, lo, hi) in extents(&t.block.galley, section.chars) {
                                let b = baseline(r);
                                let rect = Rect::from_min_max(
                                    pos2(left + lo, b - 14.0 * scale),
                                    pos2(left + hi, b + 3.5 * scale),
                                );
                                let entry = spoiler_rects.entry(sid).or_insert((shown, Vec::new()));
                                match entry
                                    .1
                                    .iter_mut()
                                    .find(|e| (e.top() - rect.top()).abs() < 0.5)
                                {
                                    Some(e) => *e = e.union(rect),
                                    None => entry.1.push(rect),
                                }
                            }
                        }
                    }
                    // Shown spoilers tint under the glyphs; hidden ones cover
                    // them, so a selection cannot reveal what they hide.
                    let mut covers = Vec::new();
                    let mut spoiler_hot = false;
                    for (sid, (shown, rects)) in &spoiler_rects {
                        for (n, rect) in rects.iter().enumerate() {
                            if *shown {
                                let fill = Color32::from_rgba_unmultiplied(
                                    c.text.r(),
                                    c.text.g(),
                                    c.text.b(),
                                    20,
                                );
                                ui.painter().rect_filled(*rect, CornerRadius::same(5), fill);
                                continue;
                            }
                            covers.push(*rect);
                            if interactive {
                                let response = ui.interact(
                                    *rect,
                                    id.with(("spoiler", p, *sid, rect.top() as i32)),
                                    Sense::click(),
                                );
                                // `role="button" aria-label="Spoiler anzeigen"`,
                                // once per spoiler.
                                if n == 0 {
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::Button,
                                            true,
                                            texts::content_show_spoiler_label(),
                                        )
                                    });
                                }
                                spoiler_hot |= response.hovered();
                                if response.clicked() {
                                    action = Some(ContentAction::RevealSpoiler(*sid));
                                }
                            }
                        }
                    }
                    t.block.paint_selectable(ui, &selection, pos2(left, top));
                    for section in &t.sections {
                        let Span::Picture(index) = section.span else {
                            continue;
                        };
                        let shown = section.spoiler.is_none_or(|(_, shown)| shown);
                        let Some(texture) = t.pictures[index].as_ref().filter(|_| shown) else {
                            continue;
                        };
                        for (r, lo, hi) in extents(&t.block.galley, section.chars) {
                            let bottom = baseline(r) + PICTURE_BELOW * body.size;
                            let rect = Rect::from_min_max(
                                pos2(left + lo, bottom - PICTURE * body.size),
                                pos2(left + hi, bottom),
                            );
                            own_emoji::paint_texture(ui.painter(), texture, rect);
                        }
                    }
                    for rect in covers {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(5),
                            mix(c.bg, c.text, 0.22),
                        );
                    }
                    if spoiler_hot {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    // Links: underline in alpha accent, currentColor on hover.
                    // A link is one control, named by its text, however many
                    // runs and lines it spans: its first box takes the focus.
                    let link_text = |index: usize| -> String {
                        t.sections
                            .iter()
                            .filter(|s| s.span == Span::Link(index))
                            .map(|s| t.block.visible_chars(s.chars.0, s.chars.1))
                            .collect()
                    };
                    let mut named: Vec<usize> = Vec::new();
                    for section in &t.sections {
                        let Span::Link(index) = section.span else {
                            continue;
                        };
                        if section.spoiler.is_some_and(|(_, shown)| !shown) {
                            continue;
                        }
                        let link = &t.links[index];
                        let rows = extents(&t.block.galley, section.chars);
                        let rects: Vec<Rect> = rows
                            .iter()
                            .map(|(r, lo, hi)| {
                                Rect::from_min_max(
                                    pos2(left + lo, top + *r as f32 * line),
                                    pos2(left + hi, top + (*r + 1) as f32 * line),
                                )
                            })
                            .collect();
                        let mut hovered = false;
                        let mut clicked = false;
                        if interactive {
                            for (n, rect) in rects.iter().enumerate() {
                                let first = !named.contains(&index);
                                let response = ui.interact(
                                    *rect,
                                    id.with(("link", p, index, n)),
                                    if first {
                                        Sense::click()
                                    } else {
                                        Sense::click() - Sense::FOCUSABLE
                                    },
                                );
                                if first {
                                    named.push(index);
                                    let label = link_text(index);
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(egui::Role::Link, true, &label)
                                    });
                                    if response.has_focus()
                                        && crate::widgets::keyboard_focus(ui.ctx())
                                    {
                                        crate::widgets::focus_ring(
                                            ui.painter(),
                                            *rect,
                                            2.0,
                                            &theme,
                                        );
                                    }
                                }
                                hovered |= response.hovered();
                                clicked |= response.clicked();
                                if response.secondary_clicked() {
                                    link_menu = Some(link.href.clone());
                                }
                                if link.masked {
                                    ui.ctx().accesskit_node_builder(response.id, |node| {
                                        node.set_description(link.href.as_str());
                                    });
                                    Tooltip::new(&link.href)
                                        .on_hover_or_focus(&response, Side::Above);
                                }
                            }
                        }
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let underline = if hovered { c.text } else { c.border_strong };
                        for (r, lo, hi) in rows {
                            crate::widgets::link::underline(
                                ui.painter(),
                                body,
                                top + r as f32 * line,
                                left + lo,
                                left + hi,
                                underline,
                            );
                        }
                        if clicked {
                            action = Some(ContentAction::OpenLink(link.href.clone()));
                        }
                    }
                    // A role's chip opens its card (GEL-107), a channel's the
                    // channel, and a time tells its full date (GEL-338), as
                    // "(bearbeitet)" does: one control per chip, named by its
                    // text. "(bearbeitet)" is no Tab stop.
                    if interactive {
                        for (s, section) in t.sections.iter().enumerate() {
                            let (kind, full) = match section.span {
                                Span::Role { .. } => (egui::Role::Button, None),
                                Span::Mention { user: Some(_), .. } => (egui::Role::Link, None),
                                Span::Channel { .. } => (egui::Role::Link, None),
                                Span::Time(at) => {
                                    let full = super::time::format_moment_full(at);
                                    (egui::Role::Label, Some(full))
                                }
                                Span::Edited(at) => {
                                    let when = super::time::format_full(at);
                                    (egui::Role::Label, Some(texts::row_edited_at(&when)))
                                }
                                _ => continue,
                            };
                            if section.spoiler.is_some_and(|(_, shown)| !shown) {
                                continue;
                            }
                            let label = t.block.visible_chars(section.chars.0, section.chars.1);
                            for (n, (r, lo, hi)) in extents(&t.block.galley, section.chars)
                                .into_iter()
                                .enumerate()
                            {
                                let b = baseline(r);
                                let rect = Rect::from_min_max(
                                    pos2(left + lo - 2.0, b - 14.0 * scale),
                                    pos2(left + hi + 2.0, b + 3.5 * scale),
                                );
                                let sense = if full.is_some() {
                                    Sense::hover()
                                } else {
                                    Sense::click()
                                };
                                let stop = n == 0 && !matches!(section.span, Span::Edited(_));
                                let sense = if stop {
                                    sense | Sense::FOCUSABLE
                                } else {
                                    sense - Sense::FOCUSABLE
                                };
                                let response = ui.interact(rect, id.with(("chip", p, s, n)), sense);
                                if n == 0 {
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(kind, true, &label)
                                    });
                                    if response.has_focus()
                                        && crate::widgets::keyboard_focus(ui.ctx())
                                    {
                                        crate::widgets::focus_ring(ui.painter(), rect, 2.0, &theme);
                                    }
                                }
                                if let Some(full) = &full {
                                    ui.ctx().accesskit_node_builder(response.id, |node| {
                                        node.set_description(full.as_str());
                                    });
                                    Tooltip::new(full).on_hover_or_focus(&response, Side::Above);
                                    continue;
                                }
                                if response.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                // A person's mention: their profile, or a
                                // right click, Umschalt+F10 or the menu key
                                // their person menu (GEL-313); a click that
                                // ends a selection opens nothing.
                                if let Span::Mention {
                                    user: Some(user), ..
                                } = section.span
                                {
                                    let menu = response.secondary_clicked()
                                        || crate::screens::shell::row_menu::menu_key(ui, &response);
                                    let open = response.clicked()
                                        && crate::selection::at_press(ui.ctx()).is_none();
                                    if menu || open {
                                        action = Some(ContentAction::Person {
                                            user,
                                            name: label.trim_start_matches('@').to_owned(),
                                            anchor: rect,
                                            menu,
                                        });
                                    }
                                    continue;
                                }
                                if response.clicked() {
                                    action = match section.span {
                                        Span::Role { id, .. } => {
                                            Some(ContentAction::RoleCard(id, rect))
                                        }
                                        Span::Channel { server, id, .. } => {
                                            Some(ContentAction::OpenChannel(server, id))
                                        }
                                        _ => None,
                                    };
                                }
                            }
                        }
                    }
                }
                PartKind::Code(code) => {
                    let rect = Rect::from_min_max(
                        pos2(origin.x, top),
                        pos2(origin.x + self.width, top + part.height),
                    );
                    let rect = crate::widgets::snap(ui.ctx(), rect);
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(5),
                        c.panel,
                        Stroke::new(1.0, c.border),
                        egui::StrokeKind::Inside,
                    );
                    if self.hit {
                        // `span.lr-md-codeblock`: padding 6 8, clipped at 8em.
                        let lines = crate::text::selectable_in(
                            ui,
                            &code.lines,
                            id.with(("code", code.index)),
                            pos2(rect.left() + 9.0, rect.top() + 1.0 + 6.0),
                            rect.shrink(1.0),
                        );
                        crate::text::join(&mut text, lines);
                        continue;
                    }
                    if let Some(lang) = &code.lang {
                        lang.paint(
                            ui.painter(),
                            pos2(rect.left() + 11.0, rect.top() + 1.0 + 2.0 + 2.0),
                        );
                    }
                    // The copy button: padding 2 6, gap 4, icon 13, 11px label.
                    let state = copied.filter(|(i, _)| *i == code.index).map(|(_, ok)| ok);
                    let (icon, label, icon_color) = match state {
                        Some(true) => (Some(Icon::Check), common::copied(), Some(c.online_text)),
                        Some(false) => (None, texts::content_copy_failed(), None),
                        None => (Some(Icon::Copy), common::copy(), None),
                    };
                    let style = text::TIME;
                    let label_block = Block::single(ui, label, style, c.muted);
                    let inner = label_block.width() + if icon.is_some() { 13.0 + 4.0 } else { 0.0 };
                    let button = Rect::from_min_size(
                        pos2(
                            rect.right() - 1.0 - 6.0 - inner - 12.0,
                            rect.top() + 1.0 + 2.0,
                        ),
                        egui::vec2(inner + 12.0, 20.5),
                    );
                    // The code's text first, so the button lies on top of it.
                    let pre_top = rect.top() + 1.0 + 22.5 + 2.0;
                    let view = Rect::from_min_max(
                        pos2(rect.left() + CODE_PAD, pre_top - 2.0),
                        pos2(rect.right() - CODE_PAD, rect.bottom() - 1.0),
                    );
                    let long = code.lines.width();
                    let slide = id.with(("code-slide", code.index));
                    let offset = side_scroll::offset(ui, view, long, slide);
                    let lines_at = pos2(view.left() - offset, pre_top - 3.0);
                    let lines_ui = crate::text::clipped(ui, view);
                    let lines =
                        code.lines
                            .select(&lines_ui, id.with(("code", code.index)), lines_at);
                    if let Some(on) = code.wrap.filter(|_| interactive) {
                        let wrap = Block::single(ui, texts::content_wrap(), style, c.muted);
                        let size = egui::vec2(wrap.width() + 12.0, button.height());
                        let left = button.left() - 2.0 - size.x;
                        let at = Rect::from_min_size(pos2(left, button.top()), size);
                        let response =
                            ui.interact(at, id.with(("wrap", code.index)), Sense::click());
                        response.widget_info(|| {
                            let label = texts::content_wrap();
                            egui::WidgetInfo::selected(egui::Role::Button, true, on, label)
                        });
                        let lit = response.hovered();
                        if lit || on {
                            let fill = if lit { c.hover } else { c.selected };
                            let radius = corner(theme.radius.xs);
                            ui.painter().rect_filled(at, radius, fill);
                        }
                        if lit {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                            crate::widgets::focus_ring_edge(
                                ui.painter(),
                                at,
                                theme.radius.xs,
                                &theme,
                            );
                        }
                        let ink = if lit || on { c.text } else { c.muted };
                        let place = at.min + egui::vec2(6.0, 2.0);
                        wrap.paint_tinted(ui.painter(), place, Some(ink));
                        if response.clicked() {
                            set_wrapped(ui.ctx(), &code.text, !on);
                            ui.ctx().request_repaint();
                        }
                    }
                    let mut hovered = false;
                    if interactive {
                        let response =
                            ui.interact(button, id.with(("copy", code.index)), Sense::click());
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, label)
                        });
                        hovered = response.hovered();
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if response.clicked() {
                            action = Some(ContentAction::CopyCode(code.index, code.text.clone()));
                        }
                    }
                    let fg = if hovered { c.text } else { c.muted };
                    if hovered {
                        ui.painter()
                            .rect_filled(button, CornerRadius::same(5), c.hover);
                    }
                    let mut x = button.left() + 6.0;
                    if let Some(icon) = icon {
                        icons::paint(
                            ui.painter(),
                            icon,
                            pos2(x, button.center().y - 6.5),
                            13.0,
                            icon_color.unwrap_or(fg),
                        );
                        x += 13.0 + 4.0;
                    }
                    label_block.paint_tinted(ui.painter(), pos2(x, button.top() + 2.0), Some(fg));
                    code.lines.paint_selectable(&lines_ui, &lines, lines_at);
                    side_scroll::edges(ui, view, long, offset, c.panel, slide);
                    crate::text::join(&mut text, lines);
                }
                PartKind::Spoiler(spoiler) => {
                    let rect = Rect::from_min_size(
                        pos2(origin.x, top),
                        egui::vec2(self.width, part.height),
                    );
                    let rect = crate::widgets::snap(ui.ctx(), rect);
                    let fill = if spoiler.shown {
                        Color32::from_rgba_unmultiplied(c.text.r(), c.text.g(), c.text.b(), 20)
                    } else {
                        mix(c.bg, c.text, 0.22)
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(5), fill);
                    if spoiler.shown {
                        let at = pos2(origin.x, top + spoiler.laid.margin_top) + SPOILER_PAD;
                        let id = id.with(("spoiler", p));
                        let inside = spoiler.laid.paint(ui, at, id, interactive, copied);
                        action = inside.action.or(action);
                        link_menu = inside.link_menu.or(link_menu);
                        if let Some(inside) = inside.text {
                            crate::text::join(&mut text, inside);
                        }
                    } else if interactive {
                        let response = ui
                            .interact(rect, id.with(("spoiler", p)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        response.widget_info(|| {
                            let label = texts::content_show_spoiler_label();
                            egui::WidgetInfo::labeled(egui::Role::Button, true, label)
                        });
                        if response.clicked() {
                            action = Some(ContentAction::RevealSpoiler(spoiler.index));
                        }
                    }
                }
            }
        }
        // The emoji under the pointer names itself (GEL-177). Sensing hover
        // only, it takes no click or drag from the text, links or row.
        if interactive {
            // One id for the whole text: the tooltip's wait starts when the
            // pointer comes onto an emoji and is forgotten when it leaves.
            let tip = id.with("emoji");
            let hovered = ui
                .ctx()
                .pointer_hover_pos()
                .filter(|pos| ui.clip_rect().contains(*pos))
                .and_then(|pos| self.emoji_at(origin, pos));
            match hovered {
                Some((rect, title)) => {
                    let response = ui.interact(rect, tip, Sense::hover());
                    Tooltip::new(title).on_hover(&response, Side::Above);
                }
                None => Tooltip::forget(ui.ctx(), tip),
            }
        }
        Painted {
            action,
            text,
            link_menu,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use egui::{Event, Modifiers, OutputCommand, PointerButton, Vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;

    use super::own_emoji::tests::PARTY;
    use super::*;

    /// A server of `members` people, each with the roles `held` says.
    fn crowd(members: usize, roles: usize, held: impl Fn(usize) -> Vec<Uuid>) -> ServerDetail {
        let server = Uuid::from_u128(1);
        let roles: Vec<_> = (0..roles)
            .map(|r| {
                serde_json::json!({
                    "id": role_id(r), "server_id": server, "name": format!("Rolle {r}"),
                    "color": "none", "permissions": [], "position": r,
                    "created_at": "2026-10-01T00:00:00Z",
                })
            })
            .collect();
        let members: Vec<_> = (0..members)
            .map(|m| {
                serde_json::json!({
                    "user_id": Uuid::from_u128(1 << 80 | m as u128), "name": format!("Person {m}"),
                    "username": format!("person{m}"), "avatar_url": null, "role": "member",
                    "status_text": null, "accent_color": null, "avatar_decoration": null,
                    "deactivated": false, "bot": false,
                    "joined_at": "2026-10-01T00:00:00Z", "role_ids": held(m),
                })
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": server, "name": "Runde", "owner_id": server, "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "blocked": false, "member_permissions": [],
            "categories": [], "channels": [], "emoji": [],
            "roles": roles, "members": members,
        }))
        .expect("a server")
    }

    fn role_id(role: usize) -> Uuid {
        Uuid::from_u128(1 << 90 | role as u128)
    }

    /// GEL-1057: the holders and their order are those of a search through
    /// the members for each role, also with roles listed twice and roles the
    /// server does not have.
    #[test]
    fn a_role_has_its_holders_in_the_order_of_the_members() {
        use std::hash::{BuildHasher as _, RandomState};
        let seed = RandomState::new().hash_one(0);
        let dice = |what: (usize, usize, usize), sides: usize| {
            let mut hasher = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&(seed, what), &mut hasher);
            std::hash::Hasher::finish(&hasher) as usize % sides
        };
        for round in 0..200 {
            let (people, roles) = (dice((round, 0, 0), 40), dice((round, 0, 1), 9));
            let detail = crowd(people, roles, |m| {
                (0..dice((round, m, 2), 12))
                    .map(|n| role_id(dice((round, m, 3 + n), roles + 2)))
                    .collect()
            });
            assert_eq!(
                (detail.members.len(), detail.roles.len()),
                (people, roles),
                "every one was read"
            );
            let searched: HashMap<Uuid, RoleTag> = detail
                .roles
                .iter()
                .map(|r| {
                    let members = detail.members.iter();
                    let tag = RoleTag {
                        name: r.name.clone(),
                        color: r.color,
                        holders: members
                            .filter(|m| m.role_ids.contains(&r.id))
                            .map(|m| m.user_id)
                            .collect(),
                    };
                    (r.id, tag)
                })
                .collect();
            assert_eq!(role_tags(&detail), searched, "seed {seed}, round {round}");
        }
    }

    /// The revealed spoilers and what the clicks asked for.
    #[derive(Default)]
    struct State {
        revealed: HashSet<usize>,
        asked: Vec<String>,
        edited: Option<DateTime<Utc>>,
    }

    /// `content` as a message row paints it, its actions noted.
    fn harness(content: String) -> Harness<'static, State> {
        harness_with(content, HashMap::new(), Vec::new())
    }

    const PLANS: Uuid = Uuid::from_u128(0xc1);
    const LOUNGE: Uuid = Uuid::from_u128(0xc2);
    /// Someone the reader knows.
    const ADA: Uuid = Uuid::from_u128(0xad);

    /// [`harness`] for a server with `roles`, of which the message
    /// mentioned `mention_roles` with effect, and the channels `pläne` and
    /// the voice channel `Lounge`.
    fn harness_with(
        content: String,
        roles: HashMap<Uuid, RoleTag>,
        mention_roles: Vec<Uuid>,
    ) -> Harness<'static, State> {
        let channels = [
            (PLANS, "pläne", ChannelKind::Text),
            (LOUNGE, "Lounge", ChannelKind::Voice),
        ]
        .map(|(id, name, kind)| {
            let tag = crate::screens::chat::mentions::ChannelTag {
                server: Uuid::nil(),
                name: name.into(),
                kind,
            };
            (id, tag)
        })
        .into();
        Harness::builder()
            .with_size(egui::vec2(700.0, 300.0))
            .build_ui_state(
                move |ui, state: &mut State| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::ensure(ui.ctx());
                    let names = HashMap::from([(ADA.to_string(), "Ada".to_owned())]);
                    let images = own_emoji::tests::pictures(ui.ctx());
                    let mentions = Mentions {
                        names: &names,
                        roles: &roles,
                        channels: &channels,
                        me: None,
                        everyone: false,
                        mentions: &[],
                        mention_roles: &mention_roles,
                        replied: None,
                        own: Some(party(&images)),
                        spoilers_shown: false,
                    };
                    let laid = layout(
                        ui,
                        &content,
                        600.0,
                        &mentions,
                        &state.revealed,
                        state.edited,
                    );
                    let id = egui::Id::unique("message");
                    match laid.paint(ui, pos2(10.0, 10.0), id, true, None).action {
                        Some(ContentAction::OpenLink(href)) => state.asked.push(href),
                        Some(ContentAction::RevealSpoiler(n)) => {
                            state.revealed.insert(n);
                        }
                        Some(ContentAction::CopyCode(_, text)) => state.asked.push(text),
                        Some(ContentAction::RoleCard(role, _)) => {
                            state.asked.push(format!("role:{role}"));
                        }
                        Some(ContentAction::OpenChannel(server, channel)) => {
                            state.asked.push(format!("channel:{server}/{channel}"));
                        }
                        Some(ContentAction::Person { user, menu, .. }) => {
                            state.asked.push(format!("person:{user}:{menu}"));
                        }
                        None => {}
                    }
                },
                State::default(),
            )
    }

    /// A server with the emoji `:party:` ([`PARTY`]).
    fn party(images: &crate::images::Images) -> OwnEmoji<'_> {
        OwnEmoji {
            list: &*PARTY,
            images,
        }
    }

    /// GEL-349: a server's emoji is its picture, named as it is called today;
    /// one the server does not have is the name it was written with. Both
    /// are read and copied as `:name:`.
    #[test]
    fn a_servers_emoji_is_a_picture_where_the_server_has_it() {
        let (one, two) = (PARTY[0].id, Uuid::from_u128(2));
        let content = format!("Los <:fest:{one}> und <:weg:{two}>!");
        with_laid(&content, false, &[], false, |laid| {
            let PartKind::Text(t) = &laid.parts[0].kind else {
                panic!("no text");
            };
            assert_eq!(t.pictures.len(), 1);
            assert!(t.pictures[0].is_some());
            let (at, name) = &t.emoji[0];
            assert_eq!(name, ":party:");
            let rows = extents(&t.block.galley, *at);
            let [(_, left, right)] = rows[..] else {
                panic!("not on one row");
            };
            let height = PICTURE * BODY.size;
            assert!((right - left - 2.0 * height).abs() < 0.5, "{left} {right}");
            assert_eq!(laid.height, BODY.line_px());
        });
        let mut harness = harness(content);
        harness.run_steps(2);
        let text = harness.get_by_label("Los :party: und :weg:!").rect();
        let (from, to) = (text.left_top() + Vec2::new(0.0, 4.0), text.right_bottom());
        let [copy, settled] = drag_and_copy(&mut harness, from, to);
        assert_eq!(copy, ["Los :party: und :weg:!"]);
        assert_eq!(settled, copy);
    }

    /// A hidden spoiler tells nothing of the emoji in it.
    #[test]
    fn a_servers_emoji_in_a_spoiler_is_hidden() {
        let content = format!("a ||<:party:{}>||", PARTY[0].id);
        let named = |revealed: &[usize]| {
            with_laid(&content, false, revealed, false, |laid| {
                let PartKind::Text(t) = &laid.parts[0].kind else {
                    panic!("no text");
                };
                (laid.visible_text(), t.emoji.len())
            })
        };
        assert_eq!(named(&[]), ("a ".to_owned(), 0));
        assert_eq!(named(&[0]), ("a :party:".to_owned(), 1));
    }

    /// What the last pass handed to the clipboards: (Ctrl+C, selection).
    fn copied(harness: &Harness<'_, State>) -> (Vec<String>, Vec<String>) {
        let mut copy = Vec::new();
        let mut settled = Vec::new();
        for command in &harness.output().platform_output.commands {
            match command {
                OutputCommand::CopyText(text) => copy.push(text.clone()),
                OutputCommand::TextSelectionSettled(text) => settled.push(text.clone()),
                _ => {}
            }
        }
        (copy, settled)
    }

    fn press(harness: &mut Harness<'_, State>, pos: Pos2, pressed: bool) {
        harness.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }

    /// Drags from `from` to `to` and copies: what Ctrl+C and the
    /// selection buffer got.
    fn drag_and_copy(harness: &mut Harness<'_, State>, from: Pos2, to: Pos2) -> [Vec<String>; 2] {
        harness.hover_at(from);
        harness.drag_at(from);
        harness.hover_at(from.lerp(to, 0.5));
        harness.hover_at(to);
        press(harness, to, false);
        harness.step();
        let (_, mut settled) = copied(harness);
        harness.step();
        settled.extend(copied(harness).1);
        harness.event(Event::Copy);
        harness.step();
        [copied(harness).0, settled]
    }

    fn mentions_secret(harness: &Harness<'_, State>) -> bool {
        harness
            .query_all_by(|node| {
                [node.label(), node.value()]
                    .into_iter()
                    .flatten()
                    .any(|text| text.contains("geheim"))
            })
            .next()
            .is_some()
    }

    /// A hidden spoiler stays out of what a selection copies and of the
    /// accessibility tree (`aria-hidden` on the web); revealed, it is in.
    #[test]
    fn hidden_spoilers_stay_out_of_a_selection() {
        let mut harness = harness("Vorher ||geheim|| nachher.\n\nZweite Zeile.".into());
        harness.run_steps(2);
        let text = harness
            .get_by_label("Vorher  nachher.\n\nZweite Zeile.")
            .rect();
        harness.get_by_label("Spoiler anzeigen");
        assert!(!mentions_secret(&harness));
        let (from, to) = (text.left_top() + Vec2::new(1.0, 4.0), text.right_bottom());
        let [copy, settled] = drag_and_copy(&mut harness, from, to);
        let expected = vec!["Vorher  nachher.\n\nZweite Zeile.".to_owned()];
        assert_eq!(copy, expected);
        assert_eq!(settled, expected);

        harness.get_by_label("Spoiler anzeigen").click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Spoiler anzeigen").is_none());
        assert!(mentions_secret(&harness));
        let text = harness
            .get_by_label("Vorher geheim nachher.\n\nZweite Zeile.")
            .rect();
        let (from, to) = (text.left_top() + Vec2::new(1.0, 4.0), text.right_bottom());
        let [copy, _] = drag_and_copy(&mut harness, from, to);
        assert_eq!(
            copy,
            vec!["Vorher geheim nachher.\n\nZweite Zeile.".to_owned()]
        );
    }

    /// Around a code block a spoiler hides the block with its copy button
    /// until a click (GEL-112).
    #[test]
    fn a_spoiler_hides_a_whole_code_block() {
        let mut harness = harness("||```rust\ngeheim\n```||".into());
        harness.run_steps(2);
        let copy = common::copy();
        assert!(!mentions_secret(&harness));
        assert!(harness.query_by_label(copy).is_none());
        harness.get_by_label("Spoiler anzeigen").click();
        harness.run_steps(2);
        assert!(mentions_secret(&harness));
        assert!(harness.query_by_label(copy).is_some());
        assert!(harness.query_by_label("Spoiler anzeigen").is_none());
    }

    /// GEL-108: "(bearbeitet)" says when, as on the web, and stays part of
    /// the text one can select.
    #[test]
    fn the_edited_mark_tells_when() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let at = "2026-11-05T16:25:00Z".parse().expect("a time");
        let tip = format!(
            "Bearbeitet am {}",
            crate::screens::chat::time::format_full(at)
        );
        // A tooltip is painted only.
        let shown =
            |harness: &Harness<'_, State>| {
                harness.output().shapes.iter().any(
                    |s| matches!(&s.shape, egui::Shape::Text(text) if text.galley.text() == tip),
                )
            };
        let mut harness = harness("Film heute?".into());
        harness.state_mut().edited = Some(at);
        harness.run_steps(2);
        let mark = harness.get_by_label("(bearbeitet)").rect();
        assert!(!shown(&harness));
        harness.hover_at(mark.center());
        harness.run_steps(60);
        assert!(shown(&harness));
        harness.hover_at(pos2(mark.left() - 30.0, mark.center().y));
        harness.run_steps(60);
        assert!(!shown(&harness));
    }

    /// A plain click on text selects nothing to copy: no whole paragraph
    /// for Ctrl+C or the middle-click buffer, as in the browser.
    #[test]
    fn a_click_on_text_copies_nothing() {
        let mut harness = harness("Film oder Spiel heute?".into());
        harness.run_steps(2);
        harness.get_by_label("Film oder Spiel heute?").click();
        for _ in 0..3 {
            harness.step();
            assert_eq!(copied(&harness), (vec![], vec![]));
        }
        harness.event(Event::Copy);
        harness.step();
        assert_eq!(copied(&harness), (vec![], vec![]));
    }

    /// A link in selectable text still opens on a click.
    #[test]
    fn a_link_in_the_text_still_opens() {
        let mut harness = harness("https://example.org/plan".into());
        harness.run_steps(2);
        // The text, not the link's own node (named alike) under it.
        harness
            .get_by_role_and_label(egui::accesskit::Role::Label, "https://example.org/plan")
            .click();
        harness.run_steps(2);
        assert_eq!(harness.state().asked, vec!["https://example.org/plan"]);
    }

    /// A link after a hidden spoiler is named by its own text, not by the
    /// text shifted by the spoiler's hidden characters.
    #[test]
    fn a_link_after_a_hidden_spoiler_is_named_by_its_text() {
        let mut harness = harness("||Geheim|| https://example.com".into());
        harness.run_steps(2);
        use egui_kittest::kittest::NodeT as _;
        let links: Vec<String> = harness
            .query_all_by_role(egui::accesskit::Role::Link)
            .map(|n| n.accesskit_node().label().unwrap_or_default())
            .collect();
        assert_eq!(links, ["https://example.com"]);
    }

    /// A code block's copy button lies over its selectable text, also on
    /// its bottom edge where the text box starts.
    #[test]
    fn the_code_copy_button_lies_over_the_code() {
        let line = "x".repeat(120);
        let mut harness = harness(format!("```\n{line}\n```"));
        harness.run_steps(2);
        let button = harness.get_by_label("Kopieren").rect();
        assert!(harness.get_by_label(&line).rect().right() > button.right());
        let at = pos2(button.center().x, button.bottom() - 0.5);
        harness.hover_at(at);
        press(&mut harness, at, true);
        press(&mut harness, at, false);
        harness.run_steps(2);
        assert_eq!(harness.state().asked, vec![line]);
    }

    /// Lines longer than the box scroll to the side, and "Umbrechen" breaks
    /// them so that all of it is in sight; short code has no such button.
    #[test]
    fn long_code_scrolls_to_the_side_or_wraps() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let line = "wort ".repeat(60) + "ende";
        let mut harness = harness(format!("```\n{line}\n```"));
        harness.run();
        let place = |h: &Harness<'static, State>| h.get_by_label(&line).rect();
        let before = place(&harness);
        assert!(before.width() > 600.0, "{before:?}");
        harness.hover_at(before.left_center() + egui::vec2(100.0, 0.0));
        harness.run();
        harness.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(-4000.0, 0.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        });
        // The wheel eases out over some frames.
        harness.run_steps(30);
        // The last word stands at the box's right edge.
        assert!((place(&harness).right() - (610.0 - CODE_PAD)).abs() < 1.0);

        harness.get_by_label("Umbrechen").click();
        harness.run();
        let wrapped = place(&harness);
        assert!(wrapped.right() <= 610.0 && wrapped.left() >= 10.0);
        assert!(wrapped.height() > 2.0 * before.height());
        harness.get_by_label("Umbrechen").click();
        harness.run();
        assert_eq!(place(&harness).height(), before.height());

        let mut harness = self::harness("```\nkurz\n```".into());
        harness.run();
        assert!(harness.query_by_label("Umbrechen").is_none());
    }

    /// GEL-334: code in a known language has several colours, in search hits
    /// too; other code keeps one.
    #[test]
    fn code_in_a_known_language_is_coloured() {
        let colors = |content: &str, hit: bool| {
            with_laid(content, false, &[], hit, |laid| {
                let PartKind::Code(code) = &laid.parts[0].kind else {
                    panic!("no code block");
                };
                let sections = &code.lines.galley.job.sections;
                sections
                    .iter()
                    .map(|section| section.format.color)
                    .collect::<HashSet<_>>()
                    .len()
            })
        };
        for hit in [false, true] {
            // Keyword, plain, punctuation, string.
            assert_eq!(colors("```js\nlet a = 'b'\n```", hit), 4);
            assert_eq!(colors("```brainfuck\nlet a = 'b'\n```", hit), 1);
            assert_eq!(colors("```\nlet a = 'b'\n```", hit), 1);
        }
    }

    #[test]
    fn coloured_code_is_copied_as_plain_text() {
        let code = "let a = 'ä'; // b\nreturn a;";
        let mut harness = harness(format!("```js\n{code}\n```"));
        harness.run_steps(2);
        let text = harness.get_by_label(code).rect();
        let (from, to) = (text.left_top() + Vec2::new(0.0, 4.0), text.right_bottom());
        let [copy, _] = drag_and_copy(&mut harness, from, to);
        assert_eq!(copy, [code]);
    }

    /// `MessageContent highlight`: the searched word is marked in plain
    /// text, bold included, but not in a spoiler, code, a link or a longer
    /// word.
    #[test]
    fn a_hit_marks_only_its_plain_text() {
        let marked = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            crate::fonts::install(ui.ctx());
            let names = HashMap::new();
            let mentions = Mentions {
                names: &names,
                roles: no_roles(),
                channels: no_channels(),
                me: None,
                everyone: false,
                mentions: &[],
                mention_roles: &[],
                replied: None,
                own: None,
                spoilers_shown: false,
            };
            let laid = layout_hit(
                ui,
                &parse_message("**Snacks** ||snacks|| `snacks` https://snacks.example snacksbar"),
                600.0,
                &mentions,
                &["snacks".to_owned()],
            );
            let mut out = Vec::new();
            for part in &laid.parts {
                if let PartKind::Text(text) = &part.kind {
                    let chars: Vec<char> = text.block.galley.text().chars().collect();
                    for s in text.sections.iter().filter(|s| s.span == Span::Match) {
                        out.push(chars[s.chars.0..s.chars.1].iter().collect::<String>());
                    }
                }
            }
            *marked.borrow_mut() = out;
        });
        harness.run();
        drop(harness);
        assert_eq!(marked.into_inner(), ["Snacks"]);
    }

    /// `f` on `content` laid out 2000 wide in German, as the chat's row
    /// does (`hit`: as a search hit), the spoilers `revealed` open.
    fn with_laid<R>(
        content: &str,
        edited: bool,
        revealed: &[usize],
        hit: bool,
        f: impl Fn(&Laid) -> R,
    ) -> R {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let revealed: HashSet<usize> = revealed.iter().copied().collect();
        let out = std::cell::RefCell::new(None);
        let mut harness = Harness::builder()
            // CI has no colour emoji font.
            .allow_missing_glyphs()
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::ensure(ui.ctx());
                let names = HashMap::new();
                let images = own_emoji::tests::pictures(ui.ctx());
                let mentions = Mentions {
                    names: &names,
                    roles: no_roles(),
                    channels: no_channels(),
                    me: None,
                    everyone: false,
                    mentions: &[],
                    mention_roles: &[],
                    replied: None,
                    own: Some(party(&images)),
                    spoilers_shown: false,
                };
                let laid = if hit {
                    layout_hit(ui, &parse_message(content), 2000.0, &mentions, &[])
                } else {
                    layout(
                        ui,
                        content,
                        2000.0,
                        &mentions,
                        &revealed,
                        edited.then(Utc::now),
                    )
                };
                *out.borrow_mut() = Some(f(&laid));
            });
        harness.run_steps(2);
        drop(harness);
        out.into_inner().expect("laid out")
    }

    /// GEL-333: headings at the title sizes, small text at 12px / 1.4, list
    /// items indented below their marker.
    #[test]
    fn headings_small_text_and_lists_have_their_sizes() {
        let parts = |content: &str, hit: bool| {
            with_laid(content, false, &[], hit, |l| {
                l.parts
                    .iter()
                    .map(|p| match &p.kind {
                        PartKind::Text(t) => (p.height, t.inset),
                        _ => panic!("only text here"),
                    })
                    .collect::<Vec<_>>()
            })
        };
        let body = BODY.line_px();
        assert_eq!(
            parts("# a\n## b\n### c\n-# d", false),
            [(27.5, 0.0), (20.8, 0.0), (body, 0.0), (16.8, 0.0)]
        );
        assert_eq!(
            parts("- a\n  - b\n- c", false),
            [(body, 24.0), (body, 48.0), (body, 24.0)]
        );
        // Room for the widest number; a hit keeps its one size.
        assert_eq!(parts("999. a\n1. b", false), [(body, 42.0); 2]);
        assert_eq!(parts("# a", true), [(BODY.line_px(), 0.0)]);
    }

    /// The empty line between a text and what follows it takes no room, as in
    /// the web client; one more does.
    #[test]
    fn an_empty_line_before_a_heading_takes_no_room() {
        let height = |content: &str| with_laid(content, false, &[], false, |l| l.height);
        let tight = height("Hallo\n# Regeln");
        assert_eq!(height("Hallo\n\n# Regeln"), tight);
        assert_eq!(height("**Hallo**\n\n# Regeln"), tight);
        assert_eq!(height("Hallo\n\n\n# Regeln"), tight + BODY.line_px());
    }

    #[test]
    fn a_list_reads_with_its_numbers() {
        let text = |content: &str| with_laid(content, true, &[], false, Laid::visible_text);
        assert_eq!(text("3. a\n   - b\n7. c"), "3. a\nb\n4. c\n(bearbeitet)");
    }

    /// A link with its own text opens its address, which shows on hover, and
    /// beside a text that names another one.
    #[test]
    fn a_link_with_its_own_text_tells_where_it_goes() {
        use egui_kittest::kittest::NodeT as _;
        let rules = "https://a.example/rules";
        let mut harness = harness(format!("Lies [die Regeln]({rules}) bitte"));
        harness.run();
        let link = harness.get_by_label("die Regeln");
        assert_eq!(link.accesskit_node().description(), Some(rules.to_owned()));
        link.click();
        harness.run();
        assert_eq!(harness.state().asked, [rules]);

        let text = |content: &str| with_laid(content, false, &[], false, Laid::visible_text);
        assert_eq!(
            text("[bank.example](https://evil.example/login)"),
            "bank.example (https://evil.example/login)"
        );
        assert_eq!(text(&format!("[a.example]({rules})")), "a.example");
    }

    /// A message of only emoji (up to 27, with spaces) is drawn twice as large
    /// in the chat (`.lr-md-jumbo`); one with anything else, and a
    /// search hit, stays at text size.
    #[test]
    fn a_message_of_only_emoji_is_drawn_large() {
        let height = |content: &str| with_laid(content, false, &[], false, |l| l.height);
        // 28 and 14 at their line heights of 1.25 and 1.5.
        assert_eq!(height("👍 🎉"), 35.0);
        assert_eq!(height("👍"), 35.0);
        assert_eq!(height("👍 ok"), BODY.line_px());
        assert_eq!(height(&"👍".repeat(27)), JUMBO.line_px());
        assert_eq!(height(&"👍".repeat(28)), BODY.line_px());
        assert_eq!(height("**👍**"), BODY.line_px());
        let hit = |content: &str| with_laid(content, false, &[], true, |l| l.height);
        assert_eq!(hit("👍"), hit("x"));
        // Server emoji count too (GEL-349), where the server has them.
        let party = format!("<:party:{}>", PARTY[0].id);
        let large = JUMBO_PICTURES.line_px();
        assert_eq!(height(&format!("👍 {party}")), large);
        // Twice as wide as high, these fill more than one line.
        assert_eq!(height(&party.repeat(27)), 2.0 * large);
        assert!(height(&party.repeat(28)) < large);
        assert_eq!(height(&format!("{party} ok")), BODY.line_px());
        assert_eq!(height(&format!("<:weg:{}>", Uuid::nil())), BODY.line_px());
    }

    /// "(bearbeitet)" stays on the large emoji's line.
    #[test]
    fn the_edited_mark_follows_large_emoji_on_their_line() {
        let (height, rows) = with_laid("👍", true, &[], false, |l| {
            let rows: Vec<usize> = l
                .parts
                .iter()
                .map(|p| match &p.kind {
                    PartKind::Text(t) => t.block.rows(),
                    _ => 0,
                })
                .collect();
            (l.height, rows)
        });
        assert_eq!(rows, [1]);
        assert_eq!(height, 35.0);
    }

    /// Emoji in plain text carry their name for the tooltip; code, links,
    /// hidden spoilers and search hits have none.
    #[test]
    fn emoji_in_text_are_named() {
        let named = |content: &str, revealed: &[usize], hit: bool| {
            with_laid(content, false, revealed, hit, |l| {
                l.parts
                    .iter()
                    .flat_map(|p| match &p.kind {
                        PartKind::Text(t) => t.emoji.clone(),
                        _ => Vec::new(),
                    })
                    .collect::<Vec<_>>()
            })
        };
        let family = "👨\u{200D}👩\u{200D}👧\u{200D}👦";
        assert_eq!(
            named(&format!("Hallo 👍 und {family}"), &[], false),
            [
                ((6, 7), ":daumen_hoch:".to_owned()),
                ((12, 19), ":familie_mann_frau_mädchen_und_junge:".to_owned()),
            ]
        );
        assert!(named("`👍`", &[], false).is_empty());
        assert!(named("https://example.com/👍", &[], false).is_empty());
        assert!(named("||👍||", &[], false).is_empty());
        assert_eq!(
            named("||👍||", &[0], false),
            [((0, 1), ":daumen_hoch:".to_owned())]
        );
        assert!(named("👍", &[], true).is_empty());
    }

    /// The emoji under the pointer is found by its glyph's box.
    #[test]
    fn the_emoji_under_the_pointer_is_found() {
        let origin = pos2(10.0, 10.0);
        let found = with_laid("Hallo 👍", false, &[], false, |l| {
            let PartKind::Text(t) = &l.parts[0].kind else {
                panic!("a text part");
            };
            let line = l.body.line_px();
            let middle = |range| {
                let (r, lo, hi) = extents(&t.block.galley, range)[0];
                pos2(
                    origin.x + t.inset + (lo + hi) / 2.0,
                    origin.y + l.parts[0].y + r as f32 * line + line / 2.0,
                )
            };
            let title = |pos| l.emoji_at(origin, pos).map(|(_, t)| t.to_owned());
            let emoji = middle((6, 7));
            [
                title(emoji),
                title(middle((0, 5))),
                title(emoji + Vec2::new(0.0, line)),
            ]
        });
        assert_eq!(found, [Some(":daumen_hoch:".to_owned()), None, None]);
    }

    fn role(name: &str, holders: &[Uuid]) -> RoleTag {
        RoleTag {
            name: name.into(),
            color: RoleColor::Green,
            holders: holders.to_vec(),
        }
    }

    /// The text runs of `content`'s first paragraph with their spans, laid
    /// out in German for a reader `me` whom the message `mentions`.
    fn spans(
        content: &str,
        roles: &HashMap<Uuid, RoleTag>,
        mention_roles: &[Uuid],
        me: Uuid,
        mentions: &[Uuid],
        replied: Option<Uuid>,
    ) -> Vec<(String, Span)> {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let out = std::cell::RefCell::new(Vec::new());
        let mut harness = Harness::new_ui(|ui| {
            crate::fonts::install(ui.ctx());
            crate::theme::ensure(ui.ctx());
            let names = HashMap::new();
            let m = Mentions {
                names: &names,
                roles,
                channels: no_channels(),
                me: Some(me),
                everyone: false,
                mentions,
                mention_roles,
                replied,
                own: None,
                spoilers_shown: false,
            };
            let laid = layout(ui, content, 600.0, &m, &HashSet::new(), None);
            let Some(PartKind::Text(t)) = laid.parts.first().map(|p| &p.kind) else {
                return;
            };
            let chars: Vec<char> = t.block.galley.text().chars().collect();
            *out.borrow_mut() = t
                .sections
                .iter()
                .map(|s| (chars[s.chars.0..s.chars.1].iter().collect(), s.span))
                .collect();
        });
        harness.run();
        drop(harness);
        out.into_inner()
    }

    /// GEL-107: a role the message mentioned with effect is a chip in its
    /// colour under its current name; a known role without effect is its
    /// name as text, one the server no longer has "@unbekannte Rolle".
    #[test]
    fn a_role_is_a_chip_only_where_it_took_effect() {
        let (moderation, quiet, gone) =
            (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let me = Uuid::from_u128(9);
        let roles = HashMap::from([
            (moderation, role("Moderation", &[])),
            (quiet, role("Stammgäste", &[])),
        ]);
        let got = spans(
            &format!("<@&{moderation}> <@&{quiet}> <@&{gone}>"),
            &roles,
            &[moderation],
            me,
            &[],
            None,
        );
        let chip = Span::Role {
            id: moderation,
            color: RoleColor::Green,
            me: false,
        };
        assert_eq!(
            got,
            [
                ("@Moderation".to_owned(), chip),
                (" ".to_owned(), Span::Plain),
                ("@Stammgäste".to_owned(), Span::Plain),
                (" ".to_owned(), Span::Plain),
                ("@unbekannte Rolle".to_owned(), Span::Plain),
            ]
        );
    }

    /// The chip is lit as mine when I hold the role and the message
    /// reached me; its holders do not turn a plain `@here` into a chip.
    #[test]
    fn my_role_lights_its_chip_and_its_holders_are_no_here() {
        let moderation = Uuid::from_u128(1);
        let me = Uuid::from_u128(9);
        let roles = HashMap::from([(moderation, role("Moderation", &[me]))]);
        let got = spans(
            &format!("<@&{moderation}> @here"),
            &roles,
            &[moderation],
            me,
            &[me],
            None,
        );
        let chip = Span::Role {
            id: moderation,
            color: RoleColor::Green,
            me: true,
        };
        assert_eq!(
            got,
            [
                ("@Moderation".to_owned(), chip),
                (" ".to_owned(), Span::Plain),
                ("@here".to_owned(), Span::Plain),
            ]
        );
    }

    /// GEL-228: the author a reply mentioned was reached by the reply, so
    /// an `@here` that went out as text stays plain for them.
    #[test]
    fn the_author_a_reply_mentioned_is_no_here() {
        let me = Uuid::from_u128(9);
        let got = spans("@here", &HashMap::new(), &[], me, &[me], Some(me));
        assert_eq!(got, [("@here".to_owned(), Span::Plain)]);
        let got = spans("@here", &HashMap::new(), &[], me, &[me], None);
        let here = Span::Mention {
            me: true,
            user: None,
        };
        assert_eq!(got, [("@here".to_owned(), here)]);
    }

    /// A click on a role's chip asks for its card.
    #[test]
    fn a_role_chip_opens_its_card() {
        let moderation = Uuid::from_u128(1);
        let roles = HashMap::from([(moderation, role("Moderation", &[]))]);
        let mut harness = harness_with(
            format!("an <@&{moderation}> bitte"),
            roles,
            vec![moderation],
        );
        harness.run();
        harness.get_by_label("@Moderation").click();
        harness.run();
        assert_eq!(harness.state().asked, [format!("role:{moderation}")]);
    }

    /// GEL-313: someone known who is mentioned is a link to their profile,
    /// a right click asks for their person menu; someone unknown is none.
    #[test]
    fn a_mention_opens_the_person() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let unknown = Uuid::from_u128(0xee);
        let mut harness = harness(format!("hallo <@{ADA}> und <@{unknown}>"));
        harness.run();
        harness.get_by_label("@Ada").click();
        harness.run();
        harness.get_by_label("@Ada").click_secondary();
        harness.run();
        assert_eq!(
            harness.state().asked,
            [format!("person:{ADA}:false"), format!("person:{ADA}:true")]
        );
        let links = harness.query_all_by_role(egui::accesskit::Role::Link);
        assert_eq!(links.count(), 1);
    }

    /// GEL-338: a channel's chip has its name and opens it; one the reader
    /// does not see is text without a name.
    #[test]
    fn a_channel_chip_opens_its_channel() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let hidden = Uuid::from_u128(0xcf);
        let mut harness = harness(format!("<#{PLANS}> <#{LOUNGE}> <#{hidden}>"));
        harness.run();
        harness.get_by_label("pläne").click();
        harness.run();
        harness.get_by_label("Lounge").click();
        harness.run();
        let nil = Uuid::nil();
        assert_eq!(
            harness.state().asked,
            [
                format!("channel:{nil}/{PLANS}"),
                format!("channel:{nil}/{LOUNGE}")
            ]
        );
        let links = harness.query_all_by_role(egui::accesskit::Role::Link);
        assert_eq!(links.count(), 2);
    }

    /// GEL-338: text copied over a channel's chip has the name, without
    /// what holds the icon's place.
    #[test]
    fn a_channel_reads_as_its_name() {
        let read = with_laid(&format!("in <#{PLANS}>!"), false, &[], false, |laid| {
            laid.visible_text()
        });
        assert_eq!(read, "in #unbekannter Kanal!");
        let mut harness = harness(format!("in <#{PLANS}>!"));
        harness.run();
        let text = harness.get_by_label_contains("in ").rect();
        let (from, to) = (text.left_top() + Vec2::new(1.0, 4.0), text.right_bottom());
        let [copied, _] = drag_and_copy(&mut harness, from, to);
        assert_eq!(copied, ["in pläne!"]);
    }

    /// GEL-338: hovering a time shows the full date with its time zone, and
    /// screen readers read it as the description.
    #[test]
    fn a_time_tells_its_full_date() {
        use chrono::TimeZone;
        use egui_kittest::kittest::NodeT;
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let at = chrono::Local
            .with_ymd_and_hms(2030, 11, 22, 20, 0, 0)
            .unwrap()
            .timestamp();
        let mut harness = harness(format!("um <t:{at}:t>"));
        harness.run();
        let time = harness.get_by_label("20:00");
        let full = time.accesskit_node().description().unwrap_or_default();
        assert!(
            full.starts_with("Freitag, 22. November 2030 um 20:00 GMT"),
            "{full}"
        );
        assert_eq!(full, crate::screens::chat::time::format_moment_full(at));
    }
}
