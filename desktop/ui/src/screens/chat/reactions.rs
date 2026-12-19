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
use crate::theme::{Theme, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};

const CHIP_H: f32 = 26.0;
const GAP: f32 = 6.0;
const STYLE: TextStyle = TextStyle::new(13.0, 400.0, 1.5);
/// A server's emoji beside them (`.lr-server-emoji`: 1.35em).
const PICTURE: f32 = 13.0 * 1.35;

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
    /// The emoji and the count, or the count alone after the picture.
    label: Block,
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
        let count = r.users.len();
        let label = match picture {
            Some(_) => format!(" {count}"),
            None => format!("{name} {count}"),
        };
        let label = Block::single(ui, &label, STYLE, theme.c.text);
        let before = picture.as_ref().map_or(0.0, |(_, w)| *w);
        let w = (before + label.width() + 18.0 + 2.0).round();
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += CHIP_H + GAP;
        }
        chips.push(Chip {
            rect: Rect::from_min_size(pos2(x, y), Vec2::new(w, CHIP_H)),
            label,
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
    /// A moderator's right click (GEL-149): the menu of this emoji's
    /// reactions, under the chip.
    Menu(String, Rect),
}

/// Paints the chips at `origin`. `moderate`: a right click opens the
/// moderator's menu of a chip's reactions.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    ui: &mut Ui,
    chips: &Chips,
    origin: Pos2,
    id: egui::Id,
    me: Uuid,
    toggle: Toggle,
    moderate: bool,
    name_of: &dyn Fn(Uuid) -> Option<String>,
) -> Option<ChipAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut out = None;
    for chip in &chips.chips {
        let Chip { rect, shown, .. } = chip;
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
            if enabled || moderate {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let n = shown.users.len();
        let label = texts::reactions_chip_label(&chip.name, n as u64, mine);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label));
        let hovered = enabled && response.hovered();
        let (fill, border) = if mine {
            (c.selected, mix(c.border, c.accent, 0.6))
        } else if hovered {
            (c.panel, mix(c.border, c.text, 0.22))
        } else {
            (c.panel, c.border)
        };
        let border = if mine && hovered {
            mix(c.border, c.text, 0.22)
        } else {
            border
        };
        let alpha = if enabled { 1.0 } else { 0.5 };
        ui.painter().rect(
            rect,
            corner(13.0),
            fill.gamma_multiply(alpha),
            Stroke::new(1.0, border.gamma_multiply(alpha)),
            StrokeKind::Inside,
        );
        let text_color: Color32 = c.text.gamma_multiply(alpha);
        let mut left = rect.left() + 10.0;
        if let Some((texture, width)) = &chip.picture {
            let size = Vec2::new(*width, PICTURE);
            let place = Rect::from_min_size(pos2(left, rect.center().y - PICTURE / 2.0), size);
            if let Some(texture) = texture {
                let mut painter = ui.painter().clone();
                painter.multiply_opacity(alpha);
                own_emoji::paint_texture(&painter, texture, place);
            }
            left += width;
        }
        chip.label.paint_tinted(
            ui.painter(),
            pos2(left, rect.center().y - STYLE.line_px() / 2.0),
            Some(text_color),
        );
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
        if moderate && response.secondary_clicked() {
            out = Some(ChipAction::Menu(shown.emoji.clone(), rect));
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
}
