//! A channel's topic (GEL-186; components/ChannelTopic.tsx, channelTopic.css)
//! where its conversation shows it: the first line in the header, and the
//! whole in the menu of the channel's name and in the details. It reads like a
//! message, but it notifies nobody.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Id, Pos2, Rect, Sense, Ui, pos2, vec2};
use gelabber_i18n::{forums, servers as texts};
use parking_lot::Mutex;
use uuid::Uuid;

use super::content::{self, ContentAction, Laid, Mentions, RoleTag};
use super::markdown;
use super::mentions::{self, Channels, Member};
use super::own_emoji::OwnEmoji;
use crate::images::Images;
use crate::screens::shell::row_menu::Above;
use crate::text::{self, Block, TextStyle};
use crate::theme::Theme;
use crate::widgets::announce;

const LINE: TextStyle = text::UI.weight(400.0);
/// Less than this of the line is left out.
const LINE_MIN: f32 = 160.0;
/// The most of it over the entries of the menu; the rest scrolls.
const IN_MENU: f32 = 160.0;

pub struct Topic<'a> {
    pub channel: Uuid,
    pub text: &'a str,
    /// A forum's guideline (GEL-272).
    pub guideline: bool,
    pub mentions: Mentions<'a>,
    /// Its spoilers that were opened, and its code block just copied.
    pub revealed: &'a HashSet<usize>,
    pub copied: Option<(usize, bool)>,
}

impl Topic<'_> {
    fn lay_out(&self, ui: &Ui, width: f32) -> Laid {
        content::layout(ui, self.text, width, &self.mentions, self.revealed, None)
    }

    fn label(&self) -> &'static str {
        if self.guideline {
            forums::guideline()
        } else {
            texts::channel_topic_label()
        }
    }

    /// The first line as plain text; what the topic starts with where it has
    /// no text of its own.
    pub fn first_line(&self) -> String {
        let lines = markdown::plain_lines(self.text);
        let first = lines.first().map_or(self.text, String::as_str);
        let own = self.mentions.own.iter().flat_map(|own| own.list);
        let emoji: Vec<Member> = own.map(Member::emoji).collect();
        let today = mentions::emoji_of_today(first, &emoji);
        mentions::readable(&today, self.mentions.names, self.mentions.channels)
    }
}

/// The first line from `left` to at most `right`, around `mid`; whether it
/// was pressed. It stands beside the name, which has the same menu for the
/// keyboard.
pub fn line(ui: &Ui, topic: &Topic, (left, right): (f32, f32), mid: f32) -> bool {
    if right - left < LINE_MIN {
        return false;
    }
    let c = Theme::of(ui.ctx()).c;
    let label = topic.first_line();
    let block = text::line(ui, &label, LINE, c.muted, right - left);
    let rect = Rect::from_min_size(
        pos2(left, mid - LINE.line_px() / 2.0),
        vec2(block.width(), LINE.line_px()),
    );
    let id = Id::unique(("gelabber-topic", topic.channel));
    let response = ui
        .interact(rect, id, Sense::CLICK)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    announce(&response, egui::Role::Label, &label);
    let tint = response.hovered().then_some(c.text);
    block.paint_tinted(ui.painter(), rect.min, tint);
    response.clicked()
}

/// What a click in the topic of a menu asked for, until the page of its
/// channel takes it.
type Asked = Vec<(Uuid, ContentAction)>;

fn asked_id() -> Id {
    Id::unique("gelabber-topic-asked")
}

/// What was asked for in the menu over `channel`'s page.
pub fn take_asked(ctx: &egui::Context, channel: Uuid) -> Option<ContentAction> {
    let asked: Arc<Mutex<Asked>> = ctx.data(|d| d.get_temp(asked_id()))?;
    let mut asked = asked.lock();
    let at = asked.iter().position(|(of, _)| *of == channel)?;
    Some(asked.remove(at).1)
}

