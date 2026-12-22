//! "Profil" (pages/ProfileForm.tsx) and the card itself
//! (components/ProfileCard.tsx, profileCard.css) with the avatar
//! decorations of index.css (`.gel-deco-*`), for member dialogs too.

use std::collections::HashSet;

use egui::{Color32, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::badges::{Badge, BadgeFacts};
use gelabber_client::{CardStyle, NameFont, ProfilePatch, RoleColor, User};
use gelabber_i18n::{auth, common, settings as texts};
use uuid::Uuid;

use super::badges;
use super::card_style;
use super::controls::{self, ImageEvent, ImageFlow};
use super::profile::{
    avatar_field_after_removal, is_uploaded_avatar, uploaded, validate_avatar_url,
};
use super::recent_avatars::{self, Pick};
use super::{adopt_user, op_pending, settled};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::images::{ImageState, Images};
use crate::rules::{Failure, FormErrors, field_message, validate_name};
use crate::screens::auth::form_error;
use crate::screens::chat::content::{self, ContentAction, Laid};
use crate::screens::chat::emoji::{self, PickerEvent};
use crate::screens::chat::emoji_usage;
use crate::screens::chat::own_emoji::OwnEmoji;
use crate::screens::shell::status_editor::{StatusDraft, StatusEditor};
use crate::server_tag::{self as chip, Chip};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, corner, hex, mix};
use crate::username;
use crate::widgets::crop::CropTarget;
use crate::widgets::field::layout_unit;
use crate::widgets::{
    Avatar, AvatarFrame, AvatarSize, Button, IconButton, InlineStatus, Presence, StatusTone,
    TextField, eased, framed,
};

/// "Über mich": 300 characters, counted as typed with their marks.
pub const BIO_MAX: usize = 300;
/// What a v0.28 server takes (remove in v0.30).
const BIO_MAX_V028: usize = 190;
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
    /// The account, whose tint the initials sit on.
    pub id: Option<Uuid>,
    pub name: String,
    /// `None` until the profile is there.
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub banner_color: Option<String>,
    pub accent_color: Option<String>,
    pub pronouns: Option<String>,
    /// The status line, its emoji in front (GEL-111,
    /// [`gelabber_client::status_line`]).
    pub status: Option<String>,
    pub bio: Option<String>,
    pub avatar_decoration: Option<String>,
    /// Its effect, its frame and its tint (GEL-335).
    pub style: CardStyle,
    /// Deactivated by its owner (GEL-287): said in place of the presence.
    pub deactivated: bool,
    /// The name shown in place of the account's: the viewer's nickname
    /// for them (GEL-313), inside a server their nickname there (GEL-91).
    /// The card's title, with the account's name beneath it.
    pub nickname: Option<String>,
    /// How the title is drawn (GEL-82): inside a server with the member's
    /// roles, else the person's own style.
    pub name_style: gelabber_client::NameStyle,
    /// The row under the name and its lines (GEL-106).
    pub badges: Vec<Badge>,
}

const NAME: TextStyle = TextStyle::new(22.0, 650.0, 1.5);
const SMALL: TextStyle = TextStyle::new(13.0, 400.0, 1.5);
const STATUS: TextStyle = text::BODY;
const ABOUT_HEAD: TextStyle = TextStyle::new(11.0, 650.0, 1.5).tracking(0.6 / 11.0);
const ABOUT: TextStyle = TextStyle::new(14.0, 400.0, 1.45);

pub struct PaintedCard {
    /// The avatar's circle.
    pub avatar: Rect,
    /// The line "@lena" under the name.
    pub username: Option<Rect>,
    /// The line "Deaktiviert", for a deactivated account.
    pub deactivated: Option<Rect>,
    /// Where [`badges::row`] goes: the caller draws it, after the buttons
    /// that Tab reaches first.
    pub badges: Pos2,
    /// What a click in "About me" asked for.
    pub bio: Option<BioClick>,
    /// The server whose tag was clicked (GEL-98).
    pub tag: Option<Uuid>,
}

/// A click in a card's "About me" (GEL-87): its links and spoilers are all
/// it holds to click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BioClick {
    OpenLink(String),
    RevealSpoiler(usize),
}

impl BioClick {
    /// Opens the link as one in a message opens, or shows the spoiler from
    /// now on: `revealed` is the card's.
    pub fn apply(self, ctx: &egui::Context, app: &mut AppCtx, revealed: &mut HashSet<usize>) {
        match self {
            Self::OpenLink(href) => crate::screens::chat::open_message_link(ctx, app, &href),
            Self::RevealSpoiler(n) => {
                revealed.insert(n);
            }
        }
    }
}

/// A card laid out `width` wide, ready to paint; `height` is all of it.
pub struct LaidCard<'a> {
    person: &'a CardPerson,
    presence: Option<Presence>,
    width: f32,
    pub height: f32,
    name: Block,
    /// The role's dot and icon after the name's last line.
    styled: crate::name::Name,
    tag: Option<Chip>,
    /// The lines under the name, each with its top below the name's.
    lines: Vec<(Block, f32)>,
    /// The badges' top below the name's.
    badges_top: f32,
    /// The name, its lines and the badges.
    head_h: f32,
    username: Option<Rect>,
    deactivated: Option<Rect>,
    status: Option<Block>,
    about: Option<Laid>,
    preview: bool,
}

/// Lays out the card `width` wide. `presence` adds the dot and the presence
/// line; `revealed` are the spoilers of "About me" clicked open.
pub fn lay_card<'a>(
    ui: &Ui,
    width: f32,
    person: &'a CardPerson,
    presence: Option<Presence>,
    revealed: &HashSet<usize>,
) -> LaidCard<'a> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let inner_w = width - 2.0 - 36.0;
    let title = person.nickname.as_deref().unwrap_or(&person.name);
    let styled = crate::name::Name::new(ui, &person.name_style, NAME);
    let tag = person.name_style.tag.as_ref();
    let tag = tag.map(|tag| Chip::new(ui, tag, chip::CARD));
    let after = styled.marks_width() + tag.as_ref().map_or(0.0, |tag| 8.0 + tag.width());
    let name = styled.wrapped(ui, title, c.text, inner_w - after);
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
    let badges_top = h + 8.0;
    if !person.badges.is_empty() {
        h = badges_top + badges::SIZE;
    }
    let status = nonempty(&person.status)
        .map(|t| Block::wrapped(ui, &t, STATUS, c.text, inner_w - 3.0 - 20.0));
    // A profile is no server: spoilers show at once only for "always".
    let spoilers_shown = super::prefs::get(ui.ctx()).spoilers.shown(false);
    let about = nonempty(&person.bio)
        .map(|t| content::layout_profile(ui, &t, inner_w, ABOUT, c.text, revealed, spoilers_shown));
    let status_h = status.as_ref().map_or(0.0, |b| 12.0 + 16.0 + b.height());
    let about_h = about
        .as_ref()
        .map_or(0.0, |b| 12.0 + ABOUT_HEAD.line_px() + 4.0 + b.height);
    LaidCard {
        person,
        presence,
        width,
        height: 1.0 + 96.0 + 46.0 + h + status_h + about_h + 18.0 + 1.0,
        name,
        styled,
        tag,
        lines,
        badges_top,
        head_h: h,
        username,
        deactivated,
        status,
        about,
        preview: false,
    }
}

