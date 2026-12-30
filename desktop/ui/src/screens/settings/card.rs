//! A person's card, as the popover and the dialogs show it, with the
//! frames their picture can have. The account's own is edited in
//! card_editor.

use std::collections::HashSet;

use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::CardStyle;
use gelabber_client::badges::Badge;
use gelabber_i18n::settings as texts;
use uuid::Uuid;

use super::badges;
use super::card_style;
use super::controls;
use super::profile::is_uploaded_banner;
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::images::{ImageState, Images};
use crate::screens::chat::content::{self, ContentAction, Laid};
use crate::server_tag::{self as chip, Chip};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, hex, mix};
use crate::widgets::{Avatar, AvatarFrame, AvatarSize, Presence, framed};

/// "Über mich": 300 characters, counted as typed with their marks.
pub const BIO_MAX: usize = 300;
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
    /// The card shows values they set for the server it is open in
    /// (GEL-94), and says so.
    pub server_profile: bool,
    /// How the title is drawn (GEL-82): inside a server with the member's
    /// roles, else the person's own style.
    pub name_style: gelabber_client::NameStyle,
    /// The row under the name and its lines (GEL-106).
    pub badges: Vec<Badge>,
    /// A bot (GEL-292), which has no presence.
    pub bot: bool,
}

pub(super) const NAME: TextStyle = text::PAGE;
pub(super) const SMALL: TextStyle = text::UI;
const STATUS: TextStyle = text::BODY;
pub(super) const ABOUT_HEAD: TextStyle = text::GROUP;
pub(super) const ABOUT: TextStyle = text::BODY;

/// The banner's height, and where the name starts below it.
pub(super) const BANNER: f32 = 96.0;
/// The same without a banner.
const BARE: f32 = 50.0;
pub(super) const HEAD: f32 = 46.0;
/// The disc the picture sits on, and how far down the card it is.
pub(super) const DISC: f32 = 72.0;
pub(super) const DISC_TOP: f32 = 60.0;
/// From the card's edge to its texts.
pub(super) const PAD: f32 = 18.0;
/// Its corners.
pub(super) const ROUND: u8 = 14;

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
    /// Down to the middle of the picture: the banner's height.
    head: f32,
    pub height: f32,
    name: Block,
    /// The role's dot and icon after the name's last line.
    styled: crate::name::Name,
    bot: Option<BotLabel>,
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

