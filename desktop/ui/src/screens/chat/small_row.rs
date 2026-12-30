//! A message made small, for the lists beside the chat and in the inbox: a
//! search's hits, the pins, what is saved. It keeps the looks of the message
//! it stands for: the face, the quote it answers, its code and files. The
//! whole row leads there; what else it does shows under the pointer and with
//! the keyboard.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use egui::{Color32, Id, Mesh, Rect, Sense, Shape, Ui, Vec2, pos2, vec2};
use gelabber_call::Call;
use gelabber_client::{Http, Message, Reply};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::attachments::{self, MediaAction};
use super::content::{self, Mentions, RoleTag};
use super::mentions::Channels;
use super::own_emoji::OwnEmoji;
use super::time;
use crate::bot_label::{self, BotLabel};
use crate::icons::Icon;
use crate::images::Images;
use crate::platform::notify::rules::preview_text;
use crate::text::{self, Block, line};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Avatar, IconButton, announce, keyboard_focus};

const PAD: Vec2 = vec2(space::S3, space::S2);
const FACE: f32 = 24.0;
const GAP: f32 = space::S2;
/// More of a message runs out softly: the chat has the whole of it.
const TALLEST: f32 = 168.0;
const FADE: f32 = 24.0;
const GIF_HEIGHT: f32 = 100.0;
const ACTION: f32 = 28.0;

/// Where a row leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stop {
    /// The conversation whose list it is in.
    pub list: Uuid,
    pub channel: Uuid,
    pub message: Uuid,
}

/// The rows of a list as they are drawn: the arrows go from one to the next.
#[derive(Default)]
pub struct Rows {
    list: Option<Id>,
    /// Whose list it is.
    of: Uuid,
    pub order: Vec<Stop>,
    /// The row the pointer or the arrows are on.
    pub at: Option<Uuid>,
    /// It comes into view: the arrows moved there.
    pub follow: bool,
    /// The pointer went to this one in this frame.
    pub pointed: Option<Stop>,
    /// This one was pressed.
    pub pressed: Option<Stop>,
    /// So many rows before this one are the same message's.
    again: usize,
    /// What the list lies on; the page unless [`Self::on`] says so.
    under: Option<Color32>,
}

impl Rows {
    /// The rows of `list` in the conversation `of`, the one `at` lit.
    pub fn new(list: Id, of: Uuid, at: Option<Uuid>, follow: bool) -> Self {
        Self {
            list: Some(list),
            of,
            at,
            follow,
            ..Self::default()
        }
    }

    /// They lie on a surface in `color`.
    pub fn on(mut self, color: Color32) -> Self {
        self.under = Some(color);
        self
    }

    pub fn id(list: Id, message: Uuid) -> Id {
        list.with(("row", message))
    }

    /// Counts what is at `rect` as a row; returns whether it is the lit one
    /// and whether the pointer is on it.
    pub fn place(&mut self, ui: &Ui, stop: Stop, rect: Rect) -> (bool, bool) {
        if self.order.last() != Some(&stop) {
            self.order.push(stop);
        }
        let lit = self.at == Some(stop.message);
        if lit && std::mem::take(&mut self.follow) {
            ui.scroll_to_rect(rect, None);
        }
        let on = ui.rect_contains_pointer(rect);
        if on && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.pointed = Some(stop);
        }
        (lit, on)
    }

    /// [`Self::place`] with the row's own press; one Tab stop for the list.
    fn row(
        &mut self,
        ui: &Ui,
        stop: Stop,
        rect: Rect,
        label: &str,
    ) -> (bool, bool, egui::Response) {
        let first = self.order.is_empty();
        // Another file of the same message goes with the row before.
        let again = self.order.last() == Some(&stop);
        self.again = if again { self.again + 1 } else { 0 };
        let (lit, on) = self.place(ui, stop, rect);
        let list = self.list.unwrap_or_else(|| ui.scope_id());
        let id = Self::id(list, stop.message);
        let id = if again { id.with(self.again) } else { id };
        let stops = lit || (first && self.at.is_none());
        let tab = (stops && !again) || ui.memory(|m| m.has_focus(id));
        let sense = if tab { Sense::click() } else { Sense::CLICK };
        let seen = rect.intersect(ui.clip_rect());
        let response = ui.interact(seen, id, sense);
        announce(&response, egui::Role::Button, label);
        if response.has_focus() {
            let filter = egui::EventFilter {
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }
        (lit, on, response)
    }
}

