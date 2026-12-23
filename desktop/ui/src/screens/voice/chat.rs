//! The chat of a voice channel beside its stage (GEL-211,
//! components/VoiceChat.tsx, useVoiceChat.ts, voiceChatState.ts): how one
//! pass lays it out, the header's button with what is unread, and the short
//! preview of a new message over the stage while the chat is closed. The
//! shell draws the column itself (screens/shell.rs), the conversation is
//! screens/chat's.

use egui::{Color32, Id, Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::store::conversation_call;
use gelabber_i18n::chat as chat_texts;
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::layout::{self, ChatLayout};
use crate::screens::shell::common::{self, line};
// A preview counts and holds as a toast does (design review F3).
use crate::screens::shell::overlays::message_toasts::{self, Countdown};
use crate::text::{self, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Button, IconButton, count_badge, eased};

/// The chat of the voice channel on the page, as one pass lays it out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub server: Uuid,
    pub channel: Uuid,
    pub layout: ChatLayout,
    /// How it opens: beside the stage where folding the member list makes
    /// room (design review F1), else as `layout`.
    pub opening: ChatLayout,
    pub shown: bool,
}

fn plan_id() -> Id {
    Id::unique("gelabber-voice-chat-plan")
}

fn ask_id() -> Id {
    Id::unique("gelabber-voice-chat-ask")
}

fn preview_id() -> Id {
    Id::unique("gelabber-voice-chat-preview")
}

pub fn toggle_id() -> Id {
    Id::unique("gelabber-voice-chat-toggle")
}

/// Whether the chat shows (`chatShown`): not in Kino.
fn shown(kino: bool, open: bool) -> bool {
    !kino && open
}

fn closed_id(conversation: Uuid) -> Id {
    Id::unique(("gelabber-call-chat-closed", conversation))
}

/// Whether the person has the chat of `call` open. Beside a conversation's
/// call (GEL-322) it stands open until it is closed there: the page is the
/// conversation's.
fn opened(ctx: &egui::Context, call: (Uuid, Uuid), layout: ChatLayout) -> bool {
    match layout {
        ChatLayout::Column { .. } if conversation_call(call.0, call.1) => {
            !ctx.data(|d| d.get_temp::<bool>(closed_id(call.1)).unwrap_or(false))
        }
        _ => layout::chat_shown(ctx, call.1, layout),
    }
}

fn set_opened(ctx: &egui::Context, call: (Uuid, Uuid), layout: ChatLayout, shown: bool) {
    match layout {
        ChatLayout::Column { .. } if conversation_call(call.0, call.1) => {
            ctx.data_mut(|d| d.insert_temp(closed_id(call.1), !shown));
        }
        _ => layout::set_chat_shown(ctx, call.1, layout, shown),
    }
}

/// Whether only the member list's room keeps the chat from standing
/// beside the stage: a page `with` wide beside the list, `without` it
/// (useVoiceChat.ts `foldable`). The open chat then folds the list away
/// (layout.rs `set_members_chat_room`) rather than take the stage's place.
pub fn foldable(ctx: &egui::Context, with: f32, without: f32, stage: f32) -> bool {
    let chosen = layout::sidebars(ctx).chat;
    layout::chat_layout(with, chosen, stage) == ChatLayout::Panel
        && matches!(
            layout::chat_layout(without, chosen, stage),
            ChatLayout::Column { .. }
        )
}

/// The stage's minimum beside the chat of `channel` (`layout::stage_min`):
/// wider while more than a few people are in the room or, inside the call
/// (the only place a Live has a picture, page.rs), one of them is live
/// (design review F24).
pub fn stage_min(app: &AppCtx, server: Uuid, channel: Uuid) -> f32 {
    let inside = app.call.with_state(session::joined) == Some((server, channel));
    app.client.with_state(|s| {
        let people = s.voice.get(&server).map_or(0, |room| {
            room.values().filter(|o| o.channel_id == channel).count()
        });
        let live = inside
            && s.live
                .get(&server)
                .and_then(|channels| channels.get(&channel))
                .is_some_and(|users| !users.is_empty());
        layout::stage_min(people, live)
    })
}

