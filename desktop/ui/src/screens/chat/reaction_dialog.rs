//! "Reaktionen ansehen" (GEL-100; components/ReactionsDialog.tsx, chat.css
//! `.lr-reactors`): every emoji of a message with its count, and the people
//! behind the selected one.

use egui::{Align, Context, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::Client;
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::actions::react;
use super::mentions::{Kind, Member};
use super::own_emoji::{self, OwnEmoji};
use super::pane::PaneState;
use super::reactions::{self, Shown};
use super::{ChatRequest, Conversation};
use crate::bot_label::{self, BotLabel};
use crate::images::{ImageState, Images};
use crate::screens::shell::row_menu;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::avatar::AvatarSize;
use crate::widgets::{Avatar, Button, Modal};

/// `.lr-reactors`: at most this high, with the gap between its two sides.
const HEIGHT: f32 = 320.0;
const GAP: f32 = 16.0;
const TAB_HEIGHT: f32 = 36.0;
const TAB_PAD: f32 = 10.0;
const GLYPH: TextStyle = crate::text::glyph(16.0);
/// A server's own emoji.
const PICTURE: f32 = 20.0;
const PERSON_HEIGHT: f32 = 44.0;
/// The emoji's level for `row_menu::walk`, beside the menus' 0 and 1.
const LEVEL: usize = 2;

/// Someone who reacted.
struct Person<'a> {
    id: Uuid,
    /// `None`: they left, or deleted their account.
    member: Option<&'a Member>,
}

/// `reactorsOf`: who reacted.
fn people<'a>(users: &[Uuid], conv: &'a Conversation, me: Uuid) -> Vec<Person<'a>> {
    let gone = conv.peer.as_ref().is_some_and(|peer| peer.deleted);
    users
        .iter()
        .map(|&id| Person {
            id,
            member: conv
                .members
                .iter()
                .find(|m| m.id == id && m.is_person() && (id == me || !gone)),
        })
        .collect()
}

/// What a click in the dialog asks for.
enum Act {
    /// The people of another emoji.
    Show(String),
    Profile(Uuid),
    /// My own reaction back, or as a moderator someone else's (GEL-149).
    Remove(Uuid),
    /// Every reaction with this emoji, as a moderator.
    RemoveAll,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    ctx: &Context,
    client: &Client,
    conv: &Conversation,
    pane: &mut PaneState,
    requests: &mut Vec<ChatRequest>,
    me: Uuid,
    own: OwnEmoji,
    now_t: f64,
) {
    let Some((id, selected)) = pane.reactors.clone() else {
        return;
    };
    let (shown, avatar) = client.with_state(|s| {
        let votes = reactions::votes(&pane.intents, id);
        let shown = s
            .find_message(id)
            .map(|m| reactions::displayed(&m.reactions, me, &votes, own.list));
        let avatar = s.me().and_then(|user| {
            s.shown(conv.server, user.id, &user.name, user.avatar_url.as_deref())
                .avatar_url
                .map(str::to_owned)
        });
        (shown.unwrap_or_default(), avatar)
    });
    // The emoji shown may lose its last reaction meanwhile.
    let at = shown.iter().position(|r| r.emoji == selected).unwrap_or(0);
    let Some(current) = shown.get(at) else {
        pane.reactors = None;
        return;
    };
    let mut act = None;
    let mut all = false;
    let emoji = own_emoji::in_words(&current.emoji, own.list);
    let mut footer = |ui: &mut Ui| {
        let label = texts::reactions_remove_all(&emoji);
        all |= ui.add(Button::new(&label).danger()).clicked();
    };
    let output = Modal::new(("reactors", id), texts::reactions_label()).show(
        ctx,
        |ui| {
            let height = HEIGHT.min(ui.ctx().content_rect().height() * 0.5);
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let right = tabs(ui, rect, id, &shown, at, own, &mut act);
            let list = Rect::from_min_max(pos2(right + GAP, rect.top()), rect.max);
            ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("reactors", id, &current.emoji))
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for person in people(&current.users, conv, me) {
                            let mine = person.id == me;
                            let picture = if mine { avatar.as_deref() } else { None };
                            let remove = (mine || conv.can_moderate) && !conv.preview;
                            row(ui, own.images, &person, picture, remove, &mut act);
                        }
                    });
            });
        },
        (conv.can_moderate && !conv.preview).then_some(&mut footer),
    );
    if output.close_requested {
        pane.reactors = None;
    }
    if all {
        act = Some(Act::RemoveAll);
    }
    match act {
        Some(Act::Show(emoji)) => pane.reactors = Some((id, emoji)),
        Some(Act::Profile(user)) => {
            // One Esc would close both dialogs.
            pane.reactors = None;
            requests.push(match conv.server {
                Some(server) => ChatRequest::Member { server, user },
                None => ChatRequest::Profile { user },
            });
        }
        Some(Act::Remove(user)) if user == me => {
            react(ctx, client, pane, me, id, &current.emoji, false, now_t);
        }
        Some(Act::Remove(user)) => client.remove_reactions(id, &current.emoji, Some(user)),
        Some(Act::RemoveAll) => client.remove_reactions(id, &current.emoji, None),
        None => {}
    }
}

