//! Full screen: one picture on black, or the stage with everyone, for the
//! second monitor. F and a double click lead there and back, Esc leaves; a
//! strip at the foot has the microphone and the way out at every width.

use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;

use super::call_bar::{self, CallKey};
use super::page::{dialog_over, ptt_of, window_ptt};
use super::session::{Picture, Room};
use super::stage::{self, PicId};
use super::video::{self, Fit};
use super::zoom::{self, Zoom};
use super::{live_sound, picture_hint, picture_stats, scene, tile};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::shell::common;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::motion::presence;
use crate::widgets::tooltip::{Side, Tooltip};

/// What has the whole screen.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fullscreen {
    /// Opened from the stage in full screen, it goes back there.
    Picture {
        id: PicId,
        from_stage: bool,
    },
    Stage,
}

fn fullscreen_id() -> Id {
    Id::unique("gelabber-voice-fullscreen")
}

fn now(ctx: &egui::Context) -> Option<Fullscreen> {
    ctx.data(|d| d.get_temp(fullscreen_id()))
}

pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    now(ctx).is_some()
}

/// The picture that has the screen to itself.
pub(super) fn picture(ctx: &egui::Context) -> Option<PicId> {
    match now(ctx)? {
        Fullscreen::Picture { id, .. } => Some(id),
        Fullscreen::Stage => None,
    }
}

pub(super) fn is_stage(ctx: &egui::Context) -> bool {
    now(ctx) == Some(Fullscreen::Stage)
}

pub(super) fn open(ctx: &egui::Context, id: PicId) {
    let from_stage = is_stage(ctx);
    stage::wake(ctx);
    set(ctx, Some(Fullscreen::Picture { id, from_stage }));
}

pub(super) fn open_stage(ctx: &egui::Context) {
    stage::wake(ctx);
    set(ctx, Some(Fullscreen::Stage));
}

pub(super) fn close(ctx: &egui::Context) {
    let next = match now(ctx) {
        Some(Fullscreen::Picture {
            from_stage: true, ..
        }) => Some(Fullscreen::Stage),
        _ => None,
    };
    if next.is_none() {
        // The header that follows hands the focus back.
        ctx.data_mut(|d| d.insert_temp(return_id(), true));
    }
    set(ctx, next);
}

/// Out of it altogether: something is to show in the window.
pub(crate) fn leave(ctx: &egui::Context) {
    if is_open(ctx) {
        set(ctx, None);
    }
}

fn set(ctx: &egui::Context, now: Option<Fullscreen>) {
    ctx.data_mut(|d| {
        if let Some(now) = now {
            d.insert_temp(fullscreen_id(), now);
        } else {
            d.remove::<Fullscreen>(fullscreen_id());
        }
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(now.is_some()));
}

fn return_id() -> Id {
    Id::unique("gelabber-stage-return")
}

/// Whether the full screen was just left: once.
pub(super) fn returned(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(return_id())) == Some(true)
}

/// F: the picture under the pointer or the one on the wall in full screen,
/// without one the stage; again, back. Not while a field has the keys, a
/// dialog is open, or as the push-to-talk key.
pub(super) fn keys(ui: &Ui) {
    let ctx = ui.ctx();
    // A button that has the focus, as "Ansicht" has on the way back, wants no
    // letters.
    if ctx.text_edit_focused() || dialog_over(ctx) || crate::widgets::popover::any_open(ctx) {
        return;
    }
    let ptt = window_ptt(ctx);
    let mut pressed = false;
    ctx.input_mut(|i| {
        i.events.retain(|event| {
            let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat,
                modifiers,
            } = event
            else {
                return true;
            };
            let ptt = ptt_of(ptt, *key, *physical_key);
            let ours = stage::fullscreen_key(*key, *modifiers, *repeat, ptt);
            pressed |= ours;
            !ours
        });
    });
    if !pressed {
        return;
    }
    let aim = scene::aim(ctx);
    match now(ctx) {
        Some(Fullscreen::Picture { .. }) => close(ctx),
        Some(Fullscreen::Stage) if aim.is_none() => close(ctx),
        _ => match aim {
            Some(picture) => open(ctx, picture),
            None => open_stage(ctx),
        },
    }
}

/// M and Leertaste mute while a picture or the stage has the whole screen
/// (`fullscreenMutes`): not with Strg/Alt/⌘ (Strg+Umschalt+M is the call
/// bar's), and Space stays a focused button's.
fn mute_keys(ctx: &egui::Context, app: &AppCtx, room: &Room) {
    let state = app.call.state();
    let space_free = zoom::keyboard_free(ctx);
    let toggle = ctx.input(|i| {
        let m = i.modifiers;
        !(m.ctrl || m.command || m.mac_cmd || m.alt)
            && (i.key_pressed(egui::Key::M) || (space_free && i.key_pressed(egui::Key::Space)))
    });
    if room.here && toggle {
        app.call.set_muted(!(state.muted || state.deafened));
    }
}