/// Lays the chat of `channel` out for a page `page_width` wide and keeps
/// the result for the header's button and the toasts. `fold` is the
/// page's width without the member list where folding the list lets the
/// chat open beside the stage. A chat that was asked for (a toast, a
/// notification, a message link) opens.
pub fn plan(
    ctx: &egui::Context,
    app: &AppCtx,
    (server, channel): (Uuid, Uuid),
    page_width: f32,
    kino: bool,
    fold: Option<f32>,
) -> Plan {
    leave(ctx, Some(channel));
    let chosen = layout::sidebars(ctx).chat;
    let stage = stage_min(app, server, channel);
    let chat_layout = layout::chat_layout(page_width, chosen, stage);
    let opening = fold.map_or(chat_layout, |w| layout::chat_layout(w, chosen, stage));
    // So does the chat a message link points into (GEL-310) or a search is
    // asked for in (GEL-144), as the web's
    // `VoiceChatFrame wanted`.
    let asked = ctx.data(|d| d.get_temp::<Uuid>(ask_id())) == Some(channel)
        || crate::screens::chat::open_pending(ctx, channel);
    if asked {
        ctx.data_mut(|d| d.remove::<Uuid>(ask_id()));
        layout::reset_members_over_chat(ctx);
        set_opened(ctx, (server, channel), opening, true);
    }
    let plan = Plan {
        server,
        channel,
        layout: chat_layout,
        opening,
        shown: shown(kino, opened(ctx, (server, channel), chat_layout)),
    };
    ctx.data_mut(|d| d.insert_temp(plan_id(), plan));
    if plan.shown {
        dismiss_preview(ctx);
    }
    plan
}

/// The page shows no voice channel: nothing is planned, and a preview
/// goes with the stage it lay over.
pub fn clear(ctx: &egui::Context) {
    if planned(ctx).is_some() {
        leave(ctx, None);
        ctx.data_mut(|d| d.remove::<Plan>(plan_id()));
        dismiss_preview(ctx);
    }
}

/// The page goes on to `next`. Leaving a voice channel closes the chat
/// that covered its stage (`setVoiceChatPage`): it is open only until the
/// page is left, and the channel shows its stage on the next visit.
fn leave(ctx: &egui::Context, next: Option<Uuid>) {
    if planned(ctx).is_some_and(|p| Some(p.channel) != next) {
        layout::close_chat_panel(ctx);
    }
}

/// Tests: `plan` as if a pass had laid the page out.
#[cfg(test)]
pub fn set_planned(ctx: &egui::Context, plan: Plan) {
    ctx.data_mut(|d| d.insert_temp(plan_id(), plan));
}

pub fn planned(ctx: &egui::Context) -> Option<Plan> {
    ctx.data(|d| d.get_temp(plan_id()))
}

/// Whether the page has a chat for `channel`: its header gets the button.
pub fn offered(ctx: &egui::Context, channel: Uuid) -> bool {
    planned(ctx).is_some_and(|p| p.channel == channel)
}

/// Whether the page showed the chat of `channel` in the last pass: the
/// conversation in front, with its history and read marks.
pub fn showing(ctx: &egui::Context, channel: Uuid) -> bool {
    planned(ctx).is_some_and(|p| p.channel == channel && p.shown)
}

/// The voice channel on the page whose chat is closed
/// (`viewedConversation`): its messages are announced like those of any
/// other channel, over its stage.
pub fn closed_on_page(ctx: &egui::Context) -> Option<Uuid> {
    planned(ctx).filter(|p| !p.shown).map(|p| p.channel)
}

/// The fragment of a voice channel's path that opens its chat.
pub const FRAGMENT: &str = "chat";

/// The voice channel's page with its chat open: where a notification of
/// the chat's message leads.
pub fn path(server: Uuid, channel: Uuid) -> String {
    format!("/s/{server}/c/{channel}#{FRAGMENT}")
}

