//! The reaction chips under a message (components/ReactionBar.tsx,
//! messages/reactions.ts, chat.css `.lr-reactions`, `.lr-reaction`).

use std::collections::HashMap;

use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2};
use gelabber_client::{ServerEmoji, parse_emoji_token, same_reaction};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::own_emoji::{self, OwnEmoji};
use crate::images::ImageState;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner, mix, motion as times};
use crate::widgets::motion::{moved_rect, now, toggled};
use crate::widgets::tooltip::{Side, Tooltip};

const CHIP_H: f32 = 26.0;
const GAP: f32 = 6.0;
/// Between the emoji and its count.
const COUNT_GAP: f32 = 4.0;
const STYLE: TextStyle = crate::text::UI.weight(400.0);
/// A server's emoji beside them (`.lr-server-emoji`: 1.35em).
const PICTURE: f32 = 13.0 * 1.35;

/// A reaction of mine pops for this long; its chip grows in this.
const POP: f32 = 0.18;
const GROW: f32 = 0.12;

/// The reaction I gave or took back last on a message, and since when.
#[derive(Clone)]
struct Mine {
    emoji: String,
    since: f64,
    /// The first with this emoji: its chip is new.
    first: bool,
}

/// Lets the reaction I just changed move on the row `row` ([`paint`]).
pub fn changed(ctx: &egui::Context, row: egui::Id, emoji: &str, first: bool) {
    let mine = Mine {
        emoji: emoji.to_owned(),
        since: ctx.input(|i| i.time),
        first,
    };
    ctx.data_mut(|d| d.insert_temp(row.with("my-reaction"), mine));
}

/// One reaction as shown: the server's list with my pending votes applied.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub emoji: String,
    pub users: Vec<Uuid>,
}

/// My votes on `message` that are on their way, (emoji, given), the oldest
/// first: the picker stays open for several (GEL-100).
pub fn votes(intents: &HashMap<(Uuid, String), (bool, f64)>, message: Uuid) -> Vec<(&str, bool)> {
    let mut votes: Vec<_> = intents
        .iter()
        .filter(|((id, _), _)| *id == message)
        .map(|((_, emoji), (add, since))| (*since, emoji.as_str(), *add))
        .collect();
    votes.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    votes
        .into_iter()
        .map(|(_, emoji, add)| (emoji, add))
        .collect()
}

/// `displayedReactions`: only my own votes are optimistic. One of a server's
/// emoji shows only while it is in `own`.
pub fn displayed(
    reactions: &[gelabber_client::Reaction],
    me: Uuid,
    votes: &[(&str, bool)],
    own: &[ServerEmoji],
) -> Vec<Shown> {
    let mut out: Vec<Shown> = reactions
        .iter()
        .map(|r| {
            let mut users = Vec::new();
            for u in &r.user_ids {
                if !users.contains(u) {
                    users.push(*u);
                }
            }
            Shown {
                emoji: r.emoji.clone(),
                users,
            }
        })
        .collect();
    for &(emoji, add) in votes {
        if !out.iter().any(|r| same_reaction(&r.emoji, emoji)) && add {
            out.push(Shown {
                emoji: emoji.to_owned(),
                users: Vec::new(),
            });
        }
        if let Some(row) = out.iter_mut().find(|r| same_reaction(&r.emoji, emoji)) {
            row.users.retain(|u| *u != me);
            if add {
                row.users.push(me);
            }
        }
    }
    let gone = |emoji: &str| {
        parse_emoji_token(emoji).is_some_and(|(id, _)| !own.iter().any(|e| e.id == id))
    };
    out.retain(|r| !r.users.is_empty() && !gone(&r.emoji));
    out
}

/// The emoji of `shown` that `user` gave.
pub fn given_by(shown: &[Shown], user: Uuid) -> Vec<String> {
    shown
        .iter()
        .filter(|r| r.users.contains(&user))
        .map(|r| r.emoji.clone())
        .collect()
}

/// "Rafi, Lena und 3 weitere"; I am "du".
pub fn reactor_names(users: &[Uuid], name_of: impl Fn(Uuid) -> Option<String>, me: Uuid) -> String {
    let names: Vec<String> = users
        .iter()
        .filter_map(|u| {
            if *u == me {
                Some(texts::reactions_you().into())
            } else {
                name_of(*u)
            }
        })
        .collect();
    let shown = 3;
    let rest = users.len() - names.len().min(shown);
    let listed: Vec<String> = names.into_iter().take(shown).collect();
    let text = match listed.len() {
        0 => return String::new(),
        _ if rest > 0 => texts::reactions_names_and_more(&listed.join(", "), rest as u64),
        1 => listed[0].clone(),
        n => texts::reactions_names_and(&listed[..n - 1].join(", "), &listed[n - 1]),
    };
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => text,
    }
}

