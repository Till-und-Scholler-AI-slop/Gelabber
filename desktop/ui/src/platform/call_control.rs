//! The call's controls from outside the call bar's buttons (GEL-245,
//! GEL-256): the tray's menu, the window's shortcuts and the global ones
//! (`platform::ptt`). They do what the call bar's buttons do, lock as
//! those do, and also work while the window is hidden.

use egui::Context;
use gelabber_call::{Call, CallState, MicStatus};

use crate::screens::settings::prefs;
use crate::screens::voice::call_bar::{self, PttSource};
use crate::screens::voice::session;

/// The call's actions that take a key (GEL-256), in the order of the
/// settings' rows and the shortcut overview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallAction {
    /// Held: the microphone sends while the key is down.
    PushToTalk,
    /// Mute on or off.
    Mute,
    /// Deafen on or off.
    Deafen,
    /// The camera on or off.
    Camera,
    /// Ends the own Live, or opens the Live menu; never starts sharing.
    Live,
    Leave,
    /// Voice activity or push-to-talk.
    VoiceInput,
}

impl CallAction {
    pub const ALL: [Self; 7] = [
        Self::PushToTalk,
        Self::Mute,
        Self::Deafen,
        Self::Camera,
        Self::Live,
        Self::Leave,
        Self::VoiceInput,
    ];

    /// The key under `shortcuts` in settings.json (the web's `Action`).
    pub fn id(self) -> &'static str {
        match self {
            Self::PushToTalk => "pushToTalk",
            Self::Mute => "mute",
            Self::Deafen => "deafen",
            Self::Camera => "camera",
            Self::Live => "live",
            Self::Leave => "leave",
            Self::VoiceInput => "voiceInput",
        }
    }

    /// The shortcut's id in the GlobalShortcuts portal, and Hyprland's
    /// `gelabber:<id>`; `push-to-talk` as before GEL-256.
    pub fn portal_id(self) -> &'static str {
        match self {
            Self::PushToTalk => "push-to-talk",
            Self::Mute => "mute",
            Self::Deafen => "deafen",
            Self::Camera => "camera",
            Self::Live => "live",
            Self::Leave => "leave",
            Self::VoiceInput => "voice-input",
        }
    }

    /// The action's name in the settings (Settings › Tastenkürzel).
    pub fn label(self) -> &'static str {
        use gelabber_i18n::settings as texts;
        match self {
            Self::PushToTalk => texts::shortcuts_push_to_talk(),
            Self::Mute => texts::shortcuts_mute(),
            Self::Deafen => texts::shortcuts_deafen(),
            Self::Camera => texts::shortcuts_camera(),
            Self::Live => texts::shortcuts_live(),
            Self::Leave => texts::shortcuts_leave(),
            Self::VoiceInput => texts::shortcuts_voice_input(),
        }
    }

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

/// Where a press comes from: the window (its keys) or outside it (the
/// tray, a global shortcut), where the window may be hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Window,
    Outside,
}

/// What is left to the caller after [`run`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum After {
    Done,
    /// The Live menu was opened from outside: the window comes up for it,
    /// or asks for attention where it may not.
    ShowWindow,
}

/// The running call, as its controls show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InCall {
    pub channel: String,
    pub mic: Control,
    pub headset: Control,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    On,
    Off,
    /// Closed, and no press opens it.
    Locked(Lock),
}

/// Why a control is locked, in the call bar's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    Moderator,
    /// The account may not speak in the call's channel.
    NoSpeak,
    MicTest,
    NoMic,
}

impl InCall {
    /// `None` outside a call; `channel_name` unknown, "Sprachkanal" as the
    /// call bar says.
    pub fn of(state: &CallState, channel_name: Option<String>) -> Option<Self> {
        session::joined(state)?;
        let mic = if state.moderator_muted {
            Control::Locked(Lock::Moderator)
        } else if !state.rights.speak {
            Control::Locked(Lock::NoSpeak)
        } else if state.test_muted {
            Control::Locked(Lock::MicTest)
        } else if matches!(state.mic, MicStatus::Unavailable | MicStatus::Denied) {
            Control::Locked(Lock::NoMic)
        } else if state.muted || state.deafened {
            Control::Off
        } else {
            Control::On
        };
        let headset = if state.moderator_deafened {
            Control::Locked(Lock::Moderator)
        } else if state.deafened {
            Control::Off
        } else {
            Control::On
        };
        Some(Self {
            channel: channel_name
                .unwrap_or_else(|| gelabber_i18n::voice::call_voice_channel().to_owned()),
            mic,
            headset,
        })
    }
}

