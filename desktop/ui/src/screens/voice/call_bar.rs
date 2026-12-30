//! The call bar: one strip from the sidebar's edge to the window's while a
//! call runs. Left the channel, which is the way to the connection; then
//! the microphone, whose button fills with the own voice, headset, camera,
//! Live and whiteboard; at the end "Verlassen". The angle in a control, a
//! right click or a long press opens its devices. What stands where is
//! [`bar_layout`].

use std::sync::Arc;

use egui::{Color32, Id, Key, PointerButton, Rect, Response, Sense, Ui, pos2, vec2};
use gelabber_call::{CallState, CallStatus, LiveSound, MicStatus, VideoKey};
use gelabber_i18n::{common as shared, voice as texts};
use uuid::Uuid;

use super::bar_layout::{self, ANGLE, Layout, Wants};
use super::bubble::{Bubble, Pressed};
use super::{connection, live_menu, menu, mixer, quick, session};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::platform::call_control::{self, CallAction, Origin};
use crate::screens::settings::prefs;
use crate::screens::shell::common::{self, line, paint_mid};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, mix, motion as times, space};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Button, IconButton, Popover, eased, float, hairline_h, lerp, motion};

/// The bar's height.
pub const HEIGHT: f32 = crate::theme::layout::DOCK_HEIGHT;
const ICON: f32 = 18.0;
const PAD: f32 = 10.0;
/// Pressed this long, a control opens its menu.
const LONG_PRESS: f64 = 0.45;

/// Whether the bar shows: while a call runs, or to offer a lost one again.
pub fn visible(app: &AppCtx) -> bool {
    app.call
        .with_state(|s| session::joined(s).is_some() || s.lost_call.is_some())
}

/// A lost call: what happened to which channel, and the ways on.
fn lost(ui: &mut Ui, app: &mut AppCtx, rect: Rect, call: &gelabber_call::LostCall) {
    let (server, channel) = (call.server, call.channel);
    let c = Theme::of(ui.ctx()).c;
    let height = crate::theme::control::MD;
    let mid = rect.center().y;
    let mut end = rect.right() - space::S3;
    let at = |end: &mut f32, width: f32| {
        let at = Rect::from_center_size(pos2(*end - width / 2.0, mid), vec2(width, height));
        *end = at.left() - space::S2;
        at
    };
    let close = IconButton::new(Icon::Close, shared::close());
    if ui.add(close.at(at(&mut end, height))).clicked() {
        app.call.dismiss_lost_call();
    }
    let again = Button::new(shared::try_again());
    let width = again.natural_width(ui);
    if ui.put(at(&mut end, width), again).clicked() {
        session::retry(ui.ctx(), app, server, channel);
    }
    let x = rect.left() + space::S4;
    let words = x + icons::MD + space::S2;
    let title = Block::single(ui, texts::call_lost(), text::UI.weight(600.0), c.danger);
    // A server or path problem: the diagnostics say more (GEL-237).
    if call.cause.diagnosable() {
        let more = Button::new(texts::quality_all_details()).ghost();
        let width = more.natural_width(ui);
        if end - width - space::S2 - words >= title.width()
            && ui.put(at(&mut end, width), more).clicked()
        {
            open_diagnostics(ui.ctx());
        }
    }
    let painter = ui.painter().clone();
    icons::paint(
        &painter,
        Icon::Warning,
        pos2(x, mid - icons::MD / 2.0),
        icons::MD,
        c.danger,
    );
    let room = (end - words).max(1.0);
    let name = app
        .client
        .with_state(|s| s.call_name(server, channel))
        .unwrap_or_default();
    let title = line(
        ui,
        texts::call_lost(),
        text::UI.weight(600.0),
        c.danger,
        room,
    );
    let place = line(ui, &name, text::META, c.muted, room);
    let top = mid - (title.height() + place.height()) / 2.0;
    title.paint(&painter, pos2(words, top));
    place.paint(&painter, pos2(words, top + title.height()));
    let said = ui.interact(
        Rect::from_min_size(pos2(words, top), title.size()),
        Id::unique("gelabber-call-lost-text"),
        Sense::hover(),
    );
    crate::widgets::announce(&said, egui::Role::Status, texts::call_lost());
}

fn open_diagnostics(ctx: &egui::Context) {
    use crate::screens::settings::{MediaTarget, open_media};
    open_media(ctx, MediaTarget::Diagnostics);
}

/// The call's keys in the window while joined (GEL-256,
/// `callShortcuts.ts`), in text fields too: each action's key, the
/// defaults' Strg+Umschalt+M, +D and +L included, does what its button
/// does (`call_control`). A held key counts once, and a push-to-talk key
/// on the same key keeps it. A key bound outside the window is the
/// binding's (`platform::ptt`), so one press does not count twice;
/// push-to-talk itself is followed in [`push_to_talk`].
fn shortcuts(ui: &Ui, app: &AppCtx) {
    use crate::shortcuts::Mods;
    let ctx = ui.ctx();
    // The settings record a key: it is theirs.
    if crate::screens::settings::shortcuts::recording_key(ctx) {
        return;
    }
    let ptt = super::page::window_ptt(ctx);
    let stored = prefs::get(ctx).shortcuts;
    let keys: Vec<_> = CallAction::ALL
        .into_iter()
        .filter(|a| *a != CallAction::PushToTalk)
        .filter_map(|a| stored.effective(a).map(|s| (a, s)))
        .collect();
    let mut pressed = Vec::new();
    ctx.input_mut(|i| {
        let super_held = crate::shortcuts::super_held(i);
        i.events.retain(|event| {
            let (found, repeat) = match event {
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat,
                    modifiers,
                } => {
                    if super::page::ptt_of(ptt, *key, *physical_key) == Some(*key) {
                        return true;
                    }
                    let mods = Mods::of(*modifiers, super_held);
                    let found = keys
                        .iter()
                        .find(|(a, s)| s.pressed_by(*a, *key, *physical_key, mods));
                    (found, *repeat)
                }
                egui::Event::PointerButton {
                    button,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let mods = Mods::of(*modifiers, super_held);
                    let found = keys.iter().find(|(a, s)| {
                        s.mouse_button() == Some(*button) && s.modifiers_match(*a, mods)
                    });
                    (found, false)
                }
                _ => return true,
            };
            let Some((action, _)) = found else {
                return true;
            };
            if !repeat {
                pressed.push(*action);
            }
            false
        });
    });
    for action in pressed {
        if !crate::platform::bound_globally(ctx, action) {
            let _ = call_control::run(ctx, app.call, action, Origin::Window, true);
        }
    }
}