pub struct Chip {
    rect: Rect,
    /// The emoji, unless it is a picture.
    glyph: Option<Block>,
    count: Block,
    /// The picture of a server's emoji (GEL-349) and its width.
    picture: Option<(Option<TextureHandle>, f32)>,
    /// What the chip is called: its emoji, or `:name:`.
    name: String,
    shown: Shown,
}

/// Laid-out chips, relative to the bar's top-left.
pub struct Chips {
    pub chips: Vec<Chip>,
    pub height: f32,
}

pub fn layout(ui: &Ui, shown: &[Shown], own: OwnEmoji, width: f32) -> Chips {
    let theme = Theme::of(ui.ctx());
    let mut chips = Vec::new();
    let (mut x, mut y) = (0.0, 0.0);
    for r in shown {
        let name = own_emoji::in_words(&r.emoji, own.list);
        let picture = own
            .of(&r.emoji)
            .and_then(|emoji| match own.images.get(ui.ctx(), &emoji.url) {
                ImageState::Ready(texture) => Some(Some(texture)),
                ImageState::Loading => Some(None),
                ImageState::Failed => None,
            })
            .map(|texture| {
                let w = own_emoji::width(texture.as_ref(), PICTURE);
                (texture, w)
            });
        let count = Block::single(ui, &r.users.len().to_string(), STYLE, theme.c.text);
        let glyph = picture
            .is_none()
            .then(|| Block::single(ui, &name, STYLE, theme.c.text));
        let before = match (&picture, &glyph) {
            (Some((_, w)), _) => *w,
            (None, glyph) => glyph.as_ref().map_or(0.0, Block::width),
        };
        let w = (before + COUNT_GAP + count.width() + 18.0 + 2.0).round();
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += CHIP_H + GAP;
        }
        chips.push(Chip {
            rect: Rect::from_min_size(pos2(x, y), Vec2::new(w, CHIP_H)),
            glyph,
            count,
            picture,
            name,
            shown: r.clone(),
        });
        x += w + GAP;
    }
    let height = if chips.is_empty() { 0.0 } else { y + CHIP_H };
    Chips { chips, height }
}

/// Which chips a click toggles: any (I may react), only those I gave, or
/// none (a message's context, outside the loaded history).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Any,
    Mine,
    None,
}

/// What a click on a chip asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum ChipAction {
    /// Give (`true`) or take back my reaction.
    Toggle(String, bool),
    /// A right click: who reacted with this emoji.
    Who(String),
}

