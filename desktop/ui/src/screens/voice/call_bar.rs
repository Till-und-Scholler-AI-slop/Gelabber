//! The call bar (components/VoiceSessionControls.tsx, VoiceControls.tsx,
//! room.css `.voice-session-dock`): one 56px strip with the user panel,
//! from the sidebar's edge to the window's. Left the connection and where
//! the call runs, in the middle who is in it, right the microphone,
//! headset, camera, "Live", the Live's sound and "Verlassen". The call
//! settings open from the small arrow beside the microphone and the
//! headset (GEL-169); everything else from the user panel's gear.

use egui::{Color32, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_call::{Call, CallState, CallStatus, LiveSeat, LiveSound, MicStatus, VideoKey};
use gelabber_i18n::{common as shared, settings as settings_texts, voice as texts};
use uuid::Uuid;

use super::look;
use super::{picture_stats, quick, session, sound_app, volume};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::platform::call_control::{self, CallAction, Origin};
use crate::route::Route;
use crate::screens::settings::{controls, prefs};
use crate::screens::shell::common::{self, line, paint_mid};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Button, IconButton, Popover, eased, hairline_h};

/// `SHOWN_PEOPLE`.
const SHOWN: usize = 3;

/// Below a laptop's width (`max-width: 1023px`) the bar keeps its
/// controls' names for tooltips only: no "Kein Mikrofon", "Live" or
/// "Verlassen" in words.
pub fn narrow(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < 1024.0
}

/// The button that ends the own Live has room for its word beside the
/// avatars and every other control (room.css, `max-width: 1279px`).
fn room_to_end_in_words(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() >= 1280.0
}

/// The bar's height for `width`: the dock's 56px, or taller with a notice
/// in its own row under the controls (`.voice-session-dock` gap 6).
pub fn height(ui: &Ui, app: &AppCtx, width: f32) -> f32 {
    let state = app.call.state();
    match current_notice(ui.ctx(), &state) {
        Some(notice) if session::joined(&state).is_some() => {
            let row = notice_block(ui, &notice, width).height().max(notice.row());
            (1.0 + 8.0 + 36.0 + 6.0 + row + 8.0).max(DOCK_HEIGHT)
        }
        _ => DOCK_HEIGHT,
    }
}

const DOCK_HEIGHT: f32 = crate::theme::layout::DOCK_HEIGHT;
/// The notice row: its "Hinweis schließen" is an `xs` icon button.
const NOTICE_ROW: f32 = 28.0;
/// A notice's action ("Mikrofon wählen"): a small button.
const NOTICE_ACTION: f32 = 32.0;

/// Whether the bar shows: while a call runs, or to offer a lost one again.
pub fn visible(app: &AppCtx) -> bool {
    app.call
        .with_state(|s| session::joined(s).is_some() || s.lost_call.is_some())
}

/// `.voice-session-lost`: the warning, "Verbindung verloren" over the
/// channel, "Erneut versuchen" and "Schließen".
fn lost(ui: &mut Ui, app: &mut AppCtx, rect: Rect, call: gelabber_call::LostCall) {
    let gelabber_call::LostCall {
        server, channel, ..
    } = call;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, c.panel);
    hairline_h(&painter, &theme, rect.left()..=rect.right(), rect.top());
    let cy = rect.top() + 1.0 + 8.0 + (rect.height() - 1.0 - 16.0) / 2.0;
    let left = rect.left() + 16.0;
    let right = rect.right() - 16.0;
    let close = Rect::from_min_size(pos2(right - 36.0, cy - 18.0), Vec2::splat(36.0));
    if ui
        .add(IconButton::new(Icon::Close, shared::close()).at(close))
        .clicked()
    {
        app.call.dismiss_lost_call();
    }
    let label = shared::try_again();
    let width = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 34.0;
    let retry = Rect::from_min_size(
        pos2(close.left() - 6.0 - width, cy - 18.0),
        vec2(width, 36.0),
    );
    if ui.put(retry, Button::new(label)).clicked() {
        session::retry(ui.ctx(), app, server, channel);
    }
    // A server or path problem: the diagnostics say more (GEL-237).
    let mut end = retry.left();
    if call.cause.diagnosable() {
        let label = texts::quality_all_details();
        let width = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 34.0;
        let details = Rect::from_min_size(pos2(end - 6.0 - width, cy - 18.0), vec2(width, 36.0));
        if ui.put(details, Button::new(label).ghost()).clicked() {
            crate::screens::settings::open_media(
                ui.ctx(),
                crate::screens::settings::MediaTarget::Diagnostics,
            );
        }
        end = details.left();
    }
    let x = left + 2.0;
    icons::paint(&painter, Icon::Warning, pos2(x, cy - 8.0), 16.0, c.danger);
    let x = x + 16.0 + 8.0;
    let max = (end - 6.0 - x).max(10.0);
    let name = app
        .client
        .with_state(|s| s.call_name(server, channel))
        .unwrap_or_default();
    let strong = line(
        ui,
        texts::call_lost(),
        TextStyle::new(12.0, 600.0, 1.3),
        c.danger,
        max,
    );
    strong.paint(&painter, pos2(x, cy - 15.6));
    ui.interact(
        Rect::from_min_size(pos2(x, cy - 15.6), strong.size()),
        Id::unique("gelabber-call-lost-text"),
        Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, texts::call_lost()));
    let place = line(ui, &name, TextStyle::new(12.0, 400.0, 1.3), c.muted, max);
    place.paint(&painter, pos2(x, cy));
}

/// One person in the call, for the avatars and the "Im Anruf" list.
struct InCall {
    id: Uuid,
    /// As the viewer sees them in the server (GEL-91).
    name: String,
    /// The account's name, for the initials.
    account: String,
    url: Option<String>,
    speaking: bool,
    me: bool,
}