/// The menus of the bar; one is open at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Menu {
    Connection,
    Microphone,
    Mixer,
    Live,
    More,
}

/// The open menu and its level.
type Open = Option<(Menu, usize)>;

fn open_id() -> Id {
    Id::unique("gelabber-call-bar-menu")
}

fn opened(ctx: &egui::Context) -> Open {
    ctx.data(|d| d.get_temp::<Open>(open_id())).flatten()
}

fn set_open(ctx: &egui::Context, open: Open) {
    ctx.data_mut(|d| d.insert_temp(open_id(), open));
}

fn toggle(ctx: &egui::Context, menu: Menu) {
    let open = opened(ctx).is_some_and(|(open, _)| open == menu);
    set_open(ctx, (!open).then_some((menu, 0)));
}

/// The call the bar is drawn for.
struct Running<'a> {
    state: &'a CallState,
    call: (Uuid, Uuid),
    name: Arc<str>,
    can_live: bool,
    own: live_menu::Own,
}

/// Draws the bar into `rect` ([`HEIGHT`] high).
pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(rect, 0.0, theme.c.panel);
    hairline_h(ui.painter(), &theme, rect.x_range(), rect.top());
    let state = app.call.state();
    let Some(call) = session::joined(&state) else {
        // A key held as the call ended is not the next call's, nor is an
        // open menu.
        release_window(&ctx, app.call);
        set_open(&ctx, None);
        ctx.data_mut(|d| d.remove::<bool>(asked_id()));
        if let Some(call) = &state.lost_call {
            lost(ui, app, rect, call);
        }
        return;
    };
    shortcuts(ui, app);
    microphone_allowed_again(&ctx, app, &state);
    // The running call's rights, as the API sent them: a preview of the
    // server (GEL-110) leaves the call as it is.
    let (name, can_live) = app.client.with_state(|s| {
        (
            s.call_name(call.0, call.1),
            s.raw_server(call.0)
                .is_none_or(|v| v.can(gelabber_client::Permission::GoLive)),
        )
    });
    let on = Running {
        state: &state,
        call,
        name: name
            .as_deref()
            .unwrap_or(texts::call_voice_channel())
            .into(),
        can_live,
        own: own_live(app, &state, call),
    };
    let c = theme.c;
    let word = |s: &str| Block::single(ui, s, text::UI, c.text).width() + space::S2;
    let wants = Wants {
        live_word: word(texts::live_badge()),
        leave_word: word(texts::call_leave()),
        camera: state.rights.camera,
        // A conversation has no whiteboard.
        board: call.0 != call.1,
    };
    let at = bar_layout::layout(rect, wants);
    channel(ui, &on, &at);
    microphone(ui, app, &on, &at);
    headset(ui, app, &state, at.headset);
    if let Some(rect) = at.camera {
        camera(ui, app, &state, rect);
    }
    live(ui, app, &on, &at);
    if let Some(rect) = at.board {
        board(ui, app, call, rect);
    }
    if let Some(rect) = at.more {
        let name = texts::controls_more();
        let more = Control::new("more", Icon::More, name).menu(Menu::More);
        if more.show(ui, rect) {
            toggle(&ctx, Menu::More);
        }
    }
    leave(ui, app, &at);
    menus(ui, app, &on, &at);
    if opened(&ctx).is_none() {
        notice(ui, app, &state, &at);
    }
}

/// The own Live's picture and how many watch it, once its source runs.
fn own_live(app: &AppCtx, state: &CallState, call: (Uuid, Uuid)) -> live_menu::Own {
    let me = state.participants.iter().find(|p| p.me)?;
    me.live.as_ref()?;
    let room = session::room(app, call.0, call.1);
    let watchers = room.map_or(0, |room| super::watchers::count(&room, me.user));
    Some((VideoKey::live(me.user), watchers))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Plain,
    /// Microphone or headset closed.
    Off,
    /// The camera sends, the whiteboard shows.
    On,
    /// The own Live runs.
    Live,
    /// Closed for good, by the server or a moderator: no press.
    Locked,
}

impl Tone {
    fn inks(self, ui: &Ui) -> (Color32, Color32, Color32) {
        let c = Theme::of(ui.ctx()).c;
        let red = c.danger_bg.gamma_multiply(0.16);
        match self {
            Self::Plain => (c.hover.gamma_multiply(0.0), c.hover, c.muted),
            Self::Off | Self::Locked => (red, c.danger_bg.gamma_multiply(0.24), c.danger),
            Self::On => (c.selected, c.selected, c.text),
            Self::Live => (c.live, mix(c.live, Color32::BLACK, 0.12), c.on_live),
        }
    }
}

/// A control of the bar. The angle at the end of one with `angle` opens
/// its menu, as a right click or a long press on it does.
struct Control<'a> {
    key: &'a str,
    icon: Icon,
    name: &'a str,
    /// The tooltip, where it says something else than the name.
    title: &'a str,
    detail: Option<String>,
    word: Option<&'a str>,
    tone: Tone,
    angle: Option<(Menu, &'a str)>,
    /// The menu it opens itself.
    menu: Option<Menu>,
}

impl<'a> Control<'a> {
    fn new(key: &'a str, icon: Icon, name: &'a str) -> Self {
        Self {
            key,
            icon,
            name,
            title: name,
            detail: None,
            word: None,
            tone: Tone::Plain,
            angle: None,
            menu: None,
        }
    }

    fn title(mut self, title: &'a str, detail: Option<String>) -> Self {
        self.title = title;
        self.detail = detail;
        self
    }

    fn word(mut self, word: Option<&'a str>) -> Self {
        self.word = word;
        self
    }

    fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    fn angle(mut self, menu: Menu, name: &'a str) -> Self {
        self.angle = Some((menu, name));
        self
    }

    fn menu(mut self, menu: Menu) -> Self {
        self.menu = Some(menu);
        self
    }

    /// Draws it; true once pressed.
    fn show(self, ui: &mut Ui, rect: Rect) -> bool {
        let (response, _) = self.sensed(ui, rect);
        let (rest, hover, ink) = self.tone.inks(ui);
        let radius = corner(Theme::of(ui.ctx()).radius.sm);
        let lit = response.lit || response.open;
        let id = control_id(self.key).with("hover");
        let fill = eased(ui.ctx(), id, lit, rest, hover);
        ui.painter().rect_filled(rect, radius, fill);
        self.content(ui, rect, &response, ink);
        response.pressed
    }

