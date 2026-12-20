//! The call's controls from outside the window (GEL-245): the tray's menu
//! now, global shortcuts later. They lock as the call bar's do.

use gelabber_call::{Call, CallState, MicStatus};

use crate::screens::voice::session;

/// What the call bar's mute, deafen and leave buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallAction {
    /// Mute on or off.
    Mute,
    /// Deafen on or off.
    Deafen,
    Leave,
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

/// Does `action` as the call bar would; nothing outside a call or on a
/// locked control.
pub fn run(call: &Call, action: CallAction) {
    let Some(now) = call.with_state(|s| InCall::of(s, None)) else {
        return;
    };
    match action {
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
        CallAction::Leave => call.leave(),
    }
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

    #[test]
    fn actions_toggle_and_leave_locked_controls_alone() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        run(&call, CallAction::Leave);
        run(&call, CallAction::Mute);
        assert_eq!(call.leaves(), 0, "no call to leave");
        assert!(call.mute_presses().is_empty());

        call.set_state(joined());
        run(&call, CallAction::Mute);
        run(&call, CallAction::Deafen);
        assert_eq!(call.mute_presses(), [true]);
        assert_eq!(call.deafen_presses(), [true]);
        call.set_state(CallState {
            muted: true,
            deafened: true,
            ..joined()
        });
        run(&call, CallAction::Mute);
        run(&call, CallAction::Deafen);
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
        run(&call, CallAction::Mute);
        assert_eq!(call.mute_presses(), [true, false]);

        run(&call, CallAction::Leave);
        assert_eq!(call.leaves(), 1);
    }
}