/// The emoji and their counts, one above the other at the left of `rect`;
/// returns where the line beside them is.
fn tabs(
    ui: &mut Ui,
    rect: Rect,
    message: Uuid,
    shown: &[Shown],
    at: usize,
    own: OwnEmoji,
    act: &mut Option<Act>,
) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    // Tab goes to the selected one, ↑ and ↓ select another.
    let indices: Vec<usize> = (0..shown.len()).collect();
    let before = ui.memory(|m| m.focused());
    row_menu::walk(ui, LEVEL, &indices);
    let focused = ui.memory(|m| m.focused());
    let walked = indices
        .iter()
        .copied()
        .find(|&i| focused != before && focused == Some(row_menu::item_id(LEVEL, i)));
    let at = walked.unwrap_or(at);
    if walked.is_some() {
        *act = Some(Act::Show(shown[at].emoji.clone()));
    }

    let labels: Vec<(String, Block, Block)> = shown
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let color = if i == at { c.text } else { c.muted };
            let name = own_emoji::in_words(&r.emoji, own.list);
            let glyph = Block::single(ui, &name, GLYPH, c.text);
            let count = Block::single(ui, &r.users.len().to_string(), text::UI, color);
            (name, glyph, count)
        })
        .collect();
    let picture = |emoji: &str| match own.images.get(ui.ctx(), &own.of(emoji)?.url) {
        ImageState::Ready(texture) => Some(Some(texture)),
        ImageState::Loading => Some(None),
        ImageState::Failed => None,
    };
    let pictures: Vec<_> = shown.iter().map(|r| picture(&r.emoji)).collect();
    let glyph_width = |i: usize| match &pictures[i] {
        Some(_) => PICTURE,
        None => labels[i].1.width(),
    };
    let width = (0..shown.len())
        .map(|i| glyph_width(i) + 8.0 + labels[i].2.width() + 2.0 * TAB_PAD)
        .fold(64.0, f32::max)
        .min(rect.width() / 2.0)
        .round();
    let line = rect.left() + width + 8.0;
    let column = Rect::from_min_max(rect.min, pos2(line, rect.bottom()));
    crate::widgets::hairline_v(ui.painter(), &theme, line, rect.y_range());
    ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
        egui::ScrollArea::vertical()
            .id_salt(("reactors-emoji", message))
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, r) in shown.iter().enumerate() {
                    let current = i == at;
                    let (name, glyph, count) = &labels[i];
                    let (tab, _) = ui.allocate_exact_size(vec2(width, TAB_HEIGHT), Sense::hover());
                    let sense = if current {
                        Sense::click()
                    } else {
                        Sense::CLICK
                    };
                    let response = ui.interact(tab, row_menu::item_id(LEVEL, i), sense);
                    let label = texts::reactions_chip_label(name, r.users.len() as u64, false);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Tab, true, current, &label)
                    });
                    if current
                        && crate::widgets::field::mounted(ui.ctx(), response.id.with(message))
                    {
                        response.request_focus();
                    }
                    if current {
                        ui.painter()
                            .rect_filled(tab, corner(theme.radius.sm), c.selected);
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(tab, corner(theme.radius.sm), c.hover);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let mut x = tab.left() + TAB_PAD;
                    let mid = tab.center().y;
                    match &pictures[i] {
                        Some(texture) => {
                            let place = Rect::from_min_size(
                                pos2(x, mid - PICTURE / 2.0),
                                vec2(PICTURE, PICTURE),
                            );
                            if let Some(texture) = texture {
                                own_emoji::paint_texture(ui.painter(), texture, place);
                            }
                        }
                        None => glyph.paint(ui.painter(), pos2(x, mid - glyph.height() / 2.0)),
                    }
                    x += glyph_width(i) + 8.0;
                    count.paint(ui.painter(), pos2(x, mid - count.height() / 2.0));
                    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                        crate::widgets::focus_ring_edge(ui.painter(), tab, 5.0, &theme);
                        if walked.is_some() {
                            response.scroll_to_me(None);
                        }
                    }
                    if response.clicked() {
                        response.request_focus();
                        *act = Some(Act::Show(r.emoji.clone()));
                    }
                }
            });
    });
    line
}

