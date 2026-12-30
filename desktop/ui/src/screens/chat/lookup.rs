//! What a conversation holds, looked up beside it: one field to search,
//! then everything, the pins, pictures, files and links. The chat follows:
//! what the pointer or the arrow keys are on shows there at once, and Esc
//! goes back to where the reader was.

use std::collections::HashSet;

use egui::{Align2, Color32, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind};
use egui::{Ui, Vec2, pos2, vec2};
use gelabber_client::store::SharedRead;
use gelabber_client::{Client, Message, OpState, Shared, SharedFile, SharedKind, SharedLink};
use gelabber_i18n::{chat as texts, common};
use uuid::Uuid;

use super::attachments::{self, Around, MediaAction, Sender};
use super::content::ContentAction;
use super::mentions::Member;
use super::place::Place as Spot;
use super::row::RowAction;
use super::search::{self, Kinds, SearchState};
use super::small_row::{self, Look, Reading, Rows, Stop};
use super::topic::{self, Topic};
use super::{pane, search_field, time};
use crate::icons::{self, Icon};
use crate::screens::layout;
use crate::text::{self, Block, TextStyle, line as one_line};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{self, Button, IconButton, announce, skeleton};

const TILE_MIN: f32 = 88.0;
const TILE_GAP: f32 = space::S1_5;
/// What the lists keep free at their sides.
const INSET: f32 = space::S3;
/// So many of a kind stand in the overview.
const FEW: usize = 3;
const NAME: TextStyle = text::UI.weight(600.0);
/// The pointer rests this long on a row before the chat goes there: on its
/// way across it moves nothing.
const REST: f64 = 0.08;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    All,
    Pins,
    Media,
    Files,
    Links,
}

impl Tab {
    const ORDER: [Self; 5] = [Self::All, Self::Pins, Self::Media, Self::Files, Self::Links];

    fn label(self) -> &'static str {
        match self {
            Self::All => texts::lookup_all(),
            Self::Pins => texts::details_pins(),
            Self::Media => texts::details_media(),
            Self::Files => texts::details_files(),
            Self::Links => texts::details_links(),
        }
    }

    fn shared(self) -> Option<SharedKind> {
        match self {
            Self::All | Self::Pins => None,
            Self::Media => Some(SharedKind::Media),
            Self::Files => Some(SharedKind::Files),
            Self::Links => Some(SharedKind::Links),
        }
    }

    fn kinds(self) -> Kinds {
        match self {
            Self::All | Self::Pins => Kinds::All,
            Self::Media => Kinds::Media,
            Self::Files => Kinds::Files,
            Self::Links => Kinds::Links,
        }
    }
}

/// The look-up of a conversation while it is open.
#[derive(Default)]
pub struct Lookup {
    pub search: SearchState,
    pub tab: Tab,
    /// Runs of blocked messages opened with "Anzeigen", by their first.
    unfolded: HashSet<Uuid>,
    /// The row the pointer or the arrows are on.
    pub at: Option<Uuid>,
    follow: bool,
    /// The rows of the last frame.
    order: Vec<Stop>,
    /// The pointer came to a row, and when.
    rests: Option<(Stop, f64)>,
    /// The field was used: its choices stay under it.
    used: bool,
    /// Where the reader was before the chat followed.
    pub origin: Option<Spot>,
    /// A view of its own made room for the chat at a hit.
    pub aside: bool,
    /// Open over the chat of a voice channel, which has no place beside it.
    pub inside: bool,
    /// It came along to another conversation.
    pub carried: bool,
}

impl Lookup {
    pub fn open(tab: Tab, focus: bool) -> Self {
        let mut lookup = Self {
            tab,
            used: focus,
            ..Self::default()
        };
        lookup.search.focus = focus;
        lookup
    }

    /// The field takes the keyboard, once nothing over the page has it.
    pub fn focus_field(&mut self) {
        (self.search.focus, self.used) = (true, true);
    }

    /// The rows start over: nothing is lit.
    fn renew(&mut self) {
        self.at = None;
        self.rests = None;
        self.order.clear();
    }
}

/// What the column is about.
pub struct Input<'a> {
    pub client: &'a Client,
    pub channel: Uuid,
    pub place: search::Place,
    pub reading: Reading<'a>,
    /// Whom a filter can name.
    pub people: &'a [Member],
    pub can_pin: bool,
    pub topic: Option<&'a Topic<'a>>,
}