/// Whether the strip and the pointer show: for a while after a move or a
/// key.
fn awake(ui: &Ui) -> bool {
    let ctx = ui.ctx();
    let moved = ui.input(|i| {
        let key = |e: &egui::Event| matches!(e, egui::Event::Key { .. });
        i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed() || i.events.iter().any(key)
    });
    if moved {
        stage::wake(ctx);
    }
    let left = stage::awake_for(ctx);
    if left > 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f64(left.max(0.05)));
    } else {
        ctx.set_cursor_icon(egui::CursorIcon::None);
    }
    left > 0.0
}

/// The strip at the foot of `screen` while it is awake, and while the
/// pointer, the keyboard or its menu is on it. True for "Vollbild beenden".
fn foot(ui: &mut Ui, app: &mut AppCtx, room: &Room, pic: Option<&Picture>, screen: Rect) -> bool {
    let band = screen.with_min_y(screen.bottom() - STRIP_BOTTOM - STRIP_HEIGHT);
    let focused = ui.memory(|m| m.focused());
    let focused = focused.and_then(|id| ui.ctx().read_response(id));
    let used = ui.rect_contains_pointer(band)
        || focused.is_some_and(|control| band.contains_rect(control.rect))
        || crate::widgets::popover::any_open(ui.ctx());
    let shown = presence(ui.ctx(), "fullscreen-strip", awake(ui) || used);
    if shown <= 0.0 {
        return false;
    }
    let mut on = super::place::child(ui, shown);
    strip(&mut on, app, room, pic, screen)
}

