//! Settings › Tastenkürzel (GEL-256): one row per call action with its
//! keys (or none), "Belegen", which records a key or a combination with
//! Strg, Alt, Umschalt or Super, "Leeren", and where the key works. Stored
//! on this device (`prefs`, `shortcuts`); the model is `crate::shortcuts`.

use egui::{Id, Sense, Ui, vec2};
use gelabber_i18n::settings as texts;

use super::controls;
use super::media::{button, hint, setting_row};
use super::prefs::{self, Prefs};
use crate::platform::{GlobalShortcuts, GlobalStatus};
use crate::shortcuts::{
    Binding, CallAction, Fixed, Mods, Refusal, Shortcut, is_modifier_code, key_label, refusal,
    silent_key_label,
};
use crate::text::{self, Block};
use crate::theme::Theme;

#[derive(Clone, Default)]
pub struct State {
    /// The action whose key is being recorded.
    recording: Option<CallAction>,
    /// A modifier key that went down alone while recording, until another
    /// key comes ("" once a second one did).
    lone: Option<&'static str>,
    /// The last recorded key was refused for this action, and why.
    refused: Option<(CallAction, String)>,
    /// A key another action has, waiting for "Verschieben": this action,
    /// the key, the other action.
    moving: Option<(CallAction, Shortcut, CallAction)>,
}

/// The question before a key moves from another action.
const MOVE: &str = "shortcut-move";

fn recording_id() -> Id {
    Id::unique("gelabber-ptt-recording")
}

/// A key is being recorded (the recorder ran last frame): its keys and the
/// mouse's side buttons are the recorder's to take, not the window's back
/// and forward, the call's keys or Esc's closing.
pub fn recording_key(ctx: &egui::Context) -> bool {
    let drawn: Option<u64> = ctx.data(|d| d.get_temp(recording_id()));
    drawn.is_some_and(|f| f + 1 >= ctx.cumulative_frame_nr())
}

/// Tests: the recorder runs in this frame, as the settings page marks it.
#[cfg(test)]
pub(crate) fn mark_recording(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(recording_id(), frame));
}

/// `usePushToTalkKeyName`: the keys push-to-talk holds, as the settings
/// name them; `None` while push-to-talk is off or has no key.
pub fn push_to_talk_key_name(ctx: &egui::Context) -> Option<String> {
    let p = prefs::get(ctx);
    if p.voice_input != "ptt" {
        return None;
    }
    p.shortcuts
        .effective(CallAction::PushToTalk)
        .map(|s| s.text())
}

pub fn area(ui: &mut Ui, s: &mut State) {
    let ctx = ui.ctx().clone();
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    if let Some(yes) = controls::answer(&ctx, MOVE)
        && let Some((action, shortcut, other)) = s.moving.take()
        && yes
    {
        p.shortcuts.clear(other);
        p.shortcuts.assign(action, shortcut);
    }
    if let Some(action) = s.recording {
        let got = listen(&ctx, &mut s.lone);
        take(&ctx, s, &mut p, action, got);
    }
    let global = crate::platform::global_shortcuts(&ctx);
    let os = Os::current();
    let theme = Theme::of(&ctx);
    controls::column(ui, ui.available_width(), |ui| {
        hint(ui, texts::shortcuts_intro());
        if let Some(GlobalStatus::Failed { reason }) =
            global.as_ref().and_then(|g| g.status.as_ref())
        {
            ui.add_space(8.0);
            hint(ui, &texts::shortcuts_window_only_note(reason));
        }
        for action in CallAction::ALL {
            setting_row(ui, action.label(), |ui| {
                let recording = s.recording == Some(action);
                let keys = if recording {
                    texts::media_ptt_recording().to_owned()
                } else {
                    p.shortcuts
                        .effective(action)
                        .map_or_else(|| texts::shortcuts_none().to_owned(), |k| k.text())
                };
                let (assign, clear) = ui
                    .horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        keys_label(ui, &keys, theme.c.text);
                        let assign = button(ui, texts::shortcuts_assign(), false, false);
                        let none = p.shortcuts.effective(action).is_none();
                        let clear = button(ui, texts::shortcuts_clear(), true, none);
                        (assign, clear)
                    })
                    .inner;
                if assign {
                    s.recording = (!recording).then_some(action);
                    s.lone = None;
                    s.refused = None;
                }
                if clear {
                    p.shortcuts.clear(action);
                    s.refused = None;
                }
                if let Some((_, why)) = s.refused.as_ref().filter(|(a, _)| *a == action) {
                    ui.add_space(4.0);
                    hint(ui, why);
                }
                // With push-to-talk on and no key the microphone stays closed.
                let no_key = action == CallAction::PushToTalk
                    && p.voice_input == "ptt"
                    && p.shortcuts.effective(action).is_none();
                if no_key {
                    ui.add_space(4.0);
                    hint(ui, texts::media_ptt_no_key_hint());
                }
                if let Some(note) = works(action, &p, global.as_ref(), os) {
                    ui.add_space(4.0);
                    hint(ui, &note);
                }
            });
        }
    });
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
}