fn people(app: &AppCtx, call: &CallState, server: Uuid, channel: Uuid) -> Vec<InCall> {
    app.client.with_state(|s| {
        let me = s.me().map(|m| m.id);
        let detail = s.detail(server);
        let mut out: Vec<InCall> = session::occupants(s, call, server, channel, true)
            .into_iter()
            .map(|(id, o)| {
                let member = detail.and_then(|d| d.members.iter().find(|m| m.user_id == id));
                let peer = s.conversation_person(channel, id);
                // Without a member list, as in a conversation's call.
                let account = match (&peer, member) {
                    (Some(p), _) => Some((p.shown_name(), p.avatar_url.as_deref())),
                    (None, Some(m)) => Some((m.name.as_str(), m.avatar_url.as_deref())),
                    (None, None) => s
                        .me()
                        .filter(|m| m.id == id && detail.is_none())
                        .map(|m| (m.name.as_str(), m.avatar_url.as_deref())),
                };
                let shown = account.map(|(name, url)| s.shown(Some(server), id, name, url));
                let someone = texts::people_someone();
                InCall {
                    id,
                    name: shown.map_or(someone, |p| p.name).to_owned(),
                    account: account.map_or(someone, |(name, _)| name).to_owned(),
                    url: shown.and_then(|p| p.avatar_url).map(str::to_owned),
                    speaking: session::speaking(call, id, o.muted, o.deafened),
                    me: Some(id) == me,
                }
            })
            .collect();
        out.sort_by_cached_key(|p| gelabber_client::store::collation_key(&p.name));
        out
    })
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

/// Draws the bar into `rect` (56px high).
pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let state = app.call.state();
    let Some((server, channel)) = session::joined(&state) else {
        // A key held as the call ended is not the next call's, nor is an
        // open Live menu.
        release_window(ui.ctx(), app.call);
        ui.ctx().data_mut(|d| d.insert_temp(live_menu_id(), false));
        if let Some(call) = state.lost_call {
            lost(ui, app, rect, call);
        }
        return;
    };
    shortcuts(ui, app);
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, c.panel);
    hairline_h(&painter, &theme, rect.left()..=rect.right(), rect.top());
    let narrow = narrow(ui.ctx());
    let shown_notice = current_notice(ui.ctx(), &state);
    let notice_h = shown_notice.as_ref().map_or(0.0, |n| {
        6.0 + notice_block(ui, n, rect.width()).height().max(n.row())
    });
    // The rows: 36 high (and the notice's), centred between the 8px
    // paddings under the line.
    let slack = ((rect.height() - 1.0 - 16.0) - (36.0 + notice_h)).max(0.0) / 2.0;
    let cy = rect.top() + 1.0 + 8.0 + slack + 18.0;
    let left = rect.left() + 16.0;
    let right = rect.right() - 16.0;

    // The running call's rights, as the API sent them: a preview of the
    // server (GEL-110) leaves the call as it is.
    let (channel_name, server_name, can_live) = app.client.with_state(|s| {
        (
            s.call_name(server, channel),
            s.raw_server(server).map(|v| v.name.clone()),
            s.raw_server(server)
                .is_none_or(|v| v.can(gelabber_client::Permission::GoLive)),
        )
    });

    // Right side, from the end.
    let leave_label =
        (!narrow).then(|| Block::single(ui, texts::call_leave(), text::UI, c.on_danger));
    // Every `.voice-control` keeps a 1px (transparent) border; narrow, the
    // padding is 8 and the word goes.
    let leave_w = match &leave_label {
        Some(label) => 1.0 + 12.0 + 18.0 + 4.0 + label.width() + 12.0 + 1.0,
        None => 1.0 + 8.0 + 18.0 + 8.0 + 1.0,
    };
    let leave = Rect::from_min_size(pos2(right - leave_w, cy - 18.0), vec2(leave_w, 36.0));
    let response = common::click(ui, leave, Id::unique("gelabber-call-leave"));
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, texts::call_leave()));
    let leave_keys = key_text(ui.ctx(), CallAction::Leave);
    Tooltip::new(texts::call_leave())
        .detail(leave_keys.as_deref())
        .on_hover_or_focus(&response, Side::Above);
    let fill = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        c.danger_bg,
        mix(c.danger_bg, Color32::BLACK, 0.12),
    );
    painter.rect_filled(leave, corner(theme.radius.sm), fill);
    let pad = if leave_label.is_some() { 13.0 } else { 9.0 };
    icons::paint(
        &painter,
        Icon::HangUp,
        pos2(leave.left() + pad, cy - 9.0),
        18.0,
        c.on_danger,
    );
    if let Some(label) = &leave_label {
        paint_mid(&painter, label, leave.left() + 13.0 + 18.0 + 4.0, cy);
    }
    if response.clicked() {
        app.call.leave();
    }
    let mut x = leave.left() - 4.0 - 6.0;

    // Controls, gap 4.
    let muted = state.muted || state.deafened;
    // Stream sound, while someone's Live plays here.
    let watching = state
        .participants
        .iter()
        .any(|p| !p.me && p.watching && p.live.is_some());
    if watching {
        let stream_muted = prefs::get(ui.ctx()).source_audio_muted;
        let sound = control(
            ui,
            &mut x,
            cy,
            if stream_muted {
                Icon::SpeakerOff
            } else {
                Icon::Speaker
            },
            None,
            false,
            if stream_muted { Tone::Off } else { Tone::Plain },
            gelabber_i18n::voice_settings::output_live_sound(),
            gelabber_i18n::voice_settings::output_live_sound(),
            None,
        );
        let rect = sound.rect;
        quick::sound_button(ui, sound, rect);
    }
    // A conversation has no whiteboard.
    let least = if state.live {
        BOARD_FROM_LIVE
    } else {
        BOARD_FROM
    };
    if server != channel && rect.width() >= least {
        board_button(ui, app, &mut x, cy, (server, channel));
    }
    if state.live {
        ui.ctx().data_mut(|d| d.insert_temp(live_menu_id(), false));
        // While live: who watches, and a press lists them with "Live
        // beenden"; the button beside it ends the Live at once
        // (`LiveControl`, GEL-234).
        let end = control(
            ui,
            &mut x,
            cy,
            Icon::Stop,
            room_to_end_in_words(ui.ctx()).then_some(texts::live_end_short()),
            false,
            Tone::Plain,
            texts::live_end(),
            texts::live_end(),
            key_text(ui.ctx(), CallAction::Live).as_deref(),
        );
        x += 2.0;
        own_live(ui, app, &mut x, cy, narrow, server, channel);
        if end.clicked() {
            // This button goes; the Live button beside it takes the focus
            // (asked for once it is drawn: a click elsewhere takes it away).
            ui.memory_mut(|m| m.request_focus(control_id(texts::live_go_live())));
            app.call.stop_live();
        }
    } else {
        ui.ctx().data_mut(|d| d.insert_temp(own_live_id(), false));
        let live = control(
            ui,
            &mut x,
            cy,
            Icon::Live,
            (!narrow).then_some(texts::live_badge()),
            true,
            Tone::Plain,
            texts::live_go_live(),
            texts::live_go_live(),
            key_text(ui.ctx(), CallAction::Live).as_deref(),
        );
        live_menu(ui, app, &live, &state, can_live);
    }
    // Only where the server allows the camera (GEL-84).
    if state.rights.camera {
        let camera = control(
            ui,
            &mut x,
            cy,
            if state.camera {
                Icon::Camera
            } else {
                Icon::CameraOff
            },
            None,
            false,
            if state.camera { Tone::On } else { Tone::Plain },
            texts::controls_camera(),
            if state.camera {
                texts::controls_camera_off()
            } else {
                texts::controls_camera_on()
            },
            key_text(ui.ctx(), CallAction::Camera).as_deref(),
        );
        if camera.clicked() {
            super::camera_preview::press(ui.ctx(), app.call);
        }
    }
    // Closed, the headset says "Taub" and the microphone "Stumm" beside
    // their icons, as "Kein Mikrofon" does (`VoiceAudioToggles`); narrow,
    // only the icons.
    // Each with the arrow that opens its settings after it, 2px apart
    // (`.voice-control-split`).
    settings_arrow(
        ui,
        app,
        &mut x,
        cy,
        texts::controls_output_settings(),
        quick::Panel::Output,
    );
    let deafen_tip = call_tip(ui.ctx(), CallKey::Deafen, state.deafened);
    if state.moderator_deafened {
        // A moderator deafened the account (GEL-145): locked, and says so.
        control(
            ui,
            &mut x,
            cy,
            Icon::HeadsetOff,
            (!narrow).then_some(texts::controls_deafened()),
            false,
            Tone::Locked,
            texts::controls_deafen(),
            texts::moderator_deafened(),
            None,
        );
    } else {
        let deafen = control(
            ui,
            &mut x,
            cy,
            if state.deafened {
                Icon::HeadsetOff
            } else {
                Icon::Headset
            },
            (state.deafened && !narrow).then_some(texts::controls_deafened()),
            false,
            if state.deafened {
                Tone::Off
            } else {
                Tone::Plain
            },
            texts::controls_deafen(),
            deafen_tip.0,
            deafen_tip.1.as_deref(),
        );
        if deafen.clicked() {
            app.call.set_deafened(!state.deafened);
        }
    }
    let mic_arrow = settings_arrow(
        ui,
        app,
        &mut x,
        cy,
        texts::controls_input_settings(),
        quick::Panel::Input,
    );
    if state.moderator_muted {
        // A moderator muted the account (GEL-145): the microphone stays
        // closed, its control locked; the own choice waits underneath.
        control(
            ui,
            &mut x,
            cy,
            Icon::MicOff,
            (!narrow).then_some(texts::controls_muted()),
            false,
            Tone::Locked,
            texts::controls_mute(),
            texts::moderator_muted(),
            None,
        );
        release_window(ui.ctx(), app.call);
    } else if !state.rights.speak {
        // One who may not speak listens (GEL-84): the microphone stays
        // closed, and its control says why: the server's flag, or the
        // channel's "Sprechen" list (GEL-92), or that it is the AFK
        // channel (GEL-198).
        let why = speak_hint(app, server, channel);
        control(
            ui,
            &mut x,
            cy,
            Icon::MicOff,
            (!narrow).then_some(texts::controls_muted()),
            false,
            Tone::Locked,
            texts::controls_mute(),
            &why,
            None,
        );
        release_window(ui.ctx(), app.call);
    } else if state.test_muted {
        // The microphone test mutes the call while it runs (GEL-170).
        control(
            ui,
            &mut x,
            cy,
            Icon::MicOff,
            (!narrow).then_some(texts::controls_muted()),
            false,
            Tone::Locked,
            texts::controls_mute(),
            texts::controls_test_muted(),
            None,
        );
        release_window(ui.ctx(), app.call);
    } else if matches!(state.mic, MicStatus::Unavailable | MicStatus::Denied) {
        // `MicProblem`: the call goes on without one; pressing says why.
        let mic = control(
            ui,
            &mut x,
            cy,
            Icon::MicOff,
            (!narrow).then_some(texts::mic_none()),
            false,
            Tone::Problem,
            texts::mic_none(),
            texts::mic_none(),
            None,
        );
        warning_dot(ui, &mic);
        mic_problem(ui, app, &mic, mic_arrow, state.mic == MicStatus::Denied);
        // No key is followed meanwhile, so none is held: its release would
        // be missed and the microphone left open once it works again.
        release_window(ui.ctx(), app.call);
    } else {
        let p = prefs::get(ui.ctx());
        let ptt = state.rights.push_to_talk(p.voice_input == "ptt");
        push_to_talk(ui, app, ptt && !muted);
        // The call's gate, whichever source holds it (and its release delay).
        let held = app.call.with_state(|s| s.push_to_talk_open);
        let (title, mut detail) = call_tip(ui.ctx(), CallKey::Mute, muted);
        let mut mark = |why: &str| {
            detail = Some(match &detail {
                Some(keys) => format!("{why} · {keys}"),
                None => why.to_owned(),
            });
        };
        // A microphone that sends nothing keeps a mark, also after its
        // notice was put away (`logic::SilentMic`); the tooltip says why.
        let silent = state.mic_silent && !muted;
        if silent {
            mark(texts::controls_mic_silent());
        }
        // Another noise filter runs than the chosen one (GEL-233): the same
        // mark; the call settings at the arrow say which, why and what to do.
        let mismatch = super::diagnostics::filter_mismatch(&p.processing_mode, &state).is_some();
        if mismatch {
            mark(texts::controls_filter_mismatch());
        }
        let word = if state.muted && !state.deafened && !narrow {
            Some(texts::controls_muted())
        } else {
            (ptt && !muted).then_some(texts::controls_ptt_badge())
        };
        let mic = control(
            ui,
            &mut x,
            cy,
            if muted { Icon::MicOff } else { Icon::Mic },
            word,
            false,
            if muted {
                Tone::Off
            } else if ptt && held {
                Tone::Talking
            } else if ptt {
                Tone::Idle
            } else {
                Tone::Plain
            },
            texts::controls_mute(),
            title,
            detail.as_deref(),
        );
        if silent || mismatch {
            let dot = warning_dot(ui, &mic);
            if mismatch {
                let mark = ui.interact(dot, Id::unique("gelabber-filter-mismatch"), Sense::hover());
                crate::widgets::announce(
                    &mark,
                    egui::Role::Image,
                    texts::controls_filter_mismatch(),
                );
            }
        }
        if mic.clicked() {
            app.call.set_muted(!muted);
        }
    }
    let controls_left = x + 4.0;

    let list = people(app, &state, server, channel);
    let mut shown: Vec<&InCall> = list
        .iter()
        .filter(|p| p.speaking)
        .chain(list.iter().filter(|p| !p.speaking))
        .take(SHOWN)
        .collect();
    shown.sort_by_cached_key(|p| gelabber_client::store::collation_key(&p.name));
    let more = list.len() - shown.len();
    let more_block = (more > 0)
        .then(|| Block::single(ui, &format!("+{more}"), text::META.weight(600.0), c.muted));
    let people_w = if shown.is_empty() {
        0.0
    } else {
        let avatars_w = shown.len() as f32 * 24.0 - (shown.len() as f32 - 1.0) * 5.0;
        6.0 + avatars_w + more_block.as_ref().map_or(0.0, |b| 4.0 + b.width()) + 6.0
    };

    // Status head: flex 0 1 340px; it gives way to the people, who keep
    // their width.
    let head_room = controls_left - 6.0 - people_w - 6.0 - left;
    let head_w = 340.0_f32.min(head_room).max(96.0);
    let head = Rect::from_min_size(pos2(left, cy - 18.0), vec2(head_w, 36.0));
    status(
        ui,
        app,
        head,
        &state,
        server,
        channel,
        channel_name.as_deref(),
        server_name.as_deref(),
    );

    // People in the middle (auto margins between head and controls).
    if !shown.is_empty() {
        let start = head.right() + 6.0;
        let end = controls_left - 6.0;
        let x0 = start + ((end - start) - people_w).max(0.0) / 2.0;
        let button = Rect::from_min_size(pos2(x0, cy - 18.0), vec2(people_w, 36.0));
        let names: Vec<String> = list.iter().map(|p| p.name.clone()).collect();
        let names = names.join(", ");
        let response = common::click(ui, button, Id::unique("gelabber-call-people"));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, texts::people_label(&names))
        });
        if !crate::widgets::popover::open_at(ui.ctx(), button) {
            Tooltip::new(&names).on_hover_or_focus(&response, Side::Above);
        }
        if response.hovered() {
            painter.rect_filled(button, corner(theme.radius.sm), c.hover);
        }
        let under = if response.hovered() { c.hover } else { c.panel };
        let mut ax = button.left() + 6.0;
        for p in &shown {
            let r = Rect::from_min_size(pos2(ax, cy - 12.0), Vec2::splat(24.0));
            // The 2px panel ring (room.css wins over the green one), the
            // glow over it.
            painter.circle_filled(r.center(), 14.0, under);
            let ring = look::speaking(ui, (Some(p.id), &p.account), p.speaking);
            look::speaking_ring(ui, &painter, r, false, ring);
            common::avatar(
                ui,
                app.images,
                r,
                Some(p.id),
                &p.account,
                p.url.as_deref(),
                10.0,
                1.0,
                under,
            );
            ax += 24.0 - 5.0;
        }
        if let Some(b) = more_block {
            paint_mid(&painter, &b, ax + 5.0 + 4.0, cy);
        }
        people_popover(ui, app, &response, &list);
    }
    if let Some(shown) = shown_notice {
        let row = Rect::from_min_max(
            pos2(left, cy + 18.0 + 6.0),
            pos2(right, cy + 18.0 + notice_h),
        );
        match (notice(ui, &shown, row), &shown) {
            (Some(NoticePress::Action), _) => quick::open_at(ui.ctx(), mic_arrow),
            (Some(NoticePress::Close), Notice::SilentMic) => app.call.dismiss_silent_mic(),
            (Some(NoticePress::Close), Notice::Sound(_)) => {
                let subject = Some(state.live_sound.clone());
                ui.ctx()
                    .data_mut(|d| d.insert_temp(dismissed_id(), subject));
            }
            (Some(NoticePress::Close), Notice::MicBack) | (None, _) => {}
        }
    }
}

