//! The message list is one Tab stop (GEL-491), as on the web
//! (`messageListKeys.ts`, GEL-438). Of the messages and what they hold
//! (links, reactions, the action bar) one element at a time is where Tab
//! enters the list. From there Tab goes through the controls of that
//! message and then leaves the list (GEL-104). The arrow keys move too: ↑
//! and ↓ between messages, → or Enter from a message into its controls, ←
//! and → among them, ← from the first one or Esc back to the message, and
//! Esc from there to the composer. Page Up and Page Down go by as many
//! messages as are in view, Home and End to the first and the last loaded
//! one. The stop roves: it stays where focus was last, so Tab out and
//! Shift+Tab back land there again. What other keys do to the focused
//! message: `message_keys.rs`.
//!
//! egui's Tab order is the order in which widgets ask for focus in a pass,
//! and every control of every row asks. The list does not take them out of
//! that order; it steps around them with two marks that take focus but
//! draw nothing, one before the rows and one after them. Tab from before
//! the list lands on the first mark, which hands the focus to the stop;
//! Tab that leaves a message puts the focus on the last mark, which hands
//! it on past the list. Shift+Tab mirrors both. An open editor keeps its own
//! Tab order and keys.

use egui::{Context, FocusDirection, Id, Key, LayerId, Modifiers, Rect};
use uuid::Uuid;

use super::message_keys::{self, MessageKey};

/// A row of the list as the last pass drew it.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub msg: Uuid,
    /// Its place among the list's items.
    pub index: usize,
    /// The message itself; none for a folded run of blocked messages,
    /// which offers its first control.
    pub message: Option<Id>,
    /// What the row holds that takes focus, in the order drawn.
    pub controls: Vec<Id>,
    /// An open editor's widgets: their own Tab order and keys.
    pub own: Vec<Id>,
    /// The ids of the row's action bar, drawn or not: it shows only while
    /// the focus is in the row.
    pub bar: Vec<Id>,
    pub rect: Rect,
}

impl Drawn {
    /// What the row offers to focus.
    fn target(&self) -> Option<Id> {
        self.message.or_else(|| self.controls.first().copied())
    }

    /// The message or one of its controls: where the list's keys work.
    pub fn holds(&self, id: Id) -> bool {
        self.message == Some(id) || self.controls.contains(&id)
    }

    /// Where Tab goes from `id` within the row; none where it leaves it.
    fn tab(&self, id: Id, direction: FocusDirection) -> Option<Id> {
        let order: Vec<Id> = self.message.iter().chain(&self.controls).copied().collect();
        let at = order.iter().position(|o| *o == id)?;
        let to = match direction {
            FocusDirection::Next => at + 1,
            _ => at.checked_sub(1)?,
        };
        order.get(to).copied()
    }
}

/// An item of the list, in order: its message and whether it is drawn as a
/// row that can take focus (not a hidden blocked message).
pub type Item = (Uuid, bool);

#[derive(Default)]
pub struct Keys {
    /// The rows drawn in the last pass, in list order.
    rows: Vec<Drawn>,
    /// How many of them were in view as a whole.
    in_view: usize,
    /// The one element Tab enters the list at.
    stop: Option<(Uuid, Id)>,
    /// Placed by focus, not by the list: kept while it is drawn.
    chosen: bool,
    /// The item index of the last stop focus placed.
    stop_index: Option<usize>,
    /// What had focus in the rows at the end of the last pass.
    focused: Option<(Uuid, Id)>,
    /// A row to focus once it is drawn in this pass, at the element given
    /// or at what the row offers.
    pending: Option<(Uuid, Option<Id>)>,
    /// The row an edit was opened in, and what had focus in it then.
    edit_opener: Option<(Uuid, Option<Id>)>,
    /// An element focused before it was drawn: a button of the bar, which
    /// the row draws only once the focus is in it.
    unsure: Option<(Uuid, Id)>,
}

/// How the keys move the list in this pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scroll {
    /// Only as far as the item needs to be in view.
    Show(usize),
    /// By this many points, as an arrow key scrolls a page.
    By(f32),
    Start,
    End,
}

/// One pass of the list's keys, from [`begin`] to [`end`].
pub struct Pass {
    layer: LayerId,
    tab: Option<FocusDirection>,
    /// Tab or Shift+Tab leaves the list from inside it.
    leaving: Option<FocusDirection>,
    /// The focus was in an open editor when the pass began.
    in_editor: bool,
    /// An element of the rows has the keyboard: the list's keys are its,
    /// other than one a slider takes.
    pub in_list: bool,
    /// Where the keys move the list.
    pub scroll: Option<Scroll>,
    /// What a key asks of the focused message.
    pub asked: Option<(Uuid, MessageKey)>,
    /// Marks take part: the list has rows that take focus.
    marks: bool,
}

/// Chromium scrolls a list by 40 points per arrow key.
const ARROW_STEP: f32 = 40.0;

fn start_mark() -> Id {
    Id::unique("gelabber-message-list-start")
}

fn end_mark() -> Id {
    Id::unique("gelabber-message-list-end")
}

/// The focused control `id` is a slider: ←, →, Home and End are its own.
/// Called in every pass that draws it focused.
pub fn takes_sideways(ctx: &Context, id: Id) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(sideways(), (id, pass)));
    let sideways = egui::EventFilter {
        horizontal_arrows: true,
        ..Default::default()
    };
    ctx.memory_mut(|m| m.set_focus_lock_filter(id, sideways));
}

fn sideways() -> Id {
    Id::unique("gelabber-message-list-sideways")
}

fn is_slider(ctx: &Context, id: Id) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(Id, u64)>(sideways()))
        .is_some_and(|(slider, at)| slider == id && at + 1 >= pass)
}

/// Takes `key` pressed without modifiers from this pass's input.
fn take(ctx: &Context, key: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key))
}

fn pressed_plain(ctx: &Context, key: Key) -> bool {
    ctx.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                if *k == key && modifiers.is_none())
        })
    })
}

/// Tab or Shift+Tab in this pass, as egui reads them to move the focus.
fn tab(ctx: &Context) -> Option<FocusDirection> {
    ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } if modifiers.is_none() => Some(FocusDirection::Next),
            egui::Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } if modifiers.shift_only() => Some(FocusDirection::Previous),
            _ => None,
        })
    })
}