pub enum Action {
    /// The pointer or the arrows are on this one; `held`: with a key held
    /// down.
    Look {
        stop: Stop,
        held: bool,
    },
    /// This one was pressed.
    Go(Stop),
    /// A post found by its title (GEL-272).
    OpenPost(Uuid),
    Unpin(Uuid),
    ReloadPins,
    /// As the same press on a message's row.
    Row(RowAction),
    Close,
}

/// Lists that were closed or left are not kept current.
pub fn settle(client: &Client, channel: Uuid, open: bool) {
    if client.with_state(|s| s.shared.keys().any(|(of, _)| !open || *of != channel)) {
        client.close_shared();
    }
}

fn list_id(channel: Uuid) -> Id {
    Id::unique(("gelabber-lookup", channel))
}

/// Draws the column into `rect`.
pub fn show(ui: &mut Ui, rect: Rect, lookup: &mut Lookup, input: &Input) -> Vec<Action> {
    let mut actions = Vec::new();
    let channel = input.channel;
    crate::gradient::paint_page(ui.painter(), rect);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = Vec2::ZERO;

    let field = search_field::id(channel);
    // Not in the frame of a click: egui takes the keyboard from whatever the
    // pointer is not on, in each of its passes.
    if lookup.search.focus && !widgets::modal::any_open(ui.ctx()) {
        if ui.input(|i| i.pointer.any_click()) {
            ui.ctx().request_repaint();
        } else {
            lookup.search.focus = false;
            search_field::enter(ui.ctx(), channel, &lookup.search);
        }
    }
    keys(ui, lookup, field, &mut actions);

    // The head: the way back where this is a view of its own, the field.
    let full = layout::right_full(ui.ctx());
    let top = rect.top() + (layout::HEADER_HEIGHT - control::MD) / 2.0;
    let left = if lookup.inside || full {
        let at = pos2(rect.left() + INSET, rect.top() + 10.0);
        let back = IconButton::new(Icon::Back, common::back())
            .id(field.with("back"))
            .at(Rect::from_min_size(at, Vec2::splat(control::SM)));
        if ui.add(back).clicked() {
            actions.push(Action::Close);
        }
        rect.left() + INSET + control::SM + space::S2
    } else {
        rect.left() + INSET
    };
    let width = rect.right() - INSET - left;
    let before = (lookup.search.text.clone(), lookup.search.marks.len());
    let at = pos2(left, top);
    let bottom = search_field::show(ui, at, width, channel, &mut lookup.search, input.people);
    lookup.used |= ui.memory(|m| m.has_focus(field)) || lookup.search.in_use();
    let mut y = bottom + space::S2;

    let picking = lookup.search.picking.is_some();
    let searches_only = input.place.here.holds_posts();
    if searches_only {
        lookup.tab = Tab::All;
    } else {
        let row = Rect::from_min_max(
            pos2(rect.left() + INSET, y),
            pos2(rect.right() - INSET, y + control::MD + 1.0),
        );
        let labels = Tab::ORDER.map(Tab::label);
        let current = Tab::ORDER.iter().position(|t| *t == lookup.tab);
        let mut tabs = ui.new_child(egui::UiBuilder::new().max_rect(row));
        let chosen = widgets::tabs::tabs(
            &mut tabs,
            ("lookup", channel),
            &labels,
            current.unwrap_or(0),
        );
        if let Some(chosen) = chosen {
            lookup.tab = Tab::ORDER[chosen];
            lookup.search.drop_picking();
            lookup.used = lookup.search.in_use();
            lookup.renew();
        }
        y = row.bottom();
    }
    let mut wide = false;
    if lookup.used {
        let row = Rect::from_min_max(
            pos2(rect.left() + space::S1, y + 2.0),
            pos2(rect.right() - space::S1, y + 2.0 + control::XS),
        );
        wide = search_field::choices(ui, row, &input.place, &mut lookup.search);
        y = row.bottom();
    }
    lookup.search.settle(input.people, lookup.tab.kinds());
    if before != (lookup.search.text.clone(), lookup.search.marks.len()) {
        lookup.renew();
    }

    let now = ui.input(|i| i.time);
    let searching = lookup.search.active(now);
    let body = Rect::from_min_max(pos2(rect.left(), y + 2.0), rect.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
    let shown = ("lookup-body", channel, lookup.tab, searching, picking);
    egui::ScrollArea::vertical()
        .id_salt(shown)
        .auto_shrink(false)
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(space::S2);
            if picking {
                let images = input.reading.images;
                search_field::pick(ui, images, channel, &mut lookup.search, input.people);
                return;
            }
            let follow = std::mem::take(&mut lookup.follow);
            let mut rows = Rows::new(list_id(channel), channel, lookup.at, follow);
            lists(
                ui,
                &mut rows,
                lookup,
                input,
                (searching, wide),
                &mut actions,
            );
            follow_focus(ui);
            finish(ui, rows, lookup, &mut actions);
            ui.add_space(space::S3);
        });
    actions
}