/// What the bar says in the row under its controls, one thing at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// The open microphone delivers nothing (`SilentMicNotice`): said
    /// before anything about a Live's sound, with "Mikrofon wählen".
    SilentMic,
    /// The microphone sends again after that notice (`MicBackNotice`): for
    /// a few seconds in its place, at its height, with nothing to do about
    /// it.
    MicBack,
    /// About the own Live's sound ([`dock_notice`]).
    Sound(String),
}

impl Notice {
    pub fn text(&self) -> &str {
        match self {
            Self::SilentMic => texts::notice_mic_silent(),
            Self::MicBack => texts::notice_mic_back(),
            Self::Sound(text_s) => text_s,
        }
    }

    /// What the notice offers to do about it, a small button before
    /// "Hinweis schließen".
    fn action(&self) -> Option<&'static str> {
        match self {
            Self::SilentMic => Some(texts::notice_choose_mic()),
            Self::MicBack | Self::Sound(_) => None,
        }
    }

    /// A confirmation (`.is-confirmation`): a check instead of the warning,
    /// no "Hinweis schließen", as it goes by itself.
    fn confirmation(&self) -> bool {
        matches!(self, Self::MicBack)
    }

    /// The row's least height: its highest control; the confirmation keeps
    /// the silent microphone's, so the bar does not jump twice.
    fn row(&self) -> f32 {
        if self.action().is_some() || self.confirmation() {
            NOTICE_ACTION
        } else {
            NOTICE_ROW
        }
    }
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