fn focus(ctx: &Context, id: Id) {
    ctx.memory_mut(|m| m.request_focus(id));
}

/// No move of egui's own by the arrow keys after the list's.
fn keep_arrows(ctx: &Context) {
    ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
}

impl Keys {
    /// Whether `id` belongs to the row of `msg` as the last pass drew it.
    pub fn within(&self, msg: Uuid, id: Id) -> bool {
        self.rows
            .iter()
            .any(|r| r.msg == msg && (r.holds(id) || r.own.contains(&id)))
    }

    /// An edit opens in `msg`: what had focus there gets it back after.
    pub fn edit_opened(&mut self, ctx: &Context, msg: Uuid) {
        let focused = ctx.memory(|m| m.focused());
        let inside = focused.filter(|f| {
            self.rows
                .iter()
                .any(|r| r.msg == msg && r.controls.contains(f))
        });
        self.edit_opener = Some((msg, inside));
    }

    pub fn forget_edit_opener(&mut self) {
        self.edit_opener = None;
    }

    /// The edit of `msg` closed: the focus goes back to what opened it in
    /// the row, otherwise to the message (GEL-401).
    pub fn edit_closed(&mut self, msg: Uuid) {
        let opener = self
            .edit_opener
            .take()
            .filter(|(row, _)| *row == msg)
            .and_then(|(_, id)| id);
        self.pending = Some((msg, opener));
    }
}

/// Takes the list's keys before anything of the list is drawn, so that it
/// can scroll it. `items` are the list's items in order. [`start`] follows
/// right before the rows. `composer` is the message field's id, drawn or not.
pub fn begin(ctx: &Context, layer: LayerId, keys: &mut Keys, items: &[Item], composer: Id) -> Pass {
    let focused = ctx.memory(|m| m.focused());
    let spot = focused.and_then(|f| {
        keys.rows
            .iter()
            .find(|r| r.holds(f))
            .map(|r| (r.clone(), f))
    });
    let in_editor = focused.is_some_and(|f| keys.rows.iter().any(|r| r.own.contains(&f)));
    let marks = items.iter().any(|(_, focusable)| *focusable);
    let mut pass = Pass {
        layer,
        tab: tab(ctx),
        leaving: None,
        in_editor,
        in_list: spot.is_some(),
        scroll: None,
        asked: None,
        marks,
    };
    // Shift+Tab from after the list landed on its last mark: on to the stop.
    if focused == Some(end_mark())
        && let Some((row, id)) = keys.stop
    {
        keys.pending = Some((row, Some(id)));
        crate::widgets::set_keyboard_focus(ctx, true);
    }
    // egui drops the focus on Esc before the pass. From a control it goes
    // back to its message, from the message on to the composer, and neither
    // is also the page's Esc (marking the conversation read). Where no
    // composer is drawn the focus stays on the message and the page's Esc
    // runs, as on the web. A theme tried on ends first.
    if focused.is_none()
        && let Some((row, id)) = keys.focused
        && pressed_plain(ctx, Key::Escape)
        && !crate::screens::settings::themes::escape_preview(ctx)
    {
        let message = keys
            .rows
            .iter()
            .find(|r| r.msg == row)
            .and_then(|r| r.message);
        if let Some(message) = message.filter(|m| *m != id) {
            take(ctx, Key::Escape);
            focus(ctx, message);
            pass.in_list = true;
        } else if ctx.read_response(composer).is_some_and(|r| r.enabled()) {
            take(ctx, Key::Escape);
            focus(ctx, composer);
        } else if let Some(message) = message {
            focus(ctx, message);
            pass.in_list = true;
        }
    }
    if let Some((row, id)) = &spot {
        arrows(ctx, keys, &mut pass, row, *id, items);
        // Not where a click took the ring away, nor under a menu or dialog.
        if row.message == Some(*id)
            && crate::widgets::keyboard_focus(ctx)
            && !super::composer::covered(ctx)
        {
            pass.asked = message_keys::take(ctx).map(|key| (row.msg, key));
        }
    }
    // Tab or Shift+Tab: through the message and its controls, then past the
    // list, from a mark.
    if let Some((row, id)) = &spot
        && let Some(direction) = pass.tab
    {
        if let Some(next) = row.tab(*id, direction) {
            focus(ctx, next);
            keep_arrows(ctx);
        } else {
            pass.leaving = Some(direction);
            focus(
                ctx,
                if direction == FocusDirection::Next {
                    end_mark()
                } else {
                    start_mark()
                },
            );
        }
    }
    pass
}

/// The mark before the rows, right before they are drawn: what is drawn
/// above them (the retry of older messages) comes before it in the Tab
/// order.
pub fn start(ctx: &Context, keys: &mut Keys, pass: &Pass) {
    if !pass.marks {
        return;
    }
    ctx.memory_mut(|m| m.interested_in_focus(start_mark(), pass.layer));
    // Tab from before the list: to the stop.
    if pass.leaving != Some(FocusDirection::Previous) && ctx.memory(|m| m.has_focus(start_mark())) {
        keep_arrows(ctx);
        keys.pending = keys.stop.map(|(row, id)| (row, Some(id)));
        crate::widgets::set_keyboard_focus(ctx, true);
    }
}