/// The body for the tab, or the hits.
fn lists(
    ui: &mut Ui,
    rows: &mut Rows,
    lookup: &mut Lookup,
    input: &Input,
    (searching, wide): (bool, bool),
    actions: &mut Vec<Action>,
) {
    let c = Theme::of(ui.ctx()).c;
    if searching && lookup.tab == Tab::Pins {
        pins(ui, rows, lookup, input, usize::MAX, actions);
        return;
    }
    if searching {
        let pressed = search::results(
            ui,
            rows,
            input.client,
            &input.place,
            &mut lookup.search,
            &input.reading,
            wide,
        );
        actions.extend(pressed.post.map(Action::OpenPost));
        actions.extend(pressed.media.map(|m| Action::Row(RowAction::Media(m))));
        return;
    }
    if let Some(kind) = lookup.tab.shared() {
        shared(ui, rows, lookup, input, kind, usize::MAX, actions);
        return;
    }
    if lookup.tab == Tab::Pins {
        pins(ui, rows, lookup, input, usize::MAX, actions);
        return;
    }
    if let Some(topic) = input.topic {
        let action = topic::inline(ui, topic, INSET);
        actions.extend(action.map(|a| Action::Row(RowAction::Content(topic.channel, a))));
    }
    if input.place.here.holds_posts() {
        return;
    }
    let mut any = input.topic.is_some();
    let mut loading = false;
    for tab in [Tab::Pins, Tab::Media, Tab::Files, Tab::Links] {
        let few = if tab == Tab::Media { 2 * FEW } else { FEW };
        let (count, more, loaded) = held(input, tab);
        loading |= !loaded;
        if count == 0 {
            continue;
        }
        any = true;
        ui.add_space(space::S2);
        if heading(ui, tab, count > few || more, c.muted) {
            lookup.tab = tab;
            lookup.renew();
        }
        match tab.shared() {
            Some(kind) => shared(ui, rows, lookup, input, kind, few, actions),
            None => pins(ui, rows, lookup, input, few, actions),
        }
    }
    if loading {
        self::loading(ui, list_id(input.channel).with("all"));
    } else if !any {
        note(ui, texts::lookup_empty());
    }
}

/// How many entries `tab` has here, whether there are more to read, and
/// whether it was read at all.
fn held(input: &Input, tab: Tab) -> (usize, bool, bool) {
    let (client, channel) = (input.client, input.channel);
    let Some(kind) = tab.shared() else {
        return client.with_state(|s| {
            let pins = s.pins.get(&channel);
            let failed = matches!(s.op(&format!("pins:{channel}")), Some(OpState::Failed(_)));
            let count = pins.map_or(0, |list| list.pins.len());
            (count, false, pins.is_some() || failed)
        });
    };
    read(client, channel, kind);
    client.with_state(|s| {
        s.shared
            .get(&(channel, kind))
            .map_or((0, false, false), |list| {
                let loaded = list.loaded() || list.failed.is_some();
                (list.entries.len(), list.has_more(), loaded)
            })
    })
}

fn read(client: &Client, channel: Uuid, kind: SharedKind) {
    if !client.with_state(|s| s.shared.contains_key(&(channel, kind))) {
        client.read_shared(channel, kind, SharedRead::Shown);
    }
}

/// The name of a part of the overview; pressed, its tab opens.
fn heading(ui: &mut Ui, tab: Tab, more: bool, color: Color32) -> bool {
    let size = vec2(ui.available_width(), control::XS);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let name = Block::single(ui, tab.label(), text::GROUP, color);
    let at = pos2(row.left() + INSET, row.center().y - name.height() / 2.0);
    name.paint(ui.painter(), at);
    let id = Id::unique(("gelabber-lookup-part", tab));
    let said = ui.interact(Rect::from_min_size(at, name.size()), id, Sense::hover());
    announce(&said, egui::Role::Heading, tab.label());
    if !more {
        return false;
    }
    let all = Button::new(texts::lookup_show_all())
        .ghost()
        .height(control::XS);
    let width = all.natural_width(ui);
    let spot = Rect::from_min_size(
        pos2(row.right() - space::S1 - width, row.top()),
        vec2(width, control::XS),
    );
    ui.push_id(id.with("all"), |ui| ui.put(spot, all))
        .inner
        .clicked()
}