    /// Its click areas: the button and the angle at its end.
    fn sensed(&self, ui: &Ui, rect: Rect) -> (Sensed, Rect) {
        let ctx = ui.ctx();
        let id = control_id(self.key);
        let locked = self.tone == Tone::Locked;
        let main = match self.angle {
            Some(_) => rect.with_max_x(rect.right() - ANGLE),
            None => rect,
        };
        let button = if locked {
            ui.interact(main, id, Sense::hover())
        } else {
            common::click(ui, main, id)
        };
        let on = matches!(self.tone, Tone::On | Tone::Live);
        button.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::Button, !locked, self.name);
            info.selected = on.then_some(true);
            info
        });
        if locked {
            // Why it takes no press, also without the pointer on it.
            ctx.accesskit_node_builder(id, |node| node.set_description(self.title));
        }
        let now = opened(ctx).map(|(menu, _)| menu);
        let own = self.menu.or(self.angle.map(|(menu, _)| menu));
        let open = now.is_some() && now == own;
        if !open {
            Tooltip::new(self.title)
                .detail(self.detail.as_deref())
                .on_hover_or_focus(&button, Side::Above);
        }
        common::focus_visible(ui, &button, main, Theme::of(ctx).radius.sm);
        let mut pressed = button.clicked();
        let mut angle = None;
        if let Some((menu, name)) = self.angle {
            let at = rect.with_min_x(main.right());
            let response = common::click(ui, at, id.with("angle"));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if !open {
                Tooltip::new(name).on_hover_or_focus(&response, Side::Above);
            }
            common::focus_visible(ui, &response, at, Theme::of(ctx).radius.sm);
            let held = held_long(ui, &button, &mut pressed);
            if response.clicked() || button.secondary_clicked() || held {
                toggle(ctx, menu);
            }
            angle = Some(response);
        }
        let near = |r: &Response| r.hovered() || r.has_focus();
        let sensed = Sensed {
            pressed,
            open,
            lit: button.hovered() || angle.as_ref().is_some_and(Response::hovered),
            near: near(&button) || angle.as_ref().is_some_and(near),
        };
        (sensed, main)
    }

    /// Icon, word and angle.
    fn content(&self, ui: &Ui, rect: Rect, on: &Sensed, ink: Color32) {
        let c = Theme::of(ui.ctx()).c;
        let ink = if self.tone == Tone::Plain && (on.lit || on.open) {
            c.text
        } else {
            ink
        };
        let mid = rect.center().y;
        let word = self.word.map(|w| Block::single(ui, w, text::UI, ink));
        let main = if self.angle.is_some() {
            rect.width() - ANGLE
        } else {
            rect.width()
        };
        let x = if word.is_some() {
            rect.left() + PAD
        } else {
            rect.left() + (main - ICON) / 2.0
        };
        icons::paint(
            ui.painter(),
            self.icon,
            pos2(x, mid - ICON / 2.0),
            ICON,
            ink,
        );
        if let Some(word) = word {
            word.paint_tinted(
                ui.painter(),
                pos2(x + ICON + space::S2, mid - word.height() / 2.0),
                Some(ink),
            );
        }
        if self.angle.is_some() {
            let faint = !(on.near || on.open);
            let ink = if faint { ink.gamma_multiply(0.6) } else { ink };
            let size = 12.0;
            // A little in from the end, under the middle of its area.
            let at = pos2(rect.right() - ANGLE + 2.0, mid - size / 2.0);
            if on.open {
                icons::paint(ui.painter(), Icon::Chevron, at, size, ink);
            } else {
                icons::paint_rotated(ui.painter(), Icon::Chevron, at, size, ink);
            }
        }
    }
}

/// What the pointer and the keyboard do with a control.
struct Sensed {
    pressed: bool,
    /// Its menu is open.
    open: bool,
    /// The pointer is on it.
    lit: bool,
    /// The pointer or the focus is on it.
    near: bool,
}

/// The id of the bar's control `key`.
pub(super) fn control_id(key: &str) -> Id {
    Id::unique(("gelabber-call-control", key))
}

/// A press that has stayed on `button` for [`LONG_PRESS`], once; its release
/// is no click any more.
fn held_long(ui: &Ui, button: &Response, clicked: &mut bool) -> bool {
    let id = button.id.with("held");
    let (primary, since, now) = ui.input(|i| {
        let p = &i.pointer;
        let since = p.press_start_time().unwrap_or(i.time);
        (p.button_down(PointerButton::Primary), since, i.time)
    });
    let down = primary && button.is_pointer_button_down_on();
    let was = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if !down {
        if was {
            *clicked = false;
            ui.data_mut(|d| d.remove::<bool>(id));
        }
        return false;
    }
    if was {
        return false;
    }
    let left = LONG_PRESS - (now - since);
    if left > 0.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
        return false;
    }
    ui.data_mut(|d| d.insert_temp(id, true));
    true
}

/// The channel: grey while all is well, else the connection's state. It
/// opens the connection.
fn channel(ui: &mut Ui, on: &Running, at: &Layout) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let rect = at.channel;
    let verdict = connection::Verdict::of(on.state);
    let joining = on.state.status == CallStatus::Connecting;
    let words: &str = if joining || verdict == connection::Verdict::Reconnecting {
        texts::call_connecting()
    } else {
        &on.name
    };
    let response = common::click(ui, rect, control_id("connection"));
    let label = texts::quality_show_details(verdict.text());
    let name = format!("{}: {label}", on.name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let open = opened(ui.ctx()).is_some_and(|(menu, _)| menu == Menu::Connection);
    if !open {
        Tooltip::new(verdict.text())
            .detail((!at.named || verdict.bad()).then_some(&*on.name))
            .on_hover_or_focus(&response, Side::Above);
    }
    let lit = response.hovered() || open;
    let clear = c.hover.gamma_multiply(0.0);
    let fill = eased(ui.ctx(), response.id.with("hover"), lit, clear, c.hover);
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), fill);
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    let mid = rect.center().y;
    let bad = verdict.bad();
    let mut x = rect.left() + space::S2;
    if bad || !at.named {
        let sign = if at.named {
            Rect::from_min_size(pos2(x, rect.top()), vec2(ICON, rect.height()))
        } else {
            rect
        };
        connection::sign(ui, sign, on.state);
        x += ICON + space::S2;
    }
    if at.named {
        let ink = if bad {
            c.warning
        } else if lit {
            c.text
        } else {
            c.muted
        };
        let room = (rect.right() - space::S2 - x).max(1.0);
        let words = line(ui, words, text::UI, ink, room);
        paint_mid(ui.painter(), &words, x, mid);
    }
    if response.clicked() {
        toggle(ui.ctx(), Menu::Connection);
    }
}