/// The keys (or "Keine Taste"), as a line screen readers read with the
/// row's name.
fn keys_label(ui: &mut Ui, keys: &str, color: egui::Color32) {
    let block = Block::single(ui, keys, text::UI.weight(600.0), color);
    let (rect, response) = ui.allocate_exact_size(vec2(block.width(), 36.0), Sense::hover());
    block.paint(
        ui.painter(),
        egui::pos2(rect.left(), rect.center().y - block.height() / 2.0),
    );
    crate::widgets::announce(&response, egui::Role::Label, keys);
}

/// What the recorder makes of this frame. The keys are its own: a focused
/// button must not take Space or Enter as a click meanwhile.
fn listen(ctx: &egui::Context, lone: &mut Option<&'static str>) -> Recorded {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(recording_id(), frame));
    ctx.input_mut(|i| {
        let held = Held {
            super_key: crate::shortcuts::super_held(i),
            alt_gr: i.key_down(egui::Key::AltRight),
        };
        let got = recorded(&i.events, held, lone);
        i.events.retain(|e| {
            !matches!(
                e,
                egui::Event::Key { .. }
                    | egui::Event::Text(_)
                    | egui::Event::Copy
                    | egui::Event::Cut
                    | egui::Event::Paste(_)
            )
        });
        got
    })
}

/// The key a recorder got, or why `action` cannot have it.
fn allowed(action: CallAction, shortcut: Shortcut, alt_gr: bool) -> Result<Shortcut, String> {
    let alt_gr =
        alt_gr || (cfg!(windows) && crate::shortcuts::alt_gr_on_windows(&shortcut.binding));
    let refused = if alt_gr {
        Some(Refusal::AltGr)
    } else {
        refusal(action, &shortcut)
    };
    match refused {
        Some(why) => Err(why.text(&shortcut.text())),
        None => Ok(shortcut),
    }
}

/// "Taste drücken" in the call bar, while push-to-talk has no key: the
/// next key is it, unless something else has that one.
pub fn push_to_talk_key(ui: &mut Ui) {
    use crate::screens::voice::menu;
    let ctx = ui.ctx().clone();
    let action = CallAction::PushToTalk;
    let shortcuts = prefs::get(&ctx).shortcuts;
    if shortcuts.effective(action).is_some() {
        return;
    }
    let id = Id::unique("gelabber-ptt-quick-recorder");
    let mut s: State = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if crate::widgets::popover::opening(&ctx) {
        s = State::default();
    }
    if s.recording.is_some() {
        let got = listen(&ctx, &mut s.lone);
        if got != Recorded::Nothing {
            s.recording = None;
        }
        let key = match got {
            Recorded::Nothing | Recorded::Cancel => None,
            Recorded::Fixed(fixed, keys) => Some(Err(Refusal::Fixed(fixed).text(&keys.text()))),
            Recorded::Key { shortcut, alt_gr } => {
                let key = allowed(action, shortcut, alt_gr);
                Some(key.and_then(|key| match shortcuts.holder(action, &key) {
                    Some(other) => Err(texts::shortcuts_taken(&key.text(), other.label())),
                    None => Ok(key),
                }))
            }
        };
        match key {
            Some(Ok(key)) => prefs::update(&ctx, |p| p.shortcuts.assign(action, key)),
            Some(Err(why)) => s.refused = Some((action, why)),
            None => {}
        }
    }
    if s.recording.is_some() {
        menu::note(ui, texts::media_ptt_recording(), egui::Role::Status);
    } else {
        if let Some((_, why)) = &s.refused {
            menu::note(ui, why, egui::Role::Status);
        }
        if menu::action(ui, crate::icons::Icon::Mic, texts::media_ptt_press(), false) {
            s.recording = Some(action);
            s.refused = None;
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, s));
}