/// ↑ and ↓ go from row to row, from the field too, and Enter goes to the
/// lit one; Esc closes.
fn keys(ui: &Ui, lookup: &mut Lookup, field: Id, actions: &mut Vec<Action>) {
    if lookup.search.picking.is_some() || lookup.order.is_empty() {
        return;
    }
    let list = list_id_of(&lookup.order);
    let Some(focused) = ui.memory(|m| m.focused()) else {
        return;
    };
    let row = |stop: &Stop| Rows::id(list, stop.message) == focused;
    let on_row = lookup.order.iter().position(row);
    if focused != field && on_row.is_none() {
        return;
    }
    let held = ui.input(|i| {
        let mut events = i.events.iter();
        events.any(|e| matches!(e, egui::Event::Key { repeat: true, .. }))
    });
    let take = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let (down, up) = (take(Key::ArrowDown), take(Key::ArrowUp));
    let lit = lookup.at;
    let at = on_row.or_else(|| lookup.order.iter().position(|s| Some(s.message) == lit));
    let last = lookup.order.len() - 1;
    let next = match (down, up, at) {
        (true, _, None) => Some(0),
        (true, _, Some(n)) => Some((n + 1).min(last)),
        (_, true, Some(0)) if on_row.is_some() => {
            ui.memory_mut(|m| m.request_focus(field));
            None
        }
        (_, true, Some(n)) => Some(n.saturating_sub(1)),
        _ => None,
    };
    if let Some(next) = next {
        let stop = lookup.order[next];
        lookup.at = Some(stop.message);
        (lookup.follow, lookup.rests) = (true, None);
        if on_row.is_some() {
            ui.memory_mut(|m| m.request_focus(Rows::id(list, stop.message)));
        }
        widgets::set_keyboard_focus(ui.ctx(), true);
        actions.push(Action::Look { stop, held });
    }
    if focused == field
        && let Some(stop) = at.map(|n| lookup.order[n])
        && ui.input_mut(|i| super::consume_plain(i, Key::Enter))
    {
        actions.push(Action::Go(stop));
    }
}

fn list_id_of(order: &[Stop]) -> Id {
    list_id(order.first().map_or(Uuid::nil(), |stop| stop.list))
}

/// What the frame's rows were asked for.
fn finish(ui: &Ui, rows: Rows, lookup: &mut Lookup, actions: &mut Vec<Action>) {
    let now = ui.input(|i| i.time);
    let mut look = |lookup: &mut Lookup, stop: Stop| {
        lookup.at = Some(stop.message);
        actions.push(Action::Look { stop, held: false });
    };
    if let Some(stop) = rows.pointed {
        if lookup.at == Some(stop.message) {
            lookup.rests = None;
        } else if lookup.rests.is_none_or(|(at, _)| at != stop) {
            lookup.rests = Some((stop, now));
        }
    }
    if let Some((stop, since)) = lookup.rests {
        let left = REST - (now - since);
        if left <= 0.0 {
            lookup.rests = None;
            look(lookup, stop);
        } else {
            let left = std::time::Duration::from_secs_f64(left);
            ui.ctx().request_repaint_after(left);
        }
    }
    // Tab went to a row: the chat follows as for the arrows.
    let focused = ui.memory(|m| m.focused());
    let list = rows.order.iter();
    if widgets::keyboard_focus(ui.ctx())
        && let Some(stop) = { list }.find(|s| focused == Some(Rows::id(list_id(s.list), s.message)))
        && lookup.at != Some(stop.message)
    {
        look(lookup, *stop);
    }
    if let Some(stop) = rows.pressed {
        lookup.at = Some(stop.message);
        lookup.rests = None;
        actions.push(Action::Go(stop));
    }
    if lookup
        .at
        .is_some_and(|at| rows.order.iter().all(|s| s.message != at))
    {
        lookup.at = None;
    }
    lookup.order = rows.order;
}

