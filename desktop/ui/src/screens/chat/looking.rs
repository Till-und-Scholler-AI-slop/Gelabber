//! How a conversation and its look-up go together: where the column stands,
//! and how the chat follows what is looked at in it. The first look keeps
//! where the reader was; Esc goes back there, a press stays.

use egui::{Rect, Ui};
use gelabber_client::Client;
use uuid::Uuid;

use super::actions::{here, restore};
use super::context::ContextState;
use super::lookup::{self, Action, Lookup, Tab};
use super::pane::ListAction;
use super::row::RowAction;
use super::small_row::Stop;
use super::{ChatState, Conversation, header, search_field};
use crate::app::AppCtx;
use crate::screens::layout::{self, Right};
use crate::screens::shell::overlays::shortcut_sheet::{self, Row};
use crate::widgets::skeleton;

/// With the arrow key held down, the server is only asked for the row it
/// stops at.
const HELD: f64 = 0.12;

/// A message on its way from the server with those around it. What stands
/// in the chat stays until then.
pub(super) struct Arriving {
    view: ContextState,
    /// Asked for from this moment on.
    from: f64,
    /// The conversation opens with it: nothing stands there yet.
    pub opens: bool,
}

impl Arriving {
    pub fn new(view: ContextState, from: f64, opens: bool) -> Self {
        Self { view, from, opens }
    }
}

/// Where the look-up is drawn.
#[derive(Clone, Copy)]
pub(super) struct Where {
    pub rect: Rect,
    /// In the chat's place, not beside it.
    pub over: bool,
}

pub(super) fn is_open(ctx: &egui::Context, chat: &ChatState, conv: &Conversation) -> bool {
    match conv.voice_chat {
        Some(_) => {
            let lookup = chat.lookups.get(&conv.channel);
            lookup.is_some_and(|l| l.inside && !l.aside)
        }
        None => layout::asked(ctx) == Some(Right::Lookup(conv.channel)),
    }
}

/// Where it is in this frame; also on its way out.
pub(super) fn place(
    ctx: &egui::Context,
    chat: &mut ChatState,
    conv: &Conversation,
    page: Rect,
) -> Option<Where> {
    let channel = conv.channel;
    if conv.voice_chat.is_some() {
        // It came along to a voice channel, whose chat has no place for it.
        if layout::asked(ctx) == Some(Right::Lookup(channel)) {
            layout::ask(ctx, None);
            let lookup = chat.lookups.entry(channel).or_default();
            (lookup.inside, lookup.aside) = (true, true);
        }
        let open = is_open(ctx, chat, conv);
        return open.then_some(Where {
            rect: page,
            over: true,
        });
    }
    let full = layout::right_full(ctx);
    // The window has room for both again.
    if let Some(lookup) = chat.lookups.get_mut(&channel).filter(|l| l.aside && !full) {
        lookup.aside = false;
        layout::ask(ctx, Some(Right::Lookup(channel)));
    }
    let rect = layout::lookup_place(ctx, channel);
    let aside = chat.lookups.get(&channel).is_some_and(|l| l.aside);
    if rect.is_none() && !aside && !is_open(ctx, chat, conv) {
        chat.lookups.remove(&channel);
    }
    let over = full && is_open(ctx, chat, conv);
    rect.map(|rect| Where { rect, over })
}

/// Opens it at `tab`, with the keyboard in its field with `focus`.
pub(super) fn open(
    ctx: &egui::Context,
    chat: &mut ChatState,
    conv: &Conversation,
    tab: Tab,
    focus: bool,
) {
    let channel = conv.channel;
    if is_open(ctx, chat, conv)
        && let Some(lookup) = chat.lookups.get_mut(&channel)
    {
        if focus {
            lookup.focus_field();
        }
    } else {
        let mut lookup = Lookup::open(tab, focus);
        lookup.inside = conv.voice_chat.is_some();
        // What a glance led to stays where a press put it.
        chat.lookups.insert(channel, lookup);
    }
    if conv.voice_chat.is_none() {
        layout::ask(ctx, Some(Right::Lookup(channel)));
    }
    ctx.request_repaint();
}