/// What the recorder got, taken: refused with the reason, asked about
/// when another action has the key, else assigned.
fn take(ctx: &egui::Context, s: &mut State, p: &mut Prefs, action: CallAction, got: Recorded) {
    let shortcut = match got {
        Recorded::Nothing => return,
        Recorded::Cancel => {
            s.recording = None;
            return;
        }
        Recorded::Fixed(fixed, keys) => {
            s.recording = None;
            s.refused = Some((action, Refusal::Fixed(fixed).text(&keys.text())));
            return;
        }
        Recorded::Key { shortcut, alt_gr } => {
            s.recording = None;
            match allowed(action, shortcut, alt_gr) {
                Ok(shortcut) => shortcut,
                Err(why) => {
                    s.refused = Some((action, why));
                    return;
                }
            }
        }
    };
    s.refused = None;
    match p.shortcuts.holder(action, &shortcut) {
        Some(other) => {
            let title = texts::shortcuts_taken(&shortcut.text(), other.label());
            let mut question =
                controls::Confirm::danger(MOVE, title, None, texts::shortcuts_move());
            question.neutral = true;
            controls::ask(ctx, question);
            s.moving = Some((action, shortcut, other));
        }
        None => p.shortcuts.assign(action, shortcut),
    }
}

/// The system the row's note is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Os {
    Windows,
    Linux,
    /// No global keys (macOS, where the app is only built to develop).
    Other,
}

impl Os {
    fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }
}

/// Hyprland's line for `action` (`HYPRLAND_BIND`), with the app id the
/// portal registers.
fn hyprland_bind(action: CallAction) -> String {
    format!(
        "bind = , <{}>, global, {}:{}", // i18n-ok
        texts::media_ptt_hyprland_key(),
        crate::platform::app_id(),
        action.portal_id()
    )
}

/// Where `action`'s key works: only in the window for a default, a key
/// the system binding cannot take or a binding that failed; everywhere for
/// a key the user assigned, with the key the desktop reports or, on Linux
/// before it reports one, how desktops take it. `None` without a key.
fn works(
    action: CallAction,
    p: &Prefs,
    global: Option<&GlobalShortcuts>,
    os: Os,
) -> Option<String> {
    p.shortcuts.effective(action)?;
    let window = || Some(texts::shortcuts_window_only().to_owned());
    let Some(own) = p.shortcuts.user_assigned(action) else {
        return window();
    };
    if os == Os::Other || !crate::platform::ptt::known(&own.binding.code) {
        return window();
    }
    let everywhere = texts::shortcuts_everywhere();
    let linux = || {
        format!(
            "{everywhere}. {}",
            texts::media_ptt_global_linux(&hyprland_bind(action))
        )
    };
    match global
        .filter(|g| g.actions.contains(&action))
        .map(|g| (g, &g.status))
    {
        Some((_, None)) => Some(texts::media_ptt_global_setting_up().to_owned()),
        Some((_, Some(GlobalStatus::Failed { .. }))) => window(),
        Some((g, Some(GlobalStatus::Bound { .. }))) => match g.trigger(action) {
            Some(trigger) => Some(format!(
                "{everywhere}. {}",
                texts::shortcuts_desktop_key(trigger)
            )),
            None if os == Os::Linux => Some(linux()),
            None => Some(everywhere.to_owned()),
        },
        // Not bound now: outside a call, or push-to-talk while voice
        // activity is the input.
        None if os == Os::Linux => Some(linux()),
        None => Some(everywhere.to_owned()),
    }
}