/// What Tab moved to, scrolled into view.
fn follow_focus(ui: &Ui) {
    let focused = ui.memory(|m| m.focused());
    let Some(focused) = focused.and_then(|id| ui.ctx().read_response(id)) else {
        return;
    };
    if focused.gained_focus()
        && focused.layer_id == ui.layer_id()
        && focused.interact_rect != focused.rect
        && focused.rect.x_range().intersects(ui.clip_rect().x_range())
    {
        ui.scroll_to_rect(focused.rect, None);
    }
}

/// The pins, `few` of them, those the search finds while one runs.
fn pins(
    ui: &mut Ui,
    rows: &mut Rows,
    lookup: &mut Lookup,
    input: &Input,
    few: usize,
    actions: &mut Vec<Action>,
) {
    let (client, channel) = (input.client, input.channel);
    let (list, failed) = client.with_state(|s| {
        let op = s.op(&format!("pins:{channel}"));
        let failed = matches!(op, Some(OpState::Failed(_)));
        (s.pins.get(&channel).cloned(), failed)
    });
    let Some(list) = list else {
        if !failed {
            loading(ui, list_id(channel).with("pins"));
        } else if reload(ui, texts::pins_failed()) {
            actions.push(Action::ReloadPins);
        }
        return;
    };
    if list.unseen && lookup.tab == Tab::Pins {
        client.mark_pins_seen(channel);
    }
    let wanted = lookup.search.wanted();
    let searching = lookup.search.in_use();
    let found: Vec<&Message> = list
        .pins
        .iter()
        .map(|pin| &pin.message)
        .filter(|message| !searching || wanted.finds(message))
        .take(few)
        .collect();
    if found.is_empty() {
        let none = if searching {
            texts::search_none()
        } else {
            texts::pins_none()
        };
        note(ui, none);
    }
    let blocked: Vec<(Uuid, bool)> = client.with_state(|s| {
        let blocked = |m: &&Message| (m.id, s.blocks_user(m.author.id));
        found.iter().map(blocked).collect()
    });
    let folds = if input.place.fold {
        pane::folds(blocked.into_iter(), &lookup.unfolded)
    } else {
        vec![None; found.len()]
    };
    let unpin = [(Icon::Close, texts::pins_unpin())];
    for (message, fold) in found.into_iter().zip(folds) {
        if folded(ui, fold, message.id, &mut lookup.unfolded) {
            continue;
        }
        let look = Look {
            actions: if input.can_pin { &unpin } else { &[] },
            ..Look::default()
        };
        let pressed = small_row::show(ui, rows, message, &input.reading, &look);
        if pressed.action.is_some() {
            actions.push(Action::Unpin(message.id));
        }
        actions.extend(pressed.media.map(|m| Action::Row(RowAction::Media(m))));
    }
}

/// Whether `message` is in a folded run: its first row is the line that says
/// so, with "Anzeigen".
pub(super) fn folded(
    ui: &mut Ui,
    fold: Option<pane::Fold>,
    message: Uuid,
    unfolded: &mut HashSet<Uuid>,
) -> bool {
    if let Some(pane::Fold::First(count)) = fold {
        let size = vec2(ui.available_width(), pane::FOLD + 8.0);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        if pane::paint_fold(ui, row.min + vec2(INSET, 4.0), count).clicked() {
            unfolded.insert(message);
        }
    }
    fold.is_some()
}

/// What failed, over "Erneut laden": whether that was pressed.
pub(crate) fn reload(ui: &mut Ui, text: &str) -> bool {
    note(ui, text);
    ui.horizontal(|ui| {
        ui.add_space(INSET);
        ui.add(Button::new(texts::list_reload()).small())
    })
    .inner
    .clicked()
}

/// One quiet line in the place of a list.
pub(crate) fn note(ui: &mut Ui, text: &str) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let block = Block::wrapped(
        ui,
        text,
        text::UI.weight(400.0),
        c.muted,
        width - 2.0 * INSET,
    );
    let size = vec2(width, block.height() + 2.0 * space::S1_5);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    announce(&response, egui::Role::Status, text);
    block.paint(ui.painter(), rect.min + vec2(INSET, space::S1_5));
}

/// Rows to come, once they take their time.
pub(crate) fn loading(ui: &mut Ui, key: Id) {
    let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 120.0));
    let share = skeleton::appear(ui, rect, key);
    if share > 0.0 {
        let inner = rect.shrink2(vec2(INSET, space::S2));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        child.multiply_opacity(share);
        skeleton::shapes(&mut child, 3);
    }
    ui.allocate_rect(rect, Sense::hover());
}

