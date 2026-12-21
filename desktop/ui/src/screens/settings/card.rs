//! "Profil" (pages/ProfileForm.tsx) and the card itself
//! (components/ProfileCard.tsx, profileCard.css) with the avatar
//! decorations of index.css (`.gel-deco-*`), for member dialogs too.

use egui::{
    Color32, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use gelabber_client::{ProfilePatch, User};
use gelabber_i18n::{auth, common, settings as texts};

use super::controls::{self, ImageEvent, ImageFlow};
use super::profile::{
    avatar_field_after_removal, is_uploaded_avatar, uploaded, validate_avatar_url,
};
use super::{adopt_user, op_pending, settled};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::images::{ImageState, Images};
use crate::rules::{Failure, FormErrors, field_message, validate_name};
use crate::screens::auth::form_error;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, hex, mix};
use crate::username;
use crate::widgets::crop::CropTarget;
use crate::widgets::field::layout_unit;
use crate::widgets::{
    Avatar, AvatarSize, Button, IconButton, InlineStatus, Presence, StatusTone, TextField, eased,
};

pub const BIO_MAX: usize = 190;
pub const PRONOUNS_MAX: usize = 40;
pub const STATUS_TEXT_MAX: usize = 80;
pub const DECORATIONS: [&str; 4] = ["ring", "glow", "rainbow", "stars"];

pub fn decoration_label(d: &str) -> &'static str {
    match d {
        "ring" => texts::card_decoration_ring(),
        "glow" => texts::card_decoration_glow(),
        "rainbow" => texts::card_decoration_rainbow(),
        "stars" => texts::card_decoration_stars(),
        _ => texts::card_decoration_none(),
    }
}

/// `safeColor`: `#rrggbb` only.
pub fn safe_color(value: Option<&str>) -> Option<Color32> {
    let v = value?;
    let digits = v.strip_prefix('#')?;
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok().map(hex)
}

pub fn color_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// What a card shows (`CardPerson`).
#[derive(Clone, Debug, Default)]
pub struct CardPerson {
    pub name: String,
    /// `None` until the profile is there.
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub banner_color: Option<String>,
    pub accent_color: Option<String>,
    pub pronouns: Option<String>,
    pub status_text: Option<String>,
    pub bio: Option<String>,
    pub avatar_decoration: Option<String>,
    /// Deactivated by its owner (GEL-287): said in place of the presence.
    pub deactivated: bool,
    /// The viewer's nickname for them (GEL-313): the card's title, with
    /// the account's name beneath it.
    pub nickname: Option<String>,
}

const NAME: TextStyle = TextStyle::new(22.0, 650.0, 1.5);
const SMALL: TextStyle = TextStyle::new(13.0, 400.0, 1.5);
const STATUS: TextStyle = text::BODY;
const ABOUT_HEAD: TextStyle = TextStyle::new(11.0, 650.0, 1.5).tracking(0.6 / 11.0);
const ABOUT: TextStyle = TextStyle::new(14.0, 400.0, 1.45);

pub struct PaintedCard {
    pub height: f32,
    /// The line "@lena" under the name.
    pub username: Option<Rect>,
    /// The line "Deaktiviert", for a deactivated account.
    pub deactivated: Option<Rect>,
}