/// How the microphone stands.
enum Mic {
    /// Open or closed by the user; push-to-talk opens it while held.
    Free { muted: bool, ptt: bool },
    /// None that works, and whether the system refused it.
    Missing { denied: bool },
    /// Closed for a reason of its own.
    Locked(String),
}

impl Mic {
    fn of(ctx: &egui::Context, app: &AppCtx, on: &Running) -> Self {
        let state = on.state;
        // A moderator's mute first (GEL-145), then the missing right, by
        // the server's flag, the channel's list or the AFK channel
        // (GEL-84, GEL-92, GEL-198), then the running test (GEL-170).
        if state.moderator_muted {
            return Self::Locked(texts::moderator_muted().to_owned());
        }
        if !state.rights.speak {
            return Self::Locked(speak_hint(app, on.call.0, on.call.1));
        }
        if state.test_muted {
            return Self::Locked(texts::controls_test_muted().to_owned());
        }
        match state.mic {
            MicStatus::Denied => Self::Missing { denied: true },
            MicStatus::Unavailable => Self::Missing { denied: false },
            _ => Self::Free {
                muted: state.muted || state.deafened,
                ptt: state
                    .rights
                    .push_to_talk(prefs::get(ctx).voice_input == "ptt"),
            },
        }
    }
}

/// The microphone: its button is the meter of the own voice.
fn microphone(ui: &mut Ui, app: &AppCtx, on: &Running, at: &Layout) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let state = on.state;
    let mic = Mic::of(&ctx, app, on);
    let worded = |w: &'static str| at.words.then_some(w);
    let mut mark = None;
    let (control, open) = match &mic {
        Mic::Locked(why) => (
            Control::new("microphone", Icon::MicOff, texts::controls_mute())
                .title(why, None)
                .word(worded(texts::controls_muted()))
                .tone(Tone::Locked),
            false,
        ),
        Mic::Missing { .. } => (
            Control::new("microphone", Icon::MicOff, texts::mic_none())
                .word(worded(texts::mic_none()))
                .tone(Tone::Off),
            false,
        ),
        Mic::Free { muted, ptt } => {
            let (title, mut detail) = call_tip(&ctx, CallKey::Mute, *muted);
            // A microphone that sends nothing keeps a mark, also after its
            // bubble was put away; so does another noise filter than the
            // chosen one (GEL-233), which the menu explains.
            let chosen = prefs::get(&ctx).processing_mode;
            if super::diagnostics::filter_mismatch(&chosen, state).is_some() {
                mark = Some(texts::controls_filter_mismatch());
            } else if state.mic_silent && !muted {
                mark = Some(texts::controls_mic_silent());
            }
            if let Some(why) = mark {
                detail = Some(match detail {
                    Some(keys) => format!("{why} ({keys})"),
                    None => why.to_owned(),
                });
            }
            let word = match (muted, ptt) {
                (true, _) => worded(texts::controls_muted()),
                // Also without room for the others: it says why nothing
                // is sent.
                (false, true) => Some(texts::controls_ptt_badge()),
                (false, false) => worded(texts::controls_microphone()),
            };
            let (icon, tone) = match muted {
                true => (Icon::MicOff, Tone::Off),
                false => (Icon::Mic, Tone::Plain),
            };
            let talks = !muted && (!ptt || app.call.with_state(|s| s.push_to_talk_open));
            (
                Control::new("microphone", icon, texts::controls_mute())
                    .title(title, detail)
                    .word(word)
                    .tone(tone),
                talks,
            )
        }
    };
    let control = control.angle(Menu::Microphone, texts::controls_input_settings());
    // No key is followed while there is nothing to open: its release would
    // be missed and the microphone left open once it works again.
    push_to_talk(
        ui,
        app,
        matches!(
            mic,
            Mic::Free {
                muted: false,
                ptt: true
            }
        ),
    );

    let rect = at.mic;
    let (sensed, _) = control.sensed(ui, rect);
    let red = control.tone != Tone::Plain;
    let radius = corner(theme.radius.sm);
    let turned = motion::toggled_in(&ctx, "call-mic-red", red, times::FEEDBACK);
    let lit = sensed.lit || sensed.open;
    let (rest, over) = (c.surface, c.hover);
    let calm = eased(
        &ctx,
        control_id("microphone").with("hover"),
        lit,
        rest,
        over,
    );
    let (closed, _, _) = Tone::Off.inks(ui);
    ui.painter().rect_filled(rect, radius, calm);
    ui.painter()
        .rect_filled(rect, radius, closed.gamma_multiply(turned));
    let voice = own_voice(&ctx, app, state, open);
    if voice > 0.0 {
        let filled = rect.with_max_x(rect.left() + rect.width() * voice);
        ui.painter()
            .with_clip_rect(filled.intersect(ui.clip_rect()))
            .rect_filled(rect, radius, c.speaking.gamma_multiply(0.3));
    }
    let quiet = matches!(mic, Mic::Free { ptt: true, .. }) && !open && !red;
    let ink = lerp(if quiet { c.muted } else { c.text }, c.danger, turned);
    control.content(ui, rect, &sensed, ink);
    if let Some(why) = mark {
        warning_dot(ui, rect, control.word.is_some(), why);
    }
    if !sensed.pressed {
        return;
    }
    match mic {
        Mic::Free { muted, .. } => app.call.set_muted(!muted),
        Mic::Missing { .. } => toggle(&ctx, Menu::Microphone),
        Mic::Locked(_) => {}
    }
}

/// How far the own voice fills the microphone: at once while it is open,
/// and empty again 100 ms after it closed.
fn own_voice(ctx: &egui::Context, app: &AppCtx, state: &CallState, open: bool) -> f32 {
    let open = open && state.status == CallStatus::Connected;
    let id = control_id("microphone").with("voice");
    let there = motion::toggled_in(ctx, "call-mic-open", open, times::FEEDBACK);
    if open {
        let me = state.participants.iter().find(|p| p.me).map(|p| p.user);
        let level = me.and_then(|me| app.call.levels().get(&me).copied());
        let level = mixer::follow(ctx, id, mixer::metered(level));
        ctx.data_mut(|d| d.insert_temp(id, level));
    }
    ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0) * there
}