/// ↑ ↓ ← → Enter Page Up Page Down Home End on `id` in `row`.
fn arrows(ctx: &Context, keys: &mut Keys, pass: &mut Pass, row: &Drawn, id: Id, items: &[Item]) {
    let on_message = row.message == Some(id);
    let Some(at) = items.iter().position(|(m, _)| *m == row.msg) else {
        return;
    };
    let key = [
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Enter,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
    ]
    .into_iter()
    .find(|k| pressed_plain(ctx, *k));
    let Some(key) = key else {
        return;
    };
    let sideways = matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End);
    if sideways && is_slider(ctx, id) {
        pass.in_list = false;
        return;
    }
    match key {
        Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => {
            let page = matches!(key, Key::PageUp | Key::PageDown);
            let rows = if page { keys.in_view.max(1) } else { 1 };
            let takes_focus = |i: &usize| items[*i].1;
            let next = if matches!(key, Key::ArrowDown | Key::PageDown) {
                (at + 1..items.len()).filter(takes_focus).take(rows).last()
            } else {
                (0..at).rev().filter(takes_focus).take(rows).last()
            };
            // At the list's ends the key scrolls it, a page in `pane.rs`.
            if next.is_none() && page {
                return;
            }
            take(ctx, key);
            keep_arrows(ctx);
            match next {
                Some(next) => {
                    keys.pending = Some((items[next].0, None));
                    pass.scroll = Some(Scroll::Show(next));
                }
                None => {
                    pass.scroll = Some(Scroll::By(if key == Key::ArrowDown {
                        ARROW_STEP
                    } else {
                        -ARROW_STEP
                    }));
                }
            }
        }
        Key::ArrowLeft | Key::ArrowRight => {
            take(ctx, key);
            keep_arrows(ctx);
            let Some(message) = row.message else {
                return;
            };
            let place = row.controls.iter().position(|c| *c == id);
            let next = if key == Key::ArrowRight {
                match place {
                    None => row.controls.first().copied(),
                    Some(n) => row.controls.get(n + 1).copied(),
                }
            } else {
                match place {
                    None => None,
                    Some(0) => Some(message),
                    Some(n) => row.controls.get(n - 1).copied(),
                }
            };
            if let Some(next) = next {
                focus(ctx, next);
            }
        }
        Key::Enter => {
            if !on_message {
                return;
            }
            let Some(first) = row.controls.first().copied() else {
                return;
            };
            take(ctx, key);
            focus(ctx, first);
        }
        Key::Home | Key::End => {
            take(ctx, key);
            keep_arrows(ctx);
            let index = if key == Key::Home {
                items.iter().position(|(_, f)| *f)
            } else {
                items.iter().rposition(|(_, f)| *f)
            };
            if let Some(index) = index {
                keys.pending = Some((items[index].0, None));
            }
            pass.scroll = Some(if key == Key::Home {
                Scroll::Start
            } else {
                Scroll::End
            });
        }
        _ => return,
    }
    crate::widgets::set_keyboard_focus(ctx, true);
}

/// Ends the list's pass after its rows: `drawn` are the rows of this pass,
/// `view` the list's visible rect.
pub fn end(ctx: &Context, keys: &mut Keys, pass: &Pass, drawn: Vec<Drawn>, view: Rect) {
    let before = ctx.memory(|m| m.focused());
    // Focused before it was drawn, and still not drawn: on to its message.
    if let Some((msg, id)) = keys.unsure.take()
        && before == Some(id)
        && let Some(row) = drawn.iter().find(|r| r.msg == msg)
        && !row.holds(id)
        && let Some(target) = row.target()
    {
        focus(ctx, target);
    }
    // A row asked for: its element, or what it offers.
    let mut resolved = false;
    if let Some((msg, id)) = keys.pending.take()
        && let Some(row) = drawn.iter().find(|r| r.msg == msg)
    {
        let target = match id {
            Some(id) if row.holds(id) => Some(id),
            // Not drawn now: a button of the bar, drawn once the focus is
            // in the row.
            Some(id) => {
                keys.unsure = Some((msg, id));
                Some(id)
            }
            None => row.target(),
        };
        if let Some(target) = target {
            focus(ctx, target);
            resolved = true;
        }
    }
    // Tab from an open editor to what follows it in the rows: on past the
    // list, as the rows are not in the Tab order.
    if pass.tab == Some(FocusDirection::Next)
        && pass.in_editor
        && before.is_some_and(|f| drawn.iter().any(|r| r.holds(f)))
    {
        focus(ctx, end_mark());
    }
    if pass.marks {
        ctx.memory_mut(|m| m.interested_in_focus(end_mark(), pass.layer));
        // The mark took a Tab that was handed on to the next widget (from
        // the editor's last button, or from the editor to the rows after
        // it): on past the list. egui spent the Tab's direction on that
        // button, so the mark moves the focus on once more.
        if pass.tab == Some(FocusDirection::Next) && ctx.memory(|m| m.has_focus(end_mark())) {
            ctx.memory_mut(|m| {
                m.move_focus(FocusDirection::Next);
                m.interested_in_focus(end_mark(), pass.layer);
            });
        }
    }
    // The stop: where focus is in the rows, kept while it is drawn.
    let now = ctx.memory(|m| m.focused());
    if let Some(f) = now {
        if let Some(row) = drawn.iter().find(|r| r.holds(f)) {
            keys.stop = Some((row.msg, f));
            keys.stop_index = Some(row.index);
            keys.chosen = true;
        } else if let Some(row) = drawn.iter().find(|r| r.own.contains(&f))
            && let Some(message) = row.message
        {
            // In the editor: the stop is its message.
            keys.stop = Some((row.msg, message));
            keys.stop_index = Some(row.index);
            keys.chosen = true;
        }
    }
    // A control is kept while its row is drawn and holds it, or has it in
    // its bar, which shows only while the focus is in the row. A control
    // gone from its row ("Anzeigen" that unfolded its run, my only
    // reaction taken back) hands the stop to the row.
    let row = keys
        .stop
        .filter(|_| keys.chosen)
        .and_then(|(msg, id)| Some((drawn.iter().find(|r| r.msg == msg)?, id)));
    let kept = row.is_some_and(|(row, id)| row.holds(id) || row.bar.contains(&id));
    if !kept {
        match row.and_then(|(row, _)| Some((row.msg, row.target()?))) {
            Some(stop) => keys.stop = Some(stop),
            None => {
                keys.chosen = false;
                keys.stop = fallback(&drawn, view, keys.stop_index);
            }
        }
    }
    // The focused element went from the rows (with its row scrolled out
    // of the drawn range or deleted, or alone from its row), or a Tab into
    // the list found no stop drawn: the focus stays in the list instead of
    // falling to the page.
    let lost = now.is_some_and(|f| {
        keys.rows.iter().any(|r| r.holds(f))
            && !drawn.iter().any(|r| r.holds(f) || r.own.contains(&f))
    });
    let unplaced = !resolved && now == Some(start_mark()) && pass.leaving.is_none();
    if (lost || unplaced)
        && let Some((_, id)) = keys.stop
    {
        focus(ctx, id);
    }
    let now = ctx.memory(|m| m.focused());
    keys.focused = now.and_then(|f| drawn.iter().find(|r| r.holds(f)).map(|r| (r.msg, f)));
    let whole = view.expand(0.5);
    let in_view = |r: &&Drawn| r.target().is_some() && whole.contains_rect(r.rect);
    keys.in_view = drawn.iter().filter(in_view).count();
    keys.rows = drawn;
}

