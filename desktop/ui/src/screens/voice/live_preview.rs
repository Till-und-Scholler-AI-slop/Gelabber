//! The preview pictures of Lives (GEL-222) for who has not joined: the
//! overview's card, the header's pill and a card at a "Live" mark. In memory
//! only, as long as the client has them. Decoration: what is live is said in
//! words there, so nothing here has a name for screen readers.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{
    Align2, Color32, Id, Order, Painter, Rect, Stroke, StrokeKind, TextureHandle, pos2, vec2,
};
use gelabber_client::{Client, LivePicture};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::images::{self, Limit};
use crate::theme::{Theme, corner};

/// A server, a voice channel of it and who is live there.
type Live = (Uuid, Uuid, Uuid);

/// The decoded picture of one Live, and which of the client's it is.
#[derive(Default)]
struct Held {
    /// [`LivePicture::live`] and [`LivePicture::serial`], of the one decoded
    /// last or now.
    of: (u64, u64),
    texture: Option<TextureHandle>,
}

type Pictures = Arc<Mutex<HashMap<Live, Held>>>;

fn pictures(ctx: &egui::Context) -> Pictures {
    let id = Id::unique("gelabber-live-previews");
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Pictures>(id).clone())
}

/// The picture of `user`'s Live in `channel`, for a place that shows it now:
/// only that loads it. The one before stays until a newer one is decoded.
/// None before a content notice not confirmed yet (GEL-264).
pub fn texture(
    ctx: &egui::Context,
    client: &Client,
    (server, channel, user): Live,
) -> Option<TextureHandle> {
    let live = (server, channel, user);
    if client.with_state(|s| s.content_hidden(server, channel)) {
        return None;
    }
    let picture = client.live_preview(server, channel, user)?;
    let pictures = pictures(ctx);
    let (texture, new) = {
        let mut pictures = pictures.lock();
        let held = pictures.entry(live).or_default();
        let of = (picture.live, picture.serial);
        let new = held.of != of;
        if held.of.0 != picture.live {
            held.texture = None;
        }
        held.of = of;
        (held.texture.clone(), new)
    };
    if new {
        decode(ctx, live, picture);
    }
    texture
}

fn decode(ctx: &egui::Context, live: Live, picture: LivePicture) {
    let ctx = ctx.clone();
    images::decode_off_thread(Box::new(move || {
        let limit = Limit {
            max_side: 640,
            cover: None,
        };
        // A decoder that panics on a crafted file fails the picture, not the
        // worker.
        let image = std::panic::catch_unwind(|| images::decode_fitted(&picture.jpeg, &limit))
            .ok()
            .and_then(|frames| frames.into_iter().next());
        let Some((image, _)) = image else { return };
        let texture = ctx.load_texture("live-preview", image, images::PHOTO);
        let pictures = pictures(&ctx);
        if let Some(held) = pictures.lock().get_mut(&live)
            && held.of == (picture.live, picture.serial)
        {
            held.texture = Some(texture);
        }
        ctx.request_repaint();
    }));
}

/// Drops the pictures the client no longer has, once per frame: their Live
/// ended, they grew old, or the account signed out.
pub fn forget_old(ctx: &egui::Context, client: &Client) {
    let pictures = pictures(ctx);
    let mut pictures = pictures.lock();
    if !pictures.is_empty() {
        client.with_state(|s| {
            pictures.retain(|(server, channel, user), _| {
                s.live_picture(*server, *channel, *user).is_some()
            });
        });
    }
}

/// The picture covering `rect`.
pub fn cover(painter: &Painter, rect: Rect, radius: f32, texture: &TextureHandle) {
    let uv = images::cover_uv(texture.resolution_vec2(), rect.size());
    let shape = egui::epaint::RectShape::filled(rect, corner(radius), Color32::WHITE);
    painter.add(shape.with_texture(texture.id(), uv));
}

/// The card's 16:9 picture.
const CARD: egui::Vec2 = vec2(320.0, 180.0);

/// The whole picture in a tooltip's place at `anchor`: above it, or below
/// where there is no room.
pub fn card(ctx: &egui::Context, anchor: Rect, texture: &TextureHandle) {
    let theme = Theme::of(ctx);
    let c = theme.c;
    let size = CARD + vec2(10.0, 10.0);
    let above = anchor.top() - 6.0 - size.y >= ctx.content_rect().top() + 8.0;
    let (y, align) = if above {
        (anchor.top() - 6.0, Align2::CENTER_BOTTOM)
    } else {
        (anchor.bottom() + 6.0, Align2::CENTER_TOP)
    };
    egui::Area::new(Id::unique("gelabber-live-preview-card"))
        .order(Order::Tooltip)
        .fixed_pos(pos2(anchor.center().x, y))
        .pivot(align)
        .interactable(false)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter();
            let radius = corner(theme.radius.sm);
            painter.add(theme.shadow_1.as_shape(rect, radius));
            painter.rect(
                rect,
                radius,
                c.elevated,
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            );
            let place = Rect::from_center_size(rect.center(), CARD);
            painter.rect_filled(place, radius, Color32::BLACK);
            let picture = texture.resolution_vec2().max(vec2(1.0, 1.0));
            let scale = (CARD / picture).min_elem();
            let picture = Rect::from_center_size(place.center(), picture * scale);
            cover(painter, picture, 0.0, texture);
        });
}