/// Paints the chips at `origin`. `asks`: a right click asks who reacted.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    ui: &mut Ui,
    chips: &Chips,
    origin: Pos2,
    id: egui::Id,
    me: Uuid,
    toggle: Toggle,
    asks: bool,
    name_of: &dyn Fn(Uuid) -> Option<String>,
) -> Option<ChipAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut out = None;
    // Only what I did myself moves; other people's reactions just stand.
    let at = now(ui.ctx());
    let changed: Option<Mine> = ui
        .data(|d| d.get_temp(id.with("my-reaction")))
        .filter(|m: &Mine| at < m.since + f64::from(times::time(ui.ctx(), POP)));
    if changed.is_some() {
        ui.ctx().request_repaint();
    }
    let share = |seconds: f32| {
        let since = changed.as_ref().map_or(0.0, |m| (at - m.since) as f32);
        (since / seconds).clamp(0.0, 1.0)
    };
    for chip in &chips.chips {
        let Chip { rect, shown, .. } = chip;
        let glide = if changed.is_some() { GROW } else { 0.0 };
        let place = id.with(("chip", &shown.emoji));
        let rect = moved_rect(ui.ctx(), place, *rect, glide);
        let rect = crate::widgets::snap(ui.ctx(), rect.translate(origin.to_vec2()));
        let mine = shown.users.contains(&me);
        let enabled = match toggle {
            Toggle::Any => true,
            Toggle::Mine => mine,
            Toggle::None => false,
        };
        let response = ui.interact(
            rect,
            id.with(("reaction", &shown.emoji)),
            if enabled || asks {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let n = shown.users.len();
        let label = texts::reactions_chip_label(&chip.name, n as u64, mine);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label));
        let hovered = enabled && response.hovered();
        let lit = toggled(ui.ctx(), place.with("mine"), mine);
        let fill = mix(c.panel, c.selected, f64::from(lit));
        let border = if hovered {
            mix(c.border, c.text, 0.22)
        } else {
            mix(c.border, c.border_strong, f64::from(lit))
        };
        let is_own = changed
            .as_ref()
            .filter(|m| mine && same_reaction(&m.emoji, &shown.emoji));
        let grown = match is_own {
            Some(m) if m.first => crate::widgets::motion::ease_out(share(GROW)),
            _ => 1.0,
        };
        let pop = match is_own {
            Some(_) => 1.0 + 0.15 * (std::f32::consts::PI * share(POP)).sin(),
            None => 1.0,
        };
        let down = enabled && response.is_pointer_button_down_on();
        let pressed = toggled(ui.ctx(), place.with("down"), down);
        let scale = (0.8 + 0.2 * grown) * (1.0 - 0.03 * pressed);
        let whole = rect;
        let rect = Rect::from_center_size(rect.center(), rect.size() * scale);
        let alpha = grown * if enabled { 1.0 } else { 0.5 };
        ui.painter().rect(
            rect,
            corner(CHIP_H / 2.0),
            fill.gamma_multiply(alpha),
            Stroke::new(1.0, border.gamma_multiply(alpha)),
            StrokeKind::Inside,
        );
        let text_color: Color32 = c.text.gamma_multiply(alpha);
        let mut left = whole.left() + 10.0;
        let line =
            |block: &Block, left: f32| pos2(left, whole.center().y - block.style.line_px() / 2.0);
        if let Some((texture, width)) = &chip.picture {
            let size = Vec2::new(*width, PICTURE);
            let middle = pos2(left + width / 2.0, whole.center().y);
            let place = Rect::from_center_size(middle, size * scale * pop);
            if let Some(texture) = texture {
                let mut painter = ui.painter().clone();
                painter.multiply_opacity(alpha);
                own_emoji::paint_texture(&painter, texture, place);
            }
            left += width;
        } else if let Some(glyph) = &chip.glyph {
            let at = line(glyph, left);
            glyph.paint_scaled(ui.painter(), at, text_color, scale * pop);
            left += glyph.width();
        }
        let at = line(&chip.count, left + COUNT_GAP);
        chip.count.paint_scaled(ui.painter(), at, text_color, scale);
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let who = reactor_names(&shown.users, name_of, me);
        if !who.is_empty() {
            Tooltip::new(&who).on_hover(&response, Side::Above);
        }
        if enabled && response.clicked() {
            out = Some(ChipAction::Toggle(shown.emoji.clone(), !mine));
        }
        if asks && response.secondary_clicked() {
            out = Some(ChipAction::Who(shown.emoji.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use gelabber_client::Reaction;

    use super::*;

    const ME: Uuid = Uuid::from_u128(1);

    fn given(emoji: &str, users: &[Uuid]) -> Reaction {
        Reaction {
            emoji: emoji.into(),
            user_ids: users.to_vec(),
        }
    }

    /// GEL-349: a reaction whose emoji the server no longer has is not shown,
    /// and a vote under another name counts on the reaction it is.
    #[test]
    fn a_servers_emoji_is_one_reaction_and_goes_with_the_emoji() {
        let (known, gone) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let old = format!("<:fest:{known}>");
        let lena = Uuid::from_u128(7);
        let all = [
            given(&old, &[lena]),
            given(&format!("<:weg:{gone}>"), &[lena]),
            given("👍", &[lena]),
        ];
        let now = own_emoji::tests::PARTY[0].token();
        let shown = displayed(&all, ME, &[(&now, true)], &*own_emoji::tests::PARTY);
        let shown: Vec<_> = shown.iter().map(|s| (&*s.emoji, s.users.len())).collect();
        assert_eq!(shown, [(&*old, 2), ("👍", 1)]);
        // A DM has none.
        assert_eq!(displayed(&all, ME, &[], &[]).len(), 1);
    }

    /// GEL-100: quick picks from one open picker show together, in the order
    /// they were made and not in the map's.
    #[test]
    fn several_votes_on_their_way_show_together() {
        let (message, other) = (Uuid::from_u128(20), Uuid::from_u128(21));
        let lena = Uuid::from_u128(7);
        let picks = ["🎉", "😀", "❤️", "🚀", "👀"];
        let mut intents: HashMap<_, _> = picks
            .iter()
            .enumerate()
            .map(|(i, emoji)| ((message, (*emoji).to_owned()), (true, i as f64)))
            .collect();
        intents.insert((message, "👍".into()), (false, 9.0));
        intents.insert((other, "😢".into()), (true, 0.0));
        let shown = displayed(
            &[given("👍", &[ME, lena])],
            ME,
            &votes(&intents, message),
            &[],
        );
        assert_eq!(shown[0].users, [lena]);
        let added: Vec<_> = shown[1..].iter().map(|s| &*s.emoji).collect();
        assert_eq!(added, picks);
        assert!(shown[1..].iter().all(|s| s.users == [ME]));
    }

    /// Its chip is called by the name the emoji has today.
    #[test]
    fn a_servers_emoji_names_its_chip() {
        use egui_kittest::kittest::Queryable as _;
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            crate::fonts::install(ui.ctx());
            crate::theme::ensure(ui.ctx());
            let images = own_emoji::tests::pictures(ui.ctx());
            let own = OwnEmoji {
                list: &*own_emoji::tests::PARTY,
                images: &images,
            };
            let old = format!("<:fest:{}>", own.list[0].id);
            let shown = displayed(&[given(&old, &[ME])], ME, &[], own.list);
            let chips = layout(ui, &shown, own, 400.0);
            let id = egui::Id::NULL;
            let origin = pos2(10.0, 10.0);
            paint(ui, &chips, origin, id, ME, Toggle::Any, false, &|_| None);
        });
        harness.run();
        harness.get_by_label(":party:: 1 Reaktion, du hast reagiert");
    }

    #[test]
    fn names() {
        let me = Uuid::from_u128(1);
        let a = Uuid::from_u128(2);
        let b = Uuid::from_u128(3);
        let name = |u: Uuid| Some(if u == a { "lena" } else { "Tom" }.to_owned());
        assert_eq!(reactor_names(&[a], name, me), "Lena");
        assert_eq!(reactor_names(&[me, a], name, me), "Du und lena");
        assert_eq!(
            reactor_names(&[a, b, me, Uuid::from_u128(4)], name, me),
            "Lena, Tom, du und 1 weitere"
        );
    }

    /// The widths of the one chip on its way after I gave its reaction, and
    /// what it ends at.
    fn growing(motion: crate::screens::settings::prefs::Motion) -> (Vec<f32>, f32) {
        let id = egui::Id::unique("row");
        let mut harness = egui_kittest::Harness::builder()
            .with_step_dt(1.0 / 60.0)
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::ensure(ui.ctx());
                crate::screens::settings::prefs::update(ui.ctx(), |p| p.motion = motion);
                let images = own_emoji::tests::pictures(ui.ctx());
                let own = OwnEmoji {
                    list: &[],
                    images: &images,
                };
                if ui.input(|i| i.key_pressed(egui::Key::A)) {
                    changed(ui.ctx(), id, "👍", true);
                    ui.data_mut(|d| d.insert_temp(id, true));
                }
                if ui.data(|d| d.get_temp(id)).unwrap_or(false) {
                    let shown = displayed(&[given("👍", &[ME])], ME, &[], own.list);
                    let chips = layout(ui, &shown, own, 400.0);
                    let origin = pos2(10.0, 10.0);
                    paint(ui, &chips, origin, id, ME, Toggle::Any, false, &|_| None);
                }
            });
        let width = |h: &egui_kittest::Harness<'_>| {
            let shapes = h.output().shapes.iter();
            let mut frames = shapes.filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.stroke.width == 1.0 => Some(r.rect.width()),
                _ => None,
            });
            frames.next()
        };
        harness.step();
        harness.key_press(egui::Key::A);
        let mut widths = Vec::new();
        for _ in 0..30 {
            harness.step();
            widths.extend(width(&harness));
        }
        let end = *widths.last().expect("the chip");
        (widths, end)
    }

    #[test]
    fn my_new_reaction_grows_into_its_place() {
        use crate::screens::settings::prefs::Motion;
        let (widths, end) = growing(Motion::Full);
        assert!(widths[0] < end - 3.0, "{widths:?}");
        let between = widths.iter().filter(|w| **w > widths[0] && **w < end);
        assert!(between.count() >= 2, "{widths:?}");
        let (widths, end) = growing(Motion::Reduce);
        assert!(widths.iter().all(|w| *w == end), "{widths:?}");
    }
}