/// The whole topic over the entries of the menu of its channel's name. The
/// menu draws before the page, so it has a copy of what the topic names.
pub fn above(topic: &Topic, images: &Images) -> Above {
    let (channel, text, guideline) = (topic.channel, topic.text.to_owned(), topic.guideline);
    let names: HashMap<String, String> = topic.mentions.names.clone();
    let roles: HashMap<Uuid, RoleTag> = topic.mentions.roles.clone();
    let channels: Channels = topic.mentions.channels.clone();
    let mention_roles = topic.mentions.mention_roles.to_vec();
    let own = topic.mentions.own.map(|own| own.list.to_vec());
    let (me, spoilers_shown) = (topic.mentions.me, topic.mentions.spoilers_shown);
    let images = images.clone();
    // Its spoilers that were opened, and its code block just copied.
    let seen = Mutex::new((topic.revealed.clone(), None));
    Above(Arc::new(move |ui, width| {
        let mut seen = seen.lock();
        let topic = Topic {
            channel,
            text: &text,
            guideline,
            mentions: Mentions {
                names: &names,
                roles: &roles,
                channels: &channels,
                me,
                everyone: false,
                mentions: &[],
                mention_roles: &mention_roles,
                replied: None,
                own: own.as_deref().map(|list| OwnEmoji {
                    list,
                    images: &images,
                }),
                spoilers_shown,
            },
            revealed: &seen.0,
            copied: seen.1,
        };
        let laid = topic.lay_out(ui, width - 20.0);
        let high = outer_height(&laid) + 12.0;
        let id = Id::unique(("gelabber-topic-menu", channel));
        let (area, _) = ui.allocate_exact_size(vec2(width, high.min(IN_MENU)), Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let action = scrolled(&mut child, id, area.height(), |ui| {
            let (all, _) = ui.allocate_exact_size(vec2(width, high), Sense::hover());
            paint(ui, &topic, &laid, all.min + vec2(10.0, 6.0), id)
        });
        match action {
            None => false,
            Some(ContentAction::RevealSpoiler(n)) => {
                seen.0.insert(n);
                false
            }
            Some(action) => {
                let stays = matches!(action, ContentAction::CopyCode(..));
                if let ContentAction::CopyCode(n, _) = action {
                    seen.1 = Some((n, true));
                }
                let asked: Arc<Mutex<Asked>> = ui.ctx().data_mut(|d| {
                    d.get_temp_mut_or_default::<Arc<Mutex<Asked>>>(asked_id())
                        .clone()
                });
                asked.lock().push((channel, action));
                ui.ctx().request_repaint();
                !stays
            }
        }
    }))
}

/// The whole topic at the cursor, `inset` from the sides: it scrolls with
/// what stands under it.
pub fn inline(ui: &mut Ui, topic: &Topic, inset: f32) -> Option<ContentAction> {
    let c = Theme::of(ui.ctx()).c;
    let id = Id::unique(("gelabber-topic-lookup", topic.channel));
    let width = ui.available_width();
    let heading = Block::single(ui, topic.label(), text::GROUP, c.muted);
    let laid = topic.lay_out(ui, width - 2.0 * inset);
    let head = heading.height() + 4.0;
    let full = 4.0 + head + outer_height(&laid) + 8.0;
    let (all, _) = ui.allocate_exact_size(vec2(width, full), Sense::hover());
    let at = all.min + vec2(inset, 4.0);
    let title = Rect::from_min_size(at, heading.size());
    let title = ui.interact(title, id.with("title"), Sense::hover());
    announce(&title, egui::Role::Heading, topic.label());
    heading.paint(ui.painter(), at);
    paint(ui, topic, &laid, at + vec2(0.0, head), id)
}

/// In a frame of its own at the cursor, at most `tallest` high.
pub fn framed(ui: &mut Ui, topic: &Topic, tallest: f32) -> Option<ContentAction> {
    whole(ui, topic, tallest, true)
}

/// The same without a frame, over what it is about: a dialog has its own.
pub fn plain(ui: &mut Ui, topic: &Topic, tallest: f32) -> Option<ContentAction> {
    whole(ui, topic, tallest, false)
}

fn whole(ui: &mut Ui, topic: &Topic, tallest: f32, frame: bool) -> Option<ContentAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    // The page and the dialog over it can both show it.
    let id = ui.scope_id().with(("topic-framed", topic.channel));
    let (pad, color) = match frame {
        true => (vec2(14.0, 12.0), c.text),
        false => (vec2(1.0, 1.0), c.muted),
    };
    let width = ui.available_width();
    let heading = Block::single(ui, topic.label(), text::UI, color);
    let head = heading.height() + 4.0;
    let laid = topic.lay_out(ui, width - 2.0 * pad.x);
    let full = pad.y + head + outer_height(&laid) + pad.y;
    let (rect, _) = ui.allocate_exact_size(vec2(width, full.min(tallest)), Sense::hover());
    if frame {
        ui.painter().rect_stroke(
            rect,
            crate::theme::corner(theme.radius.sm),
            egui::Stroke::new(1.0, c.border),
            egui::StrokeKind::Inside,
        );
    }
    let area = rect.shrink(1.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing = egui::Vec2::ZERO;
    scrolled(&mut child, id, area.height(), |ui| {
        let (all, _) = ui.allocate_exact_size(vec2(area.width(), full - 2.0), Sense::hover());
        let at = all.min + pad - vec2(1.0, 1.0);
        let title = Rect::from_min_size(at, heading.size());
        let title = ui.interact(title, id.with("title"), Sense::hover());
        announce(&title, egui::Role::Heading, topic.label());
        heading.paint(ui.painter(), at);
        paint(ui, topic, &laid, at + vec2(0.0, head), id)
    })
}

fn scrolled<R>(ui: &mut Ui, id: Id, tallest: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt(id.with("scroll"))
        .max_height(tallest)
        .min_scrolled_height(tallest)
        .show(ui, content)
        .inner
}

fn outer_height(laid: &Laid) -> f32 {
    laid.margin_top + laid.height + laid.margin_bottom
}

fn paint(ui: &mut Ui, topic: &Topic, laid: &Laid, at: Pos2, id: Id) -> Option<ContentAction> {
    let at = at + vec2(0.0, laid.margin_top);
    laid.paint(ui, at, id.with("text"), true, topic.copied)
        .action
}