/// Whether a location's fragment asks for the chat ([`path`]).
pub fn asked_by(fragment: &str) -> bool {
    fragment == FRAGMENT
}

/// Opens the chat of this voice channel once its page is there
/// (`askForVoiceChat`).
pub fn ask(ctx: &egui::Context, channel: Uuid) {
    ctx.data_mut(|d| d.insert_temp(ask_id(), channel));
}

/// Opens or closes the chat as this pass laid it out. Opened, its composer
/// takes the focus as in any conversation; closed where it took the
/// stage's place, the focus goes back to the header's button, which comes
/// back with the stage.
pub fn set_shown(ctx: &egui::Context, plan: Plan, shown: bool) {
    // In Kino the chat opens once Kino has made way (design review F4):
    // the page then lays it out as it is without Kino.
    if shown && super::stage::kino(ctx) {
        super::stage::set_kino(ctx, false);
        ask(ctx, plan.channel);
        return;
    }
    layout::reset_members_over_chat(ctx);
    let how = if shown { plan.opening } else { plan.layout };
    set_opened(ctx, (plan.server, plan.channel), how, shown);
    if plan.layout == ChatLayout::Panel && !shown {
        ctx.memory_mut(|m| m.request_focus(toggle_id()));
    }
}

/// `chatKey`: C shows or hides the chat (design review F8), as K does
/// Kino; keys with Strg, Alt, ⌘ or Umschalt stay the shell's, and so does
/// the push-to-talk key.
pub fn chat_key(
    key: egui::Key,
    modifiers: egui::Modifiers,
    repeat: bool,
    ptt: Option<egui::Key>,
) -> bool {
    !(modifiers.ctrl || modifiers.command || modifiers.mac_cmd || modifiers.alt || modifiers.shift)
        && !repeat
        && Some(key) != ptt
        && key == egui::Key::C
}

/// Takes C from this frame's keys for the chat of `plan`, on the voice
/// channel's page and in Kino: not while a field has the keys, a dialog
/// is open or a picture fills the window.
pub fn keys(ui: &Ui, plan: Plan) {
    let ctx = ui.ctx();
    if !super::zoom::keyboard_free(ctx)
        || super::page::dialog_over(ctx)
        || super::page::fullscreen_open(ctx)
    {
        return;
    }
    let ptt = super::page::window_ptt(ctx);
    let mut pressed = false;
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat,
                modifiers,
            } = e
            else {
                return true;
            };
            let ptt = super::page::ptt_of(ptt, *key, *physical_key);
            if chat_key(*key, *modifiers, *repeat, ptt) {
                pressed = true;
                return false;
            }
            true
        });
    });
    if pressed {
        set_shown(ctx, plan, !plan.shown);
    }
}