/// The dot at the corner of the microphone's icon, and why it is there.
fn warning_dot(ui: &Ui, rect: Rect, worded: bool, why: &str) {
    let c = Theme::of(ui.ctx()).c;
    let icon = if worded {
        rect.left() + PAD
    } else {
        rect.left() + (rect.width() - ANGLE - ICON) / 2.0
    };
    let at = pos2(icon + ICON - 2.0, rect.center().y - ICON / 2.0 + 2.0);
    ui.painter().circle_filled(at, 4.5, c.surface);
    ui.painter().circle_filled(at, 3.0, c.warning);
    let mark = Rect::from_center_size(at, vec2(8.0, 8.0));
    let mark = ui.interact(mark, control_id("microphone-mark"), Sense::hover());
    crate::widgets::announce(&mark, egui::Role::Image, why);
}

/// The headset: closes the ears, and its angle opens the mixer.
fn headset(ui: &mut Ui, app: &AppCtx, state: &CallState, rect: Rect) {
    let name = texts::controls_deafen();
    let (title, detail) = call_tip(ui.ctx(), CallKey::Deafen, state.deafened);
    let icon = if state.deafened || state.moderator_deafened {
        Icon::HeadsetOff
    } else {
        Icon::Headset
    };
    let control =
        Control::new("headset", icon, name).angle(Menu::Mixer, texts::controls_output_settings());
    let control = if state.moderator_deafened {
        control
            .title(texts::moderator_deafened(), None)
            .tone(Tone::Locked)
    } else {
        let tone = if state.deafened {
            Tone::Off
        } else {
            Tone::Plain
        };
        control.title(title, detail).tone(tone)
    };
    if control.show(ui, rect) {
        app.call.set_deafened(!state.deafened);
    }
}

fn camera_words(state: &CallState) -> &'static str {
    if state.camera {
        texts::controls_camera_off()
    } else {
        texts::controls_camera_on()
    }
}

fn camera(ui: &mut Ui, app: &AppCtx, state: &CallState, rect: Rect) {
    let (icon, tone) = if state.camera {
        (Icon::Camera, Tone::On)
    } else {
        (Icon::CameraOff, Tone::Plain)
    };
    let control = Control::new("camera", icon, texts::controls_camera())
        .title(camera_words(state), key_text(ui.ctx(), CallAction::Camera))
        .tone(tone);
    if control.show(ui, rect) {
        super::camera_preview::press(ui.ctx(), app.call);
    }
}

fn live_words(state: &CallState) -> &'static str {
    if state.live {
        texts::live_end()
    } else {
        texts::live_go_live()
    }
}

/// Live: a press opens the system's picker or ends the own Live, and its
/// angle opens what there is to set.
fn live(ui: &mut Ui, app: &AppCtx, on: &Running, at: &Layout) {
    let mut pressed = false;
    if let Some(button) = at.live.or(at.more) {
        ui.data_mut(|d| d.insert_temp(live_button_id(), button));
    }
    if let Some(rect) = at.live {
        let name = live_words(on.state);
        let tone = if on.state.live {
            Tone::Live
        } else {
            Tone::Plain
        };
        let control = Control::new("live", Icon::Live, name)
            .title(name, key_text(ui.ctx(), CallAction::Live))
            .word(at.words.then_some(texts::live_badge()))
            .tone(tone)
            .angle(Menu::Live, texts::live_settings());
        pressed = control.show(ui, rect);
    }
    let asked = ui.data_mut(|d| d.remove_temp::<bool>(asked_id()));
    if pressed || asked.is_some() {
        press_live(ui.ctx(), app, on, at);
    }
}

fn press_live(ctx: &egui::Context, app: &AppCtx, on: &Running, at: &Layout) {
    let seat = on.state.live_seat;
    if on.state.live {
        app.call.stop_live();
    } else if live_menu::unavailable(on.can_live, seat).is_some() {
        // The menu says why.
        let menu = at.live.map_or(Menu::More, |_| Menu::Live);
        set_open(ctx, Some((menu, 0)));
    } else {
        live_menu::start(ctx, app.call);
    }
}

fn live_button_id() -> Id {
    Id::unique("gelabber-call-live-button")
}

/// Where the Live button is, or the menu it is in: the own Live comes from
/// there and goes back.
pub(super) fn live_button(ctx: &egui::Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp(live_button_id()))
}

fn asked_id() -> Id {
    Id::unique("gelabber-call-live-asked")
}

/// The Live key was pressed (GEL-256): the bar does what its button does.
pub(crate) fn ask_live(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(asked_id(), true));
}

/// The Live key's press still waits for the bar.
#[cfg(test)]
pub(crate) fn live_asked(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(asked_id())).unwrap_or(false)
}

/// The server's whiteboard is on the stage before the user.
fn board_shown(ctx: &egui::Context, app: &AppCtx, call: (Uuid, Uuid)) -> bool {
    super::floating::on_call_page(app.nav.route(), call.1) && super::stage::board_shown(ctx, call)
}

fn press_board(ctx: &egui::Context, app: &mut AppCtx, call: (Uuid, Uuid)) {
    if board_shown(ctx, app, call) {
        super::stage::show_board(ctx, call, false);
    } else {
        crate::screens::whiteboard::open(ctx, app, call.0);
    }
}

fn board(ui: &mut Ui, app: &mut AppCtx, call: (Uuid, Uuid), rect: Rect) {
    let tone = if board_shown(ui.ctx(), app, call) {
        Tone::On
    } else {
        Tone::Plain
    };
    let name = gelabber_i18n::whiteboard::title();
    if Control::new("board", Icon::Whiteboard, name)
        .tone(tone)
        .show(ui, rect)
    {
        press_board(ui.ctx(), app, call);
    }
}

fn leave(ui: &mut Ui, app: &AppCtx, at: &Layout) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let rect = at.leave;
    let name = texts::call_leave();
    let response = common::click(ui, rect, control_id("leave"));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    Tooltip::new(name)
        .detail(key_text(ui.ctx(), CallAction::Leave).as_deref())
        .on_hover_or_focus(&response, Side::Above);
    let over = mix(c.danger_bg, Color32::BLACK, 0.12);
    let id = response.id.with("hover");
    let fill = eased(ui.ctx(), id, response.hovered(), c.danger_bg, over);
    let mid = rect.center().y;
    let painter = ui.painter();
    painter.rect_filled(rect, corner(theme.radius.sm), fill);
    let x = if at.words {
        rect.left() + PAD
    } else {
        rect.center().x - ICON / 2.0
    };
    icons::paint(
        painter,
        Icon::HangUp,
        pos2(x, mid - ICON / 2.0),
        ICON,
        c.on_danger,
    );
    if at.words {
        let word = Block::single(ui, name, text::UI, c.on_danger);
        paint_mid(painter, &word, x + ICON + space::S2, mid);
    }
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    if response.clicked() {
        app.call.leave();
    }
}