/// One list, `few` of it, read on as its end comes near.
fn shared(
    ui: &mut Ui,
    rows: &mut Rows,
    lookup: &mut Lookup,
    input: &Input,
    kind: SharedKind,
    few: usize,
    actions: &mut Vec<Action>,
) {
    let (client, channel) = (input.client, input.channel);
    read(client, channel, kind);
    let Some((entries, loaded, busy, failed, has_more)) = client.with_state(|s| {
        let list = s.shared.get(&(channel, kind))?;
        let entries = list.entries.clone();
        let more = list.has_more();
        Some((entries, list.loaded(), list.loading, list.failed, more))
    }) else {
        return;
    };
    let shown = &entries[..entries.len().min(few)];
    // A message's entries fold together and count once.
    let messages: Vec<&[Shared]> = shown.chunk_by(|a, b| a.message() == b.message()).collect();
    let folds = if input.place.fold {
        client.with_state(|s| {
            let rows = messages.iter().map(|of| {
                let blocked = s.blocks_user(of[0].author().id);
                (of[0].message(), blocked)
            });
            pane::folds(rows, &lookup.unfolded)
        })
    } else {
        vec![None; messages.len()]
    };
    // Runs of messages shown, with the folded ones between them.
    let mut at = 0;
    while at < messages.len() {
        let message = messages[at][0].message();
        if folded(ui, folds[at], message, &mut lookup.unfolded) {
            at += 1;
            continue;
        }
        let run = folds[at..].iter().take_while(|fold| fold.is_none()).count();
        let shown = &messages[at..at + run];
        at += run;
        if kind == SharedKind::Media {
            grid(ui, rows, shown, input, actions);
        } else {
            for entry in shown.iter().copied().flatten() {
                match entry {
                    Shared::File(file) => file_row(ui, rows, file, input, actions),
                    Shared::Link(link) => link_row(ui, rows, link, input, actions),
                }
            }
        }
    }
    if few < usize::MAX {
        return;
    }
    if let Some(read) = failed {
        if reload(ui, texts::details_failed()) {
            client.read_shared(channel, kind, read);
        }
    } else if !loaded || busy == Some(SharedRead::Next) {
        loading(ui, list_id(channel).with(kind));
    } else if has_more {
        let ahead = ui.clip_rect().bottom() + pane::PAGE_AHEAD;
        if busy.is_none() && ui.cursor().top() < ahead {
            client.read_shared(channel, kind, SharedRead::Next);
        }
    } else if entries.is_empty() {
        note(
            ui,
            match kind {
                SharedKind::Media => texts::details_no_media(),
                SharedKind::Files => texts::details_no_files(),
                SharedKind::Links => texts::details_no_links(),
            },
        );
    }
}

/// On screen, or the row before or after: Tab reaches it.
fn near(ui: &Ui, row: Rect) -> bool {
    ui.is_rect_visible(row.expand2(vec2(0.0, row.height())))
}

fn stop_of(input: &Input, channel: Uuid, message: Uuid) -> Stop {
    Stop {
        list: input.channel,
        channel,
        message,
    }
}

/// The pictures and videos as small squares, as many in a row as have
/// [`TILE_MIN`]. The one the pointer is on shows in the chat; pressed, it
/// opens large.
fn grid(
    ui: &mut Ui,
    rows: &mut Rows,
    messages: &[&[Shared]],
    input: &Input,
    actions: &mut Vec<Action>,
) {
    let files: Vec<(&SharedFile, &[Shared])> = messages
        .iter()
        .flat_map(|of| of.iter().map(move |entry| (entry, *of)))
        .filter_map(|(entry, of)| match entry {
            Shared::File(file) => Some((file, of)),
            Shared::Link(_) => None,
        })
        .collect();
    let theme = Theme::of(ui.ctx());
    let room = ui.available_width() - 2.0 * INSET;
    let columns = (((room + TILE_GAP) / (TILE_MIN + TILE_GAP)).floor() as usize).max(1);
    let side = (room - TILE_GAP * (columns - 1) as f32) / columns as f32;
    for line in files.chunks(columns) {
        let size = vec2(ui.available_width(), side + TILE_GAP);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        for (n, (file, of)) in line.iter().enumerate() {
            let left = row.left() + INSET + n as f32 * (side + TILE_GAP);
            let at = Rect::from_min_size(pos2(left, row.top()), Vec2::splat(side));
            let stop = stop_of(input, file.channel_id, file.message_id);
            let (lit, _) = rows.place(ui, stop, at);
            // Only what is on screen or next loads its picture.
            if !near(ui, row) {
                continue;
            }
            let pressed = ui.push_id(file.attachment.id, |ui| tile(ui, at, file, of, input));
            actions.extend(pressed.inner.map(media(file)));
            if lit {
                let ring = Stroke::new(2.0, theme.c.text);
                let around = at.expand(2.0);
                let round = corner(theme.radius.sm);
                ui.painter()
                    .rect_stroke(around, round, ring, StrokeKind::Inside);
            }
        }
    }
}

