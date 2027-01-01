//! `Avatar` and `PresenceAvatar` (components/Avatar.tsx, index.css
//! `.gel-avatar`, `.gel-presence-dot`): a circle with the picture, or the
//! initials on the tile tint of the person's account id.

use std::borrow::Cow;

use egui::{Color32, Pos2, Rect, Response, Sense, TextureHandle, Ui, Vec2, Widget};
use uuid::Uuid;

use crate::images::{Fit, Images};
use crate::initials::{initials, person_tone};
use crate::text::{self, Block};
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AvatarSize {
    /// 32px, initials 12px.
    #[default]
    Sm,
    /// 36px, 14px.
    Md,
    /// 64px, 20px.
    Lg,
    /// Any other size; initials at 3/8 of it.
    Px(u16),
}

impl AvatarSize {
    pub fn px(self) -> f32 {
        match self {
            Self::Sm => 32.0,
            Self::Md => 36.0,
            Self::Lg => 64.0,
            Self::Px(px) => f32::from(px),
        }
    }

    fn font(self) -> f32 {
        match self {
            Self::Sm => 12.0,
            Self::Md => 14.0,
            Self::Lg => 20.0,
            Self::Px(px) => (f32::from(px) * 0.375).round(),
        }
    }
}

/// Presence of `PresenceAvatar`: `o` online, `i` away, `d` do not disturb
/// (#590), `x` offline; `Invisible` only on your own avatar (web `v`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Online,
    Away,
    Dnd,
    Invisible,
    Offline,
}

impl Presence {
    pub fn label(self) -> &'static str {
        match self {
            Self::Online => gelabber_i18n::common::online(),
            Self::Away => gelabber_i18n::chat::presence_away(),
            Self::Dnd => gelabber_i18n::chat::presence_dnd(),
            Self::Invisible => gelabber_i18n::chat::presence_invisible(),
            Self::Offline => gelabber_i18n::common::offline(),
        }
    }

    /// `.gel-presence-dot` of `diameter` at `center`, with a 2px `ring`,
    /// told apart by shape as well as colour (GEL-111, index.css
    /// `.gel-presence-*`): online a filled green dot, away an orange
    /// crescent, do not disturb red with a bar across, offline a hollow
    /// grey ring. Your own invisible avatar looks offline.
    pub fn paint(
        self,
        painter: &egui::Painter,
        theme: &Theme,
        center: Pos2,
        diameter: f32,
        ring: egui::Color32,
    ) {
        let outer = diameter / 2.0;
        let inner = outer - 2.0;
        painter.circle_filled(center, outer, ring);
        match self {
            Self::Online => {
                painter.circle_filled(center, inner, theme.c.online);
            }
            Self::Away => crescent(painter, center, inner, theme.c.warning),
            Self::Dnd => {
                painter.circle_filled(center, inner, theme.c.danger);
                // 56 % wide, 24 % tall, in the ring's colour.
                let bar = Vec2::new(inner * 2.0 * 0.56, (inner * 2.0 * 0.24).max(1.5));
                painter.rect_filled(
                    Rect::from_center_size(center, bar),
                    crate::theme::corner(bar.y / 2.0),
                    ring,
                );
            }
            Self::Invisible | Self::Offline => {
                // The ring is a quarter of the coloured disc's diameter wide.
                painter.circle_filled(center, inner, theme.c.muted);
                painter.circle_filled(center, inner / 2.0, ring);
            }
        }
    }
}

/// Whether an avatar in `rect` plays its animation (GEL-330): in the open
/// profile card (`open`) and under the pointer, never under reduced motion.
pub fn plays(ui: &Ui, rect: Rect, open: bool) -> bool {
    (open || ui.rect_contains_pointer(rect)) && !crate::theme::motion::reduced(ui.ctx())
}