/// Paints the card `width` wide with its top-left at `min`. `presence`
/// adds the dot and the presence line.
pub fn paint_card(
    ui: &Ui,
    images: &Images,
    min: Pos2,
    width: f32,
    person: &CardPerson,
    presence: Option<Presence>,
) -> PaintedCard {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let inner_w = width - 2.0 - 36.0;
    let title = person.nickname.as_deref().unwrap_or(&person.name);
    let name = Block::wrapped(ui, title, NAME, c.text, inner_w);
    let mut lines: Vec<(Block, f32)> = Vec::new();
    let mut h = name.height();
    if person.nickname.is_some() {
        let b = Block::wrapped(ui, &person.name, SMALL, c.text, inner_w);
        lines.push((b, h + 2.0));
        h += 2.0 + lines.last().map_or(0.0, |l| l.0.height());
    }
    let nonempty = |v: &Option<String>| {
        v.as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
    };
    let username = person.username.as_ref().map(|username| {
        let b = Block::wrapped(ui, &format!("@{username}"), SMALL, c.muted, inner_w);
        let at = Rect::from_min_size(pos2(0.0, h + 2.0), b.size());
        lines.push((b, h + 2.0));
        h += 2.0 + at.height();
        at
    });
    if let Some(p) = nonempty(&person.pronouns) {
        let b = Block::wrapped(ui, &p, SMALL, c.muted, inner_w);
        lines.push((b, h + 2.0));
        h += 2.0 + lines.last().map_or(0.0, |l| l.0.height());
    }
    let mut deactivated = None;
    let state = if person.deactivated {
        Some(gelabber_i18n::members::deactivated())
    } else {
        presence.map(|p| p.label())
    };
    if let Some(state) = state {
        let b = Block::wrapped(ui, state, SMALL, c.muted, inner_w);
        if person.deactivated {
            deactivated = Some(Rect::from_min_size(pos2(0.0, h + 2.0), b.size()));
        }
        let top = h + 2.0;
        h = top + b.height();
        lines.push((b, top));
    }
    let status = nonempty(&person.status_text)
        .map(|t| Block::wrapped(ui, &t, STATUS, c.text, inner_w - 3.0 - 20.0));
    let about = nonempty(&person.bio).map(|t| Block::wrapped(ui, &t, ABOUT, c.text, inner_w));
    let status_h = status.as_ref().map_or(0.0, |b| 12.0 + 16.0 + b.height());
    let about_h = about
        .as_ref()
        .map_or(0.0, |b| 12.0 + ABOUT_HEAD.line_px() + 4.0 + b.height());
    let height = 1.0 + 96.0 + 46.0 + h + status_h + about_h + 18.0 + 1.0;
    let rect = Rect::from_min_size(min, vec2(width, height));
    let painter = ui.painter();
    painter.rect(
        rect,
        corner(14.0),
        c.panel,
        Stroke::NONE,
        StrokeKind::Inside,
    );
    // Banner: the image, else banner colour, else accent, else the mix.
    let banner = Rect::from_min_size(rect.min, vec2(width, 1.0 + 96.0));
    let accent = safe_color(person.accent_color.as_deref());
    let fill = safe_color(person.banner_color.as_deref())
        .or(accent)
        .unwrap_or_else(|| mix(c.panel, c.accent, 0.65));
    let banner_radius = egui::CornerRadius {
        nw: 14,
        ne: 14,
        sw: 0,
        se: 0,
    };
    let texture = person
        .banner_url
        .as_deref()
        .filter(|u| uploaded(u.trim(), "/api/banners/"))
        .and_then(|u| match images.get(ui.ctx(), u.trim()) {
            ImageState::Ready(t) => Some(t),
            _ => None,
        });
    match texture {
        Some(t) => {
            let uv = crate::images::cover_uv(t.resolution_vec2(), banner.size());
            painter.add(
                egui::epaint::RectShape::filled(banner, banner_radius, Color32::WHITE)
                    .with_texture(t.id(), uv),
            );
        }
        None => {
            painter.rect_filled(banner, banner_radius, fill);
        }
    }
    painter.rect_stroke(
        rect,
        corner(14.0),
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    // Avatar: a 72px panel disc at (18, 60) holding the 64px avatar.
    let disc = Rect::from_min_size(
        pos2(rect.left() + 1.0 + 18.0, rect.top() + 1.0 + 60.0),
        vec2(72.0, 72.0),
    );
    painter.circle_filled(disc.center(), 36.0, c.panel);
    let av = disc.shrink(4.0);
    paint_decorated(
        ui,
        images,
        av,
        &person.name,
        person.avatar_url.as_deref(),
        person.avatar_decoration.as_deref(),
        accent,
        c.panel,
        presence,
    );
    let x = rect.left() + 1.0 + 18.0;
    let mut y = rect.top() + 1.0 + 96.0 + 46.0;
    let username = username.map(|line| line.translate(vec2(x, y)));
    let deactivated = deactivated.map(|line| line.translate(vec2(x, y)));
    name.paint(painter, pos2(x, y));
    for (b, dy) in &lines {
        b.paint(painter, pos2(x, y + dy));
    }
    y += h;
    if let Some(b) = status {
        y += 12.0;
        let box_rect = Rect::from_min_size(pos2(x, y), vec2(inner_w, 16.0 + b.height()));
        painter.rect_filled(box_rect, corner(8.0), c.surface);
        let bar = Rect::from_min_max(box_rect.min, pos2(box_rect.left() + 3.0, box_rect.bottom()));
        painter
            .with_clip_rect(bar)
            .rect_filled(box_rect, corner(8.0), accent.unwrap_or(c.accent));
        b.paint(painter, pos2(x + 13.0, y + 8.0));
        y += box_rect.height();
    }
    if let Some(b) = about {
        y += 12.0;
        Block::single(ui, &texts::card_bio().to_uppercase(), ABOUT_HEAD, c.muted)
            .paint(painter, pos2(x, y));
        y += ABOUT_HEAD.line_px() + 4.0;
        b.paint(painter, pos2(x, y));
    }
    PaintedCard {
        height,
        username,
        deactivated,
    }
}

/// An avatar in `rect` with its decoration around it; `gap` is the surface
/// the gap rings show (`--lr-bg` where the avatar sits).
#[allow(clippy::too_many_arguments)]
pub fn paint_decorated(
    ui: &Ui,
    images: &Images,
    rect: Rect,
    name: &str,
    url: Option<&str>,
    decoration: Option<&str>,
    accent: Option<Color32>,
    gap: Color32,
    presence: Option<Presence>,
) {
    let theme = Theme::of(ui.ctx());
    let color = accent.unwrap_or(theme.c.accent);
    let r = rect.width() / 2.0;
    let center = rect.center();
    let painter = ui.painter();
    match decoration {
        Some("ring") => {
            painter.circle_filled(center, r + 4.0, color);
            painter.circle_filled(center, r + 2.0, gap);
        }
        Some("glow") => {
            for i in 0..8 {
                let t = i as f32 / 8.0;
                let alpha = 0.55 * (1.0 - t) * 0.16;
                painter.circle_filled(center, r + 3.0 + 10.0 * t, color.gamma_multiply(alpha));
            }
            painter.circle_filled(center, r + 2.0, color);
        }
        Some("rainbow") => {
            const STOPS: [u32; 7] = [
                0xff5f6d, 0xffc371, 0xf9f871, 0x5ee7a1, 0x4fb3ff, 0xa07cff, 0xff5f6d,
            ];
            let outer = r + 3.0;
            let n = 72;
            let mut mesh = egui::Mesh::default();
            for i in 0..n {
                let a0 = i as f32 / n as f32;
                let a1 = (i + 1) as f32 / n as f32;
                let col = |t: f32| {
                    let seg = (t * 6.0).min(5.999);
                    let k = seg.floor() as usize;
                    crate::widgets::lerp(hex(STOPS[k]), hex(STOPS[k + 1]), seg - k as f32)
                };
                // Conic gradients start at 12 o'clock and run clockwise.
                let p = |t: f32| {
                    let ang = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    center + vec2(ang.cos(), ang.sin()) * outer
                };
                let base = mesh.vertices.len() as u32;
                mesh.colored_vertex(center, col(a0));
                mesh.colored_vertex(p(a0), col(a0));
                mesh.colored_vertex(p(a1), col(a1));
                mesh.add_triangle(base, base + 1, base + 2);
            }
            painter.add(Shape::mesh(mesh));
            painter.circle_filled(center, r + 1.5, gap);
        }
        Some("stars") => {
            painter.circle_filled(center, r + 3.5, color);
            painter.circle_filled(center, r + 2.0, gap);
        }
        _ => {}
    }
    let avatar = Avatar::new(name)
        .image(url, images)
        .size(AvatarSize::Px(rect.width().round() as u16))
        .presence(presence)
        .ring(gap);
    avatar.paint(ui, rect);
    if decoration == Some("stars") {
        let big = (rect.width() * 0.36).max(10.0);
        let small = (rect.width() * 0.24).max(8.0);
        // `top -14%; right -10%` and `bottom -6%; left -12%`, glyph boxes.
        let a = pos2(
            rect.right() + rect.width() * 0.10 - big * 0.42,
            rect.top() - rect.width() * 0.14 + big * 0.5,
        );
        let b = pos2(
            rect.left() - rect.width() * 0.12 + small * 0.42,
            rect.bottom() + rect.width() * 0.06 - small * 0.5,
        );
        star(painter, a, big * 0.36, color, gap);
        star(painter, b, small * 0.36, color, gap);
    }
}

/// "✦": a four-pointed star with a thin halo in the surface colour.
fn star(painter: &Painter, center: Pos2, r: f32, color: Color32, halo: Color32) {
    let points = |r: f32| -> Vec<Pos2> {
        (0..8)
            .map(|i| {
                let ang = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
                let rr = if i % 2 == 0 { r } else { r * 0.3 };
                center + vec2(ang.cos(), ang.sin()) * rr
            })
            .collect()
    };
    for (pts, col) in [
        (points(r + 1.0), halo.gamma_multiply(0.6)),
        (points(r), color),
    ] {
        // Concave: a fan of triangles from the centre.
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(center, col);
        for p in &pts {
            mesh.colored_vertex(*p, col);
        }
        for i in 0..pts.len() as u32 {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % pts.len() as u32);
        }
        painter.add(Shape::mesh(mesh));
    }
}

