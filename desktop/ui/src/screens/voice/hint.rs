//! `LiveHint` (voice/LiveHint.tsx, chat.css `.lr-live-pill`, `.lr-live-hint`):
//! who is live where on a server and the way to come along, as a pill in a
//! voice channel's header, and under a text channel's header as a line. A
//! Live is watched in its voice channel, so the action, "Zuschauen", joins
//! it and watches (or, in another call, opens it); "Zum Live" opens the
//! channel of the own one.

use std::collections::{HashMap, HashSet};

use egui::{Id, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::{live_preview, session, summary};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::shell::common::{self, paint_mid};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::{Button, IconButton, motion, tooltip};

/// One voice channel with people live in it.
struct Entry {
    channel: Uuid,
    name: Option<String>,
    own: bool,
    who: Vec<String>,
    /// The people live there besides me.
    others: Vec<Uuid>,
    here: bool,
}

/// The voice channels with Lives, whether I may join, and my call.
fn entries(app: &AppCtx, server: Uuid) -> (Vec<Entry>, bool, Option<(Uuid, Uuid)>) {
    let joined = app.call.with_state(session::joined);
    app.client.with_state(|s| {
        let me = s.me().map(|m| m.id);
        let detail = s.detail(server);
        let name_of = |u: &Uuid| {
            detail
                .and_then(|d| d.members.iter().find(|m| m.user_id == *u))
                .map_or(texts::people_someone().to_owned(), |m| {
                    s.shown_member(m).name.to_owned()
                })
        };
        let allowed = super::session::may_join(s, server);
        let mut out: Vec<Entry> = s
            .live
            .get(&server)
            .map(|l| {
                l.iter()
                    .filter(|(_, people)| !people.is_empty())
                    .map(|(channel, people)| {
                        let own = me.is_some_and(|m| people.contains(&m));
                        let mut who: Vec<String> = Vec::new();
                        if own {
                            who.push(summary::you_name());
                        }
                        who.extend(people.iter().filter(|u| Some(**u) != me).map(name_of));
                        Entry {
                            channel: *channel,
                            name: s.channel(*channel).map(|c| c.name().to_owned()),
                            own,
                            who,
                            others: people.iter().filter(|u| Some(**u) != me).copied().collect(),
                            here: joined == Some((server, *channel)),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        // The channel list's order, for a stable first entry.
        if let Some(d) = detail {
            out.sort_by_key(|e| d.channels.iter().position(|c| c.id == e.channel));
        }
        (out, allowed, joined)
    })
}

/// The pill laid out: its blocks and width.
struct Pill {
    channel: Uuid,
    others: Vec<Uuid>,
    badge: Block,
    /// The preview picture of the Live it names first (GEL-222).
    picture: Option<egui::TextureHandle>,
    link: Block,
    link_text: String,
    title: String,
    action: Option<(Action, Block)>,
    width: f32,
}

/// The small preview picture, 16:9.
const PICTURE: egui::Vec2 = vec2(36.0, 20.0);

/// The least width of the pill's link.
const LINK_MIN: f32 = 20.0;

/// What the hint offers for one channel with a Live.
#[derive(Clone, Copy)]
enum Action {
    /// "Bild einblenden" (GEL-147): the viewer hid the floating Live.
    Show,
    /// [`watch_label`]'s word.
    Watch(&'static str),
    /// "Zum Live": the own one, from another page (GEL-234).
    ToOwn,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Show => texts::float_show(),
            Self::Watch(label) => label,
            Self::ToOwn => texts::live_to_own(),
        }
    }
}

/// `action` of LiveHint.tsx: what `entry` offers, if anything.
fn action_of(
    ctx: &egui::Context,
    app: &AppCtx,
    server: Uuid,
    entry: &Entry,
    allowed: bool,
    joined: Option<(Uuid, Uuid)>,
) -> Option<Action> {
    if shows_again(ctx, app, entry) {
        Some(Action::Show)
    } else if !entry.here && allowed && !entry.others.is_empty() {
        Some(Action::Watch(watch_label(joined, server, entry.channel)))
    } else {
        (entry.own && !super::floating::on_call_page(app.nav.route(), entry.channel))
            .then_some(Action::ToOwn)
    }
}

fn act(
    ctx: &egui::Context,
    app: &mut AppCtx,
    server: Uuid,
    channel: Uuid,
    others: &[Uuid],
    action: Action,
) {
    match action {
        Action::Show => super::floating::show_again(ctx),
        Action::Watch(_) => join_to_watch(ctx, app, server, channel, others),
        Action::ToOwn => app.nav.navigate(&format!("/s/{server}/c/{channel}")),
    }
}

fn measure(ui: &Ui, app: &AppCtx, server: Uuid, max_width: f32) -> Option<Pill> {
    let (list, allowed, joined) = entries(app, server);
    let first = list.first()?;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let badge_style = TextStyle::new(10.0, 700.0, 1.5).tracking(0.04);
    let style = TextStyle::new(12.0, 400.0, 1.5);
    let badge = Block::single(ui, "LIVE", badge_style, c.on_live);
    let more = list.len() - 1;
    let who = summary::name_list(&first.who);
    let sentence = summary::live_sentence(&first.who, first.own);
    let (who, title) = match &first.name {
        Some(n) => (texts::hint_in(&who, n), texts::hint_in(&sentence, n)),
        None => (who, sentence),
    };
    let link_text = if more > 0 {
        format!("{who} +{more}")
    } else {
        who
    };
    let bare = 1.0 + 6.0 + badge.width() + 12.0 + 8.0 + 4.0 + 1.0;
    let action_w = |b: &Block| 8.0 + b.width() + 20.0;
    // Without room for "Zum Live" the link alone opens the same page.
    let action = action_of(ui.ctx(), app, server, first, allowed, joined)
        .map(|a| (a, Block::single(ui, a.label(), style.weight(650.0), c.text)))
        .filter(|(a, b)| !matches!(a, Action::ToOwn) || bare + action_w(b) + LINK_MIN <= max_width);
    let mut fixed = bare + action.as_ref().map_or(0.0, |(_, b)| action_w(b));
    let picture = first.others.first().filter(|_| {
        let room = fixed + PICTURE.x + 8.0 + LINK_MIN <= max_width;
        room && !first.own
    });
    let picture = picture.and_then(|user| {
        live_preview::texture(ui.ctx(), app.client, (server, first.channel, *user))
    });
    if picture.is_some() {
        fixed += PICTURE.x + 8.0;
    }
    let link_max = (max_width - fixed).max(LINK_MIN);
    let link = common::line(ui, &link_text, style, c.text, link_max);
    let width = fixed + link.width();
    Some(Pill {
        channel: first.channel,
        others: first.others.clone(),
        title,
        badge,
        picture,
        link,
        link_text,
        action,
        width,
    })
}

/// The call's own channel while the viewer hid its floating Live (GEL-147):
/// the pill and the strip bring it back, on any page but the call's.
fn shows_again(ctx: &egui::Context, app: &AppCtx, entry: &Entry) -> bool {
    entry.here
        && super::floating::hidden(ctx).is_some_and(|owner| entry.others.contains(&owner))
        && !super::floating::on_call_page(app.nav.route(), entry.channel)
}

fn paint_pill(ui: &mut Ui, app: &mut AppCtx, server: Uuid, pill: Pill, x: f32, mid: f32) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let style = TextStyle::new(12.0, 400.0, 1.5);
    let rect = Rect::from_min_size(pos2(x, mid - 15.0), vec2(pill.width, 30.0));
    let painter = ui.painter().clone();
    painter.rect(
        rect,
        corner(15.0),
        mix(c.bg, c.live, 0.10),
        Stroke::new(1.0, mix(c.border, c.live, 0.45)),
        StrokeKind::Inside,
    );
    let mut cx = rect.left() + 1.0 + 6.0;
    let b = Rect::from_min_size(pos2(cx, mid - 9.0), vec2(pill.badge.width() + 12.0, 18.0));
    painter.rect_filled(b, corner(9.0), c.live);
    paint_mid(&painter, &pill.badge, b.left() + 6.0, mid);
    cx = b.right() + 8.0;
    if let Some(picture) = &pill.picture {
        let at = Rect::from_min_size(pos2(cx, mid - PICTURE.y / 2.0), PICTURE);
        live_preview::cover(&painter, at, 4.0, picture);
        let id = Id::unique(("live-pill-picture", server));
        if tooltip::hovered(&ui.interact(at, id, egui::Sense::hover())) {
            live_preview::card(ui.ctx(), at, picture);
        }
        cx = at.right() + 8.0;
    }
    let link_rect = Rect::from_min_size(pos2(cx, mid - 9.0), vec2(pill.link.width(), 18.0));
    let response = common::click(ui, link_rect, Id::unique(("live-pill-link", server)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &pill.link_text));
    let response = response.on_hover_text(&pill.title);
    paint_mid(&painter, &pill.link, cx, mid);
    if response.hovered() {
        painter.hline(
            cx..=cx + pill.link.width(),
            mid + style.baseline() - style.line_px() / 2.0 + 1.5,
            Stroke::new(1.0, c.text),
        );
    }
    let channel = pill.channel;
    if response.clicked() {
        app.nav.navigate(&format!("/s/{server}/c/{channel}"));
    }
    cx += pill.link.width();
    if let Some((action, block)) = pill.action {
        cx += 8.0;
        let r = Rect::from_min_size(pos2(cx, mid - 12.0), vec2(block.width() + 20.0, 24.0));
        let id = Id::unique(("live-pill-action", server));
        if pill_button(ui, id, action.label(), &block, r, mid) {
            act(ui.ctx(), app, server, channel, &pill.others, action);
        }
    }
    rect.right()
}

/// The action's word for a Live in `channel` (watchLive.ts `watchLabel`):
/// "Zuschauen" joins and watches, or watches in that call; in another call
/// it only opens the channel, where the room asks before it switches.
pub(crate) fn watch_label(
    joined: Option<(Uuid, Uuid)>,
    server: Uuid,
    channel: Uuid,
) -> &'static str {
    match joined {
        Some(here) if here != (server, channel) => texts::watch_to_channel(),
        _ => texts::watch_watch(),
    }
}

/// Into the voice channel of a Live, as `joinToWatch` (watchLive.ts):
/// outside a call it joins muted (GEL-114) and watches `people` from the
/// start; in that call the microphone stays as it is.
pub fn join_to_watch(
    ctx: &egui::Context,
    app: &mut AppCtx,
    server: Uuid,
    channel: Uuid,
    people: &[Uuid],
) {
    app.nav.navigate(&format!("/s/{server}/c/{channel}"));
    match app.call.with_state(session::joined) {
        None => {
            session::ask(
                ctx,
                app,
                session::Join {
                    watch: Some(people.to_vec()),
                    ..session::Join::new(server, channel)
                },
            );
        }
        Some(here) if here == (server, channel) => {
            for user in people {
                app.call.watch(*user, true);
            }
        }
        Some(_) => {}
    }
}

/// "Zuschauen" beside one person who is live (useWatchLive.ts, GEL-234), in
/// the channel list and their profile: its word, or nothing without a Live,
/// for oneself, without the right to join, and where it plays already.
pub(crate) fn watch_offer(
    app: &AppCtx,
    server: Uuid,
    channel: Uuid,
    user: Uuid,
) -> Option<&'static str> {
    let (joined, watching) = app.call.with_state(|s| {
        let watching = s.participants.iter().any(|p| p.user == user && p.watching);
        (session::joined(s), watching)
    });
    if watching && joined == Some((server, channel)) {
        return None;
    }
    app.client.with_state(|s| {
        let live = s
            .live
            .get(&server)
            .and_then(|channels| channels.get(&channel))
            .is_some_and(|people| people.contains(&user));
        let own = s.me().is_some_and(|me| me.id == user);
        (live && !own && session::may_join(s, server)).then(|| watch_label(joined, server, channel))
    })
}

/// The hint's neutral button (`.lr-live-pill > button`): watching is no
/// alarm. True when pressed.
fn pill_button(ui: &mut Ui, id: Id, label: &str, block: &Block, r: Rect, mid: f32) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let response = common::click(ui, r, id);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = if response.hovered() {
        c.hover
    } else {
        c.surface
    };
    ui.painter().rect(
        r,
        corner(r.height() / 2.0),
        fill,
        Stroke::new(1.0, c.border_strong),
        StrokeKind::Inside,
    );
    paint_mid(ui.painter(), block, r.left() + 10.0, mid);
    response.clicked()
}

/// Draws the pill from `x` centred on `mid` when someone is live on
/// `server`; returns its right edge.
pub fn pill(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    x: f32,
    mid: f32,
    max_right: f32,
) -> Option<f32> {
    let pill = measure(ui, app, server, max_right - x)?;
    Some(paint_pill(ui, app, server, pill, x, mid))
}

/// How tall the strip is.
const STRIP: f32 = 40.0;
/// Its picture, 16:9; without one the dot of a Live.
const THUMB: egui::Vec2 = vec2(46.0, 26.0);

/// What the strip shows, kept to draw it while it leaves.
#[derive(Clone)]
struct Shown {
    channel: Uuid,
    others: Vec<Uuid>,
    /// Everyone live there; the viewer is nil.
    people: HashSet<Uuid>,
    text: String,
    action: Option<Action>,
}

/// The Lives closed with the strip's ✕: per server and voice channel, who
/// was live. Someone else who goes live there brings it back.
type Closed = HashMap<(Uuid, Uuid), HashSet<Uuid>>;

fn closed_id() -> Id {
    Id::unique("gelabber-live-strip-closed")
}

/// The first Live on `server` that was not closed.
fn to_show(ctx: &egui::Context, app: &AppCtx, server: Uuid) -> Option<Shown> {
    let (list, allowed, joined) = entries(app, server);
    let mut closed: Closed = ctx.data(|d| d.get_temp(closed_id())).unwrap_or_default();
    let people = |e: &Entry| -> HashSet<Uuid> {
        let me = e.own.then(Uuid::nil);
        e.others.iter().copied().chain(me).collect()
    };
    // A Live that ended and starts again is a new one.
    let before = closed.clone();
    closed.retain(|(of, channel), gone| {
        let entry = list.iter().find(|e| e.channel == *channel);
        if *of == server {
            gone.retain(|user| entry.is_some_and(|e| people(e).contains(user)));
        }
        !gone.is_empty()
    });
    if closed != before {
        ctx.data_mut(|d| d.insert_temp(closed_id(), closed.clone()));
    }
    list.iter().find_map(|entry| {
        let action = action_of(ctx, app, server, entry, allowed, joined);
        let people = people(entry);
        // The way back to a hidden picture is never closed.
        let is_closed = !matches!(action, Some(Action::Show))
            && closed
                .get(&(server, entry.channel))
                .is_some_and(|gone| people.is_subset(gone));
        (!is_closed).then(|| {
            let sentence = summary::live_sentence(&entry.who, entry.own);
            Shown {
                channel: entry.channel,
                others: entry.others.clone(),
                people,
                text: match &entry.name {
                    Some(name) => texts::hint_in(&sentence, name),
                    None => sentence,
                },
                action,
            }
        })
    })
}

/// The line at the top of `page` that says who is live on `server`, with
/// the way to come along: it slides in and pushes what is under it down.
/// Returns its height.
pub fn strip(ui: &mut Ui, app: &mut AppCtx, server: Uuid, page: Rect) -> f32 {
    let ctx = ui.ctx().clone();
    let shown = to_show(&ctx, app, server);
    let id = Id::unique(("live-strip", server));
    let height = motion::list_shift(&ctx, id, if shown.is_some() { STRIP } else { 0.0 });
    let open = shown.is_some();
    let Some(shown) = shown.or_else(|| ctx.data(|d| d.get_temp::<Shown>(id))) else {
        return height;
    };
    if height <= 0.0 {
        ctx.data_mut(|d| d.remove::<Shown>(id));
        return 0.0;
    }
    ctx.data_mut(|d| d.insert_temp(id, shown.clone()));
    let rect = Rect::from_min_size(page.min, vec2(page.width(), height));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
    if !open {
        ui.disable();
    }
    // It comes from under the header, as a whole.
    let row = Rect::from_min_size(
        pos2(rect.left(), rect.bottom() - STRIP),
        vec2(rect.width(), STRIP),
    );
    paint_strip(&mut ui, app, server, row, &shown);
    height
}

fn paint_strip(ui: &mut Ui, app: &mut AppCtx, server: Uuid, row: Rect, shown: &Shown) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let channel = shown.channel;
    let mid = row.center().y;
    crate::widgets::rule_h(ui.painter(), c.border, row.x_range(), row.bottom() - 1.0);
    let mut left = row.left() + 20.0;
    let picture = shown
        .others
        .first()
        .and_then(|user| live_preview::texture(ui.ctx(), app.client, (server, channel, *user)));
    if let Some(picture) = &picture {
        let at = Rect::from_min_size(pos2(left, mid - THUMB.y / 2.0), THUMB);
        live_preview::cover(ui.painter(), at, theme.radius.xs, picture);
        let id = Id::unique(("live-strip-picture", server));
        if tooltip::hovered(&ui.interact(at, id, egui::Sense::hover())) {
            live_preview::card(ui.ctx(), at, picture);
        }
        left = at.right() + 10.0;
    } else {
        ui.painter()
            .circle_filled(pos2(left + 4.0, mid), 4.0, c.live);
        left += 8.0 + 10.0;
    }

    let mut right = row.right() - 12.0;
    let at = Rect::from_min_size(pos2(right - 28.0, mid - 14.0), vec2(28.0, 28.0));
    let hide = IconButton::new(Icon::Close, texts::hint_close())
        .size(28.0)
        .icon_size(icons::SM);
    if ui.put(at, hide).clicked() {
        ui.ctx().data_mut(|d| {
            let closed: &mut Closed = d.get_temp_mut_or_default(closed_id());
            closed.insert((server, channel), shown.people.clone());
        });
    }
    right = at.left() - 8.0;
    if let Some(action) = shown.action {
        let button = Button::new(action.label()).small();
        let width = button.natural_width(ui);
        let height = crate::theme::control::SM;
        let at = Rect::from_min_size(pos2(right - width, mid - height / 2.0), vec2(width, height));
        if ui.put(at, button).clicked() {
            act(ui.ctx(), app, server, channel, &shown.others, action);
        }
        right = at.left() - 12.0;
    }

    let block = common::line(ui, &shown.text, text::UI, c.text, (right - left).max(0.0));
    let at = Rect::from_min_size(pos2(left, mid - 14.0), vec2(block.width(), 28.0));
    let response = common::click(ui, at, Id::unique(("live-strip-link", server)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &shown.text));
    paint_mid(ui.painter(), &block, left, mid);
    if response.hovered() {
        let top = mid - text::UI.line_px() / 2.0;
        crate::widgets::link::underline(ui.painter(), text::UI, top, at.left(), at.right(), c.text);
    }
    common::focus_visible(ui, &response, at, theme.radius.xs);
    if response.clicked() {
        app.nav.navigate(&format!("/s/{server}/c/{channel}"));
    }
}