/// What was pressed at `file`, with its message for the viewer's bar.
fn media(file: &SharedFile) -> impl FnOnce(MediaAction) -> Action {
    let from = Sender::new(
        file.channel_id,
        file.message_id,
        &file.author,
        file.created_at,
    );
    |action| Action::Row(RowAction::Media(action.sent(from)))
}

/// A picture, which opens with the others of its message `of`; or a video,
/// which is a download, as the app plays none.
fn tile(
    ui: &mut Ui,
    rect: Rect,
    file: &SharedFile,
    of: &[Shared],
    input: &Input,
) -> Option<MediaAction> {
    let file = &file.attachment;
    let (images, spoilers) = (input.reading.images, input.reading.spoilers_shown);
    let id = Id::unique(("gelabber-lookup-tile", file.id));
    if attachments::is_image(&file.content_type) {
        let pictures: Vec<_> = of
            .iter()
            .filter_map(|entry| match entry {
                Shared::File(other) => Some(&other.attachment),
                Shared::Link(_) => None,
            })
            .filter(|other| attachments::is_image(&other.content_type))
            .collect();
        let tile = attachments::tile(ui, file, &pictures, rect.size(), spoilers);
        return tile.paint(ui, images, rect.min, id, &mut None);
    }
    if attachments::covered(ui.ctx(), file, spoilers) {
        attachments::paint_cover(ui, images, file, rect, id, &[file.id]);
        return None;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let size = attachments::format_size(file.size);
    let label = format!("{} {size}", file.filename);
    announce(&response, egui::Role::Link, &label);
    let response = response.on_hover_text(&file.filename);
    let fill = if response.hovered() { c.hover } else { c.panel };
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), fill);
    let note = if attachments::download_started(ui.ctx(), file.id) {
        texts::attachment_download_started()
    } else {
        &size
    };
    let note = one_line(ui, note, text::TIME, c.muted, rect.width() - 8.0);
    let top = rect.center().y - (20.0 + 6.0 + note.height()) / 2.0;
    let icon = Align2::CENTER_TOP.anchor_size(pos2(rect.center().x, top), Vec2::splat(20.0));
    icons::paint(ui.painter(), Icon::Play, icon.min, 20.0, c.muted);
    let at = pos2(rect.center().x - note.width() / 2.0, top + 26.0);
    note.paint(ui.painter(), at);
    if response.has_focus() && widgets::keyboard_focus(ui.ctx()) {
        widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    (response.clicked() && attachments::start_download(ui.ctx(), file.id))
        .then(|| MediaAction::download(file))
}

/// Who sent it and when, in one quiet line.
fn sender(
    ui: &Ui,
    entry: (&gelabber_client::Author, gelabber_client::Timestamp),
    input: &Input,
    room: f32,
) -> Block {
    let c = Theme::of(ui.ctx()).c;
    let (author, sent) = entry;
    let when = time::format_when(sent, input.reading.now);
    let name = crate::bot_label::spoken(author.shown_name(), author.kind());
    one_line(ui, &format!("{name}, {when}"), text::META, c.muted, room)
}

fn file_row(
    ui: &mut Ui,
    rows: &mut Rows,
    file: &SharedFile,
    input: &Input,
    actions: &mut Vec<Action>,
) {
    let room = ui.available_width() - 2.0 * INSET;
    let around = Around {
        spoilers_shown: input.reading.spoilers_shown,
        small: true,
        ..Default::default()
    };
    let files = std::slice::from_ref(&file.attachment);
    let (images, call) = (input.reading.images, input.reading.call);
    let Some(laid) = attachments::layout(ui, images, call, files, room, around) else {
        return;
    };
    let by = sender(ui, (&file.author, file.created_at), input, room);
    let height = laid.height + space::S1 + by.height();
    let stop = stop_of(input, file.channel_id, file.message_id);
    let label = texts::search_hit_label(file.author.shown_name(), &file.attachment.filename);
    let Some(small_row::Plate { at, .. }) = small_row::plate(ui, rows, stop, height, &label) else {
        return;
    };
    let id = Id::unique(("gelabber-lookup-file", file.attachment.id));
    let pressed = laid.paint(ui, images, at.min, id, &mut None);
    actions.extend(pressed.map(media(file)));
    by.paint(ui.painter(), pos2(at.left(), at.bottom() - by.height()));
}