/// Whether the person gave the card a banner, or a colour or an effect that
/// needs one. Without, the card starts with the picture.
fn has_banner(person: &CardPerson) -> bool {
    let uploaded = |url: &str| is_uploaded_banner(url.trim());
    person.banner_url.as_deref().is_some_and(uploaded)
        || safe_color(person.banner_color.as_deref()).is_some()
        || safe_color(person.accent_color.as_deref()).is_some()
        || person.style.profile_effect.is_some()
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
    let inner_w = width - 2.0 - 2.0 * PAD;
    let title = person.nickname.as_deref().unwrap_or(&person.name);
    let styled = crate::name::Name::new(ui, &person.name_style, NAME);
    let tag = person.name_style.tag.as_ref();
    let tag = tag.map(|tag| Chip::new(ui, tag, chip::CARD));
    let bot = BotLabel::of(ui, person.bot);
    let presence = presence.filter(|_| !person.bot);
    let after = styled.marks_width()
        + bot_label::width(bot.as_ref())
        + tag.as_ref().map_or(0.0, |tag| 8.0 + tag.width());
    let name = styled.wrapped(ui, title, c.text, inner_w - after);
    let mut lines: Vec<(Block, f32)> = Vec::new();
    let mut h = name.height();
    if person.nickname.is_some() {
        let b = Block::wrapped(ui, &person.name, SMALL, c.text, inner_w);
        let top = h + 2.0;
        h = top + b.height();
        lines.push((b, top));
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
        let top = h + 2.0;
        h = top + b.height();
        lines.push((b, top));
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
    let head = if has_banner(person) { BANNER } else { BARE };
    LaidCard {
        person,
        presence,
        width,
        head,
        height: 1.0 + head + HEAD + h + status_h + about_h + PAD + 1.0,
        name,
        styled,
        bot,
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
            head,
            height,
            name,
            styled,
            bot,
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
        let inner_w = width - 2.0 - 2.0 * PAD;
        let rect = Rect::from_min_size(min, vec2(width, height));
        let painter = ui.painter().clone();
        let accent = safe_color(person.accent_color.as_deref());
        let ink = theme.name_fill(person.name_style.paint);
        let tint = accent.filter(|_| person.style.card_tinted);
        let surface = card_style::surface(&theme, tint, ink);
        // A frame lies in the border's place, which then shows nothing.
        let frame = person.style.card_frame.as_deref();
        let has_frame = card_style::has_frame(frame);
        let inside = rect.shrink(1.0);
        let (face, round) = if has_frame {
            (inside, ROUND - 1)
        } else {
            (rect, ROUND)
        };
        painter.rect(
            face,
            corner(f32::from(round)),
            surface.background,
            Stroke::NONE,
            StrokeKind::Inside,
        );
        // Banner: the image, else banner colour, else accent, else the mix.
        let banner = Rect::from_min_max(face.min, pos2(face.right(), rect.top() + 1.0 + head));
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
            .filter(|u| is_uploaded_banner(u.trim()))
            .and_then(|u| match images.get(ui.ctx(), u.trim()) {
                ImageState::Ready(t) => Some(t),
                _ => None,
            });
        match texture {
            Some(t) => crate::images::paint_cover(&painter, banner, banner_radius, &t),
            None if has_banner(person) => {
                painter.rect_filled(banner, banner_radius, fill);
            }
            None => {}
        }
        // The effect runs once when the card opens, never under reduced
        // motion, and takes no clicks.
        let decor = accent.unwrap_or(c.accent);
        let effect = person.style.profile_effect.as_deref();
        let still = preview || crate::theme::motion::reduced(ui.ctx());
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
                corner(f32::from(ROUND)),
                Stroke::new(1.0, surface.border),
                StrokeKind::Inside,
            );
        }
        // The picture on a disc of the card's own colour, over the banner's
        // end.
        let disc = Rect::from_min_size(
            pos2(
                rect.left() + 1.0 + PAD,
                rect.top() + 1.0 + head - (BANNER - DISC_TOP),
            ),
            vec2(DISC, DISC),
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
        if person.server_profile {
            // Beside the picture, under the banner (`.profile-card__server`).
            let label = gelabber_i18n::members::card_server_profile();
            let right = pos2(rect.right() - 1.0 - PAD, rect.top() + 1.0 + head + 12.0);
            let area = Rect::from_min_max(pos2(disc.right(), right.y), right + vec2(0.0, 20.0));
            let layout = egui::Layout::right_to_left(egui::Align::Min);
            controls::place(ui, UiBuilder::new().max_rect(area).layout(layout), |ui| {
                let badge = ui.add(crate::widgets::Badge::new(label));
                crate::widgets::announce(&badge, egui::Role::Label, label);
            });
        }
        let x = rect.left() + 1.0 + PAD;
        let mut y = rect.top() + 1.0 + head + HEAD;
        let username = username.map(|line| line.translate(vec2(x, y)));
        let deactivated = deactivated.map(|line| line.translate(vec2(x, y)));
        name.paint(&painter, pos2(x, y));
        let last = name.galley.rows.last().map_or(0.0, |r| r.size.x);
        let mid = y + (name.rows() as f32 - 0.5) * NAME.line_px();
        let end = x + last;
        let mut end = end + styled.paint_marks(ui, ui.scope_id().with("card-name"), end, mid);
        if let Some(bot) = &bot {
            bot.paint(ui, pos2(end, mid));
            end += bot.width();
        }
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
            painter.rect_filled(box_rect, corner(theme.radius.sm), c.surface);
            let bar =
                Rect::from_min_max(box_rect.min, pos2(box_rect.left() + 3.0, box_rect.bottom()));
            painter
                .with_clip_rect(bar)
                .rect_filled(box_rect, corner(theme.radius.sm), decor);
            b.paint(&painter, pos2(x + 13.0, y + 8.0));
            y += box_rect.height();
        }
        let mut bio = None;
        if let Some(laid) = about {
            y += 12.0;
            Block::single(ui, texts::card_bio(), ABOUT_HEAD, c.muted).paint(&painter, pos2(x, y));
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

/// `validateText`: why the server would refuse a text of a profile; an
/// empty one is none.
pub(crate) fn validate_text(raw: &str, max: usize, multiline: bool) -> Option<&'static str> {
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
}

fn is_control(c: char) -> bool {
    let n = c as u32;
    n < 0x20
        || (0x7f..=0x9f).contains(&n)
        || (0x202a..=0x202e).contains(&n)
        || (0x2066..=0x2069).contains(&n)
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;

    use crate::platform::paths::testing::TempConfig;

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
                    p.motion = if reduced_motion {
                        super::super::prefs::Motion::Reduce
                    } else {
                        super::super::prefs::Motion::Full
                    };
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

    #[test]
    fn a_cards_banner_is_the_persons_picture() {
        let url = "/api/banners/00000000-0000-4000-8000-000000000001/00000000-0000-4000-8000-000000000002";
        let person = super::CardPerson {
            name: "Lena".into(),
            banner_url: Some(url.into()),
            ..Default::default()
        };
        let at = crate::images::tests::drawn_picture(url, |ui, images| {
            let laid = super::lay_card(ui, 320.0, &person, None, &Default::default());
            laid.paint(ui, images, egui::pos2(10.0, 10.0));
        });
        assert!(at.width() > 300.0 && at.top() < 20.0, "{at:?}");
    }
}