/// Closes it: the chat stands where it did before it followed.
pub(super) fn close(ui: &Ui, chat: &mut ChatState, client: &Client, conv: &Conversation) {
    let channel = conv.channel;
    let origin = chat.lookups.get_mut(&channel).and_then(|l| {
        (l.inside, l.aside) = (false, false);
        l.origin.take()
    });
    if let Some(origin) = origin {
        restore(chat, client, channel, origin);
    }
    chat.arriving.remove(&channel);
    if let Some(pane) = chat.panes.get_mut(&channel) {
        pane.lit = None;
        if origin.is_some() {
            pane.highlight = None;
        }
    }
    if layout::asked(ui.ctx()) == Some(Right::Lookup(channel)) {
        layout::ask(ui.ctx(), None);
    }
    ui.memory_mut(|m| m.request_focus(header::lookup_id(channel)));
}

/// Strg+F and Strg+Umschalt+F: the look-up with the keyboard in its field,
/// over this conversation or everything.
pub(super) fn keys(ui: &Ui, chat: &mut ChatState, conv: &Conversation) {
    // `consume_key` ignores an extra Umschalt, so its chord goes first.
    let wide = ui.input_mut(|i| {
        if shortcut_sheet::take(i, Row::SearchWide) {
            Some(true)
        } else {
            shortcut_sheet::take(i, Row::Search).then_some(false)
        }
    });
    let Some(wide) = wide else { return };
    open(ui.ctx(), chat, conv, Tab::All, true);
    if let Some(lookup) = chat.lookups.get_mut(&conv.channel) {
        lookup.search.asked_wide = Some(wide);
    }
}

/// The reader reads on in the chat: it stays where it is, with a way back.
pub(super) fn stay(chat: &mut ChatState, channel: Uuid) {
    let Some(lookup) = chat.lookups.get_mut(&channel) else {
        return;
    };
    let Some(origin) = lookup.origin.take() else {
        return;
    };
    let pane = chat.panes.entry(channel).or_default();
    pane.back.push(origin);
    pane.lit = None;
}

/// Shows the message `id` in the chat: in the list when it holds it,
/// otherwise with those around it, once they are here.
pub(super) fn show_at(
    chat: &mut ChatState,
    client: &Client,
    channel: Uuid,
    id: Uuid,
    (glides, from): (bool, f64),
) {
    let loaded = client.with_state(|s| s.messages(channel).is_some_and(|h| h.get(id).is_some()));
    chat.arriving.remove(&channel);
    if loaded {
        chat.contexts.remove(&channel);
        let pane = chat.panes.entry(channel).or_default();
        (pane.focus, pane.focus_glides) = (Some(id), glides);
        return;
    }
    let shown = chat.contexts.get_mut(&channel);
    if shown.is_some_and(|view| view.go_to(id)) {
        return;
    }
    let view = ContextState::new(id);
    chat.arriving
        .insert(channel, Arriving::new(view, from, false));
}

fn look(ui: &Ui, chat: &mut ChatState, client: &Client, stop: Stop, held: bool) {
    let channel = stop.channel;
    let from = here(chat, channel);
    if let Some(lookup) = chat.lookups.get_mut(&channel) {
        lookup.origin.get_or_insert(from);
    }
    let now = ui.input(|i| i.time);
    let wait = if held { HELD } else { 0.0 };
    show_at(chat, client, channel, stop.message, (!held, now + wait));
    chat.panes.entry(channel).or_default().lit = Some(stop.message);
    ui.ctx().request_repaint();
}

/// A press on a row: the chat stays there. In a view of its own the look-up
/// makes room for it; a hit elsewhere takes the look-up along.
fn go(ui: &Ui, app: &mut AppCtx, chat: &mut ChatState, conv: &Conversation, stop: Stop) {
    let ctx = ui.ctx();
    let channel = conv.channel;
    let over = conv.voice_chat.is_some() || layout::right_full(ctx);
    if stop.channel == channel {
        let there = chat.panes.get(&channel).and_then(|p| p.lit) == Some(stop.message);
        if !there {
            look(ui, chat, app.client, stop, false);
        }
        stay(chat, channel);
        if let Some(pane) = chat.panes.get_mut(&channel) {
            pane.highlight = Some((stop.message, ui.input(|i| i.time)));
        }
        if over && let Some(lookup) = chat.lookups.get_mut(&channel) {
            lookup.aside = true;
            if conv.voice_chat.is_none() {
                layout::ask(ctx, None);
            }
        }
        return;
    }
    if let Some(mut lookup) = chat.lookups.remove(&channel) {
        (lookup.carried, lookup.aside, lookup.inside) = (true, over, false);
        lookup.origin = None;
        chat.lookups.insert(stop.channel, lookup);
        let right = (!over).then_some(Right::Lookup(stop.channel));
        layout::ask(ctx, right);
    }
    let asked = (stop.message, std::time::Instant::now());
    chat.jumps.insert(stop.channel, asked);
    app.nav.navigate(&match conv.server {
        Some(server) => {
            crate::screens::shell::overview::chat_path(app.client, server, stop.channel)
        }
        None => format!("/d/{}", stop.channel),
    });
}