/// The header's Chat button (`VoiceChatToggle`), ending at `right`: lit
/// while the chat is open, with the unread badge while it is closed.
pub fn button(ui: &mut Ui, app: &AppCtx, channel: Uuid, right: f32, mid: f32) {
    let Some(plan) = planned(ui.ctx()).filter(|p| p.channel == channel) else {
        return;
    };
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let rect = Rect::from_min_size(pos2(right - 32.0, mid - 16.0), Vec2::splat(32.0));
    let badge = if plan.shown {
        gelabber_client::Badge::default()
    } else {
        let now = chrono::Utc::now();
        app.client.with_state(|s| s.channel_badge(channel, now))
    };
    let label = if plan.shown {
        texts::chat_hide()
    } else {
        texts::chat_show()
    };
    let response = ui.interact(rect, toggle_id(), Sense::click());
    // The name stays "Chat"; what is unread is the button's description,
    // as the web's `aria-describedby` on its badge.
    response.widget_info(|| {
        let mut info =
            egui::WidgetInfo::labeled(egui::Role::Button, true, chat_texts::voice_chat_title());
        info.selected = Some(plan.shown);
        info
    });
    common::describe_unread(ui, &response, badge);
    let lit = plan.shown || response.hovered();
    let fill = eased(
        ui.ctx(),
        toggle_id().with("fill"),
        lit,
        Color32::TRANSPARENT,
        c.hover,
    );
    ui.painter().rect_filled(rect, corner(7.0), fill);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, 7.0, &theme);
    }
    icons::paint_centered(
        ui.painter(),
        Icon::ChatLines,
        rect,
        18.0,
        if lit { c.text } else { c.muted },
    );
    // `.voice-chat-toggle-badge`: the count over the top right corner,
    // ringed in the header's colour; a dot inside it.
    if badge.count > 0 {
        count_badge(
            ui.painter(),
            ui,
            pos2(rect.right() + 4.0, rect.top() - 4.0 + 18.0),
            u32::try_from(badge.count).unwrap_or(u32::MAX),
            Some(c.bg),
        );
    } else if badge.dot {
        let center = pos2(rect.right() - 2.0 - 4.0, rect.top() + 2.0 + 4.0);
        ui.painter().circle_filled(center, 4.0 + 2.0, c.bg);
        ui.painter().circle_filled(center, 4.0, c.accent);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    Tooltip::new(label).on_hover(&response, Side::Below);
    if response.clicked() {
        set_shown(ui.ctx(), plan, !plan.shown);
    }
}

/// A new message of the closed chat (`ChatPreview`).
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub channel: Uuid,
    /// The name it shows: the viewer's nickname for them (GEL-313).
    pub author: String,
    /// Their account name, which the picture's initials keep.
    pub account: String,
    pub avatar: Option<String>,
    /// Whose picture it has: its initials sit on their tint.
    pub person: Option<Uuid>,
    pub text: String,
    pub mentioned: bool,
}

/// Shows `preview` over the stage for as long as a toast. A message of
/// the same burst counts on it (`toasts.ts` `push`); a later one takes its
/// place and counts anew.
pub fn show_preview(ctx: &egui::Context, preview: Preview, now: f64) {
    let shown = ctx.data(|d| d.get_temp::<(Preview, Countdown)>(preview_id()));
    let countdown = match shown {
        Some((old, mut countdown)) if old.channel == preview.channel && countdown.stacks(now) => {
            countdown.bump(now, preview.mentioned);
            countdown
        }
        _ => Countdown::new(now, preview.mentioned),
    };
    ctx.data_mut(|d| d.insert_temp(preview_id(), (preview, countdown)));
}

pub fn dismiss_preview(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<(Preview, Countdown)>(preview_id()));
}

/// The preview on screen at `now` for `channel`, if any, with how many
/// messages it counts.
pub fn preview_at(ctx: &egui::Context, channel: Uuid, now: f64) -> Option<(Preview, u32)> {
    let (preview, countdown) = ctx.data(|d| d.get_temp::<(Preview, Countdown)>(preview_id()))?;
    if !countdown.alive(now) {
        dismiss_preview(ctx);
        return None;
    }
    (preview.channel == channel).then_some((preview, countdown.count))
}

/// Holds the preview while the pointer or the focus is on it, as a toast.
fn hold_preview(ctx: &egui::Context, held: bool, now: f64) {
    if let Some((preview, mut countdown)) =
        ctx.data(|d| d.get_temp::<(Preview, Countdown)>(preview_id()))
    {
        countdown.hold(held, now);
        ctx.data_mut(|d| d.insert_temp(preview_id(), (preview, countdown)));
    }
}

/// "Jonas · 2 neu" for a burst, as a toast counts it.
fn preview_who(preview: &Preview, count: u32) -> String {
    if count > 1 {
        chat_texts::toast_new_count(&preview.author, u64::from(count))
    } else {
        preview.author.clone()
    }
}

/// The card's name: "Chat öffnen: {author}: {preview}".
fn preview_label(preview: &Preview, count: u32) -> String {
    let who = preview_who(preview, count);
    if preview.mentioned {
        texts::chat_preview_mentioned_label(&who, &preview.text)
    } else {
        texts::chat_preview_label(&who, &preview.text)
    }
}