// ----------------------------------------------------------------- form

/// `ProfileFields`: the page's text fields as strings ("" = unset). The
/// picture and the banner image are not in it: they save at once.
#[derive(Clone, Debug, Default, PartialEq)]
struct Form {
    name: String,
    username: String,
    avatar_url: String,
    bio: String,
    pronouns: String,
    status_text: String,
    accent_color: String,
    banner_color: String,
    avatar_decoration: String,
}

impl Form {
    fn of(u: &User) -> Self {
        Self {
            name: u.name.clone(),
            username: u.username.clone(),
            avatar_url: u.avatar_url.clone().unwrap_or_default(),
            bio: u.bio.clone().unwrap_or_default(),
            pronouns: u.pronouns.clone().unwrap_or_default(),
            status_text: u.status_text.clone().unwrap_or_default(),
            accent_color: u.accent_color.clone().unwrap_or_default(),
            banner_color: u.banner_color.clone().unwrap_or_default(),
            avatar_decoration: u.avatar_decoration.clone().unwrap_or_default(),
        }
    }

    /// `profilePatch`: only the fields that differ, normalised. An
    /// unchanged avatar stays out, so a stale form cannot undo an upload.
    fn patch(&self, saved: &User) -> ProfilePatch {
        let norm = |s: &str| s.replace("\r\n", "\n").trim().to_owned();
        let lower = |s: &str| norm(s).to_lowercase();
        let differ =
            |v: String, old: &Option<String>| (v != old.clone().unwrap_or_default()).then_some(v);
        let name = self.name.trim().to_owned();
        let username = username::normalise(&self.username);
        ProfilePatch {
            name: (name != saved.name).then_some(name),
            username: (username != saved.username).then_some(username),
            avatar_url: differ(self.avatar_url.trim().to_owned(), &saved.avatar_url),
            bio: differ(norm(&self.bio), &saved.bio),
            pronouns: differ(norm(&self.pronouns), &saved.pronouns),
            status_text: differ(norm(&self.status_text), &saved.status_text),
            accent_color: differ(lower(&self.accent_color), &saved.accent_color),
            banner_color: differ(lower(&self.banner_color), &saved.banner_color),
            avatar_decoration: differ(norm(&self.avatar_decoration), &saved.avatar_decoration),
            ..ProfilePatch::default()
        }
    }

    fn validate(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let text = |raw: &str, max: usize, multiline: bool| -> Option<&'static str> {
            let v = raw.replace("\r\n", "\n");
            let v = v.trim();
            if v.is_empty() {
                return None;
            }
            if v.chars().count() > max {
                return Some("too_long");
            }
            v.chars()
                .any(|c| !(multiline && c == '\n') && is_control(c))
                .then_some("invalid")
        };
        for (field, code) in [
            ("name", validate_name(&self.name)),
            ("username", username::validate(&self.username)),
            ("avatar_url", validate_avatar_url(&self.avatar_url)),
            ("bio", text(&self.bio, BIO_MAX, true)),
            ("pronouns", text(&self.pronouns, PRONOUNS_MAX, false)),
            (
                "status_text",
                text(&self.status_text, STATUS_TEXT_MAX, false),
            ),
            ("accent_color", color_code(&self.accent_color)),
            ("banner_color", color_code(&self.banner_color)),
        ] {
            if let Some(code) = code {
                out.push((field, field_message(field, code)));
            }
        }
        out
    }
}

fn color_code(raw: &str) -> Option<&'static str> {
    let v = raw.trim();
    (!v.is_empty() && safe_color(Some(v)).is_none()).then_some("invalid")
}

fn is_control(c: char) -> bool {
    let n = c as u32;
    n < 0x20
        || (0x7f..=0x9f).contains(&n)
        || (0x202a..=0x202e).contains(&n)
        || (0x2066..=0x2069).contains(&n)
}

fn is_empty_patch(p: &ProfilePatch) -> bool {
    p == &ProfilePatch::default()
}

/// The two images of the page; both save at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Image {
    Avatar,
    Banner,
}

impl Image {
    fn target(self) -> CropTarget {
        match self {
            Self::Avatar => CropTarget::AVATAR,
            Self::Banner => CropTarget::BANNER,
        }
    }

    /// The write its upload runs as (`running`).
    fn upload(self) -> &'static str {
        match self {
            Self::Avatar => "avatar-upload",
            Self::Banner => "banner-upload",
        }
    }

    /// The field its messages show under.
    fn field(self) -> &'static str {
        match self {
            Self::Avatar => "avatar_url",
            Self::Banner => "banner_url",
        }
    }
}

#[derive(Default)]
pub struct CardState {
    form: Option<Form>,
    /// Read by the navigation guard.
    pub dirty: bool,
    saved: bool,
    avatar_saved: bool,
    banner_saved: bool,
    errors: FormErrors,
    /// Which write runs: `save`, `avatar-upload`, `avatar-remove`,
    /// `banner-upload` or `banner-remove`.
    running: Option<&'static str>,
    /// The picture a running removal takes away.
    removing_avatar: String,
    /// The picked or dropped image on its way through the crop dialog;
    /// once applied, `running` says which upload it is.
    image: Option<(Image, ImageFlow)>,
    /// Which colour picker is open.
    picker: Option<&'static str>,
    /// The preview's height last frame, for its sticky stop.
    card_h: f32,
    /// The link field as typed 400 ms ago, for the previews.
    settled_url: Option<String>,
    typed_at: f64,
    /// Where the banner block was last frame: a file dropped there is the
    /// banner, anywhere else on the page the picture.
    banner_rect: Option<Rect>,
}

const ORDER: [&str; 9] = [
    "name",
    "username",
    "avatar_url",
    "banner_url",
    "banner_color",
    "accent_color",
    "pronouns",
    "status_text",
    "bio",
];