/// Who and what a message can name, and what draws its files.
#[derive(Clone, Copy)]
pub struct Reading<'a> {
    pub names: &'a HashMap<String, String>,
    pub roles: &'a HashMap<Uuid, RoleTag>,
    pub channels: &'a Channels,
    pub own: Option<OwnEmoji<'a>>,
    pub me: Uuid,
    pub now: DateTime<Utc>,
    /// Spoilers need no click here (`Spoilers::shown`, GEL-112).
    pub spoilers_shown: bool,
    pub images: &'a Images,
    pub call: &'a Call,
    pub http: &'a Http,
}

impl Reading<'_> {
    /// The message in one plain line.
    pub fn line(&self, message: &Message) -> String {
        let text = super::poll::one_line(message, self.names, self.channels);
        if text.is_empty() {
            let mut files = message.attachments.clone();
            if self.spoilers_shown {
                files.iter_mut().for_each(|file| file.spoiler = false);
            }
            preview_text("", &files, message.gif.is_some())
        } else {
            text
        }
    }
}

/// How a row is drawn.
#[derive(Default)]
pub struct Look<'a> {
    /// Where the message is, for a list that goes over several places.
    pub place: Option<&'a str>,
    /// Behind a content notice not confirmed yet (GEL-264): only where it is.
    pub hidden: bool,
    /// The words a search marks.
    pub marks: &'a [String],
    /// A line under it: a reminder, and whether it waits for an answer.
    pub note: Option<(&'a str, bool)>,
    /// What else the row does.
    pub actions: &'a [(Icon, &'a str)],
    /// The actions wait for the server.
    pub busy: bool,
}

/// What was pressed in a row besides the row itself.
#[derive(Default)]
pub struct Pressed {
    /// The place in [`Look::actions`].
    pub action: Option<usize>,
    pub media: Option<MediaAction>,
}

/// The quote over an answer: whom it answers, and what they wrote.
fn quote(ui: &Ui, reply: &Reply, reading: &Reading, width: f32) -> Option<Block> {
    let c = Theme::of(ui.ctx()).c;
    let words = if reply.deleted {
        texts::row_reply_deleted().to_owned()
    } else {
        let said = match &reply.excerpt {
            Some(text) => super::mentions::readable(
                &super::markdown::plain_text(text),
                reading.names,
                reading.channels,
            ),
            None if reply.has_gif => "GIF".to_owned(),
            None => texts::row_reply_attachment().to_owned(),
        };
        let author = reply.author.as_ref()?;
        format!("{}: {said}", author.shown_name())
    };
    Some(line(ui, &words, text::META, c.muted, width))
}