/// What an avatar of `url` in `rect` draws now (GEL-330): its still
/// picture, or while it [`plays`] its animation, the still standing in
/// until that is there. The animation is fetched only while it plays: an
/// uploaded animated avatar's `/animated` file, or a linked picture itself
/// (its first frame is the still). A row keeps an uploaded still small; the
/// open card keeps it large, for the viewer it opens in.
pub fn texture(
    ui: &Ui,
    images: &Images,
    rect: Rect,
    url: &str,
    open: bool,
) -> Option<TextureHandle> {
    let uploaded = if open {
        Fit::Full
    } else {
        Fit::of_avatar(rect.width(), ui.pixels_per_point())
    };
    // A linked picture is one download and one cache entry for both.
    let (animation, fit) = match crate::screens::settings::profile::animated_avatar_url(url) {
        Some(animation) => (Some(Cow::Owned(animation)), uploaded),
        None if !url.starts_with('/') => (Some(Cow::Borrowed(url)), Fit::Avatar),
        None => (None, uploaded),
    };
    let still = images
        .shown(ui.ctx(), url, fit)
        .texture()
        .cloned()
        .or_else(|| images.stand_in(ui.ctx(), url, fit));
    animation
        .filter(|_| plays(ui, rect, open))
        .and_then(|url| {
            images
                .frame(ui.ctx(), &url, true, Fit::Avatar)
                .texture()
                .cloned()
        })
        .or(still)
}

/// The away crescent: the disc of `radius` at `center` without the disc
/// of 3/4 its radius whose centre lies half a radius up and left of it.
/// Both arcs run between the two points where the circles cross; the strip
/// between them is the crescent, and a hairline along its edge in the same
/// colour smooths it as egui's own shapes are.
fn crescent(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    const STEPS: usize = 24;
    let cut_center = center - Vec2::splat(radius / 2.0);
    let cut = radius * 0.75;
    // The crossing points lie on the line through both centres' normal;
    // `a` is how far from `center` towards the cut their chord is.
    let d = (cut_center - center).length();
    let a = (d * d + radius * radius - cut * cut) / (2.0 * d);
    let toward = (cut_center - center) / d;
    let half_chord = (radius * radius - a * a).max(0.0).sqrt();
    let normal = Vec2::new(-toward.y, toward.x);
    let base = center + toward * a;
    let (p1, p2) = (base + normal * half_chord, base - normal * half_chord);
    let angle = |at: Pos2, of: Pos2| (of - at).y.atan2((of - at).x);
    // The outer arc goes the long way round (away from the cut), the
    // inner one the short way, inside the disc.
    let arc = |at: Pos2, r: f32, from: Pos2, to: Pos2, long: bool| -> Vec<Pos2> {
        let (start, end) = (angle(at, from), angle(at, to));
        let mut sweep = end - start;
        let tau = std::f32::consts::TAU;
        while sweep <= -std::f32::consts::PI {
            sweep += tau;
        }
        while sweep > std::f32::consts::PI {
            sweep -= tau;
        }
        if long {
            sweep -= sweep.signum() * tau;
        }
        (0..=STEPS)
            .map(|i| {
                let t = start + sweep * i as f32 / STEPS as f32;
                at + r * Vec2::new(t.cos(), t.sin())
            })
            .collect()
    };
    let outer = arc(center, radius, p1, p2, true);
    let inner = arc(cut_center, cut, p1, p2, false);
    let mut mesh = egui::Mesh::default();
    for (o, i) in outer.iter().zip(&inner) {
        mesh.colored_vertex(*o, color);
        mesh.colored_vertex(*i, color);
    }
    for k in 0..STEPS as u32 {
        let (o0, i0, o1, i1) = (2 * k, 2 * k + 1, 2 * k + 2, 2 * k + 3);
        mesh.add_triangle(o0, i0, o1);
        mesh.add_triangle(i0, i1, o1);
    }
    painter.add(mesh);
    let mut edge = outer;
    edge.extend(inner.into_iter().rev());
    painter.add(egui::Shape::closed_line(
        edge,
        egui::Stroke::new(0.5, color),
    ));
}