/// Settings area "Profil" (pages/ProfileForm.tsx): name, picture and the
/// card's fields left, the live card right. Uploading or removing the
/// picture (upload or link alike) or the banner saves at once; every text
/// field waits for the save bar.
pub fn area(ui: &mut Ui, app: &mut AppCtx, user: &User, s: &mut CardState, viewport: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let mut form = s.form.take().unwrap_or_else(|| Form::of(user));
    // Settled writes. An upload's answer is in the client's session, for
    // every view of it.
    let op = match s.running {
        Some("avatar-upload") => Some("avatar"),
        Some("banner-upload") => Some("banner"),
        Some(_) => Some("profile"),
        None => None,
    };
    if let Some(op) = op
        && !s.image.as_ref().is_some_and(|(_, flow)| flow.preparing())
        && let Some(result) = settled(app, op)
    {
        let which = s.running.take();
        match result {
            Ok(()) => {
                if let Some(updated) = app.client.with_state(|st| st.me().cloned()) {
                    adopt_user(app, &updated);
                    match which {
                        Some("save") => {
                            form = Form::of(&updated);
                            s.saved = true;
                        }
                        Some("avatar-upload") => {
                            form.avatar_url = updated.avatar_url.clone().unwrap_or_default();
                            s.avatar_saved = true;
                            s.errors.clear_field("avatar_url");
                        }
                        Some("avatar-remove") => {
                            form.avatar_url =
                                avatar_field_after_removal(&form.avatar_url, &s.removing_avatar);
                            s.avatar_saved = true;
                            s.errors.clear_field("avatar_url");
                        }
                        _ => {
                            s.banner_saved = true;
                            s.errors.clear_field("banner_url");
                        }
                    }
                    s.settled_url = Some(form.avatar_url.trim().to_owned());
                }
            }
            Err(e) => s.errors.from_failure(&Failure::from_api(&e), &ORDER),
        }
    }
    if let Some((image, flow)) = s.image.take() {
        let (next, event) = flow.step(ui.ctx());
        s.image = next.map(|flow| (image, flow));
        match event {
            None => {}
            Some(ImageEvent::Applied) => {
                match image {
                    Image::Avatar => s.avatar_saved = false,
                    Image::Banner => s.banner_saved = false,
                }
                s.running = Some(image.upload());
            }
            Some(ImageEvent::Ready(data, kind)) => match image {
                Image::Avatar => app.client.upload_avatar(kind, data),
                Image::Banner => app.client.upload_banner(kind, data),
            },
            Some(ImageEvent::Failed(message)) => {
                if s.running == Some(image.upload()) {
                    s.running = None;
                }
                s.errors.set_fields(vec![(image.field(), message)]);
            }
        }
    }
    if !crate::widgets::modal::any_open(ui.ctx()) {
        crate::drops::form_takes(ui.ctx());
    }
    if s.running.is_none()
        && s.image.is_none()
        && let Some(file) = controls::dropped_image_on_page(ui.ctx())
    {
        let at = ui.input(|i| i.pointer.latest_pos());
        let image = if at.zip(s.banner_rect).is_some_and(|(p, r)| r.contains(p)) {
            Image::Banner
        } else {
            Image::Avatar
        };
        s.image = Some((image, ImageFlow::open(ui.ctx(), file, image.target())));
    }
    // The client may hold a newer user than the one passed.
    let user = app
        .client
        .with_state(|st| st.me().cloned())
        .filter(|u| u.id == user.id)
        .unwrap_or_else(|| user.clone());
    let busy = s.running.is_some()
        || op_pending(app, "profile")
        || op_pending(app, "avatar")
        || op_pending(app, "banner");
    let patch = form.patch(&user);
    let dirty = !is_empty_patch(&patch);
    s.dirty = dirty;

    // The previews trail typing so a half-typed link is not fetched; an
    // invalid one shows the initials.
    let now = ui.input(|i| i.time);
    let typed = form.avatar_url.trim();
    let settled_url = s.settled_url.get_or_insert_with(|| typed.to_owned());
    if typed != settled_url.as_str() {
        if now - s.typed_at > 0.4 {
            *settled_url = typed.to_owned();
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    let preview_avatar =
        Some(settled_url.clone()).filter(|u| !u.is_empty() && validate_avatar_url(u).is_none());
    let preview_name = match form.name.trim() {
        "" => user.name.clone(),
        name => name.to_owned(),
    };

    let top = ui.cursor().min;
    let total_w = ui.available_width();
    // ≥ 760px: form `1fr`, gap 40, preview 320.
    let form_w = total_w - 40.0 - 320.0;
    let mut save_clicked = false;
    let mut discard = false;
    controls::column(ui, form_w, |ui| {
        let name = TextField::new("name", &mut form.name)
            .label(texts::profile_name())
            .char_limit(64)
            .error(s.errors.field("name"))
            .show(ui);
        if name.response.changed() {
            s.saved = false;
            s.errors.clear_field("name");
        }
        save_clicked |= name.submitted;
        ui.add_space(20.0);

        let username = TextField::new("username", &mut form.username)
            .label(auth::field_label_username())
            // And an "@" typed before it.
            .char_limit(username::USERNAME_MAX + 1)
            .error(s.errors.field("username"))
            .hint(Some(texts::profile_username_hint()))
            .show(ui);
        if username.response.changed() {
            s.saved = false;
            s.errors.clear_field("username");
        }
        save_clicked |= username.submitted;
        ui.add_space(20.0);

        // The picture: an lg avatar and its actions.
        controls::paint(
            ui,
            ui.cursor().min,
            texts::profile_picture(),
            text::UI,
            c.text,
        );
        ui.add_space(layout_unit(text::UI.line_px()) + 6.0);
        controls::row(ui, 16.0, 64.0, |ui| {
            ui.add(
                Avatar::new(&preview_name)
                    .image(preview_avatar.as_deref(), app.images)
                    .size(AvatarSize::Lg),
            );
            ui.spacing_mut().item_spacing.x = 8.0;
            let uploading = s.running == Some("avatar-upload");
            let upload_clicked = ui
                .add(
                    Button::new(texts::profile_upload())
                        .small()
                        .disabled(busy && !uploading)
                        .pending(uploading.then_some(texts::profile_uploading())),
                )
                .clicked();
            if upload_clicked && !busy && s.image.is_none() {
                let flow =
                    ImageFlow::pick(ui.ctx(), texts::profile_pick_label(), CropTarget::AVATAR);
                s.image = Some((Image::Avatar, flow));
            }
            if let Some(saved) = user.avatar_url.clone() {
                let removing = s.running == Some("avatar-remove");
                let remove = ui
                    .add(
                        Button::new(common::remove())
                            .small()
                            .ghost()
                            .disabled(busy && !removing)
                            .pending(removing.then_some(texts::profile_removing())),
                    )
                    .clicked();
                if remove && !busy {
                    s.avatar_saved = false;
                    s.errors.clear_field("avatar_url");
                    s.running = Some("avatar-remove");
                    s.removing_avatar = saved;
                    app.client.update_profile(ProfilePatch {
                        avatar_url: Some(String::new()),
                        ..ProfilePatch::default()
                    });
                }
            }
            if s.avatar_saved {
                ui.add(InlineStatus::new(
                    Some(texts::profile_picture_saved()),
                    StatusTone::Success,
                ));
            }
        });
        ui.add_space(20.0);
        let uploaded = is_uploaded_avatar(&form.avatar_url);
        let hint = if uploaded {
            texts::profile_avatar_url_replaces_upload()
        } else {
            texts::profile_avatar_url_hint()
        };
        // An uploaded picture shows as an empty field with its own placeholder.
        let mut shown = if uploaded {
            String::new()
        } else {
            form.avatar_url.clone()
        };
        let url = TextField::new("avatar_url", &mut shown)
            .label(texts::profile_avatar_url())
            .placeholder(if uploaded {
                texts::profile_avatar_url_uploaded()
            } else {
                texts::profile_avatar_url_placeholder()
            })
            .error(s.errors.field("avatar_url"))
            .hint(Some(hint))
            .show(ui);
        if url.response.changed() {
            form.avatar_url = shown;
            s.saved = false;
            s.typed_at = now;
            s.errors.clear_field("avatar_url");
        }
        save_clicked |= url.submitted;
        ui.add_space(20.0);

        // Banner.
        let banner_top = ui.cursor().min;
        controls::paint(ui, ui.cursor().min, texts::card_banner(), text::UI, c.text);
        ui.add_space(layout_unit(text::UI.line_px()) + 6.0);
        controls::row(ui, 8.0, 32.0, |ui| {
            let uploading = s.running == Some("banner-upload");
            if ui
                .add(
                    Button::new(texts::card_banner_upload())
                        .small()
                        .disabled(busy && !uploading)
                        .pending(uploading.then_some(texts::profile_uploading())),
                )
                .clicked()
                && !busy
                && s.image.is_none()
            {
                let flow = ImageFlow::pick(
                    ui.ctx(),
                    texts::card_banner_pick_label(),
                    CropTarget::BANNER,
                );
                s.image = Some((Image::Banner, flow));
            }
            if user.banner_url.is_some() {
                let removing = s.running == Some("banner-remove");
                if ui
                    .add(
                        Button::new(texts::card_banner_remove())
                            .small()
                            .ghost()
                            .disabled(busy && !removing)
                            .pending(removing.then_some(texts::profile_removing())),
                    )
                    .clicked()
                    && !busy
                {
                    s.banner_saved = false;
                    s.running = Some("banner-remove");
                    app.client.update_profile(ProfilePatch {
                        banner_url: Some(String::new()),
                        ..ProfilePatch::default()
                    });
                }
            }
            if s.banner_saved {
                ui.add(InlineStatus::new(
                    Some(texts::card_banner_saved()),
                    StatusTone::Success,
                ));
            }
        });
        ui.add_space(6.0);
        match s.errors.field("banner_url") {
            Some(e) => controls::paragraph(ui, e, text::META, c.danger, form_w),
            None => controls::paragraph(ui, texts::card_banner_hint(), text::META, c.muted, form_w),
        };
        s.banner_rect = Some(Rect::from_min_max(
            banner_top,
            pos2(banner_top.x + form_w, ui.cursor().min.y),
        ));
        ui.add_space(20.0);

        // Two colours side by side.
        let pair_top = ui.cursor().min;
        let half = (form_w - 20.0) / 2.0;
        let unset_banner =
            safe_color(Some(&form.accent_color)).unwrap_or_else(|| mix(c.panel, c.accent, 0.65));
        let fallback_banner = safe_color(Some(&form.accent_color));
        let mut h = 0.0_f32;
        for (i, (field, label)) in [
            ("banner_color", texts::card_banner_color()),
            ("accent_color", texts::card_accent_color()),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::from_min_size(
                pos2(pair_top.x + i as f32 * (half + 20.0), pair_top.y),
                vec2(half, 200.0),
            );
            let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
            child.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let (value, unset, start) = if field == "banner_color" {
                (&mut form.banner_color, unset_banner, fallback_banner)
            } else {
                (&mut form.accent_color, c.accent, None)
            };
            if color_field(&mut child, s, field, label, value, unset, start) {
                s.saved = false;
                s.errors.clear_field(field);
            }
            h = h.max(child.min_rect().height());
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(pair_top, vec2(form_w, h)));
        ui.add_space(20.0);

        // Avatar decorations.
        controls::paint(
            ui,
            ui.cursor().min,
            texts::card_decoration(),
            text::UI,
            c.text,
        );
        ui.add_space(layout_unit(text::UI.line_px()) + 8.0);
        let cols = ((form_w + 8.0) / (76.0 + 8.0)).floor().max(1.0);
        let cell = (form_w - 8.0 * (cols - 1.0)) / cols;
        let grid_top = ui.cursor().min;
        let options: Vec<&str> = std::iter::once("").chain(DECORATIONS).collect();
        let rows = (options.len() as f32 / cols).ceil();
        for (i, deco) in options.iter().enumerate() {
            let col = (i as f32) % cols;
            let row = (i as f32 / cols).floor();
            let rect = Rect::from_min_size(
                pos2(grid_top.x + col * (cell + 8.0), grid_top.y + row * 92.0),
                vec2(cell, 84.0),
            );
            // Blink snaps the box edges, the content keeps its place.
            let frame = crate::widgets::snap(ui.ctx(), rect);
            let id = Id::unique(("gelabber-deco", *deco));
            let response = ui.interact(rect, id, Sense::click());
            let checked = form.avatar_decoration == *deco;
            let fill = eased(
                ui.ctx(),
                id,
                response.hovered(),
                Color32::TRANSPARENT,
                c.hover,
            );
            let painter = ui.painter();
            painter.rect(
                frame,
                corner(theme.radius.md),
                fill,
                Stroke::new(1.0, if checked { c.accent } else { c.border }),
                StrokeKind::Inside,
            );
            if checked {
                painter.rect_stroke(
                    frame.expand(0.5),
                    corner(theme.radius.md + 0.5),
                    Stroke::new(1.0, c.accent),
                    StrokeKind::Middle,
                );
            }
            let av = Rect::from_min_size(
                pos2(rect.center().x - 18.0, rect.top() + 13.0),
                vec2(36.0, 36.0),
            );
            paint_decorated(
                ui,
                app.images,
                av,
                &preview_name,
                preview_avatar.as_deref(),
                Some(deco).filter(|d| !d.is_empty()).copied(),
                safe_color(Some(&form.accent_color)),
                c.bg,
                None,
            );
            let label = Block::single(
                ui,
                decoration_label(deco),
                text::META.line_height(1.5),
                c.text,
            );
            label.paint(
                ui.painter(),
                pos2(rect.center().x - label.width() / 2.0, rect.top() + 57.0),
            );
            if response.clicked() && !checked {
                form.avatar_decoration = (*deco).to_owned();
                s.saved = false;
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(
            grid_top,
            vec2(form_w, rows * 84.0 + (rows - 1.0) * 8.0),
        ));
        ui.add_space(20.0);

        let pronouns = TextField::new("pronouns", &mut form.pronouns)
            .label(texts::card_pronouns())
            .char_limit(PRONOUNS_MAX)
            .placeholder(texts::card_pronouns_placeholder())
            .error(s.errors.field("pronouns"))
            .show(ui);
        if pronouns.response.changed() {
            s.saved = false;
            s.errors.clear_field("pronouns");
        }
        save_clicked |= pronouns.submitted;
        ui.add_space(20.0);
        let status = TextField::new("status_text", &mut form.status_text)
            .label(texts::card_status())
            .char_limit(STATUS_TEXT_MAX)
            .error(s.errors.field("status_text"))
            .hint(Some(texts::card_status_hint()))
            .show(ui);
        if status.response.changed() {
            s.saved = false;
            s.errors.clear_field("status_text");
        }
        save_clicked |= status.submitted;
        ui.add_space(20.0);
        controls::paint(ui, ui.cursor().min, texts::card_bio(), text::UI, c.text);
        ui.add_space(layout_unit(text::UI.line_px()) + 6.0);
        let len = form.bio.replace("\r\n", "\n").trim().chars().count();
        let invalid = s.errors.field("bio").is_some() || len > BIO_MAX;
        if controls::textarea(ui, "bio", texts::card_bio(), &mut form.bio, 100.0, invalid).changed()
        {
            s.saved = false;
            s.errors.clear_field("bio");
        }
        if let Some(e) = s.errors.field("bio") {
            ui.add_space(6.0);
            controls::paragraph(ui, e, text::META, c.danger, form_w);
        }
        ui.add_space(6.0);
        controls::paragraph(
            ui,
            &texts::card_bio_count(len, BIO_MAX),
            text::META,
            if len > BIO_MAX { c.danger } else { c.muted },
            form_w,
        );
        ui.add_space(20.0);
        form_error(ui, &s.errors);

        // The save bar: sticky at the bottom of the view while dirty.
        let saving = s.running == Some("save");
        if dirty || saving {
            let natural = ui.cursor().min;
            let bar_h = 10.0 + 36.0 + 10.0 + 2.0;
            let y = natural
                .y
                .min(viewport.bottom() - 12.0 - bar_h)
                .max(natural.y.min(viewport.top()));
            let rect = Rect::from_min_size(pos2(natural.x, y), vec2(form_w, bar_h));
            crate::screens::voice::floating::set_save_bar(ui.ctx(), rect);
            let painter = ui.painter();
            painter.add(theme.shadow_2.as_shape(rect, corner(theme.radius.lg)));
            painter.rect(
                rect,
                corner(theme.radius.lg),
                c.elevated,
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            );
            controls::paint(
                ui,
                pos2(
                    rect.left() + 17.0,
                    rect.center().y - text::UI.line_px() / 2.0,
                ),
                texts::card_unsaved(),
                text::UI,
                c.text,
            );
            let buttons = Rect::from_min_max(
                pos2(rect.left() + 16.0, rect.top() + 11.0),
                pos2(rect.right() - 13.0, rect.bottom() - 11.0),
            );
            controls::place(
                ui,
                UiBuilder::new()
                    .max_rect(buttons)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    save_clicked |= ui
                        .add(
                            Button::new(common::save())
                                .primary()
                                .disabled(busy && !saving)
                                .pending(saving.then_some(texts::profile_saving())),
                        )
                        .clicked();
                    discard = ui
                        .add(Button::new(texts::card_discard()).ghost().disabled(saving))
                        .clicked();
                },
            );
            ui.advance_cursor_after_rect(Rect::from_min_size(natural, vec2(form_w, bar_h)));
        } else if s.saved {
            ui.add(InlineStatus::new(
                Some(common::saved()),
                StatusTone::Success,
            ));
        }
    });
    let form_bottom = ui.cursor().min.y;
    if discard {
        form = Form::of(&user);
        s.errors = FormErrors::default();
    }
    if save_clicked && dirty && !busy {
        s.saved = false;
        let fields = form.validate();
        if fields.is_empty() {
            s.running = Some("save");
            app.client.update_profile(form.patch(&user));
        } else {
            s.errors.set_fields(fields);
        }
    }
    // ProfileForm has no form ref, so focus stays where it was.
    s.errors.focus = None;

    // The preview sticks 24px under the top while the form scrolls.
    let person = CardPerson {
        name: preview_name,
        username: Some(username::normalise(&form.username))
            .filter(|typed| !typed.is_empty())
            .or_else(|| Some(user.username.clone())),
        avatar_url: preview_avatar,
        banner_url: user.banner_url.clone(),
        banner_color: Some(form.banner_color.clone()).filter(|v| !v.is_empty()),
        accent_color: Some(form.accent_color.clone()).filter(|v| !v.is_empty()),
        pronouns: Some(form.pronouns.clone()),
        status_text: Some(form.status_text.clone()),
        bio: Some(form.bio.clone()),
        avatar_decoration: Some(form.avatar_decoration.clone()).filter(|v| !v.is_empty()),
        deactivated: false,
        nickname: None,
    };
    let x = top.x + form_w + 40.0;
    // Sticky inside the editor: it stops where the form ends.
    let y = top
        .y
        .max(viewport.top() + 24.0)
        .min(form_bottom - s.card_h)
        .max(top.y);
    s.card_h = paint_card(ui, app.images, pos2(x, y), 320.0, &person, None).height;
    s.form = Some(form);
}

/// `ColorField`: label, a 48×36 swatch that opens a picker, the value or
/// "Standard", and a reset button once set.
fn color_field(
    ui: &mut Ui,
    s: &mut CardState,
    field: &'static str,
    label: &str,
    value: &mut String,
    unset: Color32,
    start: Option<Color32>,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let mut changed = false;
    controls::paint(ui, ui.cursor().min, label, text::UI, c.text);
    ui.add_space(layout_unit(text::UI.line_px()) + 6.0);
    let row_top = ui.cursor().min;
    let swatch = Rect::from_min_size(row_top, vec2(48.0, 36.0));
    let id = Id::unique(("gelabber-color-swatch", field));
    let response = ui.interact(swatch, id, Sense::click());
    let current = safe_color(Some(value.as_str()));
    let painter = ui.painter();
    painter.rect(
        swatch,
        corner(theme.radius.sm),
        Color32::TRANSPARENT,
        Stroke::new(1.0, c.border_strong),
        StrokeKind::Inside,
    );
    // The colour well inside Chromium's swatch: 4px in, a 1px grey edge.
    let well = swatch.shrink2(vec2(7.0, 7.0));
    painter.rect(
        well,
        0.0,
        current.unwrap_or(unset),
        Stroke::new(1.0, hex(0x777777)),
        StrokeKind::Inside,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        s.picker = if s.picker == Some(field) {
            None
        } else {
            Some(field)
        };
    }
    let shown = value.trim().to_lowercase();
    let text_block = Block::single(
        ui,
        if shown.is_empty() {
            texts::card_color_unset()
        } else {
            &shown
        },
        controls::HINT,
        c.muted,
    );
    text_block.paint(ui.painter(), pos2(swatch.right() + 10.0, row_top.y + 9.0));
    if !shown.is_empty() {
        let reset = Rect::from_min_size(
            pos2(
                swatch.right() + 10.0 + text_block.width() + 10.0,
                row_top.y + 2.0,
            ),
            vec2(32.0, 32.0),
        );
        if ui
            .add(
                IconButton::new(
                    Icon::Close,
                    if field == "banner_color" {
                        texts::card_banner_color_reset_label()
                    } else {
                        texts::card_accent_color_reset_label()
                    },
                )
                .size(32.0)
                .at(reset),
            )
            .clicked()
        {
            value.clear();
            changed = true;
        }
    }
    ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    if s.picker == Some(field) {
        let mut color = current.or(start).unwrap_or(hex(0x7c6cf2));
        let open = crate::widgets::Popover::new(("color", field), swatch).show(ui.ctx(), |ui| {
            egui::widgets::color_picker::color_picker_color32(
                ui,
                &mut color,
                egui::widgets::color_picker::Alpha::Opaque,
            )
        });
        match open {
            Some(true) => {
                *value = color_hex(color);
                changed = true;
            }
            Some(false) => {}
            None => s.picker = None,
        }
    }
    if let Some(e) = s.errors.field(field) {
        ui.add_space(6.0);
        let w = ui.available_width();
        controls::paragraph(ui, e, text::META, c.danger, w);
    }
    changed
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use parking_lot::Mutex;

    use crate::app::testkit::{
        FakeApi, Reply, click, launcher, lena, wait_for, wait_for_path, wait_for_text,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{input, type_into};
    use egui_kittest::kittest::{NodeT, Queryable};

    #[derive(Debug)]
    struct Dropped(std::path::PathBuf);
    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            panic!("read on the UI thread")
        }
    }

    /// A dropped banner lands in the client's session, not only in the
    /// card: the rest of the app (the user panel, profile popouts) reads it there.
    #[test]
    fn an_uploaded_banner_reaches_the_session() {
        let config = TempConfig::new("banner-upload");
        let api = FakeApi::start(true, |method, path, _| {
            (method == "PUT" && path == "/me/banner").then(|| {
                let mut user = lena();
                user["banner_url"] = "/api/banners/neu.png".into();
                Reply::json(user)
            })
        });
        let client = gelabber_client::Client::new(&api.origin).expect("client");
        let watched = client.clone();
        let mut harness = crate::app::testkit::launcher_with(&api, client, "/settings/profile");
        wait_for(&mut harness, "the card", |h| {
            h.query_by_label("Bannerbild hochladen").is_some()
        });
        let file = config.dir.join("banner.png");
        image::RgbaImage::from_pixel(96, 32, image::Rgba([200, 40, 40, 255]))
            .save(&file)
            .expect("png");
        // On the banner's block: a drop anywhere else is the picture.
        let at = harness.get_by_label("Bannerbild hochladen").rect().center();
        harness.event(egui::Event::PointerMoved(at));
        harness
            .input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(file)));
        wait_for(&mut harness, "the crop dialog", |h| {
            h.query_by_label("Bild zuschneiden").is_some()
        });
        assert!(!api.saw("PUT /me/banner"));
        click(&mut harness, "Anwenden");
        let banner = || watched.with_state(|s| s.me().and_then(|u| u.banner_url.clone()));
        wait_for(&mut harness, "the banner in the session", |_| {
            banner().as_deref() == Some("/api/banners/neu.png")
        });
        assert!(api.saw("PUT /me/banner"));
    }

    /// The avatar uploads the stand-in took, as sent.
    type Uploads = Arc<Mutex<Vec<Vec<u8>>>>;

    /// The profile page with the avatar uploads it took, as sent.
    fn avatar_page(
        name: &str,
    ) -> (
        TempConfig,
        FakeApi,
        Uploads,
        egui_kittest::Harness<'static, crate::Launcher>,
    ) {
        let config = TempConfig::new(name);
        let uploads = Uploads::default();
        let kept = uploads.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            (method == "PUT" && path == "/me/avatar").then(|| {
                kept.lock().push(crate::app::testkit::raw_body());
                let mut user = lena();
                user["avatar_url"] = "/api/avatars/neu.jpg".into();
                Reply::json(user)
            })
        });
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Bild hochladen").is_some()
        });
        (config, api, uploads, harness)
    }

    /// Drops `file` on the page away from the banner: the picture's.
    fn drop_picture(
        harness: &mut egui_kittest::Harness<'_, crate::Launcher>,
        file: std::path::PathBuf,
    ) {
        // Once no dialog of the frame before covers the page.
        crate::app::testkit::wait_until_idle(harness);
        let at = harness.get_by_label("Bild hochladen").rect().center();
        harness.event(egui::Event::PointerMoved(at));
        harness
            .input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(file)));
    }

    const AVATAR_LINK: &str = "Avatar-URL";

    fn crop_open(h: &egui_kittest::Harness<'_, crate::Launcher>) -> bool {
        h.query_by_label("Bild zuschneiden").is_some()
    }

    /// GEL-328: a dropped picture opens the crop dialog and uploads
    /// nothing; "Anwenden" uploads the crop at 256×256.
    #[test]
    fn a_dropped_picture_uploads_once_applied() {
        let (config, api, uploads, mut harness) = avatar_page("crop-apply");
        let file = config.dir.join("wide.png");
        image::RgbaImage::from_pixel(400, 300, image::Rgba([40, 160, 40, 255]))
            .save(&file)
            .expect("png");
        drop_picture(&mut harness, file);
        wait_for(&mut harness, "the crop dialog", crop_open);
        crate::app::testkit::wait_until_idle(&mut harness);
        assert!(!api.saw("PUT /me/avatar"));
        click(&mut harness, "Anwenden");
        wait_for_text(&mut harness, "Profilbild gespeichert.");
        assert!(!crop_open(&harness));
        let sent = uploads.lock().clone();
        assert_eq!(sent.len(), 1);
        let picture = image::load_from_memory(&sent[0]).expect("an image");
        assert_eq!((picture.width(), picture.height()), (256, 256));
    }

    /// Esc and "Abbrechen" close the dialog and upload nothing; a file
    /// that is no picture never opens it and says so where it did before.
    #[test]
    fn a_cancelled_crop_uploads_nothing() {
        let (config, api, uploads, mut harness) = avatar_page("crop-cancel");
        let file = config.dir.join("square.png");
        image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 40, 160, 255]))
            .save(&file)
            .expect("png");
        drop_picture(&mut harness, file.clone());
        wait_for(&mut harness, "the crop dialog", crop_open);
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the dialog closed by Esc", |h| !crop_open(h));
        crate::app::testkit::wait_for_path(&mut harness, "/settings/profile");

        drop_picture(&mut harness, file);
        wait_for(&mut harness, "the crop dialog", crop_open);
        click(&mut harness, "Abbrechen");
        wait_for(&mut harness, "the dialog closed by Abbrechen", |h| {
            !crop_open(h)
        });

        let broken = config.dir.join("broken.png");
        std::fs::write(&broken, b"no picture").expect("file");
        drop_picture(&mut harness, broken);
        let unreadable = "Dieses Bild kann Gelabber nicht lesen. PNG, JPEG, WebP oder GIF gehen.";
        wait_for(&mut harness, "the message at the picture's link", |h| {
            input(h, AVATAR_LINK)
                .accesskit_node()
                .description()
                .is_some_and(|d| d.contains(unreadable))
        });
        crate::app::testkit::wait_until_idle(&mut harness);
        assert!(!crop_open(&harness));
        assert!(!api.saw("PUT /me/avatar"));
        assert!(uploads.lock().is_empty());
    }

    /// The PATCHes the page sent, and the API answering them as Lena with
    /// `start` applied; each one is applied on top.
    fn profile_api(start: serde_json::Value) -> (FakeApi, Arc<Mutex<Vec<serde_json::Value>>>) {
        let patches: Arc<Mutex<Vec<serde_json::Value>>> = Arc::default();
        let user = Arc::new(Mutex::new(lena()));
        for (key, value) in start.as_object().expect("fields") {
            user.lock()[key] = value.clone();
        }
        let kept = patches.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(serde_json::json!({
                "user": user.lock().clone(), "csrf_token": "csrf", "operator": false
            }))),
            ("GET", "/me") => Some(Reply::json(user.lock().clone())),
            ("PATCH", "/me") => {
                let patch: serde_json::Value = serde_json::from_str(body).expect("json");
                let mut current = user.lock();
                for (key, value) in patch.as_object().expect("fields") {
                    current[key] = match value.as_str() {
                        Some("") => serde_json::Value::Null,
                        _ => value.clone(),
                    };
                }
                kept.lock().push(patch);
                Some(Reply::json(current.clone()))
            }
            _ => None,
        });
        (api, patches)
    }

    /// "Profilkarte" became part of "Profil" (GEL-101): its old address
    /// opens the one page, which holds the name and the card's fields.
    #[test]
    fn the_old_card_address_opens_the_profile() {
        let _config = TempConfig::new("profilkarte-alias");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/settings/profilkarte");
        wait_for_path(&mut harness, "/settings/profile");
        wait_for(&mut harness, "name and card on one page", |h| {
            h.query_by_label("Name").is_some()
                && h.query_by_label("Bannerbild hochladen").is_some()
                && h.query_by_label("Pronomen").is_some()
        });
        assert!(
            harness.query_by_label("Profilkarte").is_none(),
            "no separate area in the navigation"
        );
    }

    /// One rule for the picture: removing a linked one saves at once, as an
    /// uploaded one always did, and leaves nothing to save.
    #[test]
    fn removing_a_linked_picture_saves_at_once() {
        let _config = TempConfig::new("avatar-link-removal");
        let (api, patches) = profile_api(serde_json::json!({
            "avatar_url": "https://cdn.example/lena.png"
        }));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Name").is_some()
        });
        click(&mut harness, "Entfernen");
        wait_for_text(&mut harness, "Profilbild gespeichert.");
        assert_eq!(
            *patches.lock(),
            vec![serde_json::json!({ "avatar_url": "" })]
        );
        assert!(harness.query_by_label("Speichern").is_none(), "no save bar");
        assert!(harness.query_by_label("Entfernen").is_none());
    }

    /// Name and card fields wait for the one save bar and go in one PATCH.
    #[test]
    fn name_and_card_fields_save_together() {
        let _config = TempConfig::new("profile-save-together");
        let (api, patches) = profile_api(serde_json::json!({}));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Name").is_some()
        });
        type_into(&mut harness, "Name", "a");
        type_into(&mut harness, "Pronomen", "sie/ihr");
        assert!(patches.lock().is_empty(), "text waits for the save bar");
        // The save bar appears with its button.
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for_text(&mut harness, "Gespeichert.");
        assert_eq!(
            *patches.lock(),
            vec![serde_json::json!({ "name": "Lenaa", "pronouns": "sie/ihr" })]
        );
    }

    /// GEL-269: the username goes along only when it changed, as the server
    /// reads it.
    #[test]
    fn the_username_is_sent_when_it_changed() {
        let _config = TempConfig::new("profile-username");
        let (api, patches) = profile_api(serde_json::json!({}));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Benutzername").is_some()
        });
        type_into(&mut harness, "Benutzername", "_87");
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for_text(&mut harness, "Gespeichert.");
        type_into(&mut harness, "Name", "a");
        wait_for(&mut harness, "the save bar again", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for(&mut harness, "the second save", |_| {
            patches.lock().len() == 2
        });
        assert_eq!(
            *patches.lock(),
            vec![
                serde_json::json!({ "username": "lena_87" }),
                serde_json::json!({ "name": "Lenaa" })
            ]
        );
    }

    /// GEL-269: a taken username and the limit on changes are said at the
    /// field, the limit with when it goes again.
    #[test]
    fn a_refused_username_is_said_at_the_field() {
        let taken = serde_json::json!({
            "error": "validation_failed", "message": "x", "fields": {"username": "taken"}
        });
        let limit = serde_json::json!({
            "error": "username_change_limit", "message": "x", "retry_after": 3 * 86400
        });
        for (status, body, text) in [
            (422, taken, "Dieser Benutzername ist vergeben."),
            (
                409,
                limit,
                "Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert. Wieder möglich in 3 Tagen.",
            ),
        ] {
            let _config = TempConfig::new("profile-username-refused");
            let api = FakeApi::start(true, move |method, path, _| {
                ((method, path) == ("PATCH", "/me")).then(|| Reply::status(status, body.clone()))
            });
            let mut harness = launcher(&api, "/settings/profile");
            wait_for(&mut harness, "the page", |h| {
                h.query_by_label("Benutzername").is_some()
            });
            type_into(&mut harness, "Benutzername", "2");
            wait_for(&mut harness, "the save bar", |h| {
                h.query_by_label("Speichern").is_some()
            });
            click(&mut harness, "Speichern");
            wait_for(&mut harness, text, |h| {
                input(h, "Benutzername")
                    .accesskit_node()
                    .description()
                    .is_some_and(|d| d.contains(text))
            });
        }
    }
}