/// The title over the address, or the address alone. The title opens the
/// page, the row the message.
fn link_row(
    ui: &mut Ui,
    rows: &mut Rows,
    link: &SharedLink,
    input: &Input,
    actions: &mut Vec<Action>,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let room = ui.available_width() - 2.0 * INSET;
    let covered = link.spoiler
        && !input.reading.spoilers_shown
        && attachments::link_covered(ui.ctx(), link.message_id, &link.url);
    let name = link.title.as_deref().unwrap_or(&link.url);
    let title = one_line(ui, name, NAME, c.text, room);
    let address = link
        .title
        .is_some()
        .then(|| one_line(ui, &link.url, text::META, c.muted, room));
    let by = sender(ui, (&link.author, link.created_at), input, room);
    let words = title.height() + address.as_ref().map_or(0.0, Block::height);
    let top = if covered { attachments::FILE_H } else { words };
    let height = top + 2.0 + by.height();
    let stop = stop_of(input, input.channel, link.message_id);
    let said = if covered { "" } else { name };
    let label = texts::search_hit_label(link.author.shown_name(), said);
    let Some(small_row::Plate { at, .. }) = small_row::plate(ui, rows, stop, height, &label) else {
        return;
    };
    by.paint(ui.painter(), pos2(at.left(), at.bottom() - by.height()));
    if covered {
        attachments::paint_covered_link(ui, at.min, link.message_id, &link.url);
        return;
    }
    title.paint(ui.painter(), at.min);
    if let Some(address) = &address {
        address.paint(ui.painter(), at.min + vec2(0.0, title.height()));
    }
    let id = Id::unique(("gelabber-lookup-link", link.message_id, &link.url));
    let spot = Rect::from_min_size(at.min, title.size());
    let response = ui
        .interact(spot, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    announce(&response, egui::Role::Link, name);
    if response.hovered() {
        let (left, right) = (at.left(), at.left() + title.width());
        widgets::link::underline(ui.painter(), NAME, at.top(), left, right, c.text);
    }
    if response.has_focus() && widgets::keyboard_focus(ui.ctx()) {
        widgets::focus_ring(ui.painter(), spot, theme.radius.xs, &theme);
    }
    if response.clicked() {
        let open = ContentAction::OpenLink(link.url.clone());
        actions.push(Action::Row(RowAction::Content(link.message_id, open)));
    }
}

/// The narrow bar over a hit where the look-up is a view of its own, in the
/// header's place: back to the hits, or out to the chat.
pub fn bar(ui: &mut Ui, page: Rect, hits: bool) -> Option<Back> {
    let theme = Theme::of(ui.ctx());
    let strip = Rect::from_min_size(page.min, vec2(page.width(), layout::HEADER_HEIGHT));
    crate::gradient::paint_page(ui.painter(), strip);
    widgets::rule_h(
        ui.painter(),
        theme.c.border,
        strip.x_range(),
        strip.bottom() - 1.0,
    );
    let label = if hits {
        texts::context_back_to_results()
    } else {
        texts::lookup_back()
    };
    let mid = strip.center().y;
    let button = |label| Button::new(label).ghost().small();
    let (to_hits, to_chat) = (button(label), button(texts::pane_back_to_chat()));
    let left = strip.left() + layout::HEADER_LEAD + 12.0;
    let right = strip.right() - space::S2;
    let (first, second) = (to_hits.natural_width(ui), to_chat.natural_width(ui));
    let at = |x: f32, width: f32| {
        Rect::from_min_size(pos2(x, mid - control::SM / 2.0), vec2(width, control::SM))
    };
    let mut back = None;
    if ui.put(at(left, first), to_hits).clicked() {
        back = Some(Back::Hits);
    }
    let out = if left + first + space::S2 + second <= right {
        ui.put(at(right - second, second), to_chat)
    } else {
        let close = IconButton::new(Icon::Close, texts::pane_back_to_chat());
        ui.add(close.at(at(right - control::SM, control::SM)))
    };
    if out.clicked() {
        back = Some(Back::Chat);
    }
    back
}

/// What [`bar`] was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Hits,
    Chat,
}
