//! What single keys do to the focused message (GEL-104), as on the web
//! (`messageKeys.ts`). How the focus gets to a message: `list_keys.rs`.
//! Umschalt+F10 and the menu key are `row_menu::menu_key`'s, as in the
//! other lists.

use egui::{Context, Event, Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKey {
    /// Umschalt starts the reply without mentioning the author.
    Reply {
        quiet: bool,
    },
    Edit,
    React,
    Copy,
    /// Umschalt deletes without asking.
    Delete {
        skip: bool,
    },
}

/// With Strg, Alt or ⌘ the keys are the app's.
pub fn message_key(key: Key, modifiers: Modifiers) -> Option<MessageKey> {
    if modifiers.alt || modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
        return None;
    }
    let shift = modifiers.shift;
    match key {
        Key::R => Some(MessageKey::Reply { quiet: shift }),
        // On some keyboards with Umschalt; it is the same key either way.
        Key::Plus => Some(MessageKey::React),
        Key::Delete | Key::Backspace => Some(MessageKey::Delete { skip: shift }),
        Key::E if !shift => Some(MessageKey::Edit),
        Key::C if !shift => Some(MessageKey::Copy),
        _ => None,
    }
}

/// Takes the message's keys from this pass's input, also those the message
/// has no use for, with the text they typed. One held down acts once. The
/// push-to-talk key stays the voice's.
pub fn take(ctx: &Context) -> Option<MessageKey> {
    let ptt = crate::screens::voice::call_bar::following(ctx).and_then(|f| f.key);
    ctx.input_mut(|i| {
        let shift = i.modifiers.shift_only();
        let mut found = None;
        let mut typed = false;
        i.events.retain(|event| {
            let (does, repeat) = match event {
                Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat,
                    modifiers,
                } => {
                    let held = crate::screens::voice::page::ptt_of(ptt, *key, *physical_key);
                    let does = message_key(*key, *modifiers).filter(|_| held != Some(*key));
                    (does, *repeat)
                }
                // Umschalt+Entf on Windows, where egui-winit reads it as
                // "cut".
                Event::Cut if shift => (Some(MessageKey::Delete { skip: true }), false),
                Event::Text(_) => return !std::mem::take(&mut typed),
                _ => return true,
            };
            typed = does.is_some();
            if !repeat {
                found = found.or(does);
            }
            does.is_none()
        });
        found
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `events` do to the message, and what is left of them.
    fn taken(events: Vec<Event>, modifiers: Modifiers) -> (Option<MessageKey>, Vec<Event>) {
        let ctx = Context::default();
        let input = egui::RawInput {
            events: [vec![Event::ModifiersChanged(modifiers)], events].concat(),
            ..Default::default()
        };
        let mut out = None;
        let mut output = ctx.run_ui(input, |ui| {
            out = Some((take(ui.ctx()), ui.input(|i| i.events[1..].to_vec())));
        });
        output.textures_delta.clear();
        out.expect("a pass")
    }

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn single_keys_act_on_the_message() {
        let shift = Modifiers::SHIFT;
        let none = Modifiers::NONE;
        for (key, modifiers, does) in [
            (Key::R, none, Some(MessageKey::Reply { quiet: false })),
            (Key::R, shift, Some(MessageKey::Reply { quiet: true })),
            (Key::E, none, Some(MessageKey::Edit)),
            (Key::E, shift, None),
            (Key::C, none, Some(MessageKey::Copy)),
            (Key::C, shift, None),
            (Key::Plus, none, Some(MessageKey::React)),
            (Key::Plus, shift, Some(MessageKey::React)),
            (Key::Delete, none, Some(MessageKey::Delete { skip: false })),
            (
                Key::Backspace,
                shift,
                Some(MessageKey::Delete { skip: true }),
            ),
            (Key::X, none, None),
            (Key::R, Modifiers::CTRL, None),
            (Key::R, Modifiers::COMMAND, None),
            (Key::E, Modifiers::ALT, None),
        ] {
            let event = press(key, modifiers);
            let (found, left) = taken(vec![event.clone()], modifiers);
            assert_eq!(found, does, "{key:?} {modifiers:?}");
            let kept = if does.is_some() { vec![] } else { vec![event] };
            assert_eq!(left, kept, "{key:?} {modifiers:?}");
        }
    }

    /// A key held down acts on its first press only; what it types reaches
    /// no field the action opens.
    #[test]
    fn a_held_key_acts_once_and_types_nothing() {
        let ctx = Context::default();
        // egui tells a repeat by the key being down already.
        for does in [Some(MessageKey::Reply { quiet: false }), None] {
            let events = vec![press(Key::R, Modifiers::NONE), Event::Text("r".into())];
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                assert_eq!(take(ui.ctx()), does);
                assert_eq!(ui.input(|i| i.events.clone()), vec![]);
            });
            output.textures_delta.clear();
        }
    }

    /// Umschalt+Entf comes as "cut" on Windows.
    #[test]
    fn cut_with_shift_is_shift_delete() {
        assert_eq!(
            taken(vec![Event::Cut], Modifiers::SHIFT).0,
            Some(MessageKey::Delete { skip: true })
        );
        assert_eq!(taken(vec![Event::Cut], Modifiers::COMMAND).0, None);
    }
}
