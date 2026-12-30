//! A server's own emoji as they are drawn (GEL-349; web
//! `.lr-server-emoji`): a picture where the server whose messages are shown
//! has it, else `:name:`.

use egui::{Color32, Context, Painter, Rect, TextureHandle, pos2};
use gelabber_client::{ServerEmoji, parse_emoji_token};
use uuid::Uuid;

use crate::images::{Fit, ImageState, Images};
use crate::theme::{Theme, corner};

/// No picture is drawn wider than this many times its height.
const WIDEST: f32 = 4.0;

/// The own emoji of the server whose messages are shown, and their pictures.
#[derive(Clone, Copy)]
pub struct OwnEmoji<'a> {
    pub list: &'a [ServerEmoji],
    pub images: &'a Images,
}

impl<'a> OwnEmoji<'a> {
    pub fn find(&self, id: Uuid) -> Option<&'a ServerEmoji> {
        self.list.iter().find(|emoji| emoji.id == id)
    }

    /// The one a reaction or a pick stands for.
    pub fn of(&self, emoji: &str) -> Option<&'a ServerEmoji> {
        parse_emoji_token(emoji).and_then(|(id, _)| self.find(id))
    }

    /// What the width of the emoji in `text` depends on besides the text:
    /// each one's name of today and its picture's proportions.
    pub fn widths(&self, ctx: &Context, text: &str) -> Vec<(&'a str, u32, bool)> {
        if !text.contains("<:") {
            return Vec::new();
        }
        let text = text.to_lowercase();
        self.list
            .iter()
            .filter(|emoji| text.contains(&emoji.id.to_string()))
            .map(|emoji| {
                let texture = self.images.peek(&emoji.url, Fit::Full);
                let failed = self.images.failed(ctx, &emoji.url, Fit::Full);
                let width = width(texture.as_ref(), 1.0);
                (emoji.name.as_str(), width.to_bits(), failed)
            })
            .collect()
    }
}

/// `emojiInWords`: a reaction or a pick in words, `:name:` for a server's
/// own emoji, under its name of today where it is in `known`.
pub fn in_words(emoji: &str, known: &[ServerEmoji]) -> String {
    let Some((id, name)) = parse_emoji_token(emoji) else {
        return emoji.to_owned();
    };
    known
        .iter()
        .find(|e| e.id == id)
        .map_or_else(|| format!(":{name}:"), ServerEmoji::code)
}

/// How wide a picture `height` tall is, in its own proportions; a square
/// while it loads.
pub fn width(texture: Option<&TextureHandle>, height: f32) -> f32 {
    let aspect = texture.map_or(1.0, TextureHandle::aspect_ratio);
    height * aspect.min(WIDEST)
}

/// Paints a picture in the middle of `place`, as large as fits.
pub fn paint_texture(painter: &Painter, texture: &TextureHandle, place: Rect) {
    let size = texture.resolution_vec2();
    let fit = (place.width() / size.x).min(place.height() / size.y);
    let rect = Rect::from_center_size(place.center(), size * fit);
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(texture.id(), rect, whole, Color32::WHITE);
}

/// [`paint_texture`] of the picture at `url`; a quiet tile where it cannot be
/// shown.
pub fn paint(painter: &Painter, images: &Images, url: &str, place: Rect) {
    let ctx = painter.ctx();
    match images.get(ctx, url) {
        ImageState::Ready(texture) => paint_texture(painter, &texture, place),
        ImageState::Failed => {
            let tile = place.shrink(place.height() * 0.1);
            let theme = Theme::of(ctx);
            painter.rect_filled(tile, corner(theme.radius.xs), theme.c.hover);
        }
        ImageState::Loading => {}
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::LazyLock;

    use gelabber_client::Client;

    use super::*;

    /// No server's emoji, for views that need some.
    pub(crate) fn none() -> OwnEmoji<'static> {
        OwnEmoji {
            list: &[],
            images: crate::images::tests::none(),
        }
    }

    /// The own emoji of a server: 1, `:party:`.
    pub(crate) static PARTY: LazyLock<[ServerEmoji; 1]> = LazyLock::new(|| [emoji(1, "party")]);

    /// Images that hold the picture of [`PARTY`], twice as wide as high.
    pub(crate) fn pictures(ctx: &Context) -> Images {
        let client = || Client::new("http://127.0.0.1:9").expect("client");
        let images = ctx.data_mut(|d| {
            d.get_temp_mut_or_insert_with(egui::Id::NULL, || Images::new(client()))
                .clone()
        });
        if images.peek(&PARTY[0].url, Fit::Full).is_none() {
            images.put(ctx, &PARTY[0].url, [64, 32]);
        }
        images
    }

    /// An emoji of a server, by its number and name.
    pub(crate) fn emoji(n: u128, name: &str) -> ServerEmoji {
        let id = Uuid::from_u128(n);
        ServerEmoji {
            id,
            name: name.into(),
            url: format!("/api/server-emoji/{}/{id}", Uuid::nil()),
            uploader_id: None,
            created_at: chrono::DateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn an_emoji_in_words_has_its_name_of_today() {
        let known = [emoji(1, "party")];
        let old = format!("<:fest:{}>", Uuid::from_u128(1));
        assert_eq!(in_words(&old, &known), ":party:");
        assert_eq!(in_words(&old, &[]), ":fest:");
        assert_eq!(in_words("🎉", &known), "🎉");
    }
}