/// A notice's action button: a small `Button`, its words and 12px padding
/// in a 1px border.
pub(super) fn action_width(ui: &Ui, label: &str) -> f32 {
    let c = Theme::of(ui.ctx()).c;
    Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 26.0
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

/// The notice's words, wrapped beside its icon, its action and the close
/// button in a bar `width` wide. A notice with something to do about it
/// (the silent microphone) reads at the bar's own size and colour
/// (`.voice-session-notice.has-action`).
fn notice_block(ui: &Ui, shown: &Notice, width: f32) -> Block {
    let c = Theme::of(ui.ctx()).c;
    let action = shown
        .action()
        .map_or(0.0, |label| action_width(ui, label) + 8.0);
    let close = if shown.confirmation() {
        0.0
    } else {
        8.0 + NOTICE_ROW
    };
    let room = width - 32.0 - 4.0 - 15.0 - 8.0 - close - action;
    let (style, color) = if shown.action().is_some() || shown.confirmation() {
        (text::UI, c.text)
    } else {
        (text::META, c.muted)
    };
    Block::wrapped(ui, shown.text(), style, color, room.max(40.0))
}

/// What was pressed in the notice's row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NoticePress {
    Action,
    Close,
}

/// `.voice-session-notice`: a row of the bar under its controls, the
/// warning icon (a confirmation's check), the words, the notice's action
/// 12px after them if it has one, and "Hinweis schließen" at the end (not
/// on a confirmation). The words are a status: a
/// screen reader says them when they come.
fn notice(ui: &mut Ui, shown: &Notice, row: Rect) -> Option<NoticePress> {
    let ctx = ui.ctx().clone();
    let c = Theme::of(&ctx).c;
    let text_s = shown.text();
    let block = notice_block(ui, shown, row.width() + 32.0);
    let painter = ui.painter().clone();
    let mid = row.center().y;
    let (icon, tint) = if shown.confirmation() {
        (Icon::Check, c.online_text)
    } else {
        (Icon::Warning, c.warning)
    };
    icons::paint(
        &painter,
        icon,
        pos2(row.left() + 4.0, mid - 7.5),
        15.0,
        tint,
    );
    let tr = Rect::from_min_size(
        pos2(row.left() + 4.0 + 15.0 + 8.0, mid - block.height() / 2.0),
        block.size(),
    );
    block.paint(&painter, tr.min);
    let words = ui.interact(tr, Id::unique("gelabber-call-notice-text"), Sense::hover());
    crate::widgets::announce(&words, egui::Role::Status, text_s);
    let close = Rect::from_min_size(
        pos2(row.right() - NOTICE_ROW, mid - NOTICE_ROW / 2.0),
        Vec2::splat(NOTICE_ROW),
    );
    let mut pressed = None;
    if let Some(label) = shown.action() {
        let width = action_width(ui, label);
        let button = Rect::from_min_size(
            pos2(tr.right() + 12.0, mid - NOTICE_ACTION / 2.0),
            vec2(width, NOTICE_ACTION),
        );
        if ui.put(button, Button::new(label).small()).clicked() {
            pressed = Some(NoticePress::Action);
        }
    }
    if !shown.confirmation()
        && ui
            .add(
                IconButton::new(Icon::Close, texts::dock_dismiss_notice())
                    .size(NOTICE_ROW)
                    .icon_size(14.0)
                    .at(close),
            )
            .clicked()
    {
        pressed = Some(NoticePress::Close);
    }
    pressed
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Plain,
    /// Microphone or headset closed: danger on a 16 % danger fill.
    Off,
    /// Camera on: accent text on the selected fill.
    On,
    /// Push-to-talk held: the speaking colour.
    Talking,
    /// Push-to-talk waiting: the icon dimmed.
    Idle,
    /// No microphone: the text colour, no fill.
    Problem,
    /// Closed for good, as the server allows no speaking (GEL-84): the
    /// closed microphone's colours, and no press.
    Locked,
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

/// Opens the Live menu (the Live key, GEL-256), shown with the call bar.
pub(crate) fn open_live_menu(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(live_menu_id(), true));
}

/// The Live menu is open.
#[cfg(test)]
pub(crate) fn live_menu_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(live_menu_id())).unwrap_or(false)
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

/// The warning dot over the microphone icon's corner (`.voice-control-dot`),
/// ringed in the panel: no microphone, one that sends nothing, or another
/// noise filter than the chosen one. Returns the ring's rect.
fn warning_dot(ui: &Ui, mic: &egui::Response) -> Rect {
    let c = Theme::of(ui.ctx()).c;
    let dot = pos2(mic.rect.left() + 20.0 + 4.0, mic.rect.top() + 6.0 + 4.0);
    ui.painter().circle_filled(dot, 4.0, c.panel);
    ui.painter().circle_filled(dot, 2.5, c.warning);
    Rect::from_center_size(dot, vec2(8.0, 8.0))
}

