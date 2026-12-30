//! Who watches a Live: the list that the count on a Live's caption opens.

use egui::{Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session::Room;
use crate::app::AppCtx;
use crate::screens::shell::common::{self, line};
use crate::text;
use crate::theme::Theme;
use crate::widgets::Popover;

/// `.ui-popover.voice-watchers`.
const WIDTH: f32 = 272.0;

/// "3 schauen zu", "1 schaut zu", "Niemand schaut zu".
pub fn title(count: usize) -> String {
    if count == 0 {
        texts::watchers_title_none().to_owned()
    } else {
        texts::watchers_title(count as u64)
    }
}

/// The count's name: "{n} schauen zu – Liste anzeigen".
pub fn count_label(count: usize) -> String {
    if count == 0 {
        texts::watchers_count_label_none().to_owned()
    } else {
        texts::watchers_count_label(count as u64)
    }
}

/// How many watch `owner`'s Live in `room`.
pub fn count(room: &Room, owner: Uuid) -> usize {
    room.watchers.get(&owner).map_or(0, Vec::len)
}

/// The list a caption's count opened: whose Live, under which rect, the
/// pass its caption last drew that rect and the pass the list last showed.
#[derive(Clone, Copy)]
struct Open {
    owner: Uuid,
    anchor: Rect,
    drawn: u64,
    shown: u64,
}

fn open_id() -> Id {
    Id::unique("gelabber-voice-watchers-open")
}

fn open(ctx: &egui::Context) -> Option<Open> {
    ctx.data(|d| d.get_temp::<Option<Open>>(open_id()))
        .flatten()
}

fn set_open(ctx: &egui::Context, open: Option<Open>) {
    ctx.data_mut(|d| d.insert_temp(open_id(), open));
}

/// A press on the count of `owner`'s Live at `anchor`: opens its list, or
/// closes it when it is open.
pub fn toggle(ctx: &egui::Context, owner: Uuid, anchor: Rect) {
    let pass = ctx.cumulative_pass_nr();
    let next = (!is_open(ctx, owner)).then_some(Open {
        owner,
        anchor,
        drawn: pass,
        shown: pass,
    });
    set_open(ctx, next);
}

/// Whether the list of `owner`'s Live is open from its caption.
pub fn is_open(ctx: &egui::Context, owner: Uuid) -> bool {
    open(ctx).is_some_and(|o| o.owner == owner)
}

/// The caption of `owner`'s Live drew its count at `anchor` this pass: an
/// open list follows it, as the web's popover follows its anchor. A list
/// that did not show last pass (the page was left) closes instead.
pub fn caption_drawn(ctx: &egui::Context, owner: Uuid, anchor: Rect) {
    let Some(mut o) = open(ctx).filter(|o| o.owner == owner) else {
        return;
    };
    let pass = ctx.cumulative_pass_nr();
    if o.shown + 1 < pass {
        set_open(ctx, None);
        return;
    }
    o.anchor = anchor;
    o.drawn = pass;
    set_open(ctx, Some(o));
}

/// The list a caption's count opened (`top-start`), while its Live runs,
/// the room is joined and the caption is on the page (it unmounts with it).
pub fn show(ui: &mut Ui, app: &mut AppCtx, room: &Room) {
    let ctx = ui.ctx().clone();
    let Some(mut o) = open(&ctx) else {
        return;
    };
    let pass = ctx.cumulative_pass_nr();
    let keep = room.here
        && o.drawn == pass
        && room.watchers.contains_key(&o.owner)
        && matches!(list(ui, app, room, o.owner, o.anchor), Some(()));
    if keep {
        o.shown = pass;
        set_open(&ctx, Some(o));
    } else {
        set_open(&ctx, None);
    }
}

const SIDE: f32 = crate::widgets::float::ROW_SIDE;

/// Who watches `owner`'s Live, over `anchor`. `None` once it should close
/// (Esc, a press outside).
fn list(ui: &Ui, app: &AppCtx, room: &Room, owner: Uuid, anchor: Rect) -> Option<()> {
    let ctx = ui.ctx().clone();
    let watching = room.watchers.get(&owner).cloned().unwrap_or_default();
    let own = Some(owner) == room.me;
    let popover = Popover::new(("voice-watchers", owner), anchor)
        .min_width(WIDTH)
        .above();
    popover.show(&ctx, |ui| {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let width = WIDTH - 2.0;
        ui.set_width(width);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        // The head: padding 6 8 8, the title and where it runs.
        let heading = title(watching.len());
        let place = if own {
            texts::watchers_own_subtitle(&room.channel_name)
        } else {
            let name = room
                .person(owner)
                .map_or(texts::people_member().to_owned(), |p| p.name.clone());
            texts::watchers_subtitle(&name, &room.channel_name)
        };
        let strong = line(
            ui,
            &heading,
            text::UI.weight(600.0),
            c.text,
            width - 2.0 * SIDE,
        );
        let small = line(ui, &place, text::META, c.muted, width - 2.0 * SIDE);
        let (head, _) = ui.allocate_exact_size(
            vec2(width, 6.0 + strong.height() + 2.0 + small.height() + 8.0),
            Sense::hover(),
        );
        let at = head.min + vec2(SIDE, 6.0);
        strong.paint(ui.painter(), at);
        let below = at + vec2(0.0, strong.height() + 2.0);
        small.paint(ui.painter(), below);
        for (i, (words, pos, size)) in
            [(&heading, at, strong.size()), (&place, below, small.size())]
                .into_iter()
                .enumerate()
        {
            ui.interact(
                Rect::from_min_size(pos, size),
                Id::unique(("voice-watchers-head", owner, i)),
                Sense::hover(),
            )
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words));
        }
        for id in &watching {
            person_row(ui, app, room, *id, width);
        }
    })
}

/// A watcher: the 24px avatar and the name ("(du)" on the own).
fn person_row(ui: &mut Ui, app: &AppCtx, room: &Room, id: Uuid, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let Some(p) = room.person(id) else {
        return;
    };
    let name = p.list_name();
    let label = if p.me {
        texts::people_you(&name)
    } else {
        name.clone()
    };
    let (row, response) = ui.allocate_exact_size(vec2(width, 8.0 + 24.0 + 8.0), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &label));
    let avatar = Rect::from_min_size(pos2(row.left() + SIDE, row.top() + 8.0), Vec2::splat(24.0));
    common::avatar(
        ui,
        app.images,
        avatar,
        Some(p.id),
        &name,
        p.avatar.as_deref(),
        10.0,
        1.0,
        c.elevated,
    );
    let name = line(
        ui,
        &label,
        text::UI,
        c.text,
        row.right() - SIDE - (avatar.right() + 10.0),
    );
    common::paint_mid(ui.painter(), &name, avatar.right() + 10.0, row.center().y);
}