/// What is held besides the events' own modifiers: Super (egui names it
/// only on a Mac) and the right Alt, which is Alt Gr on a German keyboard.
#[derive(Clone, Copy, Default)]
struct Held {
    super_key: bool,
    alt_gr: bool,
}

/// What the recorder makes of a frame's events.
#[derive(Debug, PartialEq)]
enum Recorded {
    Nothing,
    Cancel,
    Key {
        shortcut: Shortcut,
        alt_gr: bool,
    },
    /// Strg+C, +X or +V: egui reports them as the clipboard's.
    Fixed(Fixed, Shortcut),
}

/// The next key with the modifiers held, or a side mouse button: the key's
/// place as the global binding knows it (`KeyboardEvent.code`), named by
/// the character it types, as `PushToTalkSettings` does. A modifier key
/// released before any other key is that key alone. Esc cancels.
fn recorded(events: &[egui::Event], held: Held, lone: &mut Option<&'static str>) -> Recorded {
    for (at, e) in events.iter().enumerate() {
        match e {
            egui::Event::Key {
                key,
                physical_key,
                pressed,
                modifiers,
                ..
            } => {
                if *pressed
                    && (*key == egui::Key::Escape || *physical_key == Some(egui::Key::Escape))
                {
                    return Recorded::Cancel;
                }
                // Enter and Rücktaste: recorded to be refused with the reason.
                let reserved = match key {
                    egui::Key::Enter => Some(("Enter", gelabber_i18n::shell::keys_enter())),
                    egui::Key::Backspace => {
                        Some(("Backspace", gelabber_i18n::shell::keys_backspace()))
                    }
                    _ => None,
                };
                if let Some((code, name)) = reserved.filter(|_| *pressed) {
                    let mods = Mods::of(*modifiers, held.super_key);
                    return Recorded::Key {
                        shortcut: Shortcut::new(Binding::with(mods, code), name),
                        alt_gr: false,
                    };
                }
                let Some(code) = physical_key.and_then(crate::platform::ptt::code_of) else {
                    continue;
                };
                if is_modifier_code(code) {
                    if *pressed {
                        *lone = match *lone {
                            None => Some(code),
                            Some(c) if c == code => Some(c),
                            Some(_) => Some(""),
                        };
                    } else if lone.take() == Some(code) {
                        return Recorded::Key {
                            shortcut: Shortcut::new(Binding::key(code), &key_label(code)),
                            alt_gr: false,
                        };
                    }
                    continue;
                }
                if !*pressed {
                    continue;
                }
                *lone = None;
                // The text the press typed, if it is one visible character;
                // with Strg or Alt nothing is typed, so the key's own name.
                let typed = events[at + 1..].iter().find_map(|e| match e {
                    egui::Event::Text(t) => Some(t.as_str()),
                    _ => None,
                });
                let own = key.name();
                let label = match typed {
                    Some(t) if t.chars().count() == 1 && t != " " => t.to_uppercase(),
                    _ if own.chars().count() == 1
                        && own.chars().all(|c| c.is_ascii_alphanumeric()) =>
                    {
                        own.to_owned()
                    }
                    _ => silent_key_label(code),
                };
                let mods = Mods::of(*modifiers, held.super_key);
                return Recorded::Key {
                    shortcut: Shortcut::new(Binding::with(mods, code), &label),
                    alt_gr: held.alt_gr,
                };
            }
            egui::Event::PointerButton {
                button,
                pressed: true,
                modifiers,
                ..
            } => {
                let code = match button {
                    egui::PointerButton::Extra1 => "Mouse4",
                    egui::PointerButton::Extra2 => "Mouse5",
                    _ => continue,
                };
                *lone = None;
                let mods = Mods::of(*modifiers, held.super_key);
                return Recorded::Key {
                    shortcut: Shortcut::new(Binding::with(mods, code), &key_label(code)),
                    alt_gr: false,
                };
            }
            egui::Event::Copy => return clipboard(Fixed::Copy, "KeyC", "C"),
            egui::Event::Cut => return clipboard(Fixed::Cut, "KeyX", "X"),
            egui::Event::Paste(_) => return clipboard(Fixed::Paste, "KeyV", "V"),
            _ => {}
        }
    }
    Recorded::Nothing
}