/// The arrow beside the microphone or the headset (`CallSettingsArrow`,
/// `.voice-control-more`): 24 wide and as high as the button, ending at
/// `*x`, which it moves left by its width and 2px, so the button before it
/// pairs with it. It opens that one's settings (`quick::Panel`); returns
/// its rect.
fn settings_arrow(
    ui: &mut Ui,
    app: &mut AppCtx,
    x: &mut f32,
    cy: f32,
    name: &str,
    panel: quick::Panel,
) -> Rect {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let rect = Rect::from_min_size(pos2(*x - 24.0, cy - 18.0), vec2(24.0, 36.0));
    *x -= 24.0 + 2.0;
    let response = common::click(ui, rect, Id::unique(("gelabber-call-control", name)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let open = crate::widgets::popover::open_at(ui.ctx(), rect);
    if !open {
        Tooltip::new(name).on_hover_or_focus(&response, Side::Above);
    }
    // The arrow that owns the open panel shows it: the hover's fill and
    // the caret turned down (`[aria-expanded="true"]`). Closed, the caret
    // is the bar's full muted colour, not a fainter one (GEL-515).
    let lit = open || response.hovered();
    if lit {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.hover);
    }
    let fg = if lit { c.text } else { c.muted };
    let at = pos2(rect.center().x - 6.0, cy - 6.0);
    if open {
        icons::paint(ui.painter(), Icon::Chevron, at, 12.0, fg);
    } else {
        icons::paint_rotated(ui.painter(), Icon::Chevron, at, 12.0, fg);
    }
    quick::button(ui, app, response, rect, panel);
    rect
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

/// A `.voice-control-compact` button ending at `*x`; moves `*x` left.
/// `title` and `detail` are its tooltip (`Tooltip`), which makes way
/// while the control's own popover is open.
#[allow(clippy::too_many_arguments)]
fn control(
    ui: &mut Ui,
    x: &mut f32,
    cy: f32,
    icon: Icon,
    label: Option<&str>,
    caret: bool,
    tone: Tone,
    name: &str,
    title: &str,
    detail: Option<&str>,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    // "PTT" is a caps badge; "Live" a word.
    let style = if label == Some(texts::controls_ptt_badge()) {
        text::CAPS.tracking(0.04)
    } else {
        text::UI
    };
    let block = label.map(|l| Block::single(ui, l, style, c.text));
    let mut w = 1.0 + 8.0 + 17.0 + 8.0 + 1.0;
    if let Some(b) = &block {
        w += 4.0 + b.width();
    }
    if caret {
        w += 4.0 + 12.0;
    }
    let w = w.max(36.0);
    let rect = Rect::from_min_size(pos2(*x - w, cy - 18.0), vec2(w, 36.0));
    *x -= w + 4.0;
    let id = control_id(name);
    let enabled = tone != Tone::Locked;
    let response = if enabled {
        common::click(ui, rect, id)
    } else {
        ui.interact(rect, id, Sense::hover())
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if !enabled {
        // Why it takes no press, also without the pointer on it.
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_description(title));
    }
    if !crate::widgets::popover::open_at(ui.ctx(), rect) {
        Tooltip::new(title)
            .detail(detail)
            .on_hover_or_focus(&response, Side::Above);
    }
    let hovered = response.hovered();
    let (fill, fg) = match tone {
        Tone::Off | Tone::Locked => (c.danger_bg.gamma_multiply(0.16), c.danger),
        Tone::On => (c.selected, c.accent_text),
        Tone::Talking => (
            if hovered {
                c.hover
            } else {
                Color32::TRANSPARENT
            },
            c.speaking,
        ),
        Tone::Idle if hovered => (c.hover, c.text),
        Tone::Idle => (Color32::TRANSPARENT, c.muted),
        Tone::Problem => (
            if hovered {
                c.hover
            } else {
                Color32::TRANSPARENT
            },
            c.text,
        ),
        Tone::Plain if hovered => (c.hover, c.text),
        Tone::Plain => (Color32::TRANSPARENT, c.muted),
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        corner(theme.radius.sm),
        fill,
        Stroke::NONE,
        StrokeKind::Inside,
    );
    let mut cx = rect.left() + 9.0;
    if block.is_none() && !caret {
        cx = rect.center().x - 8.5;
    }
    let icon_fg = if tone == Tone::Idle {
        fg.gamma_multiply(0.55)
    } else {
        fg
    };
    icons::paint(painter, icon, pos2(cx, cy - 8.5), 17.0, icon_fg);
    cx += 17.0 + 4.0;
    if let Some(b) = &block {
        b.paint_tinted(painter, pos2(cx, cy - b.height() / 2.0), Some(fg));
        cx += b.width() + 4.0;
    }
    if caret {
        icons::paint_rotated(
            painter,
            Icon::Chevron,
            pos2(cx, cy - 6.0),
            12.0,
            fg.gamma_multiply(0.75),
        );
    }
    response
}

/// So wide the bar has room for the whiteboard's button.
const BOARD_FROM: f32 = 560.0;
/// The same beside the wide button of the own Live.
const BOARD_FROM_LIVE: f32 = 640.0;

/// Puts the server's whiteboard on the stage and takes it off again.
fn board_button(ui: &mut Ui, app: &mut AppCtx, x: &mut f32, cy: f32, call: (Uuid, Uuid)) {
    let on_page = super::floating::on_call_page(app.nav.route(), call.1);
    let shown = on_page && super::stage::board_shown(ui.ctx(), call);
    let tone = if shown { Tone::On } else { Tone::Plain };
    let name = gelabber_i18n::whiteboard::title();
    let icon = Icon::Whiteboard;
    let button = control(ui, x, cy, icon, None, false, tone, name, name, None);
    if !button.clicked() {
        return;
    }
    if shown {
        super::stage::show_board(ui.ctx(), call, false);
    } else {
        crate::screens::whiteboard::open(ui.ctx(), app, call.0);
    }
}

/// The connection's state in words and where the call runs (`CallStatus`):
/// the bars once connected (else the state's icon) and the word are one
/// button that opens "Verbindung"; the place under the word is the link
/// back to the channel.
#[allow(clippy::too_many_arguments)]
fn status(
    ui: &mut Ui,
    app: &mut AppCtx,
    head: Rect,
    state: &CallState,
    server: Uuid,
    channel: Uuid,
    channel_name: Option<&str>,
    server_name: Option<&str>,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    let cy = head.center().y;
    let mut x = head.left();
    let (word, color) = match &state.status {
        CallStatus::Connected => (texts::call_connected(), c.text),
        CallStatus::Reconnecting => (texts::call_reconnecting(), mix(c.warning, c.text, 0.3)),
        CallStatus::Failed(_) => (texts::call_lost(), c.danger),
        _ => (texts::call_connecting(), c.muted),
    };
    let channel_name = channel_name.unwrap_or(texts::call_voice_channel());
    let where_ = match server_name {
        Some(s) if !s.is_empty() => format!("{channel_name} · {s}"),
        _ => channel_name.to_owned(),
    };
    let mut link_right = head.right();
    if matches!(state.status, CallStatus::Failed(_)) {
        let label = shared::try_again();
        let width = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 34.0;
        let r = Rect::from_min_size(pos2(head.right() - width, cy - 18.0), vec2(width, 36.0));
        if ui.put(r, Button::new(label)).clicked() {
            session::retry(ui.ctx(), app, server, channel);
        }
        link_right = r.left() - 8.0;
    }
    // The button spans both lines; the link lies over the second.
    let button = Rect::from_min_max(pos2(head.left(), cy - 18.0), pos2(link_right, cy + 18.0));
    // The last sample speaks only for a live connection: otherwise the
    // button says the state it shows.
    let label = match &state.status {
        CallStatus::Connected => state
            .connection
            .as_ref()
            .and_then(super::diagnostics::summary)
            .unwrap_or_else(|| texts::quality_measuring().into()),
        _ => word.to_owned(),
    };
    let response = common::click(ui, button, Id::unique("gelabber-call-quality"));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            texts::quality_show_details(&label),
        )
    });
    if !crate::widgets::popover::open_at(ui.ctx(), button) {
        Tooltip::new(&label).on_hover_or_focus(&response, Side::Above);
    }
    connection_popover(ui, app, &response, state);
    match &state.status {
        CallStatus::Connected => {
            let bars = Rect::from_min_size(pos2(x, cy - 18.0), Vec2::splat(36.0));
            let level = state.quality.min(4);
            if response.hovered() {
                painter.rect_filled(bars, corner(theme.radius.sm), c.hover);
            }
            let tone = match level {
                4 | 3 => c.text,
                2 => c.warning,
                1 => c.danger,
                _ => c.muted,
            };
            let bottom = bars.top() + 11.0 + 14.0;
            let mut bx = bars.center().x - 9.0;
            for (i, h) in [4.0, 7.0, 10.0, 13.0].iter().enumerate() {
                let lit = (i as u8) < level;
                let r = Rect::from_min_max(pos2(bx, bottom - h), pos2(bx + 3.0, bottom));
                painter.rect_filled(
                    r,
                    corner(1.0),
                    if lit { tone } else { tone.gamma_multiply(0.28) },
                );
                bx += 5.0;
            }
            x = bars.right() + 8.0;
        }
        CallStatus::Failed(_) => {
            icons::paint(
                &painter,
                Icon::Warning,
                pos2(x + 2.0, cy - 8.0),
                16.0,
                c.danger,
            );
            x += 2.0 + 16.0 + 8.0;
        }
        other => {
            let tone = if *other == CallStatus::Reconnecting {
                c.warning
            } else {
                c.muted
            };
            let pulses =
                *other == CallStatus::Connecting && !crate::theme::motion::reduced(ui.ctx());
            let alpha = if pulses {
                let t = ui.input(|i| i.time) as f32;
                crate::widgets::motion::keep_moving(ui.ctx());
                let phase = (t / 1.2).fract();
                let k = if phase < 0.5 {
                    phase * 2.0
                } else {
                    2.0 - phase * 2.0
                };
                1.0 - 0.65 * k
            } else {
                1.0
            };
            icons::paint(
                &painter,
                Icon::Signal,
                pos2(x + 2.0, cy - 8.0),
                16.0,
                tone.gamma_multiply(alpha),
            );
            x += 2.0 + 16.0 + 8.0;
        }
    }
    let style = TextStyle::new(12.0, 600.0, 1.3);
    let small = TextStyle::new(12.0, 400.0, 1.3);
    let max = (link_right - x).max(10.0);
    let strong = line(ui, word, style, color, max);
    // The grid's two rows share the bars' 36px once connected (18 each),
    // else they are the lines' own 15.6.
    let half = if state.status == CallStatus::Connected {
        18.0
    } else {
        15.6
    };
    let top = cy - half / 2.0 - 15.6 / 2.0;
    let under = cy + half / 2.0 - 15.6 / 2.0;
    strong.paint(&painter, pos2(x, top));
    // From just under the middle: the button's centre stays its own.
    let link = Rect::from_min_size(pos2(x, (cy + 1.0).max(under)), vec2(max, 14.6));
    let response = common::click(ui, link, Id::unique("gelabber-call-link"));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Link, true, format!("{word}: {where_}"))
    });
    let hover = response.hovered();
    let place = line(
        ui,
        &where_,
        small,
        if hover { c.text } else { c.muted },
        max,
    );
    place.paint(&painter, pos2(x, under));
    if hover {
        let y = under + small.baseline() + 1.5;
        painter.hline(x..=x + place.width(), y, Stroke::new(1.0, c.text));
    }
    if response.clicked() {
        app.nav.navigate_route(&Route::of_call(server, channel));
    }
}

