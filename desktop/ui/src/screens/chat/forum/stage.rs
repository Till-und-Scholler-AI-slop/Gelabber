//! The files a post of a media channel is about (GEL-276, web
//! forums/PostMedia.tsx), one at a time, above its replies.

use egui::{Align2, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::PostCard;
use gelabber_i18n::forums as texts;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::chat::attachments::{self, Around, MediaAction, Sender};
use crate::text::{self, Block};
use crate::theme::{Theme, control};
use crate::widgets::{IconButton, announce};

const PAD: egui::Vec2 = vec2(20.0, 12.0);
const GAP: f32 = 8.0;
/// What a low page keeps for the replies.
const REPLIES_MIN: f32 = 160.0;

/// At the top of `page`; how high it is, and what was pressed. `editable`:
/// the reader's own post, whose alt texts they can change.
pub fn show(
    ui: &mut Ui,
    app: &AppCtx,
    page: Rect,
    post: &PostCard,
    (editable, spoilers_shown): (bool, bool),
) -> (f32, Option<MediaAction>) {
    let files = &post.media;
    let id = egui::Id::unique(("gelabber-post-media", post.id));
    let chosen: Option<Uuid> = ui.data(|d| d.get_temp(id));
    let at = files
        .iter()
        .position(|file| Some(file.id) == chosen)
        .unwrap_or(0);
    let window = ui.ctx().content_rect().height();
    let share = if window <= 600.0 { 0.3 } else { 0.45 };
    let steps = if files.len() > 1 {
        GAP + control::SM
    } else {
        0.0
    };
    let most = (window * share).min(page.height() - REPLIES_MIN - 2.0 * PAD.y - steps);
    let room = vec2(page.width() - 2.0 * PAD.x, most);
    if room.min_elem() < 40.0 {
        return (0.0, None);
    }
    let around = Around {
        editable: post.first_message_id.filter(|_| editable),
        spoilers_shown,
        ..Around::default()
    };
    let file = (&files[at], files.as_slice());
    let Some((media, width)) = attachments::large(ui, app.images, app.call, file, room, around)
    else {
        return (0.0, None);
    };
    let high = media.height.min(room.y);
    let height = 2.0 * PAD.y + high + steps;
    let rect = Rect::from_min_size(page.min, vec2(page.width(), height));
    let c = Theme::of(ui.ctx()).c;
    crate::gradient::paint_page(ui.painter(), rect);
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), rect.bottom() - 1.0);
    let named = ui.interact(rect, id, Sense::hover());
    announce(&named, egui::Role::Region, texts::post_media());

    let area = Rect::from_min_size(rect.min + PAD, vec2(room.x, high));
    let mut child = ui.new_child(UiBuilder::new().max_rect(area));
    let file_id = id.with(files[at].id);
    let paint = |ui: &mut Ui, top: f32| {
        let origin = pos2(area.center().x - width / 2.0, top);
        media.paint(ui, app.images, origin, file_id, &mut None)
    };
    let pressed = if media.height > high {
        egui::ScrollArea::vertical()
            .id_salt(file_id)
            .show(&mut child, |ui| {
                let size = vec2(room.x, media.height);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                paint(ui, rect.top())
            })
            .inner
    } else {
        paint(&mut child, area.top())
    };
    if files.len() > 1 {
        let line = Rect::from_min_size(
            pos2(rect.left(), area.bottom() + GAP),
            vec2(rect.width(), control::SM),
        );
        let step = stepper(ui, line, id, at, files.len());
        if let Some(next) = step {
            ui.data_mut(|d| d.insert_temp(id, files[next].id));
            ui.ctx().request_repaint();
        }
    }
    let action = pressed.map(|action| match post.first_message_id {
        Some(message) => action.sent(Sender::new(post.id, message, &post.author, post.created_at)),
        None => action,
    });
    (height, action)
}

/// "2 / 3" between the buttons to the file before and after, around the
/// ends; the one pressed for.
fn stepper(ui: &mut Ui, line: Rect, id: egui::Id, at: usize, count: usize) -> Option<usize> {
    let c = Theme::of(ui.ctx()).c;
    let words = format!("{} / {count}", at + 1);
    let block = Block::single(ui, &words, text::UI.weight(400.0), c.muted);
    let middle = Align2::CENTER_CENTER.anchor_size(line.center(), block.size());
    block.paint(ui.painter(), middle.min);
    let read = ui.interact(middle, id.with("place"), Sense::hover());
    announce(&read, egui::Role::Status, &words);
    let button =
        |x: f32| Rect::from_center_size(pos2(x, line.center().y), egui::Vec2::splat(control::SM));
    let reach = GAP + control::SM / 2.0;
    let sides = [
        (
            2,
            texts::post_previous_file(),
            middle.left() - reach,
            at + count - 1,
        ),
        (0, texts::post_next_file(), middle.right() + reach, at + 1),
    ];
    let mut next = None;
    for (turn, label, x, to) in sides {
        let side = IconButton::new(Icon::ArrowRight, label)
            .turned(turn)
            .icon_size(18.0)
            .at(button(x));
        if ui.push_id(label, |ui| ui.add(side)).inner.clicked() {
            next = Some(to % count);
        }
    }
    next
}