/// The open menu over its control.
fn menus(ui: &mut Ui, app: &mut AppCtx, on: &Running, at: &Layout) {
    let ctx = ui.ctx().clone();
    let Some((open, level)) = opened(&ctx) else {
        return;
    };
    let (anchor, key) = match open {
        Menu::Connection => (Some(at.channel), "connection"),
        Menu::Microphone => (Some(at.mic), "microphone"),
        Menu::Mixer => (Some(at.headset), "headset"),
        Menu::Live => (at.live, "live"),
        Menu::More => (at.more, "more"),
    };
    let Some(anchor) = anchor else {
        // The window became wider or narrower.
        set_open(&ctx, None);
        return;
    };
    let width = match open {
        Menu::Mixer => mixer::width(&ctx),
        _ => menu::WIDTH,
    };
    let popover = Popover::new(("call-menu", open), anchor)
        .above()
        .min_width(width)
        .max_width(width);
    let popover = match open {
        Menu::More | Menu::Live => popover.align_end(),
        _ => popover,
    };
    let shown = popover.show(&ctx, |ui| {
        menu::levels(ui, open, level, |ui| match open {
            Menu::Connection => connection::show(ui, app, on.state, on.call, level),
            Menu::Microphone => microphone_menu(ui, app, on),
            Menu::Mixer => {
                mixer::show(ui, app, on.state);
                None
            }
            Menu::Live => of_live(live_menu::show(ui, app.call, level, on.can_live, on.own)),
            Menu::More => more(ui, app, on, level),
        })
    });
    match shown {
        Some(None) => {}
        Some(Some(Some(level))) => set_open(&ctx, Some((open, level))),
        Some(Some(None)) => set_open(&ctx, None),
        None => {
            set_open(&ctx, None);
            // Esc leaves the focus where the menu came from.
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                let id = control_id(key);
                let id = match open {
                    Menu::Connection | Menu::More => id,
                    _ => id.with("angle"),
                };
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
    }
}

fn of_live(next: Option<live_menu::Next>) -> Option<Option<usize>> {
    next.map(|next| match next {
        live_menu::Next::Close => None,
        live_menu::Next::Level(level) => Some(level),
    })
}

/// "…": what has no place in the bar.
fn more(ui: &mut Ui, app: &mut AppCtx, on: &Running, level: usize) -> Option<Option<usize>> {
    if level != live_menu::MAIN {
        return of_live(live_menu::show(ui, app.call, level, on.can_live, on.own));
    }
    let ctx = ui.ctx().clone();
    let state = on.state;
    let mut close = false;
    if state.rights.camera {
        let icon = if state.camera {
            Icon::CameraOff
        } else {
            Icon::Camera
        };
        if menu::action(ui, icon, camera_words(state), false) {
            super::camera_preview::press(&ctx, app.call);
            close = true;
        }
    }
    if on.call.0 != on.call.1
        && menu::action(
            ui,
            Icon::Whiteboard,
            gelabber_i18n::whiteboard::title(),
            false,
        )
    {
        press_board(&ctx, app, on.call);
        close = true;
    }
    float::rule(ui);
    let available = live_menu::unavailable(on.can_live, state.live_seat).is_none();
    if (state.live || available) && menu::action(ui, Icon::Live, live_words(state), state.live) {
        if state.live {
            app.call.stop_live();
        } else {
            live_menu::start(&ctx, app.call);
        }
        close = true;
    }
    let next = of_live(live_menu::show(ui, app.call, level, on.can_live, on.own));
    if close { Some(None) } else { next }
}

/// The microphone's menu: its devices, or why there is none.
fn microphone_menu(ui: &mut Ui, app: &mut AppCtx, on: &Running) -> Option<Option<usize>> {
    let done = match Mic::of(ui.ctx(), app, on) {
        Mic::Missing { denied } => {
            float::note(ui, mic_problem_text(denied), egui::Role::Status);
            let settings = denied && crate::platform::has_microphone_settings();
            float::inset(ui, |ui| {
                let row = vec2(ui.available_width(), crate::theme::control::FLOAT);
                ui.spacing_mut().item_spacing.y = space::S1;
                if settings
                    && ui
                        .add_sized(
                            row,
                            Button::new(texts::mic_open_settings()).small().primary(),
                        )
                        .clicked()
                {
                    crate::platform::open_microphone_settings();
                }
                let again = Button::new(shared::try_again()).small();
                let again = if settings {
                    again.ghost()
                } else {
                    again.primary()
                };
                if ui.add_sized(row, again).clicked() {
                    app.call.retry_microphone();
                }
            });
            if denied {
                return None;
            }
            float::rule(ui);
            quick::input(ui, app)
        }
        _ => quick::input(ui, app),
    };
    done.then_some(None)
}

/// Back from the system's settings, a refused microphone is asked for
/// again by itself.
fn microphone_allowed_again(ctx: &egui::Context, app: &AppCtx, state: &CallState) {
    if state.mic == MicStatus::Denied
        && ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true)))
    {
        app.call.retry_microphone();
    }
}

/// What the bar says about one of its controls, one thing at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// The open microphone delivers nothing: said before anything about a
    /// Live's sound, with "Mikrofon wählen".
    SilentMic,
    /// The microphone sends again after that; it goes by itself.
    MicBack,
    /// About the own Live's sound ([`dock_notice`]).
    Sound(String),
}

/// The notice the bar shows for `state`, if any.
pub fn current_notice(ctx: &egui::Context, state: &CallState) -> Option<Notice> {
    // The words until put away; the microphone keeps its mark.
    if state.mic_silent && !state.mic_silent_dismissed {
        return Some(Notice::SilentMic);
    }
    if state.mic_back {
        return Some(Notice::MicBack);
    }
    notice_text(ctx, state).map(Notice::Sound)
}