/// The preview's live region (`aria-live="polite"` on the web, design
/// review F14): a status node over the stage's corner that is there while
/// the closed chat can show a preview, before any message, and says the
/// card on screen ("Jonas: Kommt noch wer?"), so a screen reader announces
/// each new one. AccessKit
/// announces a node only once `live` is set on it.
fn announce_preview(ui: &Ui, stage: Rect, shown: Option<&(Preview, u32)>) {
    let rect = Rect::from_min_size(pos2(stage.right() - 1.0, stage.top()), Vec2::splat(1.0));
    let id = preview_id().with("live");
    let response = ui.interact(rect, id, Sense::hover());
    // What the card says, without the button's "Chat öffnen:".
    let said = shown
        .map(|(preview, count)| {
            let who = preview_who(preview, *count);
            if preview.mentioned {
                format!(
                    "{who} {}: {}",
                    texts::chat_preview_mentioned(),
                    preview.text
                )
            } else {
                format!("{who}: {}", preview.text)
            }
        })
        .unwrap_or_default();
    crate::widgets::announce(&response, egui::Role::Status, &said);
    ui.ctx()
        .accesskit_node_builder(id, |n| n.set_live(egui::accesskit::Live::Polite));
}

const WHO: TextStyle = text::UI.weight(600.0);
/// "Vorschau ausschalten": a small ghost button.
const OFF_HEIGHT: f32 = 32.0;