/// A press (`down`) or release of `action`'s key or entry, as the call
/// bar's button would take it: nothing outside a call or on a locked
/// control. Only push-to-talk minds the release; a held key's repeats are
/// the caller's to drop.
pub fn run(ctx: &Context, call: &Call, action: CallAction, origin: Origin, down: bool) -> After {
    if action == CallAction::PushToTalk {
        let source = match origin {
            Origin::Window => PttSource::Window,
            Origin::Outside => PttSource::Hook,
        };
        // A release always goes through: a key let go after the call
        // ended must not hold the next one open.
        if !down || call.with_state(|s| session::joined(s).is_some()) {
            call_bar::push_to_talk_from(ctx, call, source, down);
        }
        return After::Done;
    }
    if !down {
        return After::Done;
    }
    let state = call.state();
    let Some(now) = InCall::of(&state, None) else {
        return After::Done;
    };
    match action {
        CallAction::PushToTalk => {}
        CallAction::Mute => match now.mic {
            Control::On => call.set_muted(true),
            Control::Off => call.set_muted(false),
            Control::Locked(_) => {}
        },
        CallAction::Deafen => match now.headset {
            Control::On => call.set_deafened(true),
            Control::Off => call.set_deafened(false),
            Control::Locked(_) => {}
        },
        // The call plays the camera's sound. From outside, no question
        // about the picture first: the window may be hidden.
        CallAction::Camera if state.rights.camera => match origin {
            Origin::Window => crate::screens::voice::camera_preview::press(ctx, call),
            Origin::Outside => call.set_camera(!state.camera),
        },
        CallAction::Camera => {}
        // The own Live ends at once; else the Live menu opens, not under a
        // dialog, and never starts sharing by itself.
        CallAction::Live if state.live => call.stop_live(),
        CallAction::Live if origin == Origin::Window => {
            if !crate::screens::voice::page::dialog_over(ctx) {
                call_bar::open_live_menu(ctx);
            }
        }
        CallAction::Live => {
            call_bar::open_live_menu(ctx);
            return After::ShowWindow;
        }
        CallAction::Leave => call.leave(),
        // Not where the call's server allows push-to-talk only (GEL-84).
        CallAction::VoiceInput if state.rights.voice_activity => {
            prefs::update(ctx, |p| {
                p.voice_input = if p.voice_input == "ptt" {
                    "activity"
                } else {
                    "ptt"
                }
                .into();
            });
            // At once: the window that keeps the call in step may be hidden.
            call.set_settings(crate::screens::voice::sync::settings(&prefs::get(ctx)));
        }
        CallAction::VoiceInput => {}
    }
    After::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use gelabber_call::CallStatus;
    use gelabber_client::{Client, VoiceRights};
    use uuid::Uuid;

    fn joined() -> CallState {
        CallState {
            status: CallStatus::Connected,
            server: Some(Uuid::from_u128(0xa0)),
            channel: Some(Uuid::from_u128(0xb1)),
            ..CallState::default()
        }
    }

    fn mic(state: CallState) -> Control {
        InCall::of(&state, None).unwrap().mic
    }

    #[test]
    fn outside_a_call_there_is_nothing_to_control() {
        assert_eq!(InCall::of(&CallState::default(), Some("x".into())), None);
    }

    #[test]
    fn the_microphone_locks_for_the_first_reason_the_call_bar_names() {
        let mut state = joined();
        assert_eq!(mic(state.clone()), Control::On);
        state.deafened = true;
        assert_eq!(mic(state.clone()), Control::Off, "deafened closes it");
        state.mic = MicStatus::Denied;
        assert_eq!(mic(state.clone()), Control::Locked(Lock::NoMic));
        state.test_muted = true;
        assert_eq!(mic(state.clone()), Control::Locked(Lock::MicTest));
        state.rights = VoiceRights {
            speak: false,
            ..VoiceRights::ALL
        };
        assert_eq!(mic(state.clone()), Control::Locked(Lock::NoSpeak));
        state.moderator_muted = true;
        assert_eq!(mic(state), Control::Locked(Lock::Moderator));
    }

    #[test]
    fn the_headset_locks_only_for_a_moderator() {
        let mut state = joined();
        state.deafened = true;
        let call = InCall::of(&state, Some("Plauderecke".into())).unwrap();
        assert_eq!(call.headset, Control::Off);
        assert_eq!(call.channel, "Plauderecke");
        state.moderator_deafened = true;
        assert_eq!(
            InCall::of(&state, None).unwrap().headset,
            Control::Locked(Lock::Moderator)
        );
        assert_eq!(InCall::of(&state, None).unwrap().channel, "Sprachkanal");
    }

    fn press(call: &Call, action: CallAction) {
        let ctx = Context::default();
        let _ = run(&ctx, call, action, Origin::Outside, true);
    }

    #[test]
    fn actions_toggle_and_leave_locked_controls_alone() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        press(&call, CallAction::Leave);
        press(&call, CallAction::Mute);
        assert_eq!(call.leaves(), 0, "no call to leave");
        assert!(call.mute_presses().is_empty());

        call.set_state(joined());
        press(&call, CallAction::Mute);
        press(&call, CallAction::Deafen);
        assert_eq!(call.mute_presses(), [true]);
        assert_eq!(call.deafen_presses(), [true]);
        call.set_state(CallState {
            muted: true,
            deafened: true,
            ..joined()
        });
        press(&call, CallAction::Mute);
        press(&call, CallAction::Deafen);
        assert_eq!(call.mute_presses(), [true, false]);
        assert_eq!(call.deafen_presses(), [true, false]);

        // Listening only: the call bar's microphone has no press either.
        call.set_state(CallState {
            rights: VoiceRights {
                speak: false,
                ..VoiceRights::ALL
            },
            ..joined()
        });
        press(&call, CallAction::Mute);
        assert_eq!(call.mute_presses(), [true, false]);

        press(&call, CallAction::Leave);
        assert_eq!(call.leaves(), 1);
    }

    /// GEL-256: from outside the window the camera switches without the
    /// question about the picture, the Live key ends a running Live or
    /// opens the menu (never sharing by itself), and the voice input
    /// switches, but not where the server allows push-to-talk only.
    #[test]
    fn camera_live_and_voice_input_do_what_their_buttons_do() {
        let _config = crate::platform::paths::testing::TempConfig::new("call-control-actions");
        let ctx = Context::default();
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        let run = |action, origin| run(&ctx, &call, action, origin, true);
        assert_eq!(
            run(CallAction::Live, Origin::Outside),
            After::Done,
            "no call"
        );
        call.set_state(joined());
        assert_eq!(run(CallAction::Camera, Origin::Outside), After::Done);
        assert_eq!(call.camera_presses(), [true]);
        assert_eq!(run(CallAction::Live, Origin::Outside), After::ShowWindow);
        assert!(call_bar::live_menu_open(&ctx));
        assert_eq!((call.live_starts(), call.live_stops()), (0, 0));
        call.set_state(CallState {
            live: true,
            ..joined()
        });
        assert_eq!(run(CallAction::Live, Origin::Outside), After::Done);
        assert_eq!(call.live_stops(), 1);
        assert_eq!(run(CallAction::VoiceInput, Origin::Window), After::Done);
        assert_eq!(prefs::get(&ctx).voice_input, "ptt");
        assert!(call.settings().push_to_talk, "the call follows at once");
        let _ = run(CallAction::VoiceInput, Origin::Outside);
        assert_eq!(prefs::get(&ctx).voice_input, "activity");
        call.set_state(CallState {
            rights: VoiceRights {
                voice_activity: false,
                ..VoiceRights::ALL
            },
            ..joined()
        });
        let _ = run(CallAction::VoiceInput, Origin::Outside);
        assert_eq!(prefs::get(&ctx).voice_input, "activity");
    }
}
