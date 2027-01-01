//! What the composer's field grows for: the emoji or the GIFs, over the
//! draft and on the same surface. The list gives way to it as it does to a
//! longer draft, so the last message stays in sight.
//!
//! composer.rs keeps the room and says where it is ([`Place`]); the page
//! fills it with [`show`] once the composer is drawn.

use egui::{Rect, Ui, vec2};
use gelabber_client::PickedGif;
use uuid::Uuid;

use super::emoji::Typed;
use super::own_emoji::OwnEmoji;
use super::{ChatState, emoji, emoji_usage, gif};
use crate::app::AppCtx;
use crate::theme::{Theme, motion};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tray {
    Emoji,
    Gif,
}

/// Where the composer has its tray in this frame.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    kind: Tray,
    /// All of it, from the field's upper edge.
    rect: Rect,
    /// How far the field has grown for it.
    height: f32,
    /// The whole field: a press outside closes the tray.
    field: Rect,
    /// The button that opened it.
    pub button: Rect,
}

/// Inside the field's border.
const PAD: f32 = 8.0;
/// Four rows of emoji under the search.
const LEAST: f32 = 206.0;
const MOST: f32 = 320.0;

/// Between the tray and the page's header.
const GAP: f32 = 8.0;

/// The tray's height in a conversation `page_height` high that has `room`
/// for it.
pub fn full(page_height: f32, room: f32) -> f32 {
    let wanted = (page_height * 0.5).round().clamp(LEAST, MOST);
    wanted.min(room - GAP).max(0.0)
}

/// How much of it shows, 0 to 1: it grows in and out with the field.
pub fn shown(ctx: &egui::Context, channel: Uuid, open: bool) -> f32 {
    crate::widgets::motion::presence_in(
        ctx,
        ("composer-tray", channel),
        open,
        motion::PANEL,
        motion::PANEL_EXIT,
    )
}

impl Place {
    /// The tray `kind`, `full` high, `height` of it grown, at the top of
    /// `field`.
    pub fn new(kind: Tray, field: Rect, height: f32, full: f32) -> Self {
        let min = field.min + vec2(1.0, 1.0);
        Self {
            kind,
            rect: Rect::from_min_size(min, vec2(field.width() - 2.0, full)),
            height,
            field,
            button: Rect::NOTHING,
        }
    }
}

/// Fills the tray of the composer in `channel`, and does what is picked.
pub(super) fn show(
    ui: &mut Ui,
    app: &AppCtx,
    chat: &mut ChatState,
    channel: Uuid,
    me: Uuid,
    own: OwnEmoji,
) {
    let composer = chat.composers.entry(channel).or_default();
    let Some(place) = composer.tray_place else {
        // Closed: the next one opens afresh.
        if composer.tray_drawn {
            composer.tray_drawn = false;
            chat.tray = Default::default();
            chat.gif = Default::default();
        }
        return;
    };
    composer.tray_drawn = true;
    let open = composer.tray == Some(place.kind);
    let theme = Theme::of(ui.ctx());
    let grown = place.rect.with_max_y(place.rect.top() + place.height);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place.rect));
    ui.shrink_clip_rect(grown);
    ui.multiply_opacity(place.height / place.rect.height());
    if open {
        crate::widgets::popover::hold_keys(ui.ctx(), place.button);
    } else {
        ui.disable();
    }
    let area = place.rect.shrink2(vec2(PAD, 0.0));
    let area = Rect::from_min_max(area.min + vec2(0.0, PAD), area.max);
    let ground = theme.field.bg;
    let tone_open = chat.tray.tone_open();
    let mut close = false;
    match place.kind {
        Tray::Emoji => {
            let typed = composer.typed_emoji();
            let keys = std::mem::take(&mut composer.tray_keys);
            let asked = Typed {
                query: typed.as_ref().map(|(_, query)| query.as_str()),
                enter: keys.enter,
                down: keys.down,
            };
            let id = ("composer", channel);
            let state = &mut chat.tray;
            let picked = emoji::body(&mut ui, id, area, ground, me, own, &[], asked, state);
            if let Some((emoji, keep_open)) = picked.filter(|_| open) {
                emoji_usage::record(ui.ctx(), me, &emoji, emoji_usage::Use::Insert);
                if let Some(typed) = typed {
                    composer.take_typed(&typed);
                }
                // With Shift it stays open and keeps the keyboard; the next
                // emoji goes after this one.
                composer.insert(&emoji, !keep_open || keys.enter.is_some());
                app.client.typing_input(channel, &composer.draft);
                close = !keep_open;
            }
        }
        Tray::Gif => {
            let state = &mut chat.gif;
            let picked = gif::body(&mut ui, area, ground, app.client, app.images, state);
            if let Some(picked) = picked.filter(|_| open) {
                take_gif(app, chat, channel, picked);
                close = true;
            }
        }
    }
    let composer = chat.composers.entry(channel).or_default();
    if !open {
        return;
    }
    let ctx = ui.ctx();
    if !tone_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        close = true;
    }
    if close {
        composer.tray = None;
        composer.focus = true;
        ctx.request_repaint();
    }
    let outside = ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|at| !place.field.contains(at))
    });
    // The skin tones hang out of the field.
    if outside && !tone_open {
        composer.tray = None;
        ctx.request_repaint();
    }
}

/// With a text it waits for it; alone it is sent at once.
fn take_gif(app: &AppCtx, chat: &mut ChatState, channel: Uuid, picked: PickedGif) {
    let composer = chat.composers.entry(channel).or_default();
    if composer.holds_gifs() {
        composer.gif = Some(picked);
        composer.set_file_error(None);
    } else {
        let reply = composer.reply.take().map(super::composer::Replying::sent);
        app.client.send_gif(channel, "", picked, reply);
        chat.panes.entry(channel).or_default().to_latest = true;
    }
}