/// "Verbindung" (`ConnectionDetails`, 340 wide, over the status): the
/// compact status, what goes out and comes in, the way
/// to the settings and to the diagnostics.
fn connection_popover(ui: &mut Ui, app: &mut AppCtx, button: &egui::Response, state: &CallState) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("gelabber-call-connection-open");
    let mut open = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if button.clicked() {
        open = !open;
        ctx.data_mut(|d| d.insert_temp(id, open));
        return;
    }
    if !open {
        return;
    }
    let pings = app.call.diagnostics().pings(30);
    let measuring = super::diagnostics::measuring(state);
    let mut show = None;
    let shown = Popover::new("call-connection", button.rect)
        .padding(8.0)
        .min_width(340.0)
        .show(&ctx, |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let width = 340.0 - 18.0;
            super::diagnostics::status(
                ui,
                state.connection.as_ref(),
                measuring,
                &pings,
                true,
                width,
            );
            ui.add_space(12.0);
            let top = ui.cursor().min;
            hairline_h(ui.painter(), &theme, top.x..=top.x + width, top.y);
            ui.add_space(1.0);
            let rate = |bps: Option<f64>| {
                bps.map_or("–".to_owned(), |b| {
                    gelabber_call::diagnostics::format_bps(Some(b))
                })
            };
            let conn = state.connection.clone().unwrap_or_default();
            for (arrow, label, value) in [
                ("↑", texts::quality_sending(), rate(conn.sent_bps)),
                ("↓", texts::quality_receiving(), rate(conn.received_bps)),
            ] {
                // The popover's own 16px text, not the body's.
                let style = TextStyle::new(16.0, 400.0, 1.5);
                let (row, _) =
                    ui.allocate_exact_size(vec2(width, 7.0 + 24.0 + 7.0), Sense::hover());
                let a = Block::single(ui, arrow, style, c.accent_text);
                // `.connection-dir`: 1ch wide, the width of a "0".
                let ch = Block::single(ui, "0", style, c.accent_text).width();
                let l = Block::single(ui, label, style, c.subtle);
                let v = Block::single(ui, &value, style.weight(500.0), c.text);
                paint_mid(ui.painter(), &a, row.left(), row.center().y);
                paint_mid(ui.painter(), &l, row.left() + ch + 8.0, row.center().y);
                paint_mid(ui.painter(), &v, row.right() - v.width(), row.center().y);
                hairline_h(ui.painter(), &theme, row.x_range(), row.bottom());
                ui.add_space(1.0);
            }
            // The call's volumes are the headset arrow's alone (GEL-515,
            // F20).
            ui.add_space(14.0);
            let top = ui.cursor().min;
            let w1 = Block::single(
                ui,
                texts::quality_settings(),
                text::UI.weight(600.0),
                c.text,
            )
            .width()
                + 26.0;
            let a = Rect::from_min_size(top, vec2(w1, 32.0));
            if ui
                .put(a, Button::new(texts::quality_settings()).small().ghost())
                .clicked()
            {
                show = Some(crate::screens::settings::MediaTarget::Audio);
            }
            let w2 = Block::single(
                ui,
                texts::quality_all_details(),
                text::UI.weight(600.0),
                c.text,
            )
            .width()
                + 26.0;
            let b = Rect::from_min_size(pos2(top.x + width - w2, top.y), vec2(w2, 32.0));
            let details = ui.put(b, Button::new(texts::quality_all_details()).small());
            // Focus starts on the way to the details.
            crate::widgets::popover::autofocus(&details);
            if details.clicked() {
                show = Some(crate::screens::settings::MediaTarget::Diagnostics);
            }
        });
    if let Some(target) = show {
        crate::screens::settings::open_media(&ctx, target);
    }
    if shown.is_none() || show.is_some() {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}

fn mic_problem_id() -> Id {
    Id::unique("gelabber-mic-problem-open")
}

/// The popover of `MicProblem` (`.voice-mic-problem`, at most 320 wide):
/// why, "Erneut versuchen" and "Mikrofon wählen", which opens the
/// microphone's settings at its `arrow`, as the silent microphone's notice
/// does (GEL-515).
fn mic_problem(ui: &mut Ui, app: &mut AppCtx, button: &egui::Response, arrow: Rect, denied: bool) {
    let ctx = ui.ctx().clone();
    let mut open = ctx
        .data(|d| d.get_temp::<bool>(mic_problem_id()))
        .unwrap_or(false);
    if button.clicked() {
        open = !open;
        ctx.data_mut(|d| d.insert_temp(mic_problem_id(), open));
        return;
    }
    if !open {
        return;
    }
    let mut retry = false;
    let mut choose = false;
    let shown = Popover::new("mic-problem", button.rect)
        .padding(8.0)
        .show(&ctx, |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let text_s = mic_problem_text(denied);
            let width = 320.0 - 18.0;
            let p = Block::wrapped(ui, text_s, text::BODY, c.text, width);
            let (r, response) = ui.allocate_exact_size(vec2(p.width(), p.height()), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text_s));
            p.paint(ui.painter(), r.min);
            ui.add_space(12.0);
            let top = ui.cursor().min;
            let w1 = Block::single(ui, shared::try_again(), text::UI.weight(600.0), c.text).width()
                + 26.0;
            let a = Rect::from_min_size(top, vec2(w1, 32.0));
            if ui
                .put(a, Button::new(shared::try_again()).small())
                .clicked()
            {
                retry = true;
            }
            let w2 = Block::single(ui, texts::mic_choose(), text::UI.weight(600.0), c.text).width()
                + 26.0;
            let b = Rect::from_min_size(pos2(a.right() + 8.0, top.y), vec2(w2, 32.0));
            if ui
                .put(b, Button::new(texts::mic_choose()).small().ghost())
                .clicked()
            {
                choose = true;
            }
        });
    if retry {
        app.call.retry_microphone();
    }
    if choose {
        quick::open_at(&ctx, arrow);
    }
    if shown.is_none() || retry || choose {
        ctx.data_mut(|d| d.insert_temp(mic_problem_id(), false));
    }
}

/// Why there is no microphone, as the desktop app says it.
pub fn mic_problem_text(denied: bool) -> &'static str {
    if denied {
        texts::mic_blocked_system()
    } else {
        texts::mic_not_found()
    }
}