impl LaidCard<'_> {
    /// Of a form not saved yet: its effect rests.
    pub fn preview(mut self) -> Self {
        self.preview = true;
        self
    }

    /// Paints the card with its top-left at `min`; "About me" is selectable
    /// and its links and spoilers take clicks.
    pub fn paint(self, ui: &mut Ui, images: &Images, min: Pos2) -> PaintedCard {
        let Self {
            person,
            presence,
            width,
            height,
            name,
            styled,
            tag,
            lines,
            badges_top,
            head_h,
            username,
            deactivated,
            status,
            about,
            preview,
        } = self;
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let inner_w = width - 2.0 - 36.0;
        let rect = Rect::from_min_size(min, vec2(width, height));
        let painter = ui.painter().clone();
        let accent = safe_color(person.accent_color.as_deref());
        let ink = theme.name_ink(person.name_style.paint).fill;
        let tint = accent.filter(|_| person.style.card_tinted);
        let surface = card_style::surface(&theme, tint, ink);
        // A frame lies in the border's place, which then shows nothing.
        let frame = person.style.card_frame.as_deref();
        let has_frame = card_style::has_frame(frame);
        let inside = rect.shrink(1.0);
        let (face, round) = if has_frame { (inside, 13) } else { (rect, 14) };
        painter.rect(
            face,
            corner(f32::from(round)),
            surface.background,
            Stroke::NONE,
            StrokeKind::Inside,
        );
        // Banner: the image, else banner colour, else accent, else the mix.
        let banner = Rect::from_min_max(face.min, pos2(face.right(), rect.top() + 1.0 + 96.0));
        let fill = safe_color(person.banner_color.as_deref())
            .or(accent)
            .unwrap_or_else(|| mix(surface.background, c.accent, 0.65));
        let banner_radius = egui::CornerRadius {
            nw: round,
            ne: round,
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
        // The effect runs once when the card opens, never under reduced
        // motion, and takes no clicks.
        let decor = accent.unwrap_or(c.accent);
        let effect = person.style.profile_effect.as_deref();
        let still = preview || super::prefs::get(ui.ctx()).reduced_motion;
        let opened = effect.filter(|_| !still).map(|effect| {
            let id = ui.scope_id().with(("card-effect", person.id, effect));
            card_style::open_for(ui, id)
        });
        if card_style::paint_effect(&painter, inside, effect, decor, opened) {
            ui.ctx().request_repaint();
        }
        if !has_frame {
            painter.rect_stroke(
                rect,
                corner(14.0),
                Stroke::new(1.0, surface.border),
                StrokeKind::Inside,
            );
        }
        // Avatar: a 72px panel disc at (18, 60) holding the 64px avatar.
        let disc = Rect::from_min_size(
            pos2(rect.left() + 1.0 + 18.0, rect.top() + 1.0 + 60.0),
            vec2(72.0, 72.0),
        );
        painter.circle_filled(disc.center(), 36.0, surface.background);
        let av = disc.shrink(4.0);
        let avatar = Avatar::new(person.id, &person.name)
            .image(person.avatar_url.as_deref(), images)
            .size(AvatarSize::Lg)
            .presence(presence)
            .ring(surface.background)
            .open(true);
        let around = AvatarFrame::of(
            person.avatar_decoration.as_deref(),
            person.accent_color.as_deref(),
        );
        framed(ui, av, around, surface.background, || avatar.paint(ui, av));
        let x = rect.left() + 1.0 + 18.0;
        let mut y = rect.top() + 1.0 + 96.0 + 46.0;
        let username = username.map(|line| line.translate(vec2(x, y)));
        let deactivated = deactivated.map(|line| line.translate(vec2(x, y)));
        name.paint(&painter, pos2(x, y));
        let last = name.galley.rows.last().map_or(0.0, |r| r.size.x);
        let mid = y + (name.rows() as f32 - 0.5) * NAME.line_px();
        let end = x + last;
        let end = end + styled.paint_marks(ui, ui.scope_id().with("card-name"), end, mid);
        let tag = tag.filter(|tag| {
            let id = ui.scope_id().with("card-tag");
            tag.show(ui, id, pos2(end + 8.0, mid), Sense::click())
                .clicked()
        });
        for (b, dy) in &lines {
            b.paint(&painter, pos2(x, y + dy));
        }
        let badges = pos2(x, y + badges_top);
        y += head_h;
        if let Some(b) = status {
            y += 12.0;
            let box_rect = Rect::from_min_size(pos2(x, y), vec2(inner_w, 16.0 + b.height()));
            painter.rect_filled(box_rect, corner(8.0), c.surface);
            let bar =
                Rect::from_min_max(box_rect.min, pos2(box_rect.left() + 3.0, box_rect.bottom()));
            painter
                .with_clip_rect(bar)
                .rect_filled(box_rect, corner(8.0), decor);
            b.paint(&painter, pos2(x + 13.0, y + 8.0));
            y += box_rect.height();
        }
        let mut bio = None;
        if let Some(laid) = about {
            y += 12.0;
            Block::single(ui, &texts::card_bio().to_uppercase(), ABOUT_HEAD, c.muted)
                .paint(&painter, pos2(x, y));
            y += ABOUT_HEAD.line_px() + 4.0;
            let id = ui.scope_id().with("card-bio");
            bio = match laid.paint(ui, pos2(x, y), id, true, None).action {
                Some(ContentAction::OpenLink(href)) => Some(BioClick::OpenLink(href)),
                Some(ContentAction::RevealSpoiler(n)) => Some(BioClick::RevealSpoiler(n)),
                _ => None,
            };
        }
        card_style::paint_frame(&painter, inside, frame, decor, surface.background);
        PaintedCard {
            avatar: av,
            username,
            deactivated,
            badges,
            bio,
            tag: tag.map(|tag| tag.server()),
        }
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
    /// The status with its emoji and end (GEL-111).
    status: StatusDraft,
    accent_color: String,
    banner_color: String,
    avatar_decoration: String,
    /// "Effekt", "Kartenrahmen" and "Karte einfärben" (GEL-335).
    card: CardStyle,
    /// "Schrift des Namens" and "Farbe des Namens" (GEL-82).
    style: gelabber_client::PersonStyle,
}

impl Form {
    fn of(u: &User) -> Self {
        Self {
            name: u.name.clone(),
            username: u.username.clone(),
            avatar_url: u.avatar_url.clone().unwrap_or_default(),
            bio: u.bio.clone().unwrap_or_default(),
            pronouns: u.pronouns.clone().unwrap_or_default(),
            status: StatusDraft::of(u),
            accent_color: u.accent_color.clone().unwrap_or_default(),
            banner_color: u.banner_color.clone().unwrap_or_default(),
            avatar_decoration: u.avatar_decoration.clone().unwrap_or_default(),
            card: u.card.clone(),
            style: u.style.clone(),
        }
    }

    /// Takes over what the account changed from `loaded`, as last shown, to
    /// `saved`, in every field not edited here: a change made elsewhere or
    /// the end of the status is no edit to save (GEL-111).
    fn follow(&mut self, loaded: &Self, saved: &Self) {
        fn field<T: PartialEq + Clone>(shown: &mut T, loaded: &T, saved: &T) {
            if shown == loaded {
                shown.clone_from(saved);
            }
        }
        field(&mut self.name, &loaded.name, &saved.name);
        field(&mut self.username, &loaded.username, &saved.username);
        field(&mut self.avatar_url, &loaded.avatar_url, &saved.avatar_url);
        field(&mut self.bio, &loaded.bio, &saved.bio);
        field(&mut self.pronouns, &loaded.pronouns, &saved.pronouns);
        self.status
            .follow(&loaded.status, &saved.status, chrono::Local::now());
        field(
            &mut self.accent_color,
            &loaded.accent_color,
            &saved.accent_color,
        );
        field(
            &mut self.banner_color,
            &loaded.banner_color,
            &saved.banner_color,
        );
        field(
            &mut self.avatar_decoration,
            &loaded.avatar_decoration,
            &saved.avatar_decoration,
        );
        field(
            &mut self.card.profile_effect,
            &loaded.card.profile_effect,
            &saved.card.profile_effect,
        );
        field(
            &mut self.card.card_frame,
            &loaded.card.card_frame,
            &saved.card.card_frame,
        );
        field(
            &mut self.card.card_tinted,
            &loaded.card.card_tinted,
            &saved.card.card_tinted,
        );
        field(&mut self.style, &loaded.style, &saved.style);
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
        let mut patch = ProfilePatch {
            name: (name != saved.name).then_some(name),
            username: (username != saved.username).then_some(username),
            avatar_url: differ(self.avatar_url.trim().to_owned(), &saved.avatar_url),
            bio: differ(norm(&self.bio), &saved.bio),
            pronouns: differ(norm(&self.pronouns), &saved.pronouns),
            accent_color: differ(lower(&self.accent_color), &saved.accent_color),
            banner_color: differ(lower(&self.banner_color), &saved.banner_color),
            avatar_decoration: differ(norm(&self.avatar_decoration), &saved.avatar_decoration),
            profile_effect: differ(
                self.card.profile_effect.clone().unwrap_or_default(),
                &saved.card.profile_effect,
            ),
            card_frame: differ(
                self.card.card_frame.clone().unwrap_or_default(),
                &saved.card.card_frame,
            ),
            card_tinted: (self.card.card_tinted != saved.card.card_tinted)
                .then_some(self.card.card_tinted),
            // `""` clears.
            name_font: (self.style.name_font != saved.style.name_font)
                .then(|| self.style.name_font.map_or("", NameFont::name).to_owned()),
            name_color: (self.style.name_color != saved.style.name_color)
                .then(|| self.style.name_color.map_or("", RoleColor::name).to_owned()),
            ..ProfilePatch::default()
        };
        self.status.apply(saved, chrono::Local::now(), &mut patch);
        patch
    }

    fn validate(&self, bio_max: usize) -> Vec<(&'static str, String)> {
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
            ("bio", text(&self.bio, bio_max, true)),
            ("pronouns", text(&self.pronouns, PRONOUNS_MAX, false)),
            (
                "status_text",
                text(&self.status.text, STATUS_TEXT_MAX, false),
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

/// What the server that named `version` takes in "Über mich": a v0.28
/// server 190 characters (remove in v0.30), any other or one that named
/// none [`BIO_MAX`].
fn bio_max(version: Option<&str>) -> usize {
    use gelabber_client::version::at_least;
    match version {
        Some(v) if at_least(v, 0, 28) && !at_least(v, 0, 29) => BIO_MAX_V028,
        _ => BIO_MAX,
    }
}

/// Whether the server that named `version` takes an animated GIF or WebP
/// as the avatar (GEL-330): v0.29 or later. A v0.28 server, or one that
/// named no version, gets the first frame (remove in v0.30).
fn animated_avatars(version: Option<&str>) -> bool {
    version.is_some_and(|v| gelabber_client::version::at_least(v, 0, 29))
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
    /// The saved account as the form last showed it ([`Form::follow`]).
    loaded: Option<Form>,
    /// Read by the navigation guard.
    pub dirty: bool,
    saved: bool,
    avatar_saved: bool,
    banner_saved: bool,
    errors: FormErrors,
    /// Which write runs: `save`, `avatar-upload`, `avatar-recent`,
    /// `avatar-remove`, `banner-upload` or `banner-remove`.
    running: Option<&'static str>,
    /// The earlier picture `avatar-recent` makes the current one.
    choosing: Option<uuid::Uuid>,
    /// The picture the earlier ones were last read for: they change
    /// whenever it does (GEL-332).
    recent_for: Option<Option<String>>,
    /// The own profile was asked for, for the preview's badges.
    profile_requested: bool,
    /// The picture a running removal takes away.
    removing_avatar: String,
    /// The picked or dropped image on its way through the crop dialog;
    /// once applied, `running` says which upload it is.
    image: Option<(Image, ImageFlow)>,
    /// Which colour picker is open.
    picker: Option<&'static str>,
    /// The spoilers of the preview's "About me" clicked open; a change to
    /// the text hides them again.
    revealed: HashSet<usize>,
    /// The emoji picker of "Über mich".
    emoji: Option<emoji::PickerState>,
    /// "Über mich" takes the keyboard back when it is drawn next.
    focus_bio: bool,
    /// The link field as typed 400 ms ago, for the previews.
    settled_url: Option<String>,
    typed_at: f64,
    /// Where the banner block was last frame: a file dropped there is the
    /// banner, anywhere else on the page the picture.
    banner_rect: Option<Rect>,
    /// Where the picture block was last frame, marked while a file dragged
    /// over the page would land there.
    picture_rect: Option<Rect>,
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
        Some("avatar-upload" | "avatar-recent") => Some("avatar"),
        Some("banner-upload") => Some("banner"),
        Some(_) => Some("profile"),
        None => None,
    };
    if let Some(op) = op
        && !s.image.as_ref().is_some_and(|(_, flow)| flow.preparing())
        && let Some(result) = settled(app, op)
    {
        let which = s.running.take();
        s.choosing = None;
        match result {
            Ok(()) => {
                if let Some(updated) = app.client.with_state(|st| st.me().cloned()) {
                    adopt_user(app, &updated);
                    match which {
                        Some("save") => {
                            form = Form::of(&updated);
                            s.saved = true;
                        }
                        Some("avatar-upload" | "avatar-recent") => {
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
            Err(e) => {
                // One removed on another device meanwhile.
                if which == Some("avatar-recent") {
                    app.client.load_recent_avatars();
                }
                s.errors.from_failure(&Failure::from_api(&e), &ORDER);
            }
        }
    }
    let animated = animated_avatars(app.client.http().server_version().as_deref());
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
    // A file dropped with the pointer on the banner's block is the banner,
    // anywhere else on the page the picture.
    let at = ui.input(|i| i.pointer.latest_pos());
    let drop_on = if at.zip(s.banner_rect).is_some_and(|(p, r)| r.contains(p)) {
        Image::Banner
    } else {
        Image::Avatar
    };
    if s.running.is_none()
        && s.image.is_none()
        && let Some(file) = controls::dropped_image_on_page(ui.ctx())
    {
        let flow = ImageFlow::open(ui.ctx(), file, drop_on.target())
            .animated(drop_on == Image::Avatar && animated);
        s.image = Some((drop_on, flow));
    }
    let drop_target = (s.running.is_none()
        && s.image.is_none()
        && crate::drops::hovering(ui.ctx())
        && !crate::widgets::modal::any_open(ui.ctx()))
    .then_some(drop_on);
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
    if s.recent_for.as_ref() != Some(&user.avatar_url) {
        s.recent_for = Some(user.avatar_url.clone());
        app.client.load_recent_avatars();
    }
    let recent = app
        .client
        .with_state(|st| st.recent_avatars.clone())
        .unwrap_or_default();
    // Whether an operator shows their badge only their profile says.
    if app.session.operator() && !std::mem::replace(&mut s.profile_requested, true) {
        app.client.load_profile(user.id);
    }
    let saved_form = Form::of(&user);
    if let Some(loaded) = &s.loaded {
        form.follow(loaded, &saved_form);
    }
    s.loaded = Some(saved_form);
    let patch = form.patch(&user);
    let dirty = !is_empty_patch(&patch);
    let bio_max = bio_max(app.client.http().server_version().as_deref());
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
        let picture_top = ui.cursor().min;
        let picture_mark = ui.painter().add(Shape::Noop);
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
                Avatar::new(Some(user.id), &preview_name)
                    .image(preview_avatar.as_deref(), app.images)
                    .size(AvatarSize::Lg),
            );
            // The buttons, and under them the hint that a drop works too.
            let height = control::SM + 4.0 + controls::HINT.line_px();
            let stack = Rect::from_min_size(
                pos2(ui.cursor().min.x, ui.max_rect().center().y - height / 2.0),
                vec2(ui.available_width(), height),
            );
            let layout = egui::Layout::top_down(egui::Align::Min);
            controls::place(ui, UiBuilder::new().max_rect(stack).layout(layout), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                controls::row(ui, 8.0, control::SM, |ui| {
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
                        let flow = ImageFlow::pick(
                            ui.ctx(),
                            texts::profile_pick_label(),
                            CropTarget::AVATAR,
                        )
                        .animated(animated);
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
                drop_hint(ui);
            });
        });
        s.picture_rect = Some(Rect::from_min_max(
            picture_top,
            pos2(picture_top.x + form_w, ui.cursor().min.y),
        ));
        ui.add_space(20.0);
        if !recent.is_empty() {
            let busy = busy || op_pending(app, "recent_avatar_remove");
            let pick = recent_avatars::section(
                ui,
                app,
                &recent,
                user.id,
                &preview_name,
                busy,
                s.choosing,
                form_w,
            );
            match pick {
                Some(Pick::Use(file)) => {
                    s.avatar_saved = false;
                    s.errors.clear_field("avatar_url");
                    s.running = Some("avatar-recent");
                    s.choosing = Some(file);
                    app.client.use_recent_avatar(file);
                }
                Some(Pick::Remove(file)) => app.client.remove_recent_avatar(file),
                None => {}
            }
            ui.add_space(20.0);
        }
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
        let banner_mark = ui.painter().add(Shape::Noop);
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
        ui.add_space(4.0);
        drop_hint(ui);
        ui.add_space(6.0);
        match s.errors.field("banner_url") {
            Some(e) => controls::paragraph(ui, e, text::META, c.danger, form_w),
            None => controls::paragraph(ui, texts::card_banner_hint(), text::META, c.muted, form_w),
        };
        s.banner_rect = Some(Rect::from_min_max(
            banner_top,
            pos2(banner_top.x + form_w, ui.cursor().min.y),
        ));
        // Files dragged over the page: the block a drop lands on, under its
        // text and buttons.
        let mark = match drop_target {
            Some(Image::Avatar) => Some((picture_mark, s.picture_rect)),
            Some(Image::Banner) => Some((banner_mark, s.banner_rect)),
            None => None,
        };
        if let Some((slot, Some(block))) = mark {
            ui.painter().set(slot, drop_mark(&theme, block));
            ui.ctx().request_repaint();
        }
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
        // One of a newer server shows as none, and stays until another is
        // picked.
        let picked = DECORATIONS
            .into_iter()
            .find(|d| *d == form.avatar_decoration)
            .unwrap_or_default();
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
            let checked = picked == *deco;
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
            let avatar = Avatar::new(Some(user.id), &preview_name)
                .image(preview_avatar.as_deref(), app.images)
                .size(AvatarSize::Md);
            let around = AvatarFrame::of(Some(deco), Some(&form.accent_color));
            framed(ui, av, around, c.bg, || avatar.paint(ui, av));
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

        // A server before v0.29 takes none of these (remove in v0.30).
        let version = app.client.http().server_version();
        if gelabber_client::version::name_styles(version.as_deref()) {
            let accented = safe_color(Some(&form.accent_color)).is_some();
            if card_style_fields(ui, &mut form.card, accented) {
                s.saved = false;
            }
            ui.add_space(20.0);
            if name_style_fields(ui, &mut form.style, &preview_name) {
                s.saved = false;
            }
            ui.add_space(20.0);
        }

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
        // The status is one unit: an error of its emoji or end shows here.
        const STATUS_FIELDS: [&str; 3] = ["status_text", "status_emoji", "status_until"];
        let error = STATUS_FIELDS.iter().find_map(|f| s.errors.field(f));
        let status = StatusEditor::new("status_text", texts::card_status(), user.status_extras())
            .hint(Some(texts::card_status_hint()))
            .error(error)
            .show(ui, user.id, app.images, &mut form.status);
        if status.changed {
            s.saved = false;
            for field in STATUS_FIELDS {
                s.errors.clear_field(field);
            }
        }
        save_clicked |= status.submitted;
        ui.add_space(20.0);
        controls::paint(ui, ui.cursor().min, texts::card_bio(), text::UI, c.text);
        ui.add_space(layout_unit(text::UI.line_px()) + 6.0);
        let len = form.bio.replace("\r\n", "\n").trim().chars().count();
        let invalid = s.errors.field("bio").is_some() || len > bio_max;
        let field = crate::widgets::field::field_id("bio");
        let mut changed =
            controls::textarea(ui, "bio", texts::card_bio(), &mut form.bio, 100.0, invalid)
                .changed();
        // After the field: a click elsewhere just took its focus away.
        if std::mem::take(&mut s.focus_bio) {
            ui.memory_mut(|m| m.request_focus(field));
        }
        if let Some(e) = s.errors.field("bio") {
            ui.add_space(6.0);
            controls::paragraph(ui, e, text::META, c.danger, form_w);
        }
        ui.add_space(6.0);
        // The count, and at the row's end the emoji button (GEL-87).
        let row = Rect::from_min_size(ui.cursor().min, vec2(form_w, control::SM));
        controls::paint(
            ui,
            pos2(row.left(), row.center().y - text::META.line_px() / 2.0),
            &texts::card_bio_count(len, bio_max),
            text::META,
            if len > bio_max { c.danger } else { c.muted },
        );
        let label = gelabber_i18n::chat::composer_insert_emoji();
        let button = IconButton::new(Icon::Smile, label)
            .size(control::SM)
            .icon_size(18.0)
            .at(Rect::from_min_size(
                pos2(row.right() - control::SM, row.top()),
                vec2(control::SM, control::SM),
            ));
        if ui.add(button).clicked() {
            s.emoji = Some(Default::default());
        }
        ui.advance_cursor_after_rect(row);
        // Standard emoji only: a profile belongs to no server.
        if let Some(picker) = &mut s.emoji {
            let own = OwnEmoji {
                list: &[],
                images: app.images,
            };
            let ctx = ui.ctx().clone();
            match emoji::show(&ctx, "bio", label, user.id, own, &[], picker) {
                Some(PickerEvent::Picked { emoji, keep_open }) => {
                    emoji_usage::record(&ctx, user.id, &emoji, emoji_usage::Use::Insert);
                    insert_at_caret(&ctx, field, &mut form.bio, &emoji);
                    changed = true;
                    // With Shift the picker stays for the next one.
                    if !keep_open {
                        s.emoji = None;
                        s.focus_bio = true;
                    }
                }
                Some(PickerEvent::Closed) => {
                    s.emoji = None;
                    s.focus_bio = true;
                }
                None => {}
            }
        }
        if changed {
            s.saved = false;
            s.errors.clear_field("bio");
            s.revealed.clear();
        }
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
        let fields = form.validate(bio_max);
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
        id: Some(user.id),
        name: preview_name,
        username: Some(username::normalise(&form.username))
            .filter(|typed| !typed.is_empty())
            .or_else(|| Some(user.username.clone())),
        avatar_url: preview_avatar,
        banner_url: user.banner_url.clone(),
        banner_color: Some(form.banner_color.clone()).filter(|v| !v.is_empty()),
        accent_color: Some(form.accent_color.clone()).filter(|v| !v.is_empty()),
        pronouns: Some(form.pronouns.clone()),
        status: gelabber_client::status_line(
            user.status_extras().then_some(form.status.emoji.as_str()),
            Some(form.status.text.as_str()),
        ),
        bio: Some(form.bio.clone()),
        avatar_decoration: Some(form.avatar_decoration.clone()).filter(|v| !v.is_empty()),
        style: form.card.clone(),
        deactivated: false,
        nickname: None,
        name_style: gelabber_client::NameStyle::personal(&form.style),
        badges: BadgeFacts {
            created_at: Some(user.created_at),
            operator: app.client.with_state(|st| {
                st.profiles
                    .get(&user.id)
                    .is_some_and(|p| p.operator == Some(true))
            }),
            ..BadgeFacts::default()
        }
        .badges(app.client.http().server_now()),
    };
    let x = top.x + form_w + 40.0;
    let card = lay_card(ui, 320.0, &person, None, &s.revealed).preview();
    // Sticky inside the editor: it stops where the form ends.
    let y = top
        .y
        .max(viewport.top() + 24.0)
        .min(form_bottom - card.height)
        .max(top.y);
    let painted = card.paint(ui, app.images, pos2(x, y));
    badges::row(ui, &person.badges, painted.badges);
    if let Some(click) = painted.bio {
        click.apply(&ui.ctx().clone(), app, &mut s.revealed);
    }
    s.form = Some(form);
}

/// "oder Bild hierher ziehen", muted, under the upload buttons.
fn drop_hint(ui: &mut Ui) {
    let text = texts::profile_drop_hint();
    let block = Block::single(ui, text, controls::HINT, Theme::of(ui.ctx()).c.muted);
    let (rect, response) = ui.allocate_exact_size(block.size(), Sense::hover());
    block.paint(ui.painter(), rect.min);
    crate::widgets::announce(&response, egui::Role::Label, text);
}

/// The block a file dragged over the page lands on: a faint accent fill
/// and an accent outline 8px around it.
fn drop_mark(theme: &Theme, block: Rect) -> Shape {
    let c = &theme.c;
    egui::epaint::RectShape::new(
        block.expand(8.0),
        corner(theme.radius.md),
        c.accent.gamma_multiply(0.08),
        Stroke::new(2.0, c.accent),
        StrokeKind::Inside,
    )
    .into()
}

/// "Effekt", "Kartenrahmen" and "Karte einfärben" (GEL-335), whose switch
/// says when there is no accent colour to mix in. Returns whether a choice
/// changed.
fn card_style_fields(ui: &mut Ui, style: &mut CardStyle, accented: bool) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let mut changed = false;
    let mut pick = |ui: &mut Ui,
                    id: &str,
                    (heading, none): (&str, &'static str),
                    known: &[card_style::Choice],
                    value: &mut Option<String>| {
        controls::paint(ui, ui.cursor().min, heading, text::UI, c.text);
        ui.add_space(layout_unit(text::UI.line_px()) + 8.0);
        let labels: Vec<&str> = std::iter::once(none)
            .chain(known.iter().map(|(_, label)| label()))
            .collect();
        // One of a newer server shows as none.
        let at = known
            .iter()
            .position(|(name, _)| Some(*name) == value.as_deref())
            .map_or(0, |i| i + 1);
        if let Some(i) = controls::chips(ui, id, &labels, at, 32.0, None)
            && i != at
        {
            *value = i.checked_sub(1).map(|i| known[i].0.to_owned());
            changed = true;
        }
    };
    pick(
        ui,
        "profile-effect",
        (texts::card_effect(), texts::card_effect_none()),
        &card_style::EFFECTS,
        &mut style.profile_effect,
    );
    ui.add_space(8.0);
    let w = ui.available_width();
    controls::paragraph(ui, texts::card_effect_hint(), text::META, c.muted, w);
    ui.add_space(16.0);
    pick(
        ui,
        "card-frame",
        (texts::card_frame(), texts::card_frame_none()),
        &card_style::FRAMES,
        &mut style.card_frame,
    );
    ui.add_space(8.0);
    let hint = if accented {
        texts::card_tint_hint()
    } else {
        texts::card_tint_no_accent()
    };
    changed |= controls::switch_row(
        ui,
        "card-tint",
        texts::card_tint(),
        Some(hint),
        &mut style.card_tinted,
        false,
    );
    changed
}

/// "Schrift des Namens" and "Farbe des Namens" (GEL-82), the hint that a
/// role's colour wins on servers, and the own name as it will look outside
/// them. Returns whether a choice changed.
fn name_style_fields(ui: &mut Ui, style: &mut gelabber_client::PersonStyle, name: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let mut changed = false;
    let heading = |ui: &mut Ui, label: &str| {
        controls::paint(ui, ui.cursor().min, label, text::UI, c.text);
        ui.add_space(layout_unit(text::UI.line_px()) + 8.0);
    };
    heading(ui, texts::card_name_font());
    let fonts = [
        None,
        Some(NameFont::Italic),
        Some(NameFont::Bold),
        Some(NameFont::Light),
    ];
    let labels = [
        texts::card_name_font_standard(),
        texts::card_name_font_italic(),
        texts::card_name_font_bold(),
        texts::card_name_font_light(),
    ];
    let at = fonts
        .iter()
        .position(|f| *f == style.name_font)
        .unwrap_or(0);
    if let Some(i) = controls::chips(ui, "name-font", &labels, at, 32.0, None)
        && i != at
    {
        style.name_font = fonts[i];
        changed = true;
    }
    ui.add_space(16.0);
    heading(ui, texts::card_name_color());
    // "Keine" first, then the roles' twelve colours.
    let colors: Vec<RoleColor> = std::iter::once(RoleColor::NoColor)
        .chain(RoleColor::PALETTE)
        .collect();
    let current = style.name_color.unwrap_or(RoleColor::NoColor);
    let none = texts::card_name_color_none();
    if let Some(color) = crate::screens::server_settings::roles::swatches(
        ui,
        "name-color",
        &colors,
        current,
        false,
        none,
    ) && color != current
    {
        style.name_color = Some(color).filter(|c| *c != RoleColor::NoColor);
        changed = true;
    }
    ui.add_space(8.0);
    let w = ui.available_width();
    controls::paragraph(ui, texts::card_name_color_hint(), text::META, c.muted, w);
    ui.add_space(12.0);
    heading(ui, texts::card_name_preview());
    let preview = gelabber_client::NameStyle::personal(style);
    let styled = crate::name::Name::new(ui, &preview, text::BODY.weight(600.0));
    let block = styled.single(ui, name, c.text);
    let (rect, response) = ui.allocate_exact_size(block.size(), Sense::hover());
    block.paint(ui.painter(), rect.min);
    let said = format!("{}: {name}", texts::card_name_preview());
    crate::widgets::announce(&response, egui::Role::Label, &said);
    changed
}

/// Puts `emoji` into `text`, the field `field`'s, in place of what the
/// field last had selected, or at its caret (its end if it had none); the
/// caret goes behind it.
fn insert_at_caret(ctx: &egui::Context, field: Id, text: &mut String, emoji: &str) {
    let mut state = egui::text_edit::TextEditState::load(ctx, field).unwrap_or_default();
    let end = text.chars().count();
    let (from, to) = state.cursor.char_range().map_or((end, end), |range| {
        let [a, b] = [range.primary.index, range.secondary.index].map(usize::from);
        (a.min(b).min(end), a.max(b).min(end))
    });
    let byte = |at: usize| text.char_indices().nth(at).map_or(text.len(), |(b, _)| b);
    let range = byte(from)..byte(to);
    text.replace_range(range, emoji);
    let after = egui::text::CCursor::new(from + emoji.chars().count());
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(after)));
    state.store(ctx, field);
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

    use egui::accesskit::Role;

    use crate::app::testkit::{
        FakeApi, Reply, click, click_role, launcher, lena, wait_for, wait_for_path, wait_for_text,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{input, type_into, value};
    use crate::screens::settings::controls;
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
        avatar_page_of(name, None, Uploads::default())
    }

    /// [`avatar_page`] on a server that names `version`; `uploads` keeps
    /// each body after its content type.
    fn avatar_page_of(
        name: &str,
        version: Option<&'static str>,
        uploads: Uploads,
    ) -> (
        TempConfig,
        FakeApi,
        Uploads,
        egui_kittest::Harness<'static, crate::Launcher>,
    ) {
        let config = TempConfig::new(name);
        let kept = uploads.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(serde_json::json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": version,
            }))),
            ("PUT", "/me/avatar") => {
                let mut sent = crate::app::testkit::content_type().into_bytes();
                sent.push(b' ');
                sent.extend(crate::app::testkit::raw_body());
                kept.lock().push(sent);
                let mut user = lena();
                user["avatar_url"] = "/api/avatars/neu.jpg".into();
                Some(Reply::json(user))
            }
            _ => None,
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
        assert_cropped(&uploads);
    }

    /// The one upload: a crop at 256×256, as JPEG or PNG.
    fn assert_cropped(uploads: &Uploads) {
        let sent = uploads.lock().clone();
        assert_eq!(sent.len(), 1);
        let (kind, body) = upload(&sent[0]);
        assert!(["image/jpeg", "image/png"].contains(&kind), "{kind}");
        let picture = image::load_from_memory(body).expect("an image");
        assert_eq!((picture.width(), picture.height()), (256, 256));
    }

    /// An upload as kept: its content type and its body.
    fn upload(sent: &[u8]) -> (&str, &[u8]) {
        let space = sent.iter().position(|b| *b == b' ').expect("a type");
        (
            std::str::from_utf8(&sent[..space]).expect("text"),
            &sent[space + 1..],
        )
    }

    /// GEL-330: on a v0.29 server an animated GIF within the limits skips
    /// the crop and uploads as it is, once "Hochladen" is clicked.
    #[test]
    fn an_animated_picture_within_the_limits_uploads_as_it_is() {
        let (config, api, uploads, mut harness) =
            avatar_page_of("animated-fits", Some("0.29.0"), Uploads::default());
        let gif = crate::images::tests::animated_gif(64, 64, 3);
        let file = config.dir.join("dancing.gif");
        std::fs::write(&file, &gif).expect("gif");
        drop_picture(&mut harness, file);
        wait_for_text(&mut harness, "nicht zugeschnitten");
        crate::app::testkit::wait_until_idle(&mut harness);
        assert!(!crop_open(&harness));
        assert!(!api.saw("PUT /me/avatar"));
        click(&mut harness, "Hochladen");
        wait_for_text(&mut harness, "Profilbild gespeichert.");
        let sent = uploads.lock().clone();
        assert_eq!(sent.len(), 1);
        assert_eq!(upload(&sent[0]), ("image/gif", gif.as_slice()));
    }

    /// One outside the limits says them and offers its first frame, which
    /// goes through the crop as any picture.
    #[test]
    fn an_animated_picture_outside_the_limits_offers_its_first_frame() {
        let (config, api, uploads, mut harness) =
            avatar_page_of("animated-outside", Some("0.29.0"), Uploads::default());
        let file = config.dir.join("wide.gif");
        std::fs::write(&file, crate::images::tests::animated_gif(600, 400, 2)).expect("gif");
        drop_picture(&mut harness, file);
        wait_for_text(&mut harness, "512 × 512 Pixel, 2 MB und 200 Einzelbilder");
        assert!(!crop_open(&harness));
        click(&mut harness, "Erstes Bild verwenden");
        wait_for(&mut harness, "the crop dialog", crop_open);
        assert!(!api.saw("PUT /me/avatar"));
        click(&mut harness, "Anwenden");
        wait_for_text(&mut harness, "Profilbild gespeichert.");
        assert_cropped(&uploads);
    }

    /// A v0.28 server takes no animated avatar: the first frame is
    /// cropped as today (remove in v0.30).
    #[test]
    fn a_v028_server_gets_the_first_frame_of_an_animation() {
        let (config, _api, uploads, mut harness) =
            avatar_page_of("animated-v028", Some("0.28.4"), Uploads::default());
        let file = config.dir.join("dancing.gif");
        std::fs::write(&file, crate::images::tests::animated_gif(64, 64, 3)).expect("gif");
        drop_picture(&mut harness, file);
        wait_for(&mut harness, "the crop dialog", crop_open);
        assert!(
            harness
                .query_by_label_contains("nicht zugeschnitten")
                .is_none()
        );
        click(&mut harness, "Anwenden");
        wait_for_text(&mut harness, "Profilbild gespeichert.");
        assert_cropped(&uploads);
    }

    /// v0.29 and later take animated avatars; v0.28 and a server that
    /// named no version do not (remove in v0.30).
    #[test]
    fn animated_avatars_need_v029() {
        for (version, takes) in [
            (Some("0.28.4"), false),
            (None, false),
            (Some("0.29.0"), true),
            (Some("v0.30.0-rc.1"), true),
        ] {
            assert_eq!(super::animated_avatars(version), takes, "{version:?}");
        }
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

    /// The accent outlines the last frame painted.
    fn accent_outlines(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Vec<egui::Rect> {
        let accent = crate::theme::Theme::of(&h.ctx).c.accent;
        h.output()
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(r) if r.stroke.color == accent && r.stroke.width > 0.0 => {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect()
    }

    /// GEL-326: "oder Bild hierher ziehen" beside both upload buttons; a
    /// file dragged over the page outlines the block a drop lands on: the
    /// banner's with the pointer on it, else the picture's.
    #[test]
    fn a_dragged_file_outlines_where_it_lands() {
        let (_config, _api, _uploads, mut harness) = avatar_page("drop-outline");
        crate::app::testkit::wait_until_idle(&mut harness);
        assert_eq!(
            harness
                .query_all_by_label("oder Bild hierher ziehen")
                .count(),
            2
        );
        let picture = harness.get_by_label("Bild hochladen").rect();
        let banner = harness.get_by_label("Bannerbild hochladen").rect();
        let around = |h: &egui_kittest::Harness<'_, crate::Launcher>, block: egui::Rect| {
            accent_outlines(h).iter().any(|r| r.contains_rect(block))
        };
        assert!(!around(&harness, picture) && !around(&harness, banner));

        harness.input_mut().hovered_files.push(egui::HoveredFile {
            path: Some("bild.png".into()),
            mime: String::new(),
        });
        harness.event(egui::Event::PointerMoved(picture.center()));
        harness.run_steps(2);
        assert!(around(&harness, picture), "the picture's block is outlined");
        assert!(!around(&harness, banner));

        harness.event(egui::Event::PointerMoved(banner.center()));
        harness.run_steps(2);
        assert!(around(&harness, banner), "the banner's block is outlined");
        assert!(!around(&harness, picture));

        harness.input_mut().hovered_files.clear();
        harness.run_steps(2);
        assert!(!around(&harness, picture) && !around(&harness, banner));
    }

    /// The PATCHes the page sent, and the API answering them as Lena with
    /// `start` applied; each one is applied on top.
    fn profile_api(start: serde_json::Value) -> (FakeApi, Arc<Mutex<Vec<serde_json::Value>>>) {
        let (route, patches) = profile_route(start);
        (FakeApi::start(true, route), patches)
    }

    /// The answers of [`profile_api`], and the PATCHes it got.
    #[allow(clippy::type_complexity)]
    fn profile_route(
        start: serde_json::Value,
    ) -> (
        impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static,
        Arc<Mutex<Vec<serde_json::Value>>>,
    ) {
        let patches: Arc<Mutex<Vec<serde_json::Value>>> = Arc::default();
        let user = Arc::new(Mutex::new(lena()));
        for (key, value) in start.as_object().expect("fields") {
            user.lock()[key] = value.clone();
        }
        let kept = patches.clone();
        let route = move |method: &str, path: &str, body: &str| match (method, path) {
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
        };
        (route, patches)
    }

    /// A card with `bio` as "About me", 320 wide at (10, 10), as the
    /// dialogs paint it: what its clicks asked for and how tall it was.
    #[derive(Default)]
    struct Shown {
        revealed: std::collections::HashSet<usize>,
        opened: Vec<String>,
        height: f32,
    }

    fn card(bio: &str, height: f32) -> egui_kittest::Harness<'static, Shown> {
        use super::{BioClick, CardPerson, lay_card};
        let person = CardPerson {
            name: "Lena".into(),
            username: Some("lena".into()),
            bio: Some(bio.into()),
            ..CardPerson::default()
        };
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(340.0, height))
            .build_ui_state(
                move |ui, shown: &mut Shown| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::ensure(ui.ctx());
                    let laid = lay_card(ui, 320.0, &person, None, &shown.revealed);
                    shown.height = laid.height;
                    let images = crate::images::tests::none();
                    match laid.paint(ui, images, egui::pos2(10.0, 10.0)).bio {
                        Some(BioClick::OpenLink(href)) => shown.opened.push(href),
                        Some(BioClick::RevealSpoiler(n)) => {
                            shown.revealed.insert(n);
                        }
                        None => {}
                    }
                },
                Shown::default(),
            );
        harness.run_steps(2);
        harness
    }

    /// GEL-87: a link in "About me" is a link, and a click asks to open
    /// its address, as one in a message does.
    #[test]
    fn a_link_in_about_me_opens_its_address() {
        let mut harness = card("Mehr auf [meinem Blog](https://lena.example/blog).", 400.0);
        harness
            .get_by_role_and_label(egui::accesskit::Role::Link, "meinem Blog")
            .click();
        harness.run_steps(2);
        assert_eq!(harness.state().opened, ["https://lena.example/blog"]);
    }

    /// GEL-87: "About me" takes inline formatting only; a heading, a list,
    /// a mention and @everyone read as typed, and nothing in them is a link.
    #[test]
    fn about_me_keeps_headings_and_mentions_as_typed() {
        let bio = "# Kopf\n- Liste\n<@00000000-0000-4000-8000-000000000038> und @everyone";
        let harness = card(bio, 400.0);
        harness.get_by_role_and_label(egui::accesskit::Role::Label, bio);
        assert!(
            harness
                .query_all_by_role(egui::accesskit::Role::Link)
                .next()
                .is_none()
        );
    }

    /// GEL-87: a spoiler in "About me" hides its text until a click.
    #[test]
    fn a_spoiler_in_about_me_shows_on_a_click() {
        let mut harness = card("Lieblingsessen: ||Spinat||", 400.0);
        assert!(harness.query_by_label_contains("Spinat").is_none());
        harness.get_by_label("Spoiler anzeigen").click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Spoiler anzeigen").is_none());
        harness.get_by_label("Lieblingsessen: Spinat");
    }

    /// GEL-87: the tallest 300 characters, a line each for one letter, fit
    /// in the card: it grows with them and cuts none off.
    #[test]
    fn three_hundred_characters_fit_in_the_card() {
        let bio = format!("{}ab", "a\n".repeat(149));
        assert_eq!(bio.chars().count(), super::BIO_MAX);
        let harness = card(&bio, 3600.0);
        let text = harness
            .get_by_role_and_label(egui::accesskit::Role::Label, &bio)
            .rect();
        let line = super::ABOUT.line_px();
        assert!(text.height() >= 150.0 * line - 0.5, "{text:?}");
        let card_bottom = 10.0 + harness.state().height;
        // Below the text: the card's 18px padding and its border.
        assert!(
            (card_bottom - 19.0 - text.max.y).abs() < 0.5,
            "{text:?} in a card to {card_bottom}"
        );
    }

    /// GEL-87: a v0.28 server takes 190 characters in "About me", any later
    /// one, or one that named no version, 300 (remove in v0.30).
    #[test]
    fn a_v028_server_takes_190_characters_in_about_me() {
        for (version, max) in [
            (Some("0.28.2"), 190),
            (Some("v0.28.0-rc.1"), 190),
            (Some("0.29.0"), 300),
            (Some("0.30.1"), 300),
            (None, 300),
        ] {
            assert_eq!(super::bio_max(version), max, "{version:?}");
        }
    }

    /// The multi-line field labelled `label`, and its text.
    fn area_text(harness: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> String {
        harness
            .query_all_by_label(label)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::MultilineTextInput)
            .and_then(|n| n.accesskit_node().value())
            .unwrap_or_default()
    }

    /// GEL-87: 300 characters, the formatting marks counted, save.
    #[test]
    fn about_me_saves_three_hundred_characters() {
        let _config = TempConfig::new("profile-bio-300");
        let (api, patches) = profile_api(serde_json::json!({}));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Über mich").is_some()
        });
        let bio = format!("**{}**", "a".repeat(296));
        harness
            .query_all_by_label("Über mich")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::MultilineTextInput)
            .expect("the field")
            .focus();
        harness.step();
        harness.event(egui::Event::Text(bio.clone()));
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for_text(&mut harness, "Gespeichert.");
        assert_eq!(*patches.lock(), vec![serde_json::json!({ "bio": bio })]);
    }

    /// GEL-87: the emoji button beside "About me" puts the emoji where the
    /// caret was, and the caret goes on behind it.
    #[test]
    fn the_emoji_button_inserts_at_the_caret() {
        use egui::accesskit::Role;
        let _config = TempConfig::new("profile-bio-emoji");
        let (api, _) = profile_api(serde_json::json!({ "bio": "Hallo Welt" }));
        let mut harness = launcher(&api, "/settings/profile");
        // The whole page in the window.
        harness.set_size(egui::vec2(1280.0, 2400.0));
        wait_for(&mut harness, "the bio", |h| {
            area_text(h, "Über mich") == "Hallo Welt"
        });
        harness
            .query_all_by_label("Über mich")
            .find(|n| n.accesskit_node().role() == Role::MultilineTextInput)
            .expect("the field")
            .focus();
        harness.step();
        harness.key_press(egui::Key::End);
        for _ in 0..4 {
            harness.key_press(egui::Key::ArrowLeft);
        }
        harness.step();
        crate::app::testkit::click_role(&mut harness, Role::Button, "Emoji einfügen");
        wait_for(&mut harness, "the picker", |h| {
            h.query_by_role_and_label(Role::Button, "grinsendes Gesicht")
                .is_some()
        });
        crate::app::testkit::click_role(&mut harness, Role::Button, "grinsendes Gesicht");
        wait_for(&mut harness, "the emoji", |h| {
            area_text(h, "Über mich") == "Hallo 😀Welt"
        });
        wait_for(&mut harness, "the field to take the keyboard back", |h| {
            crate::app::testkit::focused_label(h).as_deref() == Some("Über mich")
        });
        harness.event(egui::Event::Text("!".into()));
        wait_for(&mut harness, "typed behind it", |h| {
            area_text(h, "Über mich") == "Hallo 😀!Welt"
        });
    }

    /// GEL-106: the overview names every badge, and the preview shows the
    /// person's own, an operator's once their profile says so.
    #[test]
    fn the_page_lists_every_badge_and_previews_the_own_ones() {
        use egui::accesskit::Role;
        for operator in [true, false] {
            let _config = TempConfig::new("profile-badges");
            let (route, _) = profile_route(serde_json::json!({
                "created_at": "2024-03-04T12:00:00Z"
            }));
            let own = format!("/users/{}", crate::app::testkit::LENA);
            let api = FakeApi::start(true, move |method, path, body| {
                if path == own {
                    let mut profile = lena();
                    profile["operator"] = true.into();
                    profile["deactivated"] = false.into();
                    return Some(Reply::json(profile));
                }
                let mut reply = route(method, path, body)?;
                if path == "/auth/session" {
                    reply.body["operator"] = operator.into();
                }
                Some(reply)
            });
            let mut harness = launcher(&api, "/settings/profile");
            harness.set_size(egui::vec2(1280.0, 2400.0));
            wait_for(&mut harness, "the preview's age", |h| {
                h.query_by_role_and_label(
                    Role::Image,
                    "2 Jahre dabei: Das Konto ist mindestens 2 Jahre alt.",
                )
                .is_some()
            });
            crate::app::testkit::wait_until_idle(&mut harness);
            assert_eq!(
                harness
                    .query_by_role_and_label(Role::Image, "Betreiber: Betreibt diese Instanz.")
                    .is_some(),
                operator
            );
            harness.get_by_role_and_label(Role::Heading, "Abzeichen");
            for (name, how) in [
                (
                    "Betreiber",
                    "Für Betreiber dieser Instanz, die es unter „Betrieb“ einschalten.",
                ),
                (
                    "Server-Inhaber",
                    "Für den Inhaber eines Servers, in Profilen, die dort geöffnet werden.",
                ),
                (
                    "1 Jahr dabei",
                    "Für Konten, die mindestens 1 Jahr alt sind.",
                ),
                (
                    "2 Jahre dabei",
                    "Für Konten, die mindestens 2 Jahre alt sind.",
                ),
                (
                    "5 Jahre dabei",
                    "Für Konten, die mindestens 5 Jahre alt sind.",
                ),
            ] {
                harness.get_by_role_and_label(Role::Label, name);
                harness.get_by_role_and_label(Role::Label, how);
            }
        }
    }

    const NOW: &str = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
    const EARLIER: [&str; 2] = [
        "1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d",
        "2b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d",
    ];

    fn avatar_url(file: &str) -> String {
        format!("/api/avatars/{}/{file}", crate::app::testkit::LENA)
    }

    /// Lena's picture is `NOW`, with `EARLIER` before it, newest first, as
    /// the GEL-332 routes keep them; `None` serves a v0.28 server, which
    /// has none of the routes (404).
    fn recent_api(earlier: Option<&[&str]>) -> FakeApi {
        let user = Arc::new(Mutex::new(lena()));
        user.lock()["avatar_url"] = avatar_url(NOW).into();
        let list: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(
            earlier
                .unwrap_or_default()
                .iter()
                .map(|f| f.to_string())
                .collect(),
        ));
        let served = earlier.is_some();
        FakeApi::start(true, move |method, path, _| {
            let recent = |list: &[String]| {
                Reply::json(serde_json::Value::Array(
                    list.iter()
                        .map(|f| {
                            serde_json::json!({
                                "file": f, "url": avatar_url(f),
                                "replaced_at": "2026-12-01T10:00:00Z"
                            })
                        })
                        .collect(),
                ))
            };
            match (method, path) {
                ("GET", "/auth/session") => Some(Reply::json(serde_json::json!({
                    "user": user.lock().clone(), "csrf_token": "csrf", "operator": false
                }))),
                ("GET", "/me") => Some(Reply::json(user.lock().clone())),
                _ if !served => None,
                ("GET", "/me/avatars") => Some(recent(&list.lock())),
                ("PUT", p) => {
                    let file = p.strip_prefix("/me/avatar/")?;
                    let mut list = list.lock();
                    let at = list.iter().position(|f| f == file)?;
                    list.remove(at);
                    let mut current = user.lock();
                    let before = current["avatar_url"]
                        .as_str()?
                        .rsplit('/')
                        .next()?
                        .to_owned();
                    list.insert(0, before);
                    current["avatar_url"] = avatar_url(file).into();
                    Some(Reply::json(current.clone()))
                }
                ("DELETE", p) => {
                    let file = p.strip_prefix("/me/avatars/")?;
                    list.lock().retain(|f| f != file);
                    Some(Reply::status(204, serde_json::Value::Null))
                }
                _ => None,
            }
        })
    }

    const RECENT: &str = "Frühere Bilder";
    const ONLY_YOU: &str = "Nur du siehst diese Bilder.";

    /// GEL-332: the earlier pictures show under the picture with the line
    /// that only Lena sees them; a v0.28 server keeps none and the page
    /// shows neither.
    #[test]
    fn earlier_pictures_show_where_the_server_keeps_them() {
        for (earlier, shown) in [(Some(&EARLIER[..]), true), (None, false)] {
            let _config = TempConfig::new("recent-avatars-shown");
            let api = recent_api(earlier);
            let mut harness = launcher(&api, "/settings/profile");
            wait_for(&mut harness, "the page", |h| {
                h.query_by_label("Bild hochladen").is_some()
            });
            crate::app::testkit::wait_until_idle(&mut harness);
            assert!(api.saw("GET /me/avatars"));
            for label in [
                RECENT,
                ONLY_YOU,
                "Früheres Bild 1 verwenden",
                "Früheres Bild 2 verwenden",
                "Früheres Bild 2 entfernen",
            ] {
                assert_eq!(harness.query_by_label(label).is_some(), shown, "{label}");
            }
            assert!(
                harness
                    .query_by_label("Früheres Bild 3 verwenden")
                    .is_none()
            );
        }
    }

    /// GEL-332: a click on an earlier picture makes it the current one
    /// again, and the one it replaced joins the earlier ones.
    #[test]
    fn an_earlier_picture_becomes_the_current_one() {
        let _config = TempConfig::new("recent-avatars-use");
        let api = recent_api(Some(&EARLIER));
        let client = gelabber_client::Client::new(&api.origin).expect("client");
        let watched = client.clone();
        let mut harness = crate::app::testkit::launcher_with(&api, client, "/settings/profile");
        wait_for(&mut harness, "the earlier pictures", |h| {
            h.query_by_label("Früheres Bild 2 verwenden").is_some()
        });
        click(&mut harness, "Früheres Bild 2 verwenden");
        wait_for_text(&mut harness, "Profilbild gespeichert.");
        assert!(api.saw(&format!("PUT /me/avatar/{}", EARLIER[1])));
        let current = watched.with_state(|s| s.me().and_then(|u| u.avatar_url.clone()));
        assert_eq!(current, Some(avatar_url(EARLIER[1])));
        let listed = || {
            watched.with_state(|s| {
                s.recent_avatars
                    .iter()
                    .flatten()
                    .map(|a| a.file.to_string())
                    .collect::<Vec<_>>()
            })
        };
        wait_for(&mut harness, "the list read again", |_| {
            listed() == [NOW, EARLIER[0]]
        });
    }

    /// GEL-332: "Entfernen" deletes an earlier picture at once and it
    /// leaves the list; the current picture stays.
    #[test]
    fn removing_an_earlier_picture_drops_it() {
        let _config = TempConfig::new("recent-avatars-remove");
        let api = recent_api(Some(&EARLIER));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the earlier pictures", |h| {
            h.query_by_label("Früheres Bild 2 entfernen").is_some()
        });
        click(&mut harness, "Früheres Bild 1 entfernen");
        wait_for(&mut harness, "one earlier picture left", |h| {
            h.query_by_label("Früheres Bild 2 entfernen").is_none()
        });
        assert!(api.saw(&format!("DELETE /me/avatars/{}", EARLIER[0])));
        assert!(
            harness
                .query_by_label("Früheres Bild 1 entfernen")
                .is_some()
        );
        assert!(!api.saw(&format!("DELETE /me/avatars/{}", EARLIER[1])));
        assert!(!api.saw("PATCH /me"));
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

    /// GEL-82: "Schrift des Namens" and "Farbe des Namens" wait for the
    /// save bar like the other fields; the preview shows the name in them;
    /// "Standard" and "Keine" clear both.
    #[test]
    fn the_name_style_saves_and_clears() {
        use crate::app::testkit::click_role;
        use egui::accesskit::Role;
        let _config = TempConfig::new("profile-name-style");
        let (api, patches) = profile_api(serde_json::json!({}));
        let mut harness = launcher(&api, "/settings/profile");
        harness.set_size(egui::vec2(1280.0, 2400.0));
        wait_for(&mut harness, "the page", |h| {
            h.query_by_role_and_label(Role::RadioButton, "Kursiv")
                .is_some()
        });
        harness.get_by_label("Vorschau: Lena");
        click_role(&mut harness, Role::RadioButton, "Kursiv");
        click_role(&mut harness, Role::RadioButton, "Türkis");
        assert!(patches.lock().is_empty(), "they wait for the save bar");
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for_text(&mut harness, "Gespeichert.");
        assert_eq!(
            *patches.lock(),
            vec![serde_json::json!({ "name_font": "italic", "name_color": "teal" })]
        );
        click_role(&mut harness, Role::RadioButton, "Standard");
        click_role(&mut harness, Role::RadioButton, "Keine");
        wait_for(&mut harness, "the save bar again", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for(&mut harness, "the second save", |_| {
            patches.lock().len() == 2
        });
        assert_eq!(
            patches.lock()[1],
            serde_json::json!({ "name_font": "", "name_color": "" })
        );
    }

    /// GEL-82: a v0.28 server takes no name style, so the page offers none
    /// (remove in v0.30).
    #[test]
    fn a_v028_server_offers_no_name_style() {
        let _config = TempConfig::new("profile-name-style-v028");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(serde_json::json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": "0.28.1"
            }))),
            ("GET", "/me") => Some(Reply::json(lena())),
            _ => None,
        });
        let mut harness = launcher(&api, "/settings/profile");
        harness.set_size(egui::vec2(1280.0, 2400.0));
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Pronomen").is_some()
        });
        for label in ["Kursiv", "Türkis", "Vorschau: Lena"] {
            assert!(harness.query_by_label(label).is_none(), "{label}");
        }
        // GEL-335: nor an effect, a card frame or a tint.
        for label in ["Schimmer", "Doppellinie", "Karte einfärben"] {
            assert!(harness.query_by_label(label).is_none(), "{label}");
        }
    }

    /// GEL-335: "Effekt", "Kartenrahmen" and "Karte einfärben" wait for the
    /// save bar; an effect of a newer server shows as none and is not sent.
    #[test]
    fn the_look_of_the_card_saves_and_keeps_an_unknown_effect() {
        use egui::accesskit::Role;
        let _config = TempConfig::new("profile-card-look");
        let (api, patches) = profile_api(serde_json::json!({ "profile_effect": "fireworks" }));
        let mut harness = launcher(&api, "/settings/profile");
        harness.set_size(egui::vec2(1280.0, 2400.0));
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Doppellinie").is_some()
        });
        assert!(crate::screens::auth::tests::painted(
            &harness,
            "Wirkt erst, wenn du oben eine Akzentfarbe gewählt hast."
        ));
        click(&mut harness, "Doppellinie");
        // Row and switch both carry the label.
        harness
            .get_all_by_role_and_label(Role::Switch, "Karte einfärben")
            .next()
            .expect("the switch")
            .click();
        harness.step();
        assert!(patches.lock().is_empty(), "they wait for the save bar");
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for_text(&mut harness, "Gespeichert.");
        assert_eq!(
            *patches.lock(),
            vec![serde_json::json!({ "card_frame": "double", "card_tinted": true })]
        );
        click(&mut harness, "Schimmer");
        wait_for(&mut harness, "the save bar again", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for(&mut harness, "the second save", |_| {
            patches.lock().len() == 2
        });
        assert_eq!(
            patches.lock()[1],
            serde_json::json!({ "profile_effect": "shimmer" })
        );
    }

    /// A card with `effect` as the profile dialog shows it, half a second a
    /// step.
    fn effect_card(
        effect: &'static str,
        reduced_motion: bool,
    ) -> egui_kittest::Harness<'static, ()> {
        let person = super::CardPerson {
            name: "Lena".into(),
            style: gelabber_client::CardStyle {
                profile_effect: Some(effect.into()),
                ..Default::default()
            },
            ..Default::default()
        };
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(340.0, 400.0))
            .with_step_dt(0.5)
            .with_max_steps(1)
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::ensure(ui.ctx());
                crate::screens::settings::prefs::update(ui.ctx(), |p| {
                    p.reduced_motion = reduced_motion;
                });
                let laid = super::lay_card(ui, 320.0, &person, None, &Default::default());
                laid.paint(ui, crate::images::tests::none(), egui::pos2(10.0, 10.0));
            })
    }

    /// GEL-335: an effect runs for three seconds after the card opened, then
    /// rests as the picture reduced motion shows from the start.
    #[test]
    fn an_effect_plays_once_and_rests() {
        for effect in ["shimmer", "stars", "confetti"] {
            let _config = TempConfig::new("card-effect");
            let mut still = effect_card(effect, true);
            still.run_steps(3);
            let rest = still.output().shapes.clone();
            still.step();
            assert!(
                still.output().shapes == rest,
                "{effect} under reduced motion"
            );

            let mut harness = effect_card(effect, false);
            harness.step();
            assert!(harness.output().shapes != rest, "{effect} moves");
            harness.run_steps(6);
            for _ in 0..4 {
                harness.step();
                assert!(harness.output().shapes == rest, "{effect} rests");
            }
        }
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

    fn path(harness: &mut egui_kittest::Harness<'_, crate::Launcher>) -> String {
        harness.state_mut().app().expect("app").nav().route().path()
    }

    /// GEL-326: another settings area asks first while the profile has
    /// changes; "no" keeps the page and what was typed, "yes" goes there.
    #[test]
    fn another_area_asks_before_dropping_a_changed_name() {
        let _config = TempConfig::new("profile-leave-asks");
        let (api, patches) = profile_api(serde_json::json!({}));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Name").is_some()
        });
        type_into(&mut harness, "Name", " Marie");
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click_role(&mut harness, Role::Link, "Sicherheit");
        wait_for(&mut harness, "the question", |h| {
            h.query_by_label("Ungespeicherte Änderungen verwerfen?")
                .is_some()
        });
        assert_eq!(path(&mut harness), "/settings/profile");

        controls::answer_for_test(&harness.ctx.clone(), "card-leave", false);
        crate::app::testkit::wait_until_idle(&mut harness);
        assert_eq!(path(&mut harness), "/settings/profile");
        assert_eq!(value(&harness, "Name"), "Lena Marie");
        assert!(harness.query_by_label("Speichern").is_some());

        click_role(&mut harness, Role::Link, "Sicherheit");
        wait_for(&mut harness, "the question again", |h| {
            h.query_by_label("Ungespeicherte Änderungen verwerfen?")
                .is_some()
        });
        controls::answer_for_test(&harness.ctx.clone(), "card-leave", true);
        wait_for_path(&mut harness, "/settings/security");
        assert!(patches.lock().is_empty(), "nothing was saved");
    }

    /// GEL-326: "Verwerfen" puts the name and the picture's link back to
    /// what is saved, and the save bar goes.
    #[test]
    fn verwerfen_restores_the_saved_name_and_link() {
        let _config = TempConfig::new("profile-discard");
        let (api, patches) = profile_api(serde_json::json!({}));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Name").is_some()
        });
        type_into(&mut harness, "Name", " Marie");
        type_into(&mut harness, AVATAR_LINK, "https://127.0.0.1:9/lena.png");
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Verwerfen");
        wait_for(&mut harness, "the save bar to go", |h| {
            h.query_by_label("Speichern").is_none()
        });
        assert_eq!(value(&harness, "Name"), "Lena");
        assert_eq!(value(&harness, AVATAR_LINK), "");
        assert_eq!(path(&mut harness), "/settings/profile");
        assert!(patches.lock().is_empty(), "nothing was saved");
    }

    /// GEL-111: the status goes as one unit with its emoji (none here) and
    /// the end picked under "Löschen nach", an hour from now.
    #[test]
    fn the_status_saves_with_the_end_picked() {
        use egui::accesskit::Role;
        let _config = TempConfig::new("profile-status-end");
        let (api, patches) = profile_api(serde_json::json!({"status_until": null}));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Statustext").is_some()
        });
        harness.get_by_role_and_label(Role::Button, "Status-Emoji wählen");
        type_into(&mut harness, "Statustext", "Im Zug");
        harness
            .get_by_role_and_label(Role::ComboBox, "Löschen nach")
            .scroll_to_me();
        crate::app::testkit::wait_until_idle(&mut harness);
        crate::app::testkit::click_role(&mut harness, Role::ComboBox, "Löschen nach");
        crate::app::testkit::click_role(&mut harness, Role::ListBoxOption, "1 Stunde");
        click(&mut harness, "Speichern");
        let before = chrono::Utc::now();
        wait_for_text(&mut harness, "Gespeichert.");
        let after = chrono::Utc::now();
        let sent = patches.lock()[0].clone();
        assert_eq!(sent["status_text"], "Im Zug");
        assert_eq!(sent["status_emoji"], "");
        let until: chrono::DateTime<chrono::Utc> =
            serde_json::from_value(sent["status_until"].clone()).expect("an end");
        let hour = chrono::Duration::hours(1);
        assert!(
            until >= before - chrono::Duration::seconds(5) + hour && until <= after + hour,
            "{until}"
        );
    }

    /// GEL-111: a status that ends while the page is open is no edit: no
    /// save bar comes up, and saving the pronouns sends the pronouns alone.
    #[test]
    fn a_status_that_ends_while_the_page_is_open_is_not_sent() {
        let _config = TempConfig::new("profile-status-ends");
        let until = chrono::Utc::now() + chrono::Duration::hours(30);
        let (route, patches) = profile_route(serde_json::json!({
            "status_text": "Im Zug", "status_emoji": "🚆", "status_until": until,
        }));
        let api = FakeApi::with_gateway(true, route);
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the status", |h| {
            h.query_by_label("Statustext").is_some() && value(h, "Statustext") == "Im Zug"
        });
        let me = lena();
        api.gateway
            .push(serde_json::json!({"op": "pf", "u": null, "p": {
                "user_id": me["id"], "name": "Lena", "username": "lena", "avatar_url": null,
                "status_text": null, "status_emoji": null, "accent_color": null,
                "avatar_decoration": null
            }}));
        wait_for(&mut harness, "the ended status to go", |h| {
            value(h, "Statustext").is_empty()
        });
        assert!(harness.query_by_label("Speichern").is_none(), "no save bar");
        type_into(&mut harness, "Pronomen", "sie/ihr");
        wait_for(&mut harness, "the save bar", |h| {
            h.query_by_label("Speichern").is_some()
        });
        click(&mut harness, "Speichern");
        wait_for_text(&mut harness, "Gespeichert.");
        assert_eq!(
            *patches.lock(),
            vec![serde_json::json!({"pronouns": "sie/ihr"})]
        );
    }

    /// GEL-111: from a v0.28 server (no `status_until`) the page shows no
    /// emoji button and no end, and sends the text alone (remove in v0.30).
    #[test]
    fn a_v028_server_gets_the_status_text_alone() {
        let _config = TempConfig::new("profile-status-v028");
        let (api, patches) = profile_api(serde_json::json!({}));
        let mut harness = launcher(&api, "/settings/profile");
        wait_for(&mut harness, "the page", |h| {
            h.query_by_label("Statustext").is_some()
        });
        assert!(harness.query_by_label("Status-Emoji wählen").is_none());
        assert!(harness.query_by_label("Löschen nach").is_none());
        type_into(&mut harness, "Statustext", "Im Zug");
        click(&mut harness, "Speichern");
        wait_for_text(&mut harness, "Gespeichert.");
        assert_eq!(
            *patches.lock(),
            vec![serde_json::json!({"status_text": "Im Zug"})]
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