/// Draws the preview over the top right corner of `stage`, under the Chat
/// button it opens (`.voice-chat-preview`, design review F17): `top` under
/// its upper edge, clear of the stage's header or Kino's picture buttons,
/// `right` in from its side, and under the window's message toasts where
/// they reach over that corner. A click opens the chat; "Vorschau
/// ausschalten" on the card turns the setting off.
pub fn preview(ui: &mut Ui, app: &mut AppCtx, stage: Rect, top: f32, right: f32) {
    let ctx = ui.ctx().clone();
    let Some(plan) = planned(&ctx).filter(|p| !p.shown) else {
        return;
    };
    let now = ctx.input(|i| i.time);
    let shown = preview_at(&ctx, plan.channel, now);
    announce_preview(ui, stage, shown.as_ref());
    let Some((preview, count)) = shown else {
        return;
    };
    let who_text = preview_who(&preview, count);
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let width = 320.0_f32.min(stage.width() - 2.0 * right);
    // "Vorschau ausschalten" on a line of its own: 4 under the text, 32 high.
    let height = 2.0 + 24.0 + WHO.line_px() + 2.0 + 21.0 + 4.0 + OFF_HEIGHT;
    let left = stage.right() - right - width;
    let mut y_top = stage.top() + top;
    // Where the message toasts reach over that corner the card starts 12
    // under them.
    if let Some(bottom) = message_toasts::bottom(&ctx)
        && message_toasts::left(ctx.content_rect()) < left + width
    {
        y_top = y_top.max((bottom + 12.0).ceil());
    }
    let rect = Rect::from_min_size(pos2(left, y_top), Vec2::new(width, height));
    super::floating::set_chat_preview(&ctx, rect);
    let card = ui.interact(rect, preview_id().with("card"), Sense::click());
    card.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, preview_label(&preview, count))
    });
    let hover = ui.rect_contains_pointer(rect);
    if hover {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // Read or used, it stays.
    hold_preview(&ctx, hover || card.has_focus(), now);
    let painter = ui.painter().clone();
    let fill = message_toasts::paint_card(&painter, &theme, rect, hover, preview.mentioned);
    let avatar = Rect::from_min_size(rect.min + Vec2::splat(13.0), Vec2::splat(32.0));
    common::avatar(
        ui,
        app.images,
        avatar,
        preview.person,
        &preview.account,
        preview.avatar.as_deref(),
        12.0,
        1.0,
        fill,
    );
    let x = avatar.right() + 12.0;
    let max = rect.right() - 41.0 - x;
    let mut y = rect.top() + 13.0;
    let who = line(ui, &who_text, WHO, c.text, max);
    who.paint(&painter, pos2(x, y));
    if preview.mentioned {
        line(
            ui,
            &format!(" {}", texts::chat_preview_mentioned()),
            text::UI.weight(400.0),
            c.muted,
            (max - who.width()).max(0.0),
        )
        .paint(&painter, pos2(x + who.width(), y));
    }
    y += WHO.line_px() + 2.0;
    line(ui, &preview.text, text::BODY, c.muted, max).paint(&painter, pos2(x, y));
    y += 21.0 + 4.0;
    let off_button = Button::new(texts::chat_preview_off())
        .ghost()
        .small()
        .height(OFF_HEIGHT);
    let off_rect = Rect::from_min_size(
        pos2(x, y),
        Vec2::new(off_button.natural_width(ui), OFF_HEIGHT),
    );
    let off = ui.put(off_rect, off_button).clicked();
    let close = Rect::from_min_size(
        pos2(rect.right() - 6.0 - 28.0, rect.top() + 6.0),
        Vec2::splat(28.0),
    );
    if ui
        .add(
            IconButton::new(Icon::Close, texts::chat_preview_close())
                .size(28.0)
                .icon_size(14.0)
                .at(close),
        )
        .clicked()
    {
        dismiss_preview(&ctx);
    } else if off {
        dismiss_preview(&ctx);
        crate::screens::settings::prefs::update(&ctx, |p| p.voice_chat_preview = false);
    } else if card.clicked() {
        dismiss_preview(&ctx);
        set_shown(&ctx, plan, true);
    }
    // Gone by itself once its time is up.
    if let Some(until) = ctx
        .data(|d| d.get_temp::<(Preview, Countdown)>(preview_id()))
        .and_then(|(_, countdown)| countdown.ends())
    {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((until - now).max(0.0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::shell::overlays::message_toasts::{HOLD, RELEASE_MIN, STACK};

    fn preview(channel: Uuid, text: &str) -> Preview {
        Preview {
            channel,
            author: "Ada".into(),
            account: "Ada".into(),
            avatar: None,
            person: None,
            text: text.into(),
            mentioned: false,
        }
    }

    #[test]
    fn an_open_chat_shows_but_not_in_kino() {
        assert!(shown(false, true));
        assert!(!shown(false, false));
        // Kino hides everything but the stage.
        assert!(!shown(true, true));
    }

    #[test]
    fn a_preview_stays_as_long_as_a_toast_and_counts_from_the_newest() {
        let ctx = egui::Context::default();
        let lobby = Uuid::from_u128(1);
        show_preview(&ctx, preview(lobby, "Hallo"), 10.0);
        assert_eq!(
            preview_at(&ctx, lobby, 10.0 + HOLD - 0.01).map(|(p, _)| p),
            Some(preview(lobby, "Hallo"))
        );
        show_preview(&ctx, preview(lobby, "Noch da?"), 15.0);
        assert_eq!(
            preview_at(&ctx, lobby, 15.0 + HOLD - 0.01).map(|(p, _)| p.text),
            Some("Noch da?".into())
        );
        assert_eq!(preview_at(&ctx, lobby, 15.0 + HOLD), None);
        // Gone for good, not only out of sight.
        assert_eq!(preview_at(&ctx, lobby, 15.0), None);
    }

    /// Design review F3: a burst counts on the preview, as on a toast.
    #[test]
    fn a_burst_counts_on_the_preview() {
        let ctx = egui::Context::default();
        let lobby = Uuid::from_u128(1);
        show_preview(&ctx, preview(lobby, "Hallo"), 10.0);
        show_preview(&ctx, preview(lobby, "Noch da?"), 10.0 + STACK / 2.0);
        assert_eq!(
            preview_at(&ctx, lobby, 11.0),
            Some((preview(lobby, "Noch da?"), 2))
        );
        // After the burst a message counts anew.
        show_preview(&ctx, preview(lobby, "Und jetzt?"), 20.0);
        assert_eq!(preview_at(&ctx, lobby, 20.0).map(|(_, n)| n), Some(1));
    }

    /// Design review F3: read, the preview stays; let go, a moment is left.
    #[test]
    fn a_held_preview_stays() {
        let ctx = egui::Context::default();
        let lobby = Uuid::from_u128(1);
        show_preview(&ctx, preview(lobby, "Hallo"), 0.0);
        hold_preview(&ctx, true, HOLD - 0.5);
        assert!(preview_at(&ctx, lobby, HOLD * 3.0).is_some());
        hold_preview(&ctx, false, HOLD * 3.0);
        assert!(preview_at(&ctx, lobby, HOLD * 3.0 + RELEASE_MIN - 0.01).is_some());
        assert!(preview_at(&ctx, lobby, HOLD * 3.0 + RELEASE_MIN).is_none());
    }

    /// Design review F4: opening the chat in Kino (its preview, C) leaves
    /// Kino, and the chat opens as the page lays it out without Kino.
    #[test]
    fn opening_the_chat_in_kino_leaves_kino() {
        let ctx = egui::Context::default();
        let lobby = Uuid::from_u128(1);
        crate::screens::voice::stage::set_kino(&ctx, true);
        let plan = Plan {
            server: Uuid::from_u128(9),
            channel: lobby,
            layout: ChatLayout::Panel,
            opening: ChatLayout::Panel,
            shown: false,
        };
        set_shown(&ctx, plan, true);
        assert!(!crate::screens::voice::stage::kino(&ctx));
        assert_eq!(ctx.data(|d| d.get_temp::<Uuid>(ask_id())), Some(lobby));
    }

    /// Design review F8: C alone, as `chatKey`.
    #[test]
    fn c_alone_is_the_chats_key() {
        use egui::{Key, Modifiers};
        assert!(chat_key(Key::C, Modifiers::NONE, false, None));
        assert!(!chat_key(Key::C, Modifiers::COMMAND, false, None));
        assert!(!chat_key(Key::C, Modifiers::SHIFT, false, None));
        assert!(!chat_key(Key::C, Modifiers::NONE, true, None));
        // The push-to-talk key stays push-to-talk.
        assert!(!chat_key(Key::C, Modifiers::NONE, false, Some(Key::C)));
        assert!(!chat_key(Key::K, Modifiers::NONE, false, None));
    }

    #[test]
    fn a_preview_is_for_its_own_channel() {
        let ctx = egui::Context::default();
        show_preview(&ctx, preview(Uuid::from_u128(1), "Hallo"), 0.0);
        assert_eq!(preview_at(&ctx, Uuid::from_u128(2), 1.0), None);
    }

    #[test]
    fn a_chat_that_was_asked_for_opens_once_and_the_closed_one_is_not_in_front() {
        let ctx = egui::Context::default();
        let lobby = Uuid::from_u128(1);
        let stored = |shown| {
            ctx.data_mut(|d| {
                d.insert_temp(
                    plan_id(),
                    Plan {
                        server: Uuid::from_u128(9),
                        channel: lobby,
                        layout: ChatLayout::Panel,
                        opening: ChatLayout::Panel,
                        shown,
                    },
                )
            })
        };
        stored(false);
        assert_eq!(closed_on_page(&ctx), Some(lobby));
        assert!(!showing(&ctx, lobby));
        stored(true);
        assert_eq!(closed_on_page(&ctx), None);
        assert!(showing(&ctx, lobby));
        assert!(!showing(&ctx, Uuid::from_u128(2)));
        // Leaving the page: nothing is in front, a preview goes.
        show_preview(&ctx, preview(lobby, "Hallo"), 0.0);
        clear(&ctx);
        assert!(!showing(&ctx, lobby));
        assert_eq!(preview_at(&ctx, lobby, 1.0), None);
    }
}