fn live_menu_id() -> Id {
    Id::unique("gelabber-live-menu-open")
}

/// Why going live is not on offer now, if it is not (`liveUnavailable`):
/// the right is missing, or it came after the seat was taken (GEL-234).
fn live_unavailable(can_live: bool, seat: LiveSeat) -> Option<&'static str> {
    if !can_live {
        return Some(texts::live_not_allowed());
    }
    match seat {
        LiveSeat::Ready => None,
        LiveSeat::Outdated => Some(texts::live_rejoin_needed()),
        LiveSeat::Renewing => Some(texts::live_rejoining()),
    }
}

/// The "Live gehen" menu (`LiveMenuItems`), above the button's end.
fn live_menu(
    ui: &mut Ui,
    app: &mut AppCtx,
    button: &egui::Response,
    state: &CallState,
    can_live: bool,
) {
    let ctx = ui.ctx().clone();
    let id = live_menu_id();
    let mut open = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if button.clicked() {
        open = !open;
        ctx.data_mut(|d| d.insert_temp(id, open));
        return;
    }
    if !open {
        return;
    }
    let mut p = prefs::get(&ctx);
    let sound = sound_on(&p.source_audio_share);
    let reason = live_unavailable(can_live, state.live_seat);
    let shown = Popover::new("live-menu", button.rect)
        .padding(8.0)
        .align_end()
        .min_width(320.0)
        .show(&ctx, |ui| {
            let theme = Theme::of(ui.ctx());
            ui.set_width(320.0 - 18.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut done = false;
            let go_live = menu_row(
                ui,
                Icon::Live,
                texts::live_go_live(),
                Some(reason.unwrap_or(texts::live_hint())),
                reason.is_some(),
            );
            if go_live.clicked() && reason.is_none() {
                app.call.start_live(sound);
                done = true;
            }
            if can_live
                && state.live_seat == LiveSeat::Outdated
                && menu_row(
                    ui,
                    Icon::Speaker,
                    texts::live_rejoin(),
                    Some(texts::live_rejoin_hint()),
                    false,
                )
                .clicked()
            {
                go_live.request_focus();
                app.call.renew_live_seat();
            }
            ui.add_space(4.0);
            let top = ui.cursor().min;
            hairline_h(ui.painter(), &theme, top.x..=top.x + 320.0 - 18.0, top.y);
            ui.add_space(1.0 + 4.0);
            // "Text scharf halten", "Vorschaubild zeigen" and "Ton
            // mitsenden" with their switch tracks.
            sharp_switch(ui, &mut p, 320.0 - 18.0, 27.0);
            preview_switch(ui, &mut p, 320.0 - 18.0, 27.0);
            sound_switch(ui, &mut p, 320.0 - 18.0, 27.0);
            sound_app::entry(ui, app.call, &mut p, false, 320.0 - 18.0, 27.0);
            quality(ui, app.call, &mut p, 320.0 - 18.0, None);
            done
        });
    if prefs::get(&ctx) != p {
        prefs::update(&ctx, |q| *q = p.clone());
    }
    match shown {
        Some(false) => {}
        _ => {
            ctx.data_mut(|d| d.insert_temp(id, false));
        }
    }
}

fn quality(
    ui: &mut Ui,
    call: &Call,
    p: &mut prefs::Prefs,
    width: f32,
    sends: Option<(VideoKey, usize)>,
) {
    super::tile::menu_title(ui, settings_texts::media_quality_label(), width);
    let rect = Rect::from_min_size(
        ui.cursor().min + vec2(6.0, 0.0),
        vec2(width - 12.0, f32::INFINITY),
    );
    let used = controls::place(ui, UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Some((key, watchers)) = sends {
            picture_stats::sending(ui, call, key, watchers, width - 12.0);
            ui.add_space(8.0);
        }
        crate::screens::settings::media::live_quality(ui, call, p);
        ui.min_rect()
    });
    ui.allocate_exact_size(vec2(width, used.height() + 6.0), Sense::hover());
}

/// "Text scharf halten" (`KeepSharpSwitch`, GEL-26): a Live lowers its
/// frame rate before its resolution; it applies at once.
fn sharp_switch(ui: &mut Ui, p: &mut prefs::Prefs, width: f32, indent: f32) {
    let sharp = p.screen_mode == "sharp";
    let hint = if sharp {
        texts::live_keep_sharp_on()
    } else {
        texts::live_keep_sharp_off()
    };
    if switch_entry(
        ui,
        texts::live_keep_sharp(),
        Some(hint),
        sharp,
        width,
        indent,
    ) {
        p.screen_mode = if sharp { "smooth" } else { "sharp" }.into();
    }
}

/// "Vorschaubild zeigen" (`PreviewSwitch`, GEL-222): whether members see a
/// picture of the own Live before they join.
fn preview_switch(ui: &mut Ui, p: &mut prefs::Prefs, width: f32, indent: f32) {
    let (label, hint) = (texts::live_preview(), texts::live_preview_hint());
    if switch_entry(ui, label, Some(hint), p.live_preview, width, indent) {
        p.live_preview = !p.live_preview;
    }
}

/// "Ton mitsenden" (`ShareSoundSwitch`): the title and the switch track at
/// the end; where the sound comes from is the entry under it. `indent` is
/// where the words start (after the menu's icon column, or 10 without one).
fn sound_switch(ui: &mut Ui, p: &mut prefs::Prefs, width: f32, indent: f32) {
    let sound = sound_on(&p.source_audio_share);
    if switch_entry(ui, texts::live_share_sound(), None, sound, width, indent) {
        p.source_audio_share = if sound { "off" } else { "on" }.into();
    }
}