/// The notice's bubble over the control it is about.
fn notice(ui: &Ui, app: &AppCtx, state: &CallState, at: &Layout) {
    let ctx = ui.ctx();
    let Some(shown) = current_notice(ctx, state) else {
        return;
    };
    let (words, control) = match &shown {
        Notice::SilentMic => (texts::notice_nobody_hears(), at.mic),
        Notice::MicBack => (texts::notice_mic_back(), at.mic),
        Notice::Sound(words) => (words.as_str(), at.live.or(at.more).unwrap_or(at.mic)),
    };
    let bubble = Bubble {
        words,
        action: (shown == Notice::SilentMic).then(texts::notice_choose_mic),
        good: shown == Notice::MicBack,
        close: texts::dock_dismiss_notice(),
    };
    match (bubble.show(ctx, control), shown) {
        (Some(Pressed::Action), _) => set_open(ctx, Some((Menu::Microphone, 0))),
        (Some(Pressed::Close), Notice::SilentMic) => app.call.dismiss_silent_mic(),
        (Some(Pressed::Close), _) => {
            let subject = Some(state.live_sound.clone());
            ctx.data_mut(|d| d.insert_temp(dismissed_id(), subject));
        }
        (None, _) => {}
    }
}

/// `dockNotices` of the desktop app: what the bar says about the own
/// Live's sound, which comes from `app`, most important first; `None`
/// without one.
pub fn dock_notice(state: &CallState, app: &str) -> Option<String> {
    if !state.live {
        return None;
    }
    match &state.live_sound {
        LiveSound::Unavailable(Some(reason)) => Some(texts::notice_sound_failed_because(reason)),
        LiveSound::Unavailable(None) => Some(texts::notice_sound_failed().into()),
        LiveSound::Ended => Some(texts::notice_sound_ended().into()),
        LiveSound::Silent(name) => Some(texts::notice_sound_silent(name)),
        LiveSound::Sharing if app.is_empty() => Some(texts::notice_sound_all_apps().into()),
        // Switched on during a Live, the sound joins it at once: nothing
        // waits for the next one, unlike in a browser.
        LiveSound::Sharing | LiveSound::Off => None,
    }
}

/// The notice the bar shows, unless "Hinweis schließen" put it away; a
/// new notice shows again. The dismissal holds the sound status the notice
/// was about, not its words, so a language switch keeps it away.
fn notice_text(ctx: &egui::Context, state: &CallState) -> Option<String> {
    let p = prefs::get(ctx);
    let text_s = dock_notice(state, state.live_app.id(&p.source_audio_app));
    let subject = text_s.as_ref().map(|_| state.live_sound.clone());
    let dismissed: Option<LiveSound> = ctx.data(|d| d.get_temp(dismissed_id())).flatten();
    // A put-away notice that went may come back with the next Live.
    if dismissed.is_some() && dismissed != subject {
        ctx.data_mut(|d| d.remove::<Option<LiveSound>>(dismissed_id()));
        return text_s;
    }
    text_s.filter(|_| dismissed.is_none())
}

fn dismissed_id() -> Id {
    Id::unique("gelabber-call-notice-dismissed")
}

/// Who reports the push-to-talk key: the window's own keys, or the global
/// hook (`platform::ptt`) that also sees it while another app has the focus.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PttSource {
    Window,
    Hook,
}

/// What each source holds; the call gets their OR (`setHeld("page", …)`),
/// so one letting go does not close the microphone the other holds open.
#[derive(Clone, Copy, Default)]
struct PttHeld {
    window: bool,
    hook: bool,
}

/// `source` holds the key down or lets it go.
pub fn push_to_talk_from(
    ctx: &egui::Context,
    call: &gelabber_call::Call,
    source: PttSource,
    held: bool,
) {
    let id = Id::unique("gelabber-ptt-held");
    let before: PttHeld = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut after = before;
    match source {
        PttSource::Window => after.window = held,
        PttSource::Hook => after.hook = held,
    }
    ctx.data_mut(|d| d.insert_temp(id, after));
    let any = |h: PttHeld| h.window || h.hook;
    if any(after) != any(before) {
        call.push_to_talk(any(after));
    }
}

/// The side mouse buttons the call's keys take in a running call:
/// push-to-talk's while it is the voice input, and every other action's
/// (GEL-256). They do not also go back or forward (pushToTalk.ts
/// `onMouse`).
pub fn taken_side_buttons(
    ctx: &egui::Context,
    call: &gelabber_call::Call,
) -> Vec<egui::PointerButton> {
    let (in_call, rights) = call.with_state(|s| {
        (
            matches!(
                s.status,
                CallStatus::Connecting | CallStatus::Connected | CallStatus::Reconnecting
            ),
            s.rights,
        )
    });
    if !in_call {
        return Vec::new();
    }
    let p = prefs::get(ctx);
    let ptt = rights.push_to_talk(p.voice_input == "ptt");
    CallAction::ALL
        .into_iter()
        .filter(|a| *a != CallAction::PushToTalk || ptt)
        .filter_map(|a| p.shortcuts.effective(a)?.mouse_button())
        .collect()
}

/// The keys of `action` as tooltips name them; `None` without a key.
fn key_text(
    ctx: &egui::Context,
    action: crate::platform::call_control::CallAction,
) -> Option<String> {
    prefs::get(ctx)
        .shortcuts
        .effective(action)
        .map(|s| s.text())
}

/// Whether the window's key holds push-to-talk now, as last told to the call.
fn window_id() -> Id {
    Id::unique("gelabber-ptt-window")
}

/// The window's key as followed from its presses and releases: egui keeps
/// only logical keys down, and a release can come as another logical key
/// (Shift let go of "1" as "!"), so a release counts by its place too.
#[derive(Clone, Copy, Default)]
struct Hold {
    down: bool,
    /// The press's `key` and `physical_key`.
    key: Option<Key>,
    physical: Option<Key>,
}

fn place_id() -> Id {
    Id::unique("gelabber-ptt-window-place")
}

/// The window's push-to-talk while it follows the key: in a call, with
/// push-to-talk the input and the microphone on (`push_to_talk`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Following {
    /// The main key it follows (`None` for Maustaste 4/5 or an unknown
    /// key).
    pub key: Option<crate::shortcuts::WindowKey>,
    /// Whether that key is down now.
    pub down: bool,
    /// The pass that last followed it.
    pass: u64,
}

fn following_id() -> Id {
    Id::unique("gelabber-ptt-window-following")
}

/// What the window's push-to-talk follows, as the call bar last saw it
/// (in this pass or the one before: the page draws before the bar);
/// `None` while it follows no key. The composer's typing leaves that key
/// alone, and types nothing while it is held (GEL-483).
pub fn following(ctx: &egui::Context) -> Option<Following> {
    let f: Following = ctx.data(|d| d.get_temp(following_id()))?;
    (f.pass + 1 >= ctx.cumulative_pass_nr()).then_some(f)
}

/// What push-to-talk is held with in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Key(crate::shortcuts::WindowKey),
    Button(egui::PointerButton),
}