#[must_use]
pub struct Avatar<'a> {
    /// The account whose tint the initials sit on; `None` for authors
    /// without one, who get their name's tint.
    id: Option<Uuid>,
    name: &'a str,
    url: Option<&'a str>,
    images: Option<&'a Images>,
    /// In place of what is behind the address.
    picture: Option<&'a TextureHandle>,
    size: AvatarSize,
    presence: Option<Presence>,
    /// The colour behind the presence dot's 2px ring (`--lr-bg` by default).
    ring: Option<Color32>,
    /// In the open profile card: an animation plays without the pointer.
    open: bool,
}

impl<'a> Avatar<'a> {
    pub fn new(id: Option<Uuid>, name: &'a str) -> Self {
        Self {
            id,
            name,
            url: None,
            images: None,
            picture: None,
            size: AvatarSize::Sm,
            presence: None,
            ring: None,
            open: false,
        }
    }

    /// The picture; initials while it loads or when it fails.
    pub fn image(mut self, url: Option<&'a str>, images: &'a Images) -> Self {
        self.url = url.filter(|u| !u.is_empty());
        self.images = Some(images);
        self
    }

    /// A picture chosen but not uploaded yet, which has no address.
    pub fn picture(mut self, picture: Option<&'a TextureHandle>) -> Self {
        self.picture = picture;
        self
    }

    pub fn size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }

    pub fn presence(mut self, presence: Option<Presence>) -> Self {
        self.presence = presence;
        self
    }

    pub fn ring(mut self, color: Color32) -> Self {
        self.ring = Some(color);
        self
    }

    /// Shown in the open profile card: an animated picture plays.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Paints into `rect` (a square) without allocating.
    pub fn paint(&self, ui: &Ui, rect: Rect) {
        let theme = Theme::of(ui.ctx());
        let painter = ui.painter();
        let texture = match (self.url, self.images) {
            _ if self.picture.is_some() => self.picture.cloned(),
            (Some(url), Some(images)) => texture(ui, images, rect, url, self.open),
            _ => None,
        };
        let radius = rect.width() / 2.0;
        if let Some(texture) = texture {
            let round = egui::CornerRadius::same(radius.round() as u8);
            crate::images::paint_cover(painter, rect, round, &texture);
        } else {
            let tint = theme.tile(person_tone(self.id, self.name));
            painter.circle_filled(rect.center(), radius, tint);
            let style = text::glyph(self.size.font());
            let block = Block::single(ui, &initials(self.name), style, theme.c.text);
            block.paint(
                painter,
                Pos2::new(
                    rect.center().x - block.width() / 2.0,
                    rect.center().y - block.height() / 2.0,
                ),
            );
        }
        if let Some(presence) = self.presence {
            let dot = (rect.width() * 0.23).max(10.0);
            let dot_rect = Rect::from_min_max(rect.max - Vec2::splat(dot), rect.max);
            presence.paint(
                painter,
                &theme,
                dot_rect.center(),
                dot,
                self.ring.unwrap_or(theme.c.bg),
            );
        }
    }
}

impl Widget for Avatar<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(self.size.px()), Sense::hover());
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect);
        }
        match self.presence {
            Some(presence) => response.on_hover_text(presence.label()),
            None => response,
        }
    }
}