/// `color` coming in from above over the lower end of `rect`.
fn fade(ui: &Ui, rect: Rect, color: Color32) {
    let at = rect.with_min_y(rect.bottom() - FADE);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(at.left_top(), color.gamma_multiply(0.0));
    mesh.colored_vertex(at.right_top(), color.gamma_multiply(0.0));
    mesh.colored_vertex(at.right_bottom(), color);
    mesh.colored_vertex(at.left_bottom(), color);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

/// A row that its caller draws into.
pub struct Plate {
    /// The room inside the padding.
    pub at: Rect,
    ground: Ground,
}

/// What lies under a row, and what lies on it besides its text.
struct Ground {
    row: Id,
    stop: Stop,
    /// The rounded part.
    rect: Rect,
    color: Color32,
    /// The pointer is on it.
    on: bool,
}

impl Ground {
    fn new(ui: &Ui, rows: &Rows, rect: Rect, stop: Stop, (lit, on): (bool, bool), row: Id) -> Self {
        let theme = Theme::of(ui.ctx());
        let under = rows.under;
        let color = match (lit, on) {
            (true, _) => theme.c.selected,
            (_, true) => theme.c.hover,
            _ => under.unwrap_or(theme.c.bg),
        };
        let rect = rect.shrink2(vec2(space::S1, 0.0));
        if lit || on {
            let round = corner(theme.radius.sm);
            ui.painter().rect_filled(rect, round, color);
        }
        if on {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        Self {
            row,
            stop,
            rect,
            color,
            on,
        }
    }

    /// What else the row does, under the pointer and with the keyboard;
    /// which was pressed.
    fn actions(
        &self,
        ui: &mut Ui,
        rows: &mut Rows,
        actions: &[(Icon, &str)],
        busy: bool,
    ) -> Option<usize> {
        let theme = Theme::of(ui.ctx());
        let ids: Vec<Id> = (0..actions.len())
            .map(|n| self.row.with(("action", n)))
            .collect();
        let focused = ui.memory(|m| m.focused());
        let inside = focused.is_some_and(|id| id == self.row || ids.contains(&id));
        if actions.is_empty() || !(self.on || (inside && keyboard_focus(ui.ctx()))) {
            return None;
        }
        let size = vec2(ACTION * actions.len() as f32, ACTION);
        // In the middle of a row of one line, else at its top.
        let down = ((self.rect.height() - ACTION) / 2.0).min(PAD.y);
        let min = pos2(self.rect.right() - down - size.x, self.rect.top() + down);
        let at = Rect::from_min_size(min, size);
        ui.painter()
            .rect_filled(at, corner(theme.radius.sm), self.color);
        let mut pressed = None;
        for (n, (icon, label)) in actions.iter().enumerate() {
            let min = pos2(at.left() + ACTION * n as f32, at.top());
            let button = IconButton::new(*icon, label)
                .icon_size(16.0)
                .disabled(busy)
                .id(ids[n])
                .at(Rect::from_min_size(min, Vec2::splat(ACTION)));
            if ui.add(button).clicked() {
                pressed = Some(n);
                if rows.pressed == Some(self.stop) {
                    rows.pressed = None;
                }
            }
        }
        pressed
    }

    fn ring(&self, ui: &Ui, response: &egui::Response) {
        if response.has_focus() && keyboard_focus(ui.ctx()) {
            let theme = Theme::of(ui.ctx());
            crate::widgets::focus_ring_inset(ui.painter(), self.rect, theme.radius.sm, &theme);
        }
    }
}

impl Plate {
    /// Once the row is drawn: what else it does; which was pressed.
    pub fn actions(
        &self,
        ui: &mut Ui,
        rows: &mut Rows,
        actions: &[(Icon, &str)],
        busy: bool,
    ) -> Option<usize> {
        self.ground.actions(ui, rows, actions, busy)
    }
}

/// A row of `rows` with `height` for what its caller draws; `None` out of
/// view.
pub fn plate(ui: &mut Ui, rows: &mut Rows, stop: Stop, height: f32, label: &str) -> Option<Plate> {
    let size = vec2(ui.available_width(), height + 2.0 * PAD.y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let (lit, on, response) = rows.row(ui, stop, rect, label);
    if response.clicked() {
        rows.pressed = Some(stop);
    }
    if !ui.is_rect_visible(rect.expand2(vec2(0.0, rect.height()))) {
        return None;
    }
    let ground = Ground::new(ui, rows, rect, stop, (lit, on), response.id);
    ground.ring(ui, &response);
    let at = rect.shrink2(PAD);
    Some(Plate { at, ground })
}

/// Draws `message` as a row of `rows` at the cursor, as wide as there is
/// room.
pub fn show(
    ui: &mut Ui,
    rows: &mut Rows,
    message: &Message,
    reading: &Reading,
    look: &Look,
) -> Pressed {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let full = ui.available_width();
    let left = PAD.x + FACE + GAP;
    let width = (full - left - PAD.x).max(1.0);
    let when = time::format_when(message.created_at, reading.now);
    let hidden = look.hidden;

    // The head: who, when and where, as much of it as there is room.
    let stamp = Block::single(ui, &when, text::TIME, c.muted);
    let bot = BotLabel::of(ui, message.author.kind()).filter(|_| !hidden);
    let bot_w = bot_label::width(bot.as_ref());
    let room = width - stamp.width() - GAP - bot_w;
    let head = if hidden {
        look.place.unwrap_or_default()
    } else {
        message.author.shown_name()
    };
    let place = look.place.filter(|_| !hidden);
    let share = if place.is_some() { 0.6 } else { 1.0 };
    let name = line(ui, head, text::UI.weight(600.0), c.text, room * share);
    let place = place.map(|place| {
        let room = room - name.width() - GAP;
        line(ui, place, text::META, c.muted, room)
    });

    let quote = message
        .reply
        .as_ref()
        .filter(|_| !hidden)
        .and_then(|reply| quote(ui, reply, reading, width - 10.0));
    let mentions = Mentions {
        names: reading.names,
        roles: reading.roles,
        channels: reading.channels,
        me: Some(reading.me),
        everyone: message.mention_everyone,
        mentions: &message.mentions,
        mention_roles: &message.mention_roles,
        replied: message
            .reply
            .as_ref()
            .and_then(|r| r.author.as_ref())
            .map(|a| a.id),
        own: reading.own,
        spoilers_shown: reading.spoilers_shown,
    };
    let laid = (!hidden).then(|| {
        let blocks = content::blocks_of(message);
        content::layout_hit(ui, &blocks, width, &mentions, look.marks)
    });
    let veiled = hidden.then(|| {
        let words = gelabber_i18n::servers::content_notice_hidden();
        Block::wrapped(ui, words, text::UI.weight(400.0), c.muted, width)
    });
    let around = attachments::Around {
        spoilers_shown: reading.spoilers_shown,
        small: true,
        ..Default::default()
    };
    let shown = if hidden {
        &[][..]
    } else {
        &message.attachments
    };
    let files = attachments::layout(ui, reading.images, reading.call, shown, width, around);
    let gif = message.gif.as_ref().filter(|_| !hidden).map(|gif| {
        let size = attachments::gif_box(gif);
        let fits = (GIF_HEIGHT / size.y).min(width / size.x).min(1.0);
        (gif, size * fits)
    });
    let note = look.note.map(|(words, due)| {
        let (style, color) = if due {
            (text::META.weight(600.0), c.text)
        } else {
            (text::META, c.muted)
        };
        line(ui, words, style, color, width - 18.0)
    });

    let quote_h = quote.as_ref().map_or(0.0, |q| q.height() + 2.0);
    let text_full = laid
        .as_ref()
        .map_or(0.0, |l| l.margin_top + l.height + l.margin_bottom);
    let text_h = text_full.min(TALLEST);
    let veiled_h = veiled.as_ref().map_or(0.0, |v| v.height() + 2.0);
    let files_h = files.as_ref().map_or(0.0, |f| f.height + 4.0);
    let gif_h = gif.as_ref().map_or(0.0, |(_, size)| size.y + 4.0);
    let note_h = note.as_ref().map_or(0.0, |n| n.height() + 4.0);
    let inner = name.height() + quote_h + text_h + veiled_h + files_h + gif_h + note_h;
    let height = inner.max(FACE) + 2.0 * PAD.y;
    let (rect, _) = ui.allocate_exact_size(vec2(full, height), Sense::hover());

    let said = if hidden {
        gelabber_i18n::servers::content_notice_hidden().to_owned()
    } else {
        reading.line(message)
    };
    let author = bot_label::spoken(message.author.shown_name(), message.author.kind());
    let label = match look.place {
        Some(place) if hidden => format!("{place}, {when}: {said}"),
        Some(place) => texts::search_hit_label_in(&author, place, &said),
        None => texts::search_hit_label(&author, &said),
    };
    let stop = Stop {
        list: rows.of,
        channel: message.channel_id,
        message: message.id,
    };
    let mut pressed = Pressed::default();
    let (lit, on, response) = rows.row(ui, stop, rect, &label);
    if response.clicked() {
        rows.pressed = Some(stop);
    }
    // One out of view keeps its place in the order and nothing else.
    if !ui.is_rect_visible(rect.expand2(vec2(0.0, rect.height()))) {
        return pressed;
    }
    let ground = Ground::new(ui, rows, rect, stop, (lit, on), response.id);

    let face = Rect::from_min_size(rect.min + PAD, Vec2::splat(FACE));
    if hidden {
        crate::icons::paint_centered(ui.painter(), Icon::EyeOff, face, 16.0, c.muted);
    } else {
        Avatar::new(Some(message.author.id), message.author.shown_name())
            .image(message.author.avatar_url.as_deref(), reading.images)
            .paint(ui, face);
    }
    let x = rect.left() + left;
    let mut y = rect.top() + PAD.y;
    let mid = y + name.height() / 2.0;
    name.paint(ui.painter(), pos2(x, y));
    if let Some(bot) = &bot {
        bot.paint(ui, pos2(x + name.width(), mid));
    }
    let mut end = x + name.width() + bot_w + GAP;
    if let Some(place) = &place {
        place.paint(ui.painter(), pos2(end, mid - place.height() / 2.0));
        end += place.width() + GAP;
    }
    stamp.paint(ui.painter(), pos2(end, mid - stamp.height() / 2.0));
    y += name.height();
    if let Some(quote) = &quote {
        let bar = Rect::from_min_size(pos2(x, y + 2.0), vec2(2.0, quote.height() - 3.0));
        ui.painter().rect_filled(bar, 1.0, c.border_strong);
        quote.paint(ui.painter(), pos2(x + 10.0, y));
        y += quote_h;
    }
    if let Some(laid) = &laid {
        let clip = Rect::from_min_size(pos2(x, y), vec2(width, text_h));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(clip));
        if text_full > text_h {
            child.set_clip_rect(clip.intersect(ui.clip_rect()));
        }
        let id = response.id.with("text");
        let at = pos2(x, y + laid.margin_top);
        let painted = laid.paint(&mut child, at, id, false, None);
        // The text can be marked, so it lies over the row.
        if painted.text.is_some_and(|text| text.clicked()) {
            rows.pressed = Some(stop);
        }
        if text_full > text_h {
            fade(ui, clip, ground.color);
        }
        y += text_h;
    }
    if let Some(veiled) = &veiled {
        veiled.paint(ui.painter(), pos2(x, y + 2.0));
        y += veiled_h;
    }
    if let Some(files) = &files {
        let id = response.id.with("files");
        let at = pos2(x, y + 4.0);
        pressed.media = files.paint(ui, reading.images, at, id, &mut None);
        y += files_h;
    }
    if let Some((gif, size)) = gif {
        let still = gif.still.as_deref().unwrap_or(&gif.url);
        let still = reading.http.gif_media_url(still);
        let at = Rect::from_min_size(pos2(x, y + 4.0), size);
        let id = response.id.with("gif");
        attachments::paint_gif(ui, reading.images, gif, &still, message.id, at, id);
        y += gif_h;
    }
    if let Some((note, (words, _))) = note.as_ref().zip(look.note) {
        let at = pos2(x + 18.0, y + 4.0);
        let clock = pos2(x, at.y + (note.height() - 14.0) / 2.0);
        crate::icons::paint(ui.painter(), Icon::Clock, clock, 14.0, c.muted);
        note.paint(ui.painter(), at);
        let said = Rect::from_min_size(at, note.size());
        let said = ui.interact(said, response.id.with("note"), Sense::hover());
        announce(&said, egui::Role::Label, words);
    }

    pressed.action = ground.actions(ui, rows, look.actions, look.busy);
    ground.ring(ui, &response);
    pressed
}

#[cfg(test)]
pub(crate) mod testing {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    use crate::app::testkit::{press_at, wait_until, wait_until_idle};

    type Harness<'a> = egui_kittest::Harness<'a, crate::setup::Launcher>;

    /// The rows of small messages, top to bottom, by their accessible names.
    pub fn rows(h: &Harness<'_>) -> Vec<String> {
        h.query_all_by_role(Role::Button)
            .filter_map(|n| n.accesskit_node().label())
            .filter(|label| label.starts_with("Zur Nachricht von"))
            .collect()
    }

    fn row(h: &Harness<'_>, words: &str) -> Option<egui::Rect> {
        h.query_all_by_role(Role::Button)
            .find(|n| {
                n.accesskit_node()
                    .label()
                    .is_some_and(|l| l.contains(words))
            })
            .map(|n| n.rect())
    }

    /// Lays the pointer on the row whose name contains `words`.
    pub fn point(h: &mut Harness<'_>, words: &str) {
        wait_until(h, words, |h| row(h, words).is_some());
        wait_until_idle(h);
        let at = row(h, words).expect("the row");
        h.hover_at(egui::pos2(at.left() + 4.0, at.center().y));
        h.run_steps(2);
    }

    /// Presses that row.
    pub fn press(h: &mut Harness<'_>, words: &str) {
        point(h, words);
        let at = row(h, words).expect("the row");
        press_at(h, egui::pos2(at.left() + 4.0, at.center().y));
        h.run_steps(2);
    }

    /// Presses `action` of that row, which shows with the pointer on it.
    pub fn act(h: &mut Harness<'_>, words: &str, action: &str) {
        point(h, words);
        let at = h.get_by_role_and_label(Role::Button, action).rect();
        press_at(h, at.center());
        h.run_steps(2);
    }
}