/// The stage with everyone over the whole window, and the strip under it.
pub(super) fn show_stage(ui: &mut Ui, app: &mut AppCtx, room: &Room) {
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut leave = esc && !crate::widgets::popover::any_open(&ctx);
    mute_keys(&ctx, app, room);
    egui::Area::new(Id::unique("gelabber-stage-fullscreen-area"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(&ctx, |ui| {
            ui.allocate_rect(screen, Sense::hover());
            crate::gradient::paint_page(ui.painter(), screen);
            let mut area = screen.shrink(if screen.width() <= 640.0 { 12.0 } else { 24.0 });
            area.max.y = screen.bottom() - STRIP_BOTTOM - STRIP_HEIGHT - stage::GAP;
            scene::show(ui, app, room, area);
            leave |= foot(ui, app, room, None, screen);
        });
    if leave {
        close(&ctx);
    }
}

/// The large view: the picture contained on black over the whole window.
/// Esc and a double click leave it, M and Leertaste mute.
pub(super) fn show(ui: &mut Ui, app: &mut AppCtx, room: &Room) {
    let ctx = ui.ctx().clone();
    let Some(id) = picture(&ctx) else {
        return;
    };
    let mut pictures = room.shares.iter().chain(&room.cameras);
    let Some(pic) = pictures.find(|p| p.id == id).cloned() else {
        close(&ctx);
        return;
    };
    let screen = ctx.content_rect();
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut leave = esc && !crate::widgets::popover::any_open(&ctx);
    mute_keys(&ctx, app, room);
    let shown = presence(&ctx, ("fullscreen", id), true);
    egui::Area::new(Id::unique("gelabber-voice-fullscreen-area"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(&ctx, |ui| {
            ui.multiply_opacity(shown);
            ui.painter().rect_filled(screen, 0.0, Color32::BLACK);
            ui.allocate_rect(screen, Sense::hover());
            leave |= large(ui, app, room, &pic, screen);
            leave |= foot(ui, app, room, Some(&pic), screen);
        });
    if leave {
        close(&ctx);
    }
}

/// The picture itself with its zoom, its numbers and its hint; true once a
/// double click left it.
fn large(ui: &mut Ui, app: &AppCtx, room: &Room, pic: &Picture, screen: Rect) -> bool {
    let ctx = ui.ctx().clone();
    let zoomable = pic.can_zoom();
    let mut zoomed = if zoomable {
        zoom::held(&ctx, pic.id)
    } else {
        Zoom::WHOLE
    };
    let body_id = Id::unique("gelabber-voice-large-view");
    let takes_keyboard = zoom::takes_keyboard(&ctx, body_id);
    let body = ui.interact(screen, body_id, zoom::sense(zoomed));
    let frame = pic.key.and_then(|k| app.call.frame(k));
    if let Some(frame) = &frame {
        if zoomable {
            if takes_keyboard {
                body.request_focus();
            }
            let whole = video::drawn_rect(screen, frame, Fit::Contain);
            zoomed = zoom::interact(ui, &body, whole, zoomed, &pic.label);
        }
        let fit = Fit::Zoomed(zoomed);
        if let Some(key) = pic.key {
            video::request_fit(ui, app.call, key, screen, Some(frame), fit, 60);
        }
        if !pic.own {
            video::received(ui, screen);
        }
        // The copy the stage drew: the picture goes on, only larger.
        let id = tile::picture_id(pic.id).with("video");
        video::paint(ui, id, screen, Arc::clone(frame), fit, pic.mirror, 0.0);
    }
    let mut at = screen.min + Vec2::splat(16.0);
    if zoomable {
        if frame.is_some() {
            zoom::focus_ring(ui, &body, 0.0);
            zoom::cursor(ui, &body, zoomed);
            zoom::label(ui, &body, at, &mut zoomed);
            if zoomed.zoomed() {
                at.y += zoom::LABEL_HEIGHT + 6.0;
            }
        }
        zoom::hold(&ctx, pic.id, zoomed);
    }
    if let Some(key) = pic.key.filter(|_| frame.is_some())
        && let Some(line) = picture_stats::Line::of(ui, app.call, key)
    {
        line.paint(ui, key, at, 1.0);
    }
    let area = Rect::from_min_max(
        screen.min + vec2(16.0, 0.0),
        screen.max - vec2(16.0, STRIP_BOTTOM + STRIP_HEIGHT + 10.0),
    );
    let owner = room.person(pic.id.user);
    let owner = owner.map_or(texts::people_someone(), |p| &p.name);
    picture_hint::show(ui, app.call, pic, owner, area);
    body.double_clicked()
}

/// The strip's height and its distance from the screen's bottom.
const STRIP_HEIGHT: f32 = 50.0;
const STRIP_BOTTOM: f32 = 16.0;
const BUTTON: f32 = 36.0;
const GAP: f32 = 4.0;
const PAD: f32 = 7.0;
/// Narrower than this the strip has icons only.
const WORDS_FROM: f32 = 800.0;

/// What the strip has room for. The microphone, the headset, the menu and
/// the way out are always there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Strip {
    /// Of the name; 0 leaves it out.
    name: f32,
    /// The slider beside the Live's sound.
    slider: bool,
    /// "Vollbild beenden" beside its icon.
    word: bool,
    width: f32,
}

/// Lays the strip out in a window `screen` wide: `buttons` of them, the name
/// and the word for the way out this wide, and `sound` where a Live has one.
fn fit(screen: f32, buttons: usize, name: f32, word: f32, sound: bool) -> Strip {
    let most = screen - 2.0 * STRIP_BOTTOM;
    let buttons = buttons as f32 * (BUTTON + GAP) - GAP;
    let word_w = 6.0 + word + 6.0;
    let slider_w = GAP + live_sound::STRIP_SLIDER + GAP;
    let mut room = most - 2.0 * PAD - buttons;
    let mut strip = Strip {
        name: 0.0,
        slider: false,
        word: false,
        width: 2.0 * PAD + buttons,
    };
    if screen >= WORDS_FROM && word_w <= room {
        strip.word = true;
        strip.width += word_w;
        room -= word_w;
    }
    if screen >= WORDS_FROM && sound && slider_w <= room {
        strip.slider = true;
        strip.width += slider_w;
        room -= slider_w;
    }
    let name_room = room - 7.0 - 12.0;
    if name_room >= 48.0 {
        strip.name = name.min(name_room);
        strip.width += 7.0 + strip.name + 12.0;
    }
    strip
}

/// A button on the strip's dark ground.
fn button(ui: &Ui, rect: Rect, id: &str, icon: Icon, name: &str, off: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let response = common::click(ui, rect, Id::unique(("watch-strip", id)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let fill = if off {
        theme.c.danger_bg.gamma_multiply(0.45)
    } else if response.hovered() {
        Color32::from_white_alpha(36)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, corner(theme.radius.sm), fill);
    let at = Rect::from_min_size(rect.min, Vec2::splat(BUTTON));
    icons::paint_centered(painter, icon, at, icons::MD, Color32::WHITE);
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    response
}

/// The strip over `pic`'s large view, or over the whole stage; true for
/// "Vollbild beenden".
fn strip(ui: &mut Ui, app: &mut AppCtx, room: &Room, pic: Option<&Picture>, screen: Rect) -> bool {
    let theme = Theme::of(ui.ctx());
    let white = Color32::WHITE;
    let state = app.call.state();
    let name = pic.map_or(&room.channel_name, |pic| &pic.label);
    let style = text::UI.weight(600.0);
    let whole = Block::single(ui, name, style, white).width();
    let exit = Block::single(ui, texts::tile_exit_fullscreen(), text::UI, white);
    // Someone else's Live has its sound here, the whole stage that of all.
    let sound = pic.map_or(room.watching_any, Picture::watched_live);
    // Your own camera's menu would be empty.
    let menu = pic.filter(|pic| !pic.own || pic.id.kind == stage::Kind::Live);
    let buttons = 3 + usize::from(sound) + usize::from(menu.is_some());
    let has = fit(screen.width(), buttons, whole, exit.width(), sound);
    let min = pos2(
        screen.center().x - has.width / 2.0,
        screen.bottom() - STRIP_BOTTOM - STRIP_HEIGHT,
    );
    let rect = Rect::from_min_size(min, vec2(has.width, STRIP_HEIGHT));
    let radius = corner(theme.radius.lg);
    let painter = ui.painter().clone();
    painter.add(theme.shadow_1.as_shape(rect, radius));
    painter.rect(
        rect,
        radius,
        Color32::from_rgba_unmultiplied(18, 20, 21, 235),
        Stroke::new(1.0, Color32::from_white_alpha(36)),
        StrokeKind::Inside,
    );
    // Not through to the picture under it.
    ui.interact(rect, Id::unique("watch-strip"), Sense::CLICK);
    let cy = rect.center().y;
    let mut x = rect.left() + PAD;
    if has.name > 0.0 {
        let name = common::line(ui, name, style, white, has.name + 1.0);
        common::paint_mid(&painter, &name, x + 7.0, cy);
        x += 7.0 + has.name + 12.0;
    }
    let mut next = |width: f32| {
        let at = Rect::from_min_size(pos2(x, cy - BUTTON / 2.0), vec2(width, BUTTON));
        x += width + GAP;
        at
    };
    let (off_mic, off_headset) = (state.mic_closed(), state.headset_closed());
    let mic = if off_mic { Icon::MicOff } else { Icon::Mic };
    let mic = button(
        ui,
        next(BUTTON),
        "mic",
        mic,
        texts::controls_mute(),
        off_mic,
    );
    call_tip(ui, &mic, CallKey::Mute, off_mic);
    if mic.clicked() {
        app.call.set_muted(!off_mic);
    }
    let headset = if off_headset {
        Icon::HeadsetOff
    } else {
        Icon::Headset
    };
    let name = texts::controls_deafen();
    let headset = button(ui, next(BUTTON), "headset", headset, name, off_headset);
    call_tip(ui, &headset, CallKey::Deafen, off_headset);
    if headset.clicked() {
        app.call.set_deafened(!state.deafened);
    }
    if sound {
        let owner = pic.map(|pic| pic.id.user);
        let at = next(BUTTON);
        live_sound::strip(ui, app.call, owner, (at.left(), cy), BUTTON, has.slider);
        if has.slider {
            next(live_sound::STRIP_SLIDER);
        }
    }
    if let Some(pic) = menu {
        let name = texts::tile_more_actions();
        let more = button(ui, next(BUTTON), "more", Icon::More, name, false);
        Tooltip::new(name).on_hover(&more, Side::Above);
        if more.clicked() {
            tile::toggle_picture_menu(ui.ctx(), pic.id, true);
        }
        if let Some(act) = tile::picture_menu(ui, pic, more.rect, true) {
            tile::act(ui.ctx(), app.call, pic, act);
        }
    }
    let word = if has.word {
        6.0 + exit.width() + 6.0
    } else {
        0.0
    };
    let name = texts::tile_exit_fullscreen();
    let leave = button(ui, next(BUTTON + word), "exit", Icon::Collapse, name, false);
    if has.word {
        common::paint_mid(&painter, &exit, leave.rect.left() + BUTTON + 2.0, cy);
    } else {
        Tooltip::new(name).on_hover_or_focus(&leave, Side::Above);
    }
    leave.clicked()
}

/// The call bar's tooltip of the microphone and the headset.
fn call_tip(ui: &Ui, response: &Response, key: CallKey, off: bool) {
    let (title, detail) = call_bar::call_tip(ui.ctx(), key, off);
    Tooltip::new(title)
        .detail(detail.as_deref())
        .on_hover_or_focus(response, Side::Above);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The strip never leaves the window: first the word and the slider go,
    /// then the name gets shorter, and the buttons always stay.
    #[test]
    fn the_strip_fits_every_window() {
        for screen in [480.0_f32, 640.0, 800.0, 960.0, 1920.0] {
            for name in [60.0, 400.0, 2000.0] {
                let strip = fit(screen, 5, name, 120.0, true);
                assert!(strip.width <= screen - 2.0 * STRIP_BOTTOM, "{screen}");
                assert!(strip.width >= 5.0 * BUTTON, "{screen}");
                assert_eq!(strip.word, screen >= WORDS_FROM, "{screen}");
                assert!(strip.name >= 48.0_f32.min(name), "{screen} {name}");
            }
        }
        assert_eq!(
            fit(260.0, 5, 200.0, 120.0, true).name,
            0.0,
            "no room for it"
        );
    }
}