/// A menu entry with a title, maybe a hint, and a switch track at the end;
/// true when it was clicked.
pub(super) fn switch_entry(
    ui: &mut Ui,
    label: &str,
    hint: Option<&str>,
    on: bool,
    width: f32,
    indent: f32,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let title = Block::single(ui, label, text::UI, c.text);
    let room = width - 10.0 - indent - 10.0 - 32.0;
    let small = hint.map(|h| Block::wrapped(ui, h, text::META, c.muted, room));
    let words = title.height() + small.as_ref().map_or(0.0, |b| 2.0 + b.height());
    let h = (16.0 + words).max(36.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    crate::widgets::popover::focus_first(&response);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let tx = rect.left() + 10.0 + indent;
    let ty = rect.center().y - words / 2.0;
    title.paint(ui.painter(), pos2(tx, ty));
    if let Some(small) = small {
        small.paint(ui.painter(), pos2(tx, ty + title.height() + 2.0));
    }
    let track = Rect::from_min_size(
        pos2(rect.right() - 10.0 - 32.0, rect.center().y - 9.0),
        vec2(32.0, 18.0),
    );
    let (fill, border, knob) = if on {
        (c.accent, c.accent, c.accent_ink)
    } else {
        (c.surface, c.border_strong, c.muted)
    };
    ui.painter().rect(
        track,
        corner(9.0),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let kx = track.left() + 1.0 + 2.0 + if on { 14.0 } else { 0.0 };
    ui.painter()
        .circle_filled(pos2(kx + 6.0, track.top() + 1.0 + 2.0 + 6.0), 6.0, knob);
    response.clicked()
}

/// The id of the bar's control called `name`.
fn control_id(name: &str) -> Id {
    Id::unique(("gelabber-call-control", name))
}

/// Tests hand the bar the room, which the offline client cannot load.
#[cfg(test)]
pub(super) fn test_room_id() -> Id {
    Id::unique("gelabber-call-bar-test-room")
}

fn own_live_id() -> Id {
    Id::unique("gelabber-own-live-open")
}

/// The Live button while live, ending at `*x`: the Live icon, "Live"
/// (not narrow), after a divider the eye and how many watch, the caret, on
/// the Live pill. Still named "Live gehen"; a press lists who watches, with
/// "Live beenden", "Quelle wechseln" and "Ton mitsenden" (`top-end`).
fn own_live(
    ui: &mut Ui,
    app: &mut AppCtx,
    x: &mut f32,
    cy: f32,
    narrow: bool,
    server: Uuid,
    channel: Uuid,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let ctx = ui.ctx().clone();
    let room = session::room(app, server, channel);
    #[cfg(test)]
    let room = room.or_else(|| ctx.data(|d| d.get_temp::<session::Room>(test_room_id())));
    let me = room.as_ref().and_then(|r| r.me);
    let count = match (&room, me) {
        (Some(room), Some(me)) => super::watchers::count(room, me),
        _ => 0,
    };
    let word = (!narrow).then(|| Block::single(ui, texts::live_badge(), text::UI, c.on_live));
    let number = Block::single(
        ui,
        &gelabber_i18n::intl::count(count as u64),
        text::UI.weight(600.0),
        c.on_live,
    );
    // `.voice-control-watchers`: padding-left 7 after its divider, gap 4.
    let watchers_w = 1.0 + 7.0 + 15.0 + 4.0 + number.width();
    let mut w = 1.0 + 8.0 + 17.0 + 4.0 + watchers_w + 4.0 + 12.0 + 8.0 + 1.0;
    if let Some(b) = &word {
        w += b.width() + 4.0;
    }
    let rect = Rect::from_min_size(pos2(*x - w, cy - 18.0), vec2(w, 36.0));
    *x -= w + 4.0;
    let response = common::click(ui, rect, control_id(texts::live_go_live()));
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, true, texts::live_go_live())
    });
    let open = ctx
        .data(|d| d.get_temp::<bool>(own_live_id()))
        .unwrap_or(false);
    if !open {
        let tip = texts::live_you_are_live_watchers(&super::watchers::title(count));
        Tooltip::new(&tip).on_hover_or_focus(&response, Side::Above);
    }
    let painter = ui.painter().clone();
    painter.rect_filled(rect, corner(theme.radius.sm), c.live);
    let mut cx = rect.left() + 9.0;
    icons::paint(&painter, Icon::Live, pos2(cx, cy - 8.5), 17.0, c.on_live);
    cx += 17.0 + 4.0;
    if let Some(b) = &word {
        paint_mid(&painter, b, cx, cy);
        cx += b.width() + 4.0;
    }
    let divider = mix(c.live, c.on_live, 0.4);
    painter.vline(cx + 0.5, (cy - 9.0)..=(cy + 9.0), Stroke::new(1.0, divider));
    cx += 1.0 + 7.0;
    icons::paint(&painter, Icon::Eye, pos2(cx, cy - 7.5), 15.0, c.on_live);
    cx += 15.0 + 4.0;
    paint_mid(&painter, &number, cx, cy);
    cx += number.width() + 4.0;
    icons::paint_rotated(
        &painter,
        Icon::Chevron,
        pos2(cx, cy - 6.0),
        12.0,
        c.on_live.gamma_multiply(0.75),
    );
    if response.clicked() {
        ctx.data_mut(|d| d.insert_temp(own_live_id(), !open));
        return;
    }
    let (Some(room), Some(me), true) = (room, me, open) else {
        return;
    };
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    let call = app.call.clone();
    // Not while the first picker is still open.
    let source_runs = call.with_state(|s| {
        s.participants
            .iter()
            .any(|p| p.user == me && p.live.is_some())
    });
    let mut extra = |ui: &mut Ui| {
        let label = texts::live_switch_source();
        let width = 272.0 - 18.0;
        let switch =
            source_runs && super::watchers::action(ui, Icon::Screen, label, c.text, c.muted, width);
        if switch {
            call.switch_live_source();
        }
        sharp_switch(ui, &mut p, width, 0.0);
        preview_switch(ui, &mut p, width, 0.0);
        sound_switch(ui, &mut p, width, 0.0);
        sound_app::entry(ui, &call, &mut p, source_runs, width, 0.0);
        quality(ui, &call, &mut p, width, Some((VideoKey::live(me), count)));
        switch
    };
    let shown = super::watchers::list(ui, app, &room, me, rect, true, Some(&mut extra));
    if p != before {
        prefs::update(&ctx, |q| *q = p.clone());
    }
    if !matches!(shown, Some(false)) {
        ctx.data_mut(|d| d.insert_temp(own_live_id(), false));
    }
}

/// `sharesSourceAudio` in the desktop app, whose capture leaves itself out.
fn sound_on(share: &str) -> bool {
    share != "off"
}

/// A `.voice-menu-item`: icon, title and hint.
fn menu_row(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    hint: Option<&str>,
    disabled: bool,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width().max(320.0 - 18.0);
    let tone = if disabled { c.subtle } else { c.text };
    let icon_tone = if disabled { c.subtle } else { c.muted };
    let t = Block::single(ui, title, text::UI, tone);
    let h_block = hint.map(|h| Block::wrapped(ui, h, text::META, c.muted, width - 20.0 - 27.0));
    let content = t.height() + h_block.as_ref().map_or(0.0, |b| 2.0 + b.height());
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, (content + 16.0).max(36.0)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, !disabled, title));
    if let Some(hint) = hint {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(hint));
    }
    crate::widgets::popover::focus_first(&response);
    // `:focus-visible` gives an entry the hover fill.
    let keyed = response.has_focus() && crate::widgets::keyboard_focus(ui.ctx());
    if (response.hovered() || keyed) && !disabled {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    icons::paint(
        ui.painter(),
        icon,
        pos2(rect.left() + 10.0, rect.top() + 8.0 + 1.0),
        17.0,
        icon_tone,
    );
    t.paint(
        ui.painter(),
        pos2(rect.left() + 10.0 + 27.0, rect.top() + 8.0),
    );
    if let Some(b) = h_block {
        b.paint(
            ui.painter(),
            pos2(
                rect.left() + 10.0 + 27.0,
                rect.top() + 8.0 + t.height() + 2.0,
            ),
        );
    }
    response
}

/// "Im Anruf": everyone with their volume, above the avatars.
fn people_popover(ui: &mut Ui, app: &mut AppCtx, button: &egui::Response, list: &[InCall]) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("gelabber-call-people-open");
    let mut open = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if button.clicked() {
        open = !open;
        ctx.data_mut(|d| d.insert_temp(id, open));
        return;
    }
    if !open {
        return;
    }
    let call = app.call.clone();
    let shown = Popover::new("call-people", button.rect)
        .padding(8.0)
        .min_width(260.0 + 8.0 + 18.0)
        .show(&ctx, |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            let width = 260.0;
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(4.0);
            for (i, p) in list.iter().enumerate() {
                if i > 0 {
                    ui.add_space(14.0);
                }
                let (row, _) = ui.allocate_exact_size(vec2(width + 8.0, 32.0), Sense::hover());
                let avatar =
                    Rect::from_min_size(pos2(row.left() + 4.0, row.top()), Vec2::splat(32.0));
                look::avatar(
                    ui,
                    app.images,
                    avatar,
                    Some(p.id),
                    &p.account,
                    p.url.as_deref(),
                    12.0,
                    c.elevated,
                    None,
                    p.speaking,
                );
                let name = if p.me {
                    texts::people_you(&p.name)
                } else {
                    p.name.clone()
                };
                let n = line(
                    ui,
                    &name,
                    text::UI.weight(600.0),
                    c.text,
                    width - 32.0 - 16.0,
                );
                paint_mid(ui.painter(), &n, avatar.right() + 8.0, row.center().y);
                if list.len() > 1 {
                    ui.add_space(6.0);
                }
                if !p.me {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(
                        Rect::from_min_size(ui.cursor().min + vec2(4.0, 0.0), vec2(width, 200.0)),
                    ));
                    volume::control(&mut child, &call, p.id);
                    let used = child.min_rect().height();
                    ui.allocate_exact_size(vec2(width, used), Sense::hover());
                }
            }
            ui.add_space(4.0);
        });
    if shown.is_none() {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}