/// `hold` after this frame's input, for push-to-talk on `target` with
/// `shortcut`'s modifiers: it holds from a press with them, and lets go
/// as the main key comes up, whatever the modifiers do (GEL-256).
fn follow(
    mut hold: Hold,
    target: Target,
    shortcut: &crate::shortcuts::Shortcut,
    i: &egui::InputState,
) -> Hold {
    use crate::shortcuts::{Mods, WindowKey};
    let super_held = crate::shortcuts::super_held(i);
    let fits = |modifiers: &egui::Modifiers| {
        shortcut.modifiers_match(CallAction::PushToTalk, Mods::of(*modifiers, super_held))
    };
    for e in &i.events {
        match (e, target) {
            (
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed,
                    modifiers,
                    ..
                },
                Target::Key(target),
            ) => {
                let ours = match target {
                    WindowKey::Logical(k) => *key == k,
                    WindowKey::Place(k) => *physical_key == Some(k),
                };
                if *pressed && ours && fits(modifiers) {
                    hold = Hold {
                        down: true,
                        key: Some(*key),
                        physical: *physical_key,
                    };
                } else if !*pressed
                    && (ours || (hold.physical.is_some() && *physical_key == hold.physical))
                {
                    hold.down = false;
                }
            }
            (
                egui::Event::PointerButton {
                    button,
                    pressed,
                    modifiers,
                    ..
                },
                Target::Button(target),
            ) if *button == target => {
                if !*pressed {
                    hold.down = false;
                } else if fits(modifiers) {
                    hold.down = true;
                }
            }
            (egui::Event::WindowFocused(false), _) => hold.down = false,
            _ => {}
        }
    }
    // egui let the key go (a release seen in a frame not followed here).
    let still = match target {
        Target::Key(_) => hold.key.is_none_or(|k| i.key_down(k)),
        Target::Button(b) => i.pointer.button_down(b),
    };
    if hold.down && !still {
        hold.down = false;
    }
    hold
}

/// The window lets push-to-talk go and forgets the key it followed, while
/// it does not follow the key (no call, no microphone, push-to-talk off).
/// The global hook's hold is its own.
pub fn release_window(ctx: &egui::Context, call: &gelabber_call::Call) {
    ctx.data_mut(|d| {
        d.insert_temp(place_id(), Hold::default());
        d.insert_temp(window_id(), false);
        d.remove::<Following>(following_id());
    });
    // Tells the call only when the window's hold changes.
    push_to_talk_from(ctx, call, PttSource::Window, false);
}

/// Push-to-talk inside the window: the chosen key or combination (or
/// Maustaste 4/5) opens the microphone while held.
fn push_to_talk(ui: &Ui, app: &AppCtx, active: bool) {
    let id = window_id();
    let place_id = place_id();
    let was: bool = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
    let shortcut = prefs::get(ui.ctx())
        .shortcuts
        .effective(CallAction::PushToTalk);
    let Some(shortcut) = shortcut.filter(|_| active) else {
        release_window(ui.ctx(), app.call);
        return;
    };
    let key = shortcut.window_key();
    let target = match shortcut.mouse_button() {
        Some(button) => Some(Target::Button(button)),
        None => key.map(Target::Key),
    };
    // Read outside `input`: the context's lock is not reentrant.
    let typing = !super::zoom::keyboard_free(ui.ctx());
    let hold_was: Hold = ui.ctx().data(|d| d.get_temp(place_id)).unwrap_or_default();
    let (held, hold) = ui.input(|i| match target {
        Some(target) => {
            let hold = follow(hold_was, target, &shortcut, i);
            let typed = typing && matches!(target, Target::Key(_));
            (hold.down && !typed, hold)
        }
        None => (false, Hold::default()),
    });
    let following = Following {
        key,
        down: hold.down,
        pass: ui.ctx().cumulative_pass_nr(),
    };
    ui.ctx().data_mut(|d| {
        d.insert_temp(place_id, hold);
        d.insert_temp(following_id(), following);
    });
    if held != was {
        let _ = call_control::run(
            ui.ctx(),
            app.call,
            CallAction::PushToTalk,
            Origin::Window,
            held,
        );
        ui.ctx().data_mut(|d| d.insert_temp(id, held));
    }
}

/// The microphone's or the headset's toggle.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CallKey {
    Mute,
    Deafen,
}

/// `callTip`: the tooltip of the microphone or headset toggle, in the call
/// bar and the fullscreen strip. What a press does, and beneath it the
/// keys (none where there are none), with the push-to-talk key while that
/// holds the open microphone.
pub(super) fn call_tip(
    ctx: &egui::Context,
    which: CallKey,
    off: bool,
) -> (&'static str, Option<String>) {
    match which {
        CallKey::Mute => (
            if off {
                texts::controls_unmute()
            } else {
                texts::controls_mute()
            },
            match (
                key_text(ctx, CallAction::Mute),
                crate::screens::settings::shortcuts::push_to_talk_key_name(ctx),
            ) {
                (Some(keys), Some(ptt)) if !off => {
                    Some(texts::controls_push_to_talk_detail(&keys, &ptt))
                }
                (None, Some(ptt)) if !off => Some(texts::controls_push_to_talk_key(&ptt)),
                (keys, _) => keys,
            },
        ),
        CallKey::Deafen => (
            if off {
                texts::controls_undeafen()
            } else {
                texts::controls_deafen()
            },
            key_text(ctx, CallAction::Deafen),
        ),
    }
}

/// Why the microphone is locked in the call's channel. The server is read
/// as the API sent it: a preview of it (GEL-110) leaves the call as it is.
fn speak_hint(app: &AppCtx, server: Uuid, channel: Uuid) -> String {
    use gelabber_client::{Permission, Talk};
    app.client
        .with_state(|s| {
            if s.is_afk_channel(server, channel) {
                return Some(texts::controls_afk_channel().to_owned());
            }
            let detail = s.raw_detail(server)?;
            match detail.talks_in(channel, s.me()?.id) {
                Talk::Only(roles) if detail.server.can(Permission::Speak) => {
                    Some(texts::controls_speak_only_roles(&roles))
                }
                _ => None,
            }
        })
        .unwrap_or_else(|| texts::controls_speak_not_allowed().to_owned())
}

/// Why there is no microphone, as the desktop app says it.
pub fn mic_problem_text(denied: bool) -> &'static str {
    if denied {
        texts::mic_blocked_system()
    } else {
        texts::mic_not_found()
    }
}