/// The stop no focus placed: the row in view nearest to where it was, else
/// the newest in view.
fn fallback(drawn: &[Drawn], view: Rect, near: Option<usize>) -> Option<(Uuid, Id)> {
    let in_view: Vec<&Drawn> = drawn
        .iter()
        .filter(|r| r.target().is_some() && r.rect.intersects(view))
        .collect();
    let pool: Vec<&Drawn> = if in_view.is_empty() {
        drawn.iter().filter(|r| r.target().is_some()).collect()
    } else {
        in_view
    };
    let row = match near {
        Some(near) => pool
            .iter()
            .min_by_key(|r| (r.index as i64 - near as i64).unsigned_abs())
            .copied(),
        None => pool.last().copied(),
    }?;
    Some((row.msg, row.target()?))
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{By, NodeT, Queryable};
    use serde_json::json;

    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, Reply, launcher, wait_for, wait_for_label, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    const JONAS: &str = "00000000-0000-4000-8000-00000000007c";

    /// Message `n` of #allgemein, by Jonas, a minute after the one before.
    fn message(n: u8, content: &str) -> serde_json::Value {
        json!({
            "id": format!("00000000-0000-4000-8000-0000000003{n:02}"),
            "channel_id": ALLGEMEIN,
            "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
            "content": content,
            "created_at": format!("2026-11-05T16:{n:02}:00Z"),
            "edited_at": null,
            "revision": 0,
            "created_order": n,
        })
    }

    /// #allgemein with `messages`, where Lena may write.
    fn open(
        name: &str,
        messages: Vec<serde_json::Value>,
    ) -> (TempConfig, FakeApi, Harness<'static, Launcher>) {
        open_with(name, messages, |_, _| None)
    }

    /// As [`open`], with `extra` answering first. With the gateway, so no
    /// connection notice (and its button) stands before the list.
    fn open_with(
        name: &str,
        messages: Vec<serde_json::Value>,
        extra: impl Fn(&str, &str) -> Option<Reply> + Send + Sync + 'static,
    ) -> (TempConfig, FakeApi, Harness<'static, Launcher>) {
        launch(name, true, messages, extra)
    }

    fn launch(
        name: &str,
        gateway: bool,
        messages: Vec<serde_json::Value>,
        extra: impl Fn(&str, &str) -> Option<Reply> + Send + Sync + 'static,
    ) -> (TempConfig, FakeApi, Harness<'static, Launcher>) {
        let config = TempConfig::new(name);
        let route = move |method: &str, path: &str, _: &str| {
            if let Some(reply) = extra(method, path) {
                return Some(reply);
            }
            match (method, path) {
                ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(
                    json!({"messages": messages.clone(), "has_more": false}),
                )),
                // Saved, so no notice of a read mark not saved (and its
                // button) stands before the list.
                ("PUT", p) if p == format!("/channels/{ALLGEMEIN}/read") => {
                    Some(Reply::json(json!({
                        "channel_id": ALLGEMEIN, "server_id": HOME, "read_message_id": null,
                        "read_at": null, "read_order": null,
                        "membership_at": "2026-11-01T00:00:00Z", "latest_order": null,
                        "suppress_everyone": false, "content_hidden": false,
                        "unread_count": 0, "mention_count": 0,
                    })))
                }
                _ => {
                    let mut reply = workspace(method, path)?;
                    if let Some(list) = reply
                        .body
                        .get_mut("permissions")
                        .and_then(|p| p.as_array_mut())
                    {
                        list.push(json!("send_messages"));
                        list.push(json!("add_reactions"));
                    }
                    Some(reply)
                }
            }
        };
        let api = if gateway {
            FakeApi::with_gateway(true, route)
        } else {
            FakeApi::start(true, route)
        };
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        if gateway {
            wait_for(&mut harness, "the subscription", |_| {
                api.gateway.subscribed(HOME, Some(ALLGEMEIN))
            });
        }
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(4);
        (config, api, harness)
    }

    /// The focused node: its role, name and description.
    fn focused(h: &Harness<'_, Launcher>) -> Option<(Role, String, String)> {
        h.query_all(By::new().predicate(|n| n.is_focused()))
            .next()
            .map(|n| {
                let node = n.accesskit_node();
                (
                    node.role(),
                    node.label().unwrap_or_default(),
                    node.description().unwrap_or_default().to_owned(),
                )
            })
    }

    fn press(h: &mut Harness<'_, Launcher>, key: egui::Key) {
        h.key_press(key);
        h.run_steps(3);
    }

    fn shift_tab(h: &mut Harness<'_, Launcher>) {
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
        h.run_steps(3);
    }

    fn tab(h: &mut Harness<'_, Launcher>) {
        press(h, egui::Key::Tab);
    }

    /// The name a message is announced by: its author and time.
    fn name(n: u8) -> String {
        let at = format!("2026-11-05T16:{n:02}:00Z").parse().expect("time");
        format!(
            "Jonas, {}",
            crate::screens::chat::time::format_when(at, chrono::Utc::now())
        )
    }

    /// The focused message's text, or what else has focus.
    fn on(h: &Harness<'_, Launcher>) -> String {
        match focused(h) {
            Some((Role::Article, _, text)) => text,
            Some((role, label, _)) => format!("{role:?} {label}"),
            None => "nothing".into(),
        }
    }

    /// From the composer, Shift+Tab past its first button into the list.
    fn into_list(h: &mut Harness<'_, Launcher>) {
        crate::app::testkit::click(h, "Nachricht an #allgemein");
        h.run_steps(3);
        shift_tab(h);
        assert_eq!(on(h), "Button Anhängen");
        shift_tab(h);
    }

    fn numbered(count: u8) -> Vec<serde_json::Value> {
        (1..=count)
            .map(|n| message(n, &format!("Nachricht {n}")))
            .collect()
    }

    /// Tab enters the list once, at its newest message, goes through that
    /// message's controls and leaves the list: the controls of the other 29
    /// are no stops. The message is announced by its author, time and text.
    #[test]
    fn the_message_list_is_one_tab_stop() {
        let mut messages = numbered(30);
        for n in [3, 12, 27] {
            messages[n - 1]["content"] = json!(format!("Nachricht {n} https://example.com/{n}"));
            messages[n]["reactions"] = json!([{"emoji": "👍", "user_ids": [JONAS]}]);
        }
        let (_config, _api, mut h) = open("list-one-stop", messages);
        into_list(&mut h);
        assert_eq!(
            focused(&h),
            Some((Role::Article, name(30), "Nachricht 30".into()))
        );
        // Out of the list in one step, to the header's last button, and
        // back in one.
        shift_tab(&mut h);
        assert_eq!(on(&h), "Button Mitgliederliste ausblenden");
        tab(&mut h);
        assert_eq!(on(&h), "Nachricht 30");
        for control in [
            "Button Mit 👍 reagieren",
            "Button Mit ❤️ reagieren",
            "Button Mit 😂 reagieren",
            "Button Reaktion hinzufügen",
            "Button Antworten",
            "Button Weitere Aktionen",
            "Button Anhängen",
            "MultilineTextInput Nachricht an #allgemein",
        ] {
            tab(&mut h);
            assert_eq!(on(&h), control);
        }
        // Back in at the control left last, and through them to the message.
        shift_tab(&mut h);
        shift_tab(&mut h);
        assert_eq!(on(&h), "Button Weitere Aktionen");
        shift_tab(&mut h);
        assert_eq!(on(&h), "Button Antworten");
        // Alt+↓ on a message still goes to the next channel.
        press(&mut h, egui::Key::Escape);
        assert_eq!(on(&h), "Nachricht 30");
        h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
        // The voice room Wohnzimmer follows #allgemein.
        let wohnzimmer = "00000000-0000-4000-8000-0000000000c2";
        crate::app::testkit::wait_for_path(&mut h, &format!("/s/{HOME}/c/{wohnzimmer}"));
    }

    /// ↑ and ↓ move between messages, → or Enter into a message's controls,
    /// ← and → among them, ← from the first one or Esc back to the message.
    /// The stop stays where the focus was, and a letter typed on a message
    /// stays out of the composer, as on the web.
    #[test]
    fn the_arrow_keys_move_between_messages_and_into_their_controls() {
        let (_config, _api, mut h) = open(
            "list-arrows",
            vec![
                message(1, "Nachricht 1"),
                message(2, "Siehe https://example.com/a"),
                message(3, "Nachricht 3"),
            ],
        );
        into_list(&mut h);
        assert_eq!(on(&h), "Nachricht 3");
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "Siehe https://example.com/a");
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "Nachricht 1");
        // The first message: ↑ keeps it.
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "Nachricht 1");
        press(&mut h, egui::Key::ArrowDown);
        assert_eq!(on(&h), "Siehe https://example.com/a");
        // ← on a message goes nowhere.
        press(&mut h, egui::Key::ArrowLeft);
        assert_eq!(on(&h), "Siehe https://example.com/a");
        press(&mut h, egui::Key::ArrowRight);
        assert_eq!(on(&h), "Link https://example.com/a");
        press(&mut h, egui::Key::ArrowRight);
        assert_eq!(on(&h), "Button Mit 👍 reagieren");
        press(&mut h, egui::Key::ArrowLeft);
        assert_eq!(on(&h), "Link https://example.com/a");
        press(&mut h, egui::Key::ArrowLeft);
        assert_eq!(on(&h), "Siehe https://example.com/a");
        press(&mut h, egui::Key::Enter);
        assert_eq!(on(&h), "Link https://example.com/a");
        press(&mut h, egui::Key::Escape);
        assert_eq!(on(&h), "Siehe https://example.com/a");
        // Esc on the message goes on to the composer; the stop stays.
        press(&mut h, egui::Key::Escape);
        assert_eq!(on(&h), "MultilineTextInput Nachricht an #allgemein");
        shift_tab(&mut h);
        shift_tab(&mut h);
        assert_eq!(on(&h), "Siehe https://example.com/a");
        // A letter stays with the message, not the composer.
        h.key_press(egui::Key::X);
        h.event(egui::Event::Text("x".into()));
        h.run_steps(3);
        assert_eq!(on(&h), "Siehe https://example.com/a");
        assert!(
            crate::screens::chat::chat_state(&h.ctx)
                .lock()
                .composers
                .values()
                .all(|c| c.draft.is_empty())
        );
    }

    /// Home and End go to the first and the last loaded message, and the
    /// list goes there with them.
    #[test]
    fn home_and_end_go_to_the_first_and_the_last_loaded_message() {
        let (_config, _api, mut h) = open("list-home-end", numbered(30));
        into_list(&mut h);
        let composer = h.get_by_label("Nachricht an #allgemein").rect();
        for (key, text) in [
            (egui::Key::Home, "Nachricht 1"),
            (egui::Key::End, "Nachricht 30"),
            (egui::Key::Home, "Nachricht 1"),
        ] {
            press(&mut h, key);
            assert_eq!(on(&h), text);
            let shown = h.get_by_label(text).rect();
            assert!(
                shown.top() >= 0.0 && shown.bottom() <= composer.top(),
                "{text} in view: {shown:?}"
            );
        }
    }

    /// Page Up and Page Down move the focus by as many messages as are in
    /// view, and stop at the first and the last one.
    #[test]
    fn page_up_and_page_down_move_the_focus_by_a_screen() {
        let (_config, _api, mut h) = open("list-pages", numbered(50));
        into_list(&mut h);
        let composer = h.get_by_label("Nachricht an #allgemein").rect();
        let number = |h: &Harness<'_, Launcher>| -> i32 {
            let text = on(h);
            let shown = h.get_by_label(&text).rect();
            assert!(
                shown.top() >= 0.0 && shown.bottom() <= composer.top(),
                "{text} in view: {shown:?}"
            );
            let n = text.strip_prefix("Nachricht ").expect("a message");
            n.parse().expect("a number")
        };
        assert_eq!(number(&h), 50);
        press(&mut h, egui::Key::PageUp);
        let screen = 50 - number(&h);
        assert!(screen > 3, "a screen of messages: {screen}");
        press(&mut h, egui::Key::PageUp);
        assert!(number(&h) < 50 - screen - 3, "another screen");
        for _ in 0..10 {
            press(&mut h, egui::Key::PageUp);
        }
        assert_eq!(number(&h), 1);
        press(&mut h, egui::Key::PageDown);
        assert!(number(&h) > 3, "a screen down");
        for _ in 0..10 {
            press(&mut h, egui::Key::PageDown);
        }
        assert_eq!(number(&h), 50);
    }

    /// Page Up past the first loaded message loads the older ones.
    #[test]
    fn page_up_at_the_top_loads_older_messages() {
        let pages = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // Without the gateway: it would ask for the first page again.
        let (_config, _api, mut h) =
            launch("list-older", false, Vec::new(), move |method, path| {
                if method != "GET" || path != format!("/channels/{ALLGEMEIN}/messages") {
                    return None;
                }
                let all = numbered(50);
                let first = pages.fetch_add(1, std::sync::atomic::Ordering::AcqRel) == 0;
                let page = if first { &all[10..] } else { &all[..10] };
                Some(Reply::json(json!({"messages": page, "has_more": first})))
            });
        into_list(&mut h);
        press(&mut h, egui::Key::Home);
        assert_eq!(on(&h), "Nachricht 11");
        // The page at the top asked for them; the focus stays meanwhile.
        wait_for_label(&mut h, "Nachricht 10");
        assert_eq!(on(&h), "Nachricht 11");
        press(&mut h, egui::Key::PageUp);
        assert_eq!(on(&h), "Nachricht 1");
    }

    /// R answers the focused message, C copies its text, E edits my own,
    /// and none of it happens from a control or with a key held.
    #[test]
    fn single_keys_act_on_the_focused_message() {
        let (_config, _api, mut h) = open(
            "list-keys",
            vec![message(1, "Kommt ihr **heute**?"), mine(2, "Ja, um acht")],
        );
        crate::screens::chat::clipboard::set_copier(&h.ctx, |ctx, text| {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("copied"), text.to_owned()));
            true
        });
        let copied = |h: &Harness<'_, Launcher>| -> Option<String> {
            h.ctx.data(|d| d.get_temp(egui::Id::unique("copied")))
        };
        let reply = |h: &Harness<'_, Launcher>| {
            let chat = crate::screens::chat::chat_state(&h.ctx);
            let chat = chat.lock();
            let replies = chat.composers.values().filter_map(|c| c.reply.as_ref());
            replies.map(|r| (r.id, r.notify)).next()
        };
        into_list(&mut h);
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "Kommt ihr heute?");
        press(&mut h, egui::Key::C);
        assert_eq!(copied(&h).as_deref(), Some("Kommt ihr **heute**?"));
        assert_eq!(on(&h), "Kommt ihr heute?");
        // Not mine: nothing to edit or delete.
        press(&mut h, egui::Key::E);
        press(&mut h, egui::Key::Delete);
        assert_eq!(on(&h), "Kommt ihr heute?");
        // On a control the key is the control's.
        press(&mut h, egui::Key::ArrowRight);
        press(&mut h, egui::Key::R);
        assert_eq!(reply(&h), None);
        press(&mut h, egui::Key::Escape);
        press(&mut h, egui::Key::R);
        let first = "00000000-0000-4000-8000-000000000301".parse().expect("id");
        assert_eq!(reply(&h), Some((first, true)));
        assert_eq!(on(&h), "MultilineTextInput Nachricht an #allgemein");
        // Esc drops the reply, and its bar's controls with it.
        press(&mut h, egui::Key::Escape);
        assert_eq!(reply(&h), None);
        shift_tab(&mut h);
        shift_tab(&mut h);
        assert_eq!(on(&h), "Kommt ihr heute?");
        press(&mut h, egui::Key::ArrowDown);
        assert_eq!(on(&h), "Ja, um acht");
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::R);
        h.run_steps(3);
        assert_eq!(reply(&h).map(|(_, notify)| notify), Some(false));
        press(&mut h, egui::Key::Escape);
        shift_tab(&mut h);
        shift_tab(&mut h);
        press(&mut h, egui::Key::E);
        wait_for_label(&mut h, "Speichern");
        h.run_steps(3);
        assert!(on(&h).starts_with("MultilineTextInput"), "{}", on(&h));
        press(&mut h, egui::Key::Escape);
        assert_eq!(on(&h), "Ja, um acht");
    }

    /// Entf takes my message out of the list, where the focus stays.
    #[test]
    fn delete_keeps_the_focus_in_the_list() {
        let all = vec![message(1, "Erste"), mine(2, "Zweite"), message(3, "Dritte")];
        let kept = parking_lot::Mutex::new(all);
        let (_config, api, mut h) = open_with("list-delete", Vec::new(), move |method, path| {
            if method == "DELETE" {
                kept.lock().retain(|m| m["content"] != "Zweite");
                return Some(Reply::json(json!({})));
            }
            let history = format!("/channels/{ALLGEMEIN}/messages");
            (method == "GET" && path == history)
                .then(|| Reply::json(json!({"messages": *kept.lock(), "has_more": false})))
        });
        let deleted = |api: &FakeApi| {
            let seen = api.seen.lock();
            seen.iter().filter(|r| r.starts_with("DELETE")).count()
        };
        into_list(&mut h);
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "Zweite");
        super::super::tests_menu::set_undo_time(&mut h, 0);
        press(&mut h, egui::Key::Backspace);
        wait_for(&mut h, "the message to go", |h| {
            h.query_by_label("Zweite").is_none() && on(h) != "Zweite"
        });
        wait_for(&mut h, "the request", |_| deleted(&api) == 1);
        assert!(["Erste", "Dritte"].contains(&on(&h).as_str()), "{}", on(&h));
    }

    /// + opens the reaction picker, and Esc in it comes back to the message.
    #[test]
    fn plus_opens_the_reaction_picker() {
        let (_config, _api, mut h) = open("list-plus", numbered(2));
        into_list(&mut h);
        h.event(egui::Event::Text("+".into()));
        press(&mut h, egui::Key::Plus);
        wait_for_label(&mut h, "Reaktion auswählen");
        // The key itself searches for nothing.
        h.get_by_label("Mehr");
        press(&mut h, egui::Key::Escape);
        assert!(h.query_by_label("Reaktion auswählen").is_none());
        assert_eq!(on(&h), "Nachricht 2");
    }

    /// Umschalt+F10 opens the message's menu with the focus in it: ↑ and ↓
    /// move, Enter picks, and Esc comes back to the message.
    #[test]
    fn shift_f10_opens_the_menu_for_the_keyboard() {
        let (_config, _api, mut h) = open("list-menu", numbered(2));
        into_list(&mut h);
        let menu = |h: &mut Harness<'_, Launcher>| {
            h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
            h.run_steps(3);
        };
        menu(&mut h);
        assert_eq!(on(&h), "MenuItem Mit 👍 reagieren");
        press(&mut h, egui::Key::Escape);
        assert_eq!(on(&h), "Nachricht 2");
        assert!(h.query_by_label("Mehr").is_none());
        menu(&mut h);
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "MenuItem Mehr");
        press(&mut h, egui::Key::ArrowRight);
        assert_eq!(on(&h), "MenuItem Als ungelesen markieren");
        press(&mut h, egui::Key::Escape);
        assert_eq!(on(&h), "MenuItem Mehr");
        for _ in 0..20 {
            if on(&h) == "MenuItem Antworten" {
                break;
            }
            press(&mut h, egui::Key::ArrowDown);
        }
        press(&mut h, egui::Key::Enter);
        assert!(h.query_by_label("Mehr").is_none());
        assert_eq!(on(&h), "MultilineTextInput Nachricht an #allgemein");
    }

    /// A long message is announced by its first 200 characters.
    #[test]
    fn a_long_message_is_announced_cut() {
        let long = "ä".repeat(199) + " b" + &"c".repeat(50);
        let (_config, _api, mut h) = open(
            "list-long",
            vec![message(1, &"d".repeat(200)), message(2, &long)],
        );
        into_list(&mut h);
        assert_eq!(on(&h), format!("{}…", "ä".repeat(199)));
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "d".repeat(200));
    }

    /// Esc in an editor opened from the edit button puts the focus back on
    /// the button (GEL-401), in the list's stop.
    #[test]
    fn esc_in_the_editor_returns_to_the_edit_button() {
        let mut mine = message(1, "Kommt ihr heute?");
        mine["author"] =
            json!({"id": crate::app::testkit::LENA, "name": "Lena", "avatar_url": null});
        let (_config, _api, mut h) = open("list-edit-esc", vec![mine]);
        into_list(&mut h);
        assert_eq!(on(&h), "Kommt ihr heute?");
        // The author's name leads the controls (GEL-313), then the bar.
        press(&mut h, egui::Key::ArrowRight);
        assert_eq!(on(&h), "Link Lena");
        for _ in 0..6 {
            press(&mut h, egui::Key::ArrowRight);
        }
        assert_eq!(on(&h), "Button Nachricht bearbeiten");
        press(&mut h, egui::Key::Enter);
        wait_for_label(&mut h, "Speichern");
        h.run_steps(3);
        assert!(on(&h).starts_with("MultilineTextInput"), "{}", on(&h));
        press(&mut h, egui::Key::Escape);
        assert!(h.query_by_label("Speichern").is_none());
        assert_eq!(on(&h), "Button Nachricht bearbeiten");
        // The row keeps the stop: out and back in.
        into_list(&mut h);
        assert_eq!(on(&h), "Button Nachricht bearbeiten");
    }

    /// ↑ that only moves the focus leaves a list at its end pinned there:
    /// a new message is still followed, and the focus stays where it was.
    #[test]
    fn moving_the_focus_keeps_the_list_at_its_end() {
        use crate::app::testkit::{EPOCH, wait_until_idle};
        let _config = TempConfig::new("list-pinned");
        let kept = std::sync::Arc::new(parking_lot::Mutex::new(numbered(50)));
        let history = kept.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let messages = history.lock().clone();
                Some(Reply::json(
                    json!({"messages": messages, "has_more": false}),
                ))
            }
            _ => {
                let mut reply = workspace(method, path)?;
                if let Some(list) = reply
                    .body
                    .get_mut("permissions")
                    .and_then(|p| p.as_array_mut())
                {
                    list.push(json!("send_messages"));
                    list.push(json!("add_reactions"));
                }
                Some(reply)
            }
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the subscription", |_| {
            api.gateway.subscribed(HOME, Some(ALLGEMEIN))
        });
        wait_for_label(&mut h, "Nachricht 50");
        wait_until_idle(&mut h);
        into_list(&mut h);
        assert_eq!(on(&h), "Nachricht 50");
        press(&mut h, egui::Key::ArrowUp);
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "Nachricht 48");
        for (n, epoch_n) in [(51, 1), (52, 2), (53, 3)] {
            let new = message(n, &format!("Neu {epoch_n}"));
            kept.lock().push(new.clone());
            api.gateway.push(json!({
                "op": "e", "t": "c", "s": HOME, "c": ALLGEMEIN, "n": epoch_n, "ep": EPOCH,
                "i": new["id"], "d": new, "r": new["revision"]
            }));
        }
        wait_for_label(&mut h, "Neu 1");
        wait_until_idle(&mut h);
        let composer = h.get_by_label("Nachricht an #allgemein").rect();
        let newest = h
            .query_by_label("Neu 3")
            .map(|n| n.rect())
            .filter(|r| r.bottom() <= composer.top());
        assert!(newest.is_some(), "the newest message in view: {newest:?}");
        assert_eq!(on(&h), "Nachricht 48");
    }

    /// Strg+/ shows the list's keys in their own group of the sheet.
    #[test]
    fn the_shortcut_sheet_has_the_message_list_group() {
        let (_config, _api, mut h) = open("list-sheet", numbered(3));
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Slash);
        wait_for(&mut h, "the sheet", |h| {
            h.query_by_role_and_label(Role::Heading, "In der Nachrichtenliste")
                .is_some()
        });
    }

    /// A message by Lena.
    fn mine(n: u8, content: &str) -> serde_json::Value {
        let mut m = message(n, content);
        m["author"] = json!({"id": crate::app::testkit::LENA, "name": "Lena", "avatar_url": null});
        m
    }

    /// Enter on "Anzeigen" of a folded run of blocked messages unfolds it:
    /// the link goes, and the focus lands on the run's first message
    /// instead of falling out of the list.
    #[test]
    fn showing_a_folded_run_lands_on_its_first_message() {
        let (_config, _api, mut h) = open_with(
            "list-fold",
            vec![
                mine(1, "Erste"),
                message(2, "Nachricht 2"),
                message(3, "Nachricht 3"),
                mine(4, "Letzte"),
            ],
            |method, path| {
                (method == "GET" && path == "/users/me/blocks").then(|| {
                    Reply::json(json!([{
                        "id": JONAS, "name": "Jonas", "avatar_url": null,
                        "created_at": "2026-11-15T10:00:00Z",
                    }]))
                })
            },
        );
        wait_for_label(&mut h, "Anzeigen");
        into_list(&mut h);
        assert_eq!(on(&h), "Letzte");
        press(&mut h, egui::Key::ArrowUp);
        assert_eq!(on(&h), "Link Anzeigen");
        press(&mut h, egui::Key::Enter);
        wait_for_label(&mut h, "Nachricht 2");
        h.run_steps(3);
        assert_eq!(on(&h), "Nachricht 2");
        // The stop went with it: out and back in.
        into_list(&mut h);
        assert_eq!(on(&h), "Nachricht 2");
    }

    /// Enter on my only reaction takes it back: the chip goes, and the
    /// focus lands on its message instead of falling out of the list.
    #[test]
    fn taking_back_my_only_reaction_lands_on_its_message() {
        let mut liked = message(1, "Kommt ihr heute?");
        liked["reactions"] = json!([{"emoji": "👍", "user_ids": [crate::app::testkit::LENA]}]);
        let id = liked["id"].as_str().expect("id").to_owned();
        let mut taken_back = liked.clone();
        taken_back["reactions"] = json!([]);
        let (_config, _api, mut h) =
            open_with("list-reaction", vec![liked], move |method, path| {
                (method == "DELETE" && path.starts_with(&format!("/messages/{id}/reactions/")))
                    .then(|| Reply::json(taken_back.clone()))
            });
        into_list(&mut h);
        assert_eq!(on(&h), "Kommt ihr heute?");
        // The author's name leads the controls (GEL-313).
        press(&mut h, egui::Key::ArrowRight);
        assert_eq!(on(&h), "Link Jonas");
        press(&mut h, egui::Key::ArrowRight);
        assert_eq!(on(&h), "Button 👍: 1 Reaktion, du hast reagiert");
        press(&mut h, egui::Key::Enter);
        wait_for(&mut h, "the chip to go", |h| {
            h.query_by_label("👍: 1 Reaktion, du hast reagiert")
                .is_none()
        });
        h.run_steps(3);
        assert_eq!(on(&h), "Kommt ihr heute?");
    }

    /// The retry of failed older messages, drawn above the rows, is in the
    /// Tab order before the list: Shift+Tab from the list reaches it, and
    /// Tab from it enters the list.
    #[test]
    fn the_retry_of_older_messages_comes_before_the_list() {
        let pages = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // Without the gateway: it would ask for the first page again.
        let (_config, _api, mut h) =
            launch("list-retry", false, Vec::new(), move |method, path| {
                if method != "GET" || path != format!("/channels/{ALLGEMEIN}/messages") {
                    return None;
                }
                if pages.fetch_add(1, std::sync::atomic::Ordering::AcqRel) > 0 {
                    return Some(Reply::error(503, "internal"));
                }
                Some(Reply::json(
                    json!({"messages": numbered(30), "has_more": true}),
                ))
            });
        into_list(&mut h);
        assert_eq!(on(&h), "Nachricht 30");
        // At the top the older page is asked for, and fails.
        press(&mut h, egui::Key::Home);
        wait_for_label(&mut h, "Erneut laden");
        h.run_steps(3);
        assert_eq!(on(&h), "Nachricht 1");
        shift_tab(&mut h);
        assert_eq!(on(&h), "Button Erneut laden");
        tab(&mut h);
        assert_eq!(on(&h), "Nachricht 1");
    }

    /// Tab walks the open editor's own controls, and Tab from its last
    /// button leaves the list for the composer, also with rows after it.
    #[test]
    fn tab_from_the_editors_last_button_leaves_the_list() {
        for (name, messages) in [
            ("list-edit-tab", vec![mine(1, "Kommt ihr heute?")]),
            (
                "list-edit-tab-more",
                vec![mine(1, "Kommt ihr heute?"), message(2, "Nachricht 2")],
            ),
        ] {
            let (_config, _api, mut h) = open(name, messages);
            into_list(&mut h);
            press(&mut h, egui::Key::Home);
            assert_eq!(on(&h), "Kommt ihr heute?");
            // The author's name leads the controls (GEL-313).
            for _ in 0..7 {
                press(&mut h, egui::Key::ArrowRight);
            }
            assert_eq!(on(&h), "Button Nachricht bearbeiten");
            press(&mut h, egui::Key::Enter);
            wait_for_label(&mut h, "Speichern");
            h.run_steps(3);
            assert!(on(&h).starts_with("MultilineTextInput"), "{}", on(&h));
            tab(&mut h);
            assert_eq!(on(&h), "Button Emoji einfügen");
            tab(&mut h);
            assert_eq!(on(&h), "Button Abbrechen");
            tab(&mut h);
            assert_eq!(on(&h), "Button Speichern");
            tab(&mut h);
            assert_eq!(on(&h), "Button Anhängen", "{name}");
        }
    }
}