/// One person: the avatar and the name, which open the profile, and
/// "Entfernen" beside those the account may take off.
fn row(
    ui: &mut Ui,
    images: &Images,
    person: &Person,
    picture: Option<&str>,
    remove: bool,
    act: &mut Option<Act>,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let size = AvatarSize::Sm;
    let before = 8.0 + size.px() + 10.0;
    let remove_label = texts::reactions_remove_user();
    let remove_width = Block::single(ui, remove_label, text::UI, c.text).width() + 32.0;
    let after = if remove { remove_width } else { 8.0 };
    let (name, color, sense) = match person.member {
        Some(member) => (member.name.as_str(), c.text, Sense::click()),
        None => (texts::reactions_former_member(), c.muted, Sense::hover()),
    };
    let bot = BotLabel::of(ui, person.member.is_some_and(Member::is_bot));
    let width = ui.available_width();
    let room = width - before - after - bot_label::width(bot.as_ref());
    let said = Block::wrapped(ui, name, text::BODY, color, room);
    let height = PERSON_HEIGHT.max(said.height() + 8.0);
    let (line, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut rect = line;
    if remove {
        let mut side = ui.new_child(
            UiBuilder::new()
                .max_rect(line)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let button = side.add(Button::new(remove_label).small().ghost());
        if button.clicked() {
            *act = Some(Act::Remove(person.id));
        }
        rect.set_right(button.rect.left() - 8.0);
    }
    let name_at = pos2(rect.left() + before, rect.center().y - said.height() / 2.0);
    let response = ui.interact(rect, ui.scope_id().with(person.id), sense);
    let Some(member) = person.member else {
        crate::widgets::announce(&response, egui::Role::Label, name);
        said.paint(ui.painter(), name_at);
        return;
    };
    let spoken = bot_label::spoken(name, bot.is_some());
    crate::widgets::announce(&response, egui::Role::Button, &spoken);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let face = match &member.kind {
        Kind::Person(face) => face.avatar.as_deref(),
        _ => None,
    };
    Avatar::new(Some(person.id), &member.name)
        .image(picture.or(face), images)
        .size(size)
        .paint(
            ui,
            Rect::from_min_size(
                pos2(rect.left() + 8.0, rect.center().y - size.px() / 2.0),
                vec2(size.px(), size.px()),
            ),
        );
    said.paint(ui.painter(), name_at);
    if let Some(bot) = &bot {
        bot.paint(ui, pos2(name_at.x + said.width(), rect.center().y));
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_edge(ui.painter(), rect, 5.0, &theme);
    }
    if response.clicked() {
        *act = Some(Act::Profile(person.id));
    }
}