/// What a presence dot drawn into `image` (at `ppp` pixels per point, the
/// dot `diameter` points wide at `center`, with its `ring`) shows, read
/// from a few pixels: the centre, points up left, left and down right. An
/// invisible dot reads as offline, as it looks. `None`: none of the shapes.
#[cfg(test)]
pub(crate) fn drawn_presence(
    image: &image::RgbaImage,
    theme: &Theme,
    ppp: f32,
    center: Pos2,
    diameter: f32,
    ring: Color32,
) -> Option<Presence> {
    let inner = diameter / 2.0 - 2.0;
    let at = |dx: f32, dy: f32| -> [u8; 3] {
        let p = (center + Vec2::new(dx, dy) * inner) * ppp;
        let px = image.get_pixel(p.x as u32, p.y as u32).0;
        [px[0], px[1], px[2]]
    };
    let is = |px: [u8; 3], c: Color32| {
        px.iter()
            .zip(c.to_array())
            .all(|(a, b)| a.abs_diff(b) <= 24)
    };
    let c = theme.c;
    let (middle, up_left, left, down_right) =
        (at(0.0, 0.0), at(-0.35, -0.35), at(-0.8, 0.0), at(0.5, 0.5));
    if is(middle, c.online) && is(down_right, c.online) {
        Some(Presence::Online)
    } else if is(up_left, ring) && is(down_right, c.warning) {
        Some(Presence::Away)
    } else if is(middle, ring) && is(left, c.danger) && is(down_right, c.danger) {
        Some(Presence::Dnd)
    } else if is(middle, ring) && is(left, c.muted) && is(down_right, c.muted) {
        Some(Presence::Offline)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, Rect, Vec2, pos2};
    use egui_kittest::kittest::Queryable;
    use gelabber_client::Client;

    use super::*;
    use crate::app::testkit::{FakeApi, Reply, account, launcher, lena, wait_for, wait_until_idle};
    use crate::images::Images;
    use crate::images::tests::{animated_gif, png, serve};
    use crate::platform::paths::testing::TempConfig;

    /// Lena's animated upload (a version-8 UUID as its file name): its
    /// address serves the still, the animation is beside it.
    const STILL: &str =
        "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d";
    const AVATAR: &str = STILL;
    const ANIMATION: &str = "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d/animated";

    const LARGEST_AVATAR: &str =
        "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/2b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d";
    const LARGEST: &str = "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/2b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d/animated";

    /// The requests as the stand-in API logs them, without `/api`.
    fn get(url: &str) -> String {
        format!("GET {}", url.strip_prefix("/api").expect("an API path"))
    }

    /// Lena with the animated avatar, both files served.
    fn api() -> FakeApi {
        let mut me = lena();
        me["avatar_url"] = AVATAR.into();
        FakeApi::start(true, move |method, path, _| {
            account(&me, method, path).or_else(|| match format!("/api{path}") {
                p if method == "GET" && p == STILL => Some(Reply::file(png(4, 4))),
                p if method == "GET" && p == ANIMATION => Some(Reply::file(animated_gif(8, 8, 2))),
                _ => None,
            })
        })
    }

    /// The middle of Lena's avatar in the user panel.
    fn panel_avatar(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Pos2 {
        let button = h.get_by_role_and_label(egui::accesskit::Role::Button, "Lena");
        let rect = button.rect();
        pos2(rect.left() + 20.0, rect.center().y)
    }

    #[test]
    fn a_picture_shows_in_place_of_the_initials() {
        let rect = Rect::from_min_size(pos2(20.0, 30.0), Vec2::splat(40.0));
        let url = "/api/avatars/x/1.png";
        let at = crate::images::tests::drawn_picture(url, |ui, images| {
            Avatar::new(None, "Lena")
                .image(Some(url), images)
                .paint(ui, rect);
        });
        assert_eq!(at, rect);
    }

    /// GEL-330: the user panel shows the still and asks for nothing more;
    /// the pointer over the avatar fetches the animation.
    #[test]
    fn the_animation_is_fetched_only_under_the_pointer() {
        let _config = TempConfig::new("avatar-hover");
        let api = api();
        let mut h = launcher(&api, "/");
        wait_for(&mut h, "the still", |_| api.saw(&get(STILL)));
        wait_until_idle(&mut h);
        assert!(!api.saw(&get(ANIMATION)));
        let at = panel_avatar(&h);
        h.event(egui::Event::PointerMoved(at));
        wait_for(&mut h, "the animation", |_| api.saw(&get(ANIMATION)));
    }

    /// Under reduced motion nothing plays, not even under the pointer.
    #[test]
    fn reduced_motion_never_fetches_the_animation() {
        let _config = TempConfig::new("avatar-reduced-motion");
        let api = api();
        let mut h = launcher(&api, "/");
        crate::screens::settings::prefs::update(&h.ctx, |p| {
            p.motion = crate::screens::settings::prefs::Motion::Reduce;
        });
        wait_for(&mut h, "the still", |_| api.saw(&get(STILL)));
        let at = panel_avatar(&h);
        h.event(egui::Event::PointerMoved(at));
        wait_until_idle(&mut h);
        assert!(!api.saw(&get(ANIMATION)));
    }

    /// The profile card plays the animation without the pointer.
    #[test]
    fn the_profile_card_plays_the_animation() {
        let _config = TempConfig::new("avatar-card");
        let api = api();
        let mut h = launcher(&api, "/settings/profile");
        wait_for(&mut h, "the animation", |_| api.saw(&get(ANIMATION)));
    }

    /// Under the pointer the frames follow each other, 10 s each; away
    /// from it the still is back. A linked picture plays itself.
    #[test]
    fn under_the_pointer_the_frames_play() {
        let origin = serve(vec![
            (AVATAR, png(4, 4)),
            (ANIMATION, animated_gif(8, 8, 2)),
            ("/link.gif", animated_gif(6, 6, 2)),
            // The most frames of the largest size the server takes.
            (LARGEST, animated_gif(512, 512, 200)),
        ]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(10.0, 10.0), Vec2::splat(32.0));
        let draw = |url: &str, time: f64, pointer: Option<Pos2>| {
            let event = match pointer {
                Some(at) => egui::Event::PointerMoved(at),
                None => egui::Event::PointerGone,
            };
            let input = egui::RawInput {
                time: Some(time),
                events: vec![event],
                ..Default::default()
            };
            let mut drawn = None;
            let mut output = ctx.run_ui(input, |ui| {
                drawn = texture(ui, &images, rect, url, false);
            });
            output.textures_delta.clear();
            drawn.map(|t| (t.id(), t.resolution()))
        };
        let sized = |size: [usize; 2]| {
            move |d: &Option<(egui::TextureId, [usize; 2])>| d.is_some_and(|(_, s)| s == size)
        };
        let settle = |url: &str, time: f64, pointer: Option<Pos2>, size: [usize; 2]| {
            let mut last = None;
            crate::app::testkit::eventually("the picture", || {
                last = draw(url, time, pointer);
                sized(size)(&last)
            });
            last.expect("drawn").0
        };
        settle(AVATAR, 0.0, None, [4, 4]);
        let first = settle(AVATAR, 0.0, Some(rect.center()), [8, 8]);
        let second = settle(AVATAR, 11.0, Some(rect.center()), [8, 8]);
        assert_ne!(first, second, "the second frame");
        settle(AVATAR, 12.0, None, [4, 4]);

        let link = format!("{origin}/link.gif");
        let first = settle(&link, 20.0, Some(rect.center()), [6, 6]);
        let second = settle(&link, 31.0, Some(rect.center()), [6, 6]);
        assert_ne!(first, second, "the link's second frame");
        // The pass the pointer leaves in still has it.
        draw(&link, 32.0, None);
        let still = settle(&link, 33.0, None, [6, 6]);
        assert_eq!(still, settle(&link, 43.0, None, [6, 6]), "a still");

        let first = settle(LARGEST_AVATAR, 50.0, Some(rect.center()), [256, 256]);
        let second = settle(LARGEST_AVATAR, 61.0, Some(rect.center()), [256, 256]);
        assert_ne!(first, second, "the largest upload's second frame");
    }

    /// GEL-1055: a row holds an uploaded avatar as large as it is drawn, not
    /// as large as it was uploaded; the open card and a sharper screen get
    /// their larger one, and never show the initials on the way there.
    #[test]
    fn a_row_keeps_a_small_avatar_and_the_card_a_large_one() {
        const URL: &str = "/api/avatars/x/1.png";
        let origin = serve(vec![(URL, png(256, 256))]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let draw = |width: f32, scale: f32, open: bool| {
            ctx.set_pixels_per_point(scale);
            let rect = Rect::from_min_size(pos2(10.0, 10.0), Vec2::splat(width));
            let mut drawn = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                drawn = texture(ui, &images, rect, URL, open);
            });
            output.textures_delta.clear();
            drawn.map(|t| t.resolution()[0])
        };
        let settle = |width: f32, scale: f32, open: bool, side: usize| {
            crate::app::testkit::eventually("the avatar's size", || {
                draw(width, scale, open) == Some(side)
            });
        };
        // The scale holds from the pass after it was set.
        draw(36.0, 1.0, false);
        settle(36.0, 1.0, false, 128);
        assert_eq!(draw(64.0, 1.0, true), Some(128), "the card's stand-in");
        settle(64.0, 1.0, true, 256);
        assert_eq!(draw(36.0, 1.0, false), Some(128));
        assert_eq!(draw(65.0, 1.0, false), Some(256), "wider than a row");
        // A window moved to a sharper screen, and on to one that the small
        // size is not enough for.
        draw(64.0, 2.0, false);
        assert_eq!(draw(64.0, 2.0, false), Some(128));
        draw(36.0, 3.0, false);
        assert_eq!(draw(36.0, 3.0, false), Some(256));
    }

    /// A row whose own size cannot load shows the size that is there.
    #[test]
    fn an_avatar_that_fails_in_one_size_shows_in_another() {
        const URL: &str = "/api/avatars/x/1.png";
        let images = Images::new(Client::new("http://127.0.0.1:9").expect("client"));
        let ctx = egui::Context::default();
        images.put(&ctx, URL, [256, 256]);
        let rect = Rect::from_min_size(pos2(10.0, 10.0), Vec2::splat(36.0));
        crate::app::testkit::eventually("the row's size to fail", || {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let shown = texture(ui, &images, rect, URL, false).expect("the large one");
                assert_eq!(shown.resolution(), [256, 256]);
            });
            output.textures_delta.clear();
            images.failed_at(URL).is_some()
        });
    }

    /// GEL-111: each presence has its own shape, not only its colour, and
    /// your own invisible dot looks exactly like offline.
    #[test]
    fn each_presence_has_its_shape() {
        const PPP: f32 = 4.0;
        const ALL: [Presence; 5] = [
            Presence::Online,
            Presence::Away,
            Presence::Dnd,
            Presence::Offline,
            Presence::Invisible,
        ];
        let center = |i: usize| Pos2::new(20.0 + 30.0 * i as f32, 20.0);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(200.0, 40.0))
            .with_pixels_per_point(PPP)
            .renderer(crate::app::testkit::gpu_renderer())
            .build_ui(move |ui| {
                crate::theme::set(ui.ctx(), Theme::dark());
                let theme = Theme::dark();
                ui.painter().rect_filled(ui.max_rect(), 0.0, theme.c.bg);
                for (i, presence) in ALL.into_iter().enumerate() {
                    presence.paint(ui.painter(), &theme, center(i), 10.0, theme.c.bg);
                }
            });
        harness.run_steps(2);
        let image = harness.render().expect("render");
        let theme = Theme::dark();
        let read: Vec<Option<Presence>> = (0..ALL.len())
            .map(|i| drawn_presence(&image, &theme, PPP, center(i), 10.0, theme.c.bg))
            .collect();
        assert_eq!(
            read,
            [
                Some(Presence::Online),
                Some(Presence::Away),
                Some(Presence::Dnd),
                Some(Presence::Offline),
                Some(Presence::Offline),
            ]
        );
    }
}