fn clipboard(fixed: Fixed, code: &str, label: &str) -> Recorded {
    Recorded::Fixed(
        fixed,
        Shortcut::new(Binding::with(Mods::command(), code), label),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    fn press(logical: Key, physical: Option<Key>, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key {
            key: logical,
            physical_key: physical,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn release(logical: Key) -> egui::Event {
        egui::Event::Key {
            key: logical,
            physical_key: Some(logical),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn key(text: &str, label: &str) -> Recorded {
        Recorded::Key {
            shortcut: Shortcut::new(Binding::parse(text).unwrap(), label),
            alt_gr: false,
        }
    }

    fn record(events: &[egui::Event]) -> Recorded {
        recorded(events, Held::default(), &mut None)
    }

    /// The key's place is recorded, as the global binding listens by place.
    #[test]
    fn the_recorder_keeps_the_place_and_names_the_character() {
        let none = Modifiers::NONE;
        // QWERTZ: the key labelled Z sits where US keyboards have Y.
        assert_eq!(
            record(&[
                press(Key::Z, Some(Key::Y), none),
                egui::Event::Text("z".into())
            ]),
            key("KeyY", "Z")
        );
        assert_eq!(
            record(&[press(Key::ArrowUp, Some(Key::ArrowUp), none)]),
            key("ArrowUp", "ArrowUp")
        );
        assert_eq!(
            record(&[press(Key::Backtick, Some(Key::Backtick), none)]),
            key("Backquote", "^")
        );
        // On a US keyboard the same place types a character, which names it.
        assert_eq!(
            record(&[
                press(Key::Backtick, Some(Key::Backtick), none),
                egui::Event::Text("`".into())
            ]),
            key("Backquote", "`")
        );
        assert_eq!(
            record(&[
                press(Key::Space, Some(Key::Space), none),
                egui::Event::Text(" ".into())
            ]),
            key("Space", "Leertaste")
        );
        assert_eq!(
            record(&[press(Key::Escape, Some(Key::Escape), none)]),
            Recorded::Cancel
        );
        // Enter is recorded, to be refused with the reason.
        assert_eq!(
            record(&[press(Key::Enter, Some(Key::Enter), none)]),
            key("Enter", "Eingabe")
        );
        assert_eq!(
            record(&[press(Key::Backspace, Some(Key::Backspace), none)]),
            key("Backspace", "Rücktaste")
        );
    }

    /// GEL-256: the modifiers held come with the key (Strg types nothing,
    /// so the key names itself), a modifier let go alone is that key, and
    /// a side button keeps its modifiers.
    #[test]
    fn the_recorder_takes_combinations() {
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        // QWERTZ's Z with Strg: no text, the logical key names it.
        assert_eq!(
            record(&[press(Key::Z, Some(Key::Y), ctrl_shift)]),
            key("Control+Shift+KeyY", "Z")
        );
        assert_eq!(
            recorded(
                &[press(Key::F5, Some(Key::F5), Modifiers::ALT)],
                Held {
                    super_key: true,
                    alt_gr: false
                },
                &mut None
            ),
            key("Alt+Meta+F5", "F5")
        );
        // Strg goes down and up alone: Strg links alone.
        let mut lone = None;
        let held = Held::default();
        assert_eq!(
            recorded(
                &[press(
                    Key::ControlLeft,
                    Some(Key::ControlLeft),
                    Modifiers::CTRL
                )],
                held,
                &mut lone
            ),
            Recorded::Nothing
        );
        assert_eq!(
            recorded(&[release(Key::ControlLeft)], held, &mut lone),
            key("ControlLeft", "Control links")
        );
        // Strg then M: the combination, and Strg's release is no key then.
        let mut lone = None;
        assert_eq!(
            recorded(
                &[
                    press(Key::ControlLeft, Some(Key::ControlLeft), Modifiers::CTRL),
                    press(Key::M, Some(Key::M), Modifiers::CTRL),
                ],
                held,
                &mut lone
            ),
            key("Control+KeyM", "M")
        );
        assert_eq!(
            recorded(&[release(Key::ControlLeft)], held, &mut lone),
            Recorded::Nothing
        );
        assert_eq!(
            record(&[egui::Event::PointerButton {
                pos: egui::Pos2::ZERO,
                button: egui::PointerButton::Extra2,
                pressed: true,
                modifiers: Modifiers::SHIFT,
            }]),
            key("Shift+Mouse5", "Maustaste 5")
        );
        // Alt Gr held: refused later, as it types characters.
        let Recorded::Key { alt_gr, .. } = recorded(
            &[press(Key::Q, Some(Key::Q), Modifiers::NONE)],
            Held {
                super_key: false,
                alt_gr: true,
            },
            &mut None,
        ) else {
            panic!("a key");
        };
        assert!(alt_gr);
        // Strg+C arrives as the clipboard's copy.
        assert!(matches!(
            record(&[egui::Event::Copy]),
            Recorded::Fixed(Fixed::Copy, _)
        ));
    }

    fn assigned(text: &str, label: &str) -> Prefs {
        let mut p = Prefs::default();
        p.shortcuts.assign(
            CallAction::Camera,
            Shortcut::new(Binding::parse(text).unwrap(), label),
        );
        p
    }

    /// Each row says where its key works: a default in the window only, a
    /// key of the user's everywhere, with what the desktop reports.
    #[test]
    fn each_row_says_where_its_key_works() {
        let p = assigned("Alt+F13", "F13");
        assert_eq!(
            works(CallAction::Mute, &p, None, Os::Linux).as_deref(),
            Some("Nur im Fenster")
        );
        assert_eq!(works(CallAction::Leave, &p, None, Os::Linux), None);
        assert_eq!(
            works(CallAction::Camera, &p, None, Os::Windows).as_deref(),
            Some("Überall, auch in anderen Programmen")
        );
        let linux = works(CallAction::Camera, &p, None, Os::Linux).unwrap();
        assert!(linux.starts_with("Überall, auch in anderen Programmen. KDE und GNOME"));
        assert!(linux.contains("„bind = , <Taste>, global, gelabber:camera“"));
        let bound = |status| GlobalShortcuts {
            actions: vec![CallAction::Camera],
            status,
        };
        let reported = bound(Some(GlobalStatus::Bound {
            triggers: vec![(CallAction::Camera, "Alt+F13".into())],
        }));
        assert_eq!(
            works(CallAction::Camera, &p, Some(&reported), Os::Linux).as_deref(),
            Some("Überall, auch in anderen Programmen. Der Desktop meldet: Alt+F13")
        );
        assert_eq!(
            works(CallAction::Camera, &p, Some(&bound(None)), Os::Linux).as_deref(),
            Some("Die globale Taste wird eingerichtet …")
        );
        let failed = bound(Some(GlobalStatus::Failed {
            reason: "kein Portal".into(),
        }));
        assert_eq!(
            works(CallAction::Camera, &p, Some(&failed), Os::Linux).as_deref(),
            Some("Nur im Fenster")
        );
        // Where the app binds nothing outside the window.
        assert_eq!(
            works(CallAction::Camera, &p, None, Os::Other).as_deref(),
            Some("Nur im Fenster")
        );
    }
}