/// What the look-up asked for; what a message's row would do is left to the
/// caller.
pub(super) fn act(
    ui: &Ui,
    app: &mut AppCtx,
    chat: &mut ChatState,
    conv: &Conversation,
    action: Action,
) -> Option<ListAction> {
    let channel = conv.channel;
    match action {
        // One elsewhere only shows once it is pressed.
        Action::Look { stop, .. } if stop.channel != channel => {}
        Action::Look { stop, held } => look(ui, chat, app.client, stop, held),
        Action::Go(stop) => go(ui, app, chat, conv, stop),
        Action::OpenPost(post) if post == channel => close(ui, chat, app.client, conv),
        Action::OpenPost(post) => {
            if let Some(server) = conv.server {
                app.nav.navigate(&format!("/s/{server}/c/{post}"));
            }
        }
        Action::Unpin(id) => app.client.set_pin(channel, id, false),
        Action::ReloadPins => app.client.load_pins(channel),
        Action::Row(RowAction::JumpTo(id)) => {
            let list = channel;
            let stop = Stop {
                list,
                channel,
                message: id,
            };
            go(ui, app, chat, conv, stop);
        }
        Action::Row(row) => return Some(ListAction::Row(row)),
        Action::Close => close(ui, chat, app.client, conv),
    }
    None
}

/// The bar over a hit, in the header's place.
pub(super) fn bar(
    ui: &mut Ui,
    page: Rect,
    chat: &mut ChatState,
    app: &AppCtx,
    conv: &Conversation,
) {
    let channel = conv.channel;
    let Some(lookup) = chat.lookups.get_mut(&channel) else {
        return;
    };
    match lookup::bar(ui, page, lookup.search.in_use()) {
        Some(lookup::Back::Hits) => {
            lookup.aside = false;
            if conv.voice_chat.is_none() {
                layout::ask(ui.ctx(), Some(Right::Lookup(channel)));
            }
        }
        Some(lookup::Back::Chat) => {
            chat.lookups.remove(&channel);
            let pane = chat.panes.entry(channel).or_default();
            if let Some(from) = pane.back.pop() {
                restore(chat, app.client, channel, from);
            }
            ui.memory_mut(|m| m.request_focus(header::lookup_id(channel)));
        }
        None => {}
    }
}

/// What a message on its way does to the chat.
pub(super) enum Shown {
    /// What stood there still does.
    Before,
    /// Rows to come, so far faded in.
    Skeleton(f32),
}

/// Takes what arrived, and says what stands in `rect` until then.
pub(super) fn arrive(
    ui: &Ui,
    chat: &mut ChatState,
    client: &Client,
    channel: Uuid,
    rect: Rect,
) -> Shown {
    let now = ui.input(|i| i.time);
    let Some(arriving) = chat.arriving.get_mut(&channel) else {
        return Shown::Before;
    };
    if arriving.from > now {
        let left = std::time::Duration::from_secs_f64(arriving.from - now);
        ui.ctx().request_repaint_after(left);
        return Shown::Before;
    }
    if arriving.view.arrive(client, channel) {
        if let Some(mut arrived) = chat.arriving.remove(&channel) {
            chat.arrivals = chat.arrivals.wrapping_add(1);
            arrived.view.turn = chat.arrivals;
            chat.contexts.insert(channel, arrived.view);
        }
        return Shown::Before;
    }
    let opens = arriving.opens;
    let key = egui::Id::unique(("gelabber-arriving", channel, arriving.view.target));
    let share = skeleton::appear(ui, rect, key);
    if share > 0.0 || opens {
        Shown::Skeleton(share)
    } else {
        Shown::Before
    }
}

/// Whether the field of the look-up is empty and has the keyboard.
pub(super) fn in_empty_field(chat: &ChatState, channel: Uuid, focused: egui::Id) -> bool {
    let lookup = chat.lookups.get(&channel);
    focused == search_field::id(channel) && lookup.is_none_or(|l| l.search.text.is_empty())
}
