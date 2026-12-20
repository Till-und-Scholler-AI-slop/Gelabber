//! Global shortcuts (GEL-256): the keys the user assigned to the call's
//! actions, push-to-talk's among them (as the Tauri app had it), held
//! anywhere on the desktop, not only while the window has the focus. This
//! only reports each key going down and up; the call keeps the gate and
//! `call_control` does the action.
//!
//! - Windows: a low-level keyboard and/or mouse hook on a thread of its
//!   own (`hook.rs`, as the Tauri app has it), one for every key. Every key
//!   is passed on.
//! - Linux: the GlobalShortcuts portal of xdg-desktop-portal (`portal.rs`),
//!   one session with every key. The desktop owns the keys: ours are the
//!   suggestions KDE and GNOME offer; on Hyprland the user binds
//!   `global, gelabber:<id>` (`push-to-talk`, `mute`, …).

use std::sync::Arc;

use crate::platform::call_control::CallAction;
use crate::shortcuts::{Mods, Shortcut};

#[cfg(windows)]
mod hook;
#[cfg(target_os = "linux")]
mod portal;

/// What the binding reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The keys work globally. `triggers`: each action's key as the desktop
    /// shows it (Linux), where it says.
    Bound {
        triggers: Vec<(CallAction, String)>,
    },
    /// No global keys: the window keeps its own. Windows refuses a hook at
    /// once, as the command's error.
    #[cfg_attr(windows, allow(dead_code))]
    Failed {
        reason: String,
    },
    /// The action's key went down, or up.
    Press(CallAction),
    Release(CallAction),
}

pub type Report = Arc<dyn Fn(Event) + Send + Sync>;

/// A running platform binding; dropping it ends it.
pub trait Running: Send {}

/// One key to bind for an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub action: CallAction,
    pub shortcut: Shortcut,
}

/// Global shortcuts; dropping them ends the binding.
pub struct Global {
    _running: Box<dyn Running>,
}

/// Binds `wanted` (keys as the settings store them: a `KeyboardEvent.code`
/// or `Mouse4`/`Mouse5`, with modifiers) and reports `Bound` or `Failed`,
/// then each key's `Press` and `Release`, from another thread. End an
/// older binding first: on Linux both would be portal sessions with the
/// same shortcuts.
pub fn bind(wanted: &[Wanted], report: Report) -> Result<Global, String> {
    if wanted.is_empty() {
        return Err("no keys to bind".into()); // i18n-ok
    }
    if let Some(unknown) = wanted.iter().find(|w| !known(&w.shortcut.binding.code)) {
        return Err(format!("unknown key: {}", unknown.shortcut.binding.code)); // i18n-ok
    }
    Ok(Global {
        _running: start(wanted, report)?,
    })
}

#[cfg(windows)]
fn start(wanted: &[Wanted], report: Report) -> Result<Box<dyn Running>, String> {
    Ok(Box::new(hook::start(hook_triggers(wanted), report)?))
}

#[cfg(target_os = "linux")]
fn start(wanted: &[Wanted], report: Report) -> Result<Box<dyn Running>, String> {
    let shortcuts = wanted
        .iter()
        .map(|w| portal::Shortcut {
            action: w.action,
            preferred: portal_trigger(&w.shortcut),
        })
        .collect();
    Ok(Box::new(portal::start(shortcuts, report)))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn start(_wanted: &[Wanted], _report: Report) -> Result<Box<dyn Running>, String> {
    Err("no global keys on this system".into()) // i18n-ok
}

/// What a page's key means on Windows: a virtual key where Windows tells
/// left and right apart that way (modifiers, function keys), a scan code
/// where the key's place counts, as in `KeyboardEvent.code` (letters,
/// punctuation, the number pad whatever Num Lock says), or a side button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Virtual(u32),
    Scan {
        code: u32,
        extended: bool,
    },
    /// `XBUTTON1` (1) or `XBUTTON2` (2).
    Mouse(u16),
}

struct Key {
    code: &'static str,
    windows: Trigger,
    /// The key's xkb keysym name, for the portal's suggested trigger; none
    /// for keys a desktop does not take alone (modifiers, mouse buttons).
    xkb: Option<&'static str>,
}

const fn vk(code: &'static str, key: u32, xkb: Option<&'static str>) -> Key {
    Key {
        code,
        windows: Trigger::Virtual(key),
        xkb,
    }
}

const fn sc(code: &'static str, scan: u32, xkb: &'static str) -> Key {
    Key {
        code,
        windows: Trigger::Scan {
            code: scan,
            extended: false,
        },
        xkb: Some(xkb),
    }
}

const fn ext(code: &'static str, scan: u32, xkb: &'static str) -> Key {
    Key {
        code,
        windows: Trigger::Scan {
            code: scan,
            extended: true,
        },
        xkb: Some(xkb),
    }
}

/// Every key a page may bind. Scan codes are set 1, as Windows reports them
/// (W3C UI Events KeyboardEvent code values, Windows column).
const KEYS: &[Key] = &[
    sc("Backquote", 0x29, "grave"),
    sc("Digit1", 0x02, "1"),
    sc("Digit2", 0x03, "2"),
    sc("Digit3", 0x04, "3"),
    sc("Digit4", 0x05, "4"),
    sc("Digit5", 0x06, "5"),
    sc("Digit6", 0x07, "6"),
    sc("Digit7", 0x08, "7"),
    sc("Digit8", 0x09, "8"),
    sc("Digit9", 0x0a, "9"),
    sc("Digit0", 0x0b, "0"),
    sc("Minus", 0x0c, "minus"),
    sc("Equal", 0x0d, "equal"),
    sc("Tab", 0x0f, "Tab"),
    sc("KeyQ", 0x10, "q"),
    sc("KeyW", 0x11, "w"),
    sc("KeyE", 0x12, "e"),
    sc("KeyR", 0x13, "r"),
    sc("KeyT", 0x14, "t"),
    sc("KeyY", 0x15, "y"),
    sc("KeyU", 0x16, "u"),
    sc("KeyI", 0x17, "i"),
    sc("KeyO", 0x18, "o"),
    sc("KeyP", 0x19, "p"),
    sc("BracketLeft", 0x1a, "bracketleft"),
    sc("BracketRight", 0x1b, "bracketright"),
    sc("KeyA", 0x1e, "a"),
    sc("KeyS", 0x1f, "s"),
    sc("KeyD", 0x20, "d"),
    sc("KeyF", 0x21, "f"),
    sc("KeyG", 0x22, "g"),
    sc("KeyH", 0x23, "h"),
    sc("KeyJ", 0x24, "j"),
    sc("KeyK", 0x25, "k"),
    sc("KeyL", 0x26, "l"),
    sc("Semicolon", 0x27, "semicolon"),
    sc("Quote", 0x28, "apostrophe"),
    sc("Backslash", 0x2b, "backslash"),
    sc("IntlBackslash", 0x56, "less"),
    sc("KeyZ", 0x2c, "z"),
    sc("KeyX", 0x2d, "x"),
    sc("KeyC", 0x2e, "c"),
    sc("KeyV", 0x2f, "v"),
    sc("KeyB", 0x30, "b"),
    sc("KeyN", 0x31, "n"),
    sc("KeyM", 0x32, "m"),
    sc("Comma", 0x33, "comma"),
    sc("Period", 0x34, "period"),
    sc("Slash", 0x35, "slash"),
    sc("Space", 0x39, "space"),
    sc("CapsLock", 0x3a, "Caps_Lock"),
    sc("ScrollLock", 0x46, "Scroll_Lock"),
    sc("Numpad0", 0x52, "KP_0"),
    sc("Numpad1", 0x4f, "KP_1"),
    sc("Numpad2", 0x50, "KP_2"),
    sc("Numpad3", 0x51, "KP_3"),
    sc("Numpad4", 0x4b, "KP_4"),
    sc("Numpad5", 0x4c, "KP_5"),
    sc("Numpad6", 0x4d, "KP_6"),
    sc("Numpad7", 0x47, "KP_7"),
    sc("Numpad8", 0x48, "KP_8"),
    sc("Numpad9", 0x49, "KP_9"),
    sc("NumpadDecimal", 0x53, "KP_Decimal"),
    sc("NumpadAdd", 0x4e, "KP_Add"),
    sc("NumpadSubtract", 0x4a, "KP_Subtract"),
    sc("NumpadMultiply", 0x37, "KP_Multiply"),
    ext("NumpadDivide", 0x35, "KP_Divide"),
    ext("NumpadEnter", 0x1c, "KP_Enter"),
    ext("Insert", 0x52, "Insert"),
    ext("Delete", 0x53, "Delete"),
    ext("Home", 0x47, "Home"),
    ext("End", 0x4f, "End"),
    ext("PageUp", 0x49, "Prior"),
    ext("PageDown", 0x51, "Next"),
    ext("ArrowUp", 0x48, "Up"),
    ext("ArrowDown", 0x50, "Down"),
    ext("ArrowLeft", 0x4b, "Left"),
    ext("ArrowRight", 0x4d, "Right"),
    ext("ContextMenu", 0x5d, "Menu"),
    vk("Pause", 0x13, Some("Pause")),
    vk("F1", 0x70, Some("F1")),
    vk("F2", 0x71, Some("F2")),
    vk("F3", 0x72, Some("F3")),
    vk("F4", 0x73, Some("F4")),
    vk("F5", 0x74, Some("F5")),
    vk("F6", 0x75, Some("F6")),
    vk("F7", 0x76, Some("F7")),
    vk("F8", 0x77, Some("F8")),
    vk("F9", 0x78, Some("F9")),
    vk("F10", 0x79, Some("F10")),
    vk("F11", 0x7a, Some("F11")),
    vk("F12", 0x7b, Some("F12")),
    vk("F13", 0x7c, Some("F13")),
    vk("F14", 0x7d, Some("F14")),
    vk("F15", 0x7e, Some("F15")),
    vk("F16", 0x7f, Some("F16")),
    vk("F17", 0x80, Some("F17")),
    vk("F18", 0x81, Some("F18")),
    vk("F19", 0x82, Some("F19")),
    vk("F20", 0x83, Some("F20")),
    vk("F21", 0x84, Some("F21")),
    vk("F22", 0x85, Some("F22")),
    vk("F23", 0x86, Some("F23")),
    vk("F24", 0x87, Some("F24")),
    // Left and right apart, as the low-level hook reports them.
    vk("ShiftLeft", 0xa0, None),
    vk("ShiftRight", 0xa1, None),
    vk("ControlLeft", 0xa2, None),
    vk("ControlRight", 0xa3, None),
    vk("AltLeft", 0xa4, None),
    vk("AltRight", 0xa5, None),
    vk("MetaLeft", 0x5b, None),
    vk("MetaRight", 0x5c, None),
    Key {
        code: "Mouse4",
        windows: Trigger::Mouse(1),
        xkb: None,
    },
    Key {
        code: "Mouse5",
        windows: Trigger::Mouse(2),
        xkb: None,
    },
];

fn key(code: &str) -> Option<&'static Key> {
    KEYS.iter().find(|key| key.code == code)
}

/// Whether `code` is one of [`KEYS`] (a place code, not an older egui name).
pub fn known(code: &str) -> bool {
    key(code).is_some()
}

/// The code a physical key (egui's `physical_key`) binds, from [`KEYS`].
/// egui reports the number pad's digits, `-`, `/` and `.` as the main
/// keys, so those bind the main keys' codes.
pub fn code_of(physical: egui::Key) -> Option<&'static str> {
    KEYS.iter()
        .map(|key| key.code)
        .find(|code| egui::Key::from_name(code) == Some(physical))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn windows_trigger(code: &str) -> Option<Trigger> {
    key(code).map(|key| key.windows)
}

/// The portal's suggested trigger, in the shortcuts specification's form:
/// a keysym name.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn xkb_trigger(code: &str) -> Option<&'static str> {
    key(code).and_then(|key| key.xkb)
}

/// The portal's suggestion for `shortcut`, in the shortcuts
/// specification's form (`CTRL+SHIFT+m`, `LOGO+F1`). A keysym is looked
/// up through the desktop's layout, so a letter or digit is named by the
/// label the user saw (QWERTZ's Z is stored at KeyY, its keysym is "z");
/// other keys by the US name of their place. None for a key a desktop does
/// not take as a trigger (a modifier alone, a mouse button).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn portal_trigger(shortcut: &Shortcut) -> Option<String> {
    let code = shortcut.binding.code.as_str();
    let mut chars = shortcut.label.chars();
    let typed = match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => {
            let sym = c.to_ascii_lowercase().to_string();
            KEYS.iter().filter_map(|k| k.xkb).find(|x| *x == sym)
        }
        _ => None,
    };
    let sym = typed.or_else(|| xkb_trigger(code))?;
    let Mods {
        ctrl,
        alt,
        shift,
        meta,
    } = shortcut.binding.mods;
    let mut out = String::new();
    for (on, name) in [
        (ctrl, "CTRL"),
        (alt, "ALT"),
        (shift, "SHIFT"),
        (meta, "LOGO"),
    ] {
        if on {
            out.push_str(name);
            out.push('+');
        }
    }
    out.push_str(sym);
    Some(out)
}

/// The modifiers' virtual keys as the low-level hook reports them, left
/// and right: Strg, Alt, Umschalt, Windows.
#[cfg_attr(not(windows), allow(dead_code))]
const MODIFIER_KEYS: [(u32, usize); 8] = [
    (0xa2, 0),
    (0xa3, 0),
    (0xa4, 1),
    (0xa5, 1),
    (0xa0, 2),
    (0xa1, 2),
    (0x5b, 3),
    (0x5c, 3),
];

/// The scan code of the left Strg that Windows makes up with Alt Gr: not
/// a Strg the user holds.
#[cfg_attr(not(windows), allow(dead_code))]
const ALT_GR_CONTROL_SCAN: u32 = 0x21d;

/// A key or side button as the Windows hook sees it go down or up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Input {
    Key {
        vk: u32,
        scan: u32,
        extended: bool,
        down: bool,
    },
    /// `XBUTTON1` (1) or `XBUTTON2` (2).
    Mouse { button: u16, down: bool },
}

/// One action's key for the hook: the main key, and the modifiers it needs
/// (`None`: any, push-to-talk on a key alone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct HookTrigger {
    pub action: CallAction,
    pub trigger: Trigger,
    pub mods: Option<Mods>,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn hook_triggers(wanted: &[Wanted]) -> Vec<HookTrigger> {
    wanted
        .iter()
        .filter_map(|w| {
            let binding = &w.shortcut.binding;
            let any = w.action == CallAction::PushToTalk && !binding.mods.any();
            Some(HookTrigger {
                action: w.action,
                trigger: windows_trigger(&binding.code)?,
                mods: (!any).then_some(binding.mods),
            })
        })
        .collect()
}

/// Follows the hook's events: the modifiers held, from the hook's own
/// key events (nothing else is asked or kept), and which action's key is
/// down. A key counts as it goes down with exactly its modifiers, and lets
/// go as its main key comes up, whatever happened to the modifiers.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Watcher {
    triggers: Vec<HookTrigger>,
    /// Strg, Alt, Umschalt, Windows: how many of each side are down.
    held: [[bool; 2]; 4],
    down: Vec<bool>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Watcher {
    pub fn new(triggers: Vec<HookTrigger>) -> Self {
        let down = vec![false; triggers.len()];
        Self {
            triggers,
            held: [[false; 2]; 4],
            down,
        }
    }

    /// A keyboard hook is needed: a key, or modifiers to follow.
    pub fn keyboard(&self) -> bool {
        self.triggers
            .iter()
            .any(|t| !matches!(t.trigger, Trigger::Mouse(_)) || t.mods.is_some_and(Mods::any))
    }

    /// A mouse hook is needed: a side button.
    pub fn mouse(&self) -> bool {
        self.triggers
            .iter()
            .any(|t| matches!(t.trigger, Trigger::Mouse(_)))
    }

    fn mods(&self) -> Mods {
        let [ctrl, alt, shift, meta] = self.held.map(|sides| sides[0] || sides[1]);
        Mods {
            ctrl,
            alt,
            shift,
            meta,
        }
    }

    /// [`Self::note`], with the modifiers first read again from what
    /// Windows holds (`held_now`, a virtual key's state) as a main key or a
    /// side button goes down: the hook sees no key-ups behind the lock
    /// screen, a UAC prompt or an elevated window, so after Win+L its own
    /// count would keep Super, or Alt, held for good.
    pub fn note_synced(
        &mut self,
        input: Input,
        held_now: impl Fn(u32) -> bool,
    ) -> Vec<(CallAction, bool)> {
        let main_down = match input {
            Input::Key { vk, down, .. } => down && !MODIFIER_KEYS.iter().any(|(key, _)| *key == vk),
            Input::Mouse { down, .. } => down,
        };
        if main_down {
            for (at, (vk, kind)) in MODIFIER_KEYS.iter().enumerate() {
                self.held[*kind][at % 2] = held_now(*vk);
            }
        }
        self.note(input)
    }

    /// The actions whose key went down (`true`) or up with `input`. A held
    /// key's repeated key-down changes nothing.
    pub fn note(&mut self, input: Input) -> Vec<(CallAction, bool)> {
        let mods = self.mods();
        // The right Alt is Alt Gr on a German keyboard: what it types is
        // text, so no key with Strg or Alt counts while it is down, as the
        // recorder refuses it.
        let alt_gr = self.held[1][1];
        if let Input::Key { vk, scan, down, .. } = input
            && scan != ALT_GR_CONTROL_SCAN
            && let Some(at) = MODIFIER_KEYS.iter().position(|(key, _)| *key == vk)
        {
            self.held[MODIFIER_KEYS[at].1][at % 2] = down;
        }
        let mut changes = Vec::new();
        for (at, t) in self.triggers.iter().enumerate() {
            let Some(down) = matches(t.trigger, input) else {
                continue;
            };
            let wanted = t
                .mods
                .is_none_or(|m| m == mods && !(alt_gr && (m.ctrl || m.alt)));
            if down && !self.down[at] && wanted {
                self.down[at] = true;
                changes.push((t.action, true));
            } else if !down && self.down[at] {
                self.down[at] = false;
                changes.push((t.action, false));
            }
        }
        changes
    }

    /// The hook ends: every key still down lets go.
    pub fn release_all(&mut self) -> Vec<(CallAction, bool)> {
        let mut changes = Vec::new();
        for (at, t) in self.triggers.iter().enumerate() {
            if std::mem::take(&mut self.down[at]) {
                changes.push((t.action, false));
            }
        }
        changes
    }
}

/// Whether `input` is `trigger` going down (`Some(true)`) or up.
#[cfg_attr(not(windows), allow(dead_code))]
fn matches(trigger: Trigger, input: Input) -> Option<bool> {
    match (trigger, input) {
        (
            Trigger::Virtual(key),
            Input::Key {
                vk, down: pressed, ..
            },
        ) => (vk == key).then_some(pressed),
        (
            Trigger::Scan { code, extended },
            Input::Key {
                scan,
                extended: e,
                down: pressed,
                ..
            },
        ) => (scan == code && e == extended).then_some(pressed),
        (Trigger::Mouse(button), Input::Mouse { button: b, down }) => (b == button).then_some(down),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ALT_GR_CONTROL_SCAN, CallAction, Event, HookTrigger, Input, KEYS, Trigger, Wanted, Watcher,
        hook_triggers, portal_trigger, windows_trigger, xkb_trigger,
    };
    use crate::shortcuts::{Binding, Mods, Shortcut};
    use std::collections::HashSet;

    fn shortcut(text: &str, label: &str) -> Shortcut {
        Shortcut::new(Binding::parse(text).expect(text), label)
    }

    #[test]
    fn each_key_once_and_each_windows_trigger_once() {
        let codes: HashSet<_> = KEYS.iter().map(|key| key.code).collect();
        assert_eq!(codes.len(), KEYS.len());
        let triggers: Vec<_> = KEYS.iter().map(|key| key.windows).collect();
        for (at, trigger) in triggers.iter().enumerate() {
            assert!(!triggers[at + 1..].contains(trigger), "{trigger:?} twice");
        }
    }

    #[test]
    fn keys_map_by_place_modifiers_and_function_keys_by_virtual_key() {
        assert_eq!(
            windows_trigger("KeyA"),
            Some(Trigger::Scan {
                code: 0x1e,
                extended: false
            })
        );
        // The same scan code as Numpad8, told apart by the extended flag.
        assert_eq!(
            windows_trigger("ArrowUp"),
            Some(Trigger::Scan {
                code: 0x48,
                extended: true
            })
        );
        assert_eq!(
            windows_trigger("ControlRight"),
            Some(Trigger::Virtual(0xa3))
        );
        assert_eq!(windows_trigger("F13"), Some(Trigger::Virtual(0x7c)));
        assert_eq!(windows_trigger("Mouse5"), Some(Trigger::Mouse(2)));
        assert_eq!(windows_trigger("Escape"), None);
        assert_eq!(windows_trigger(""), None);
    }

    #[test]
    fn the_portal_gets_keysyms_and_nothing_for_modifiers_or_buttons() {
        assert_eq!(xkb_trigger("Backquote"), Some("grave"));
        assert_eq!(xkb_trigger("F13"), Some("F13"));
        assert_eq!(xkb_trigger("KeyV"), Some("v"));
        assert_eq!(xkb_trigger("ControlLeft"), None);
        assert_eq!(xkb_trigger("Mouse4"), None);
    }

    #[test]
    fn physical_keys_bind_their_place_codes() {
        use egui::Key;
        assert_eq!(super::code_of(Key::Y), Some("KeyY"));
        assert_eq!(super::code_of(Key::Num4), Some("Digit4"));
        assert_eq!(super::code_of(Key::ArrowUp), Some("ArrowUp"));
        assert_eq!(super::code_of(Key::Backtick), Some("Backquote"));
        assert_eq!(super::code_of(Key::Equals), Some("Equal"));
        assert_eq!(super::code_of(Key::OpenBracket), Some("BracketLeft"));
        assert_eq!(super::code_of(Key::Plus), Some("NumpadAdd"));
        assert_eq!(super::code_of(Key::ShiftLeft), Some("ShiftLeft"));
        assert_eq!(super::code_of(Key::SuperRight), Some("MetaRight"));
        assert_eq!(super::code_of(Key::Menu), Some("ContextMenu"));
        assert_eq!(super::code_of(Key::Escape), None);
        // Every code it gives is one the bindings know.
        for code in KEYS.iter().filter_map(|k| egui::Key::from_name(k.code)) {
            let bound = super::code_of(code).expect("a code");
            assert!(KEYS.iter().any(|k| k.code == bound));
        }
    }

    /// The desktop maps the suggested keysym through its layout: QWERTZ's Z
    /// (stored at KeyY) is suggested as "z", the key the user pressed; a
    /// combination in the specification's form.
    #[test]
    fn the_portal_is_offered_the_key_the_user_saw() {
        let offered = |text: &str, label: &str| portal_trigger(&shortcut(text, label));
        assert_eq!(offered("KeyY", "Z").as_deref(), Some("z"));
        assert_eq!(offered("KeyZ", "Z").as_deref(), Some("z"));
        assert_eq!(offered("Digit4", "4").as_deref(), Some("4"));
        // Keys without such a label keep their place's name.
        assert_eq!(offered("F13", "F13").as_deref(), Some("F13"));
        assert_eq!(offered("Backquote", "^").as_deref(), Some("grave"));
        assert_eq!(offered("BracketLeft", "Ü").as_deref(), Some("bracketleft"));
        assert_eq!(offered("ControlLeft", "Control links"), None);
        assert_eq!(offered("Alt+Mouse4", "Maustaste 4"), None);
        assert_eq!(
            offered("Control+Shift+KeyM", "M").as_deref(),
            Some("CTRL+SHIFT+m")
        );
        assert_eq!(
            offered("Control+Alt+Shift+Meta+F5", "F5").as_deref(),
            Some("CTRL+ALT+SHIFT+LOGO+F5")
        );
    }

    #[test]
    fn unknown_keys_and_nothing_to_bind_are_refused_before_anything_starts() {
        let report: super::Report = std::sync::Arc::new(|_: Event| {});
        let wanted = |text: &str| Wanted {
            action: CallAction::PushToTalk,
            shortcut: shortcut(text, ""),
        };
        assert!(super::bind(&[wanted("Escape")], report.clone()).is_err());
        // An egui name an older version stored works in the window only.
        assert!(super::bind(&[wanted("F13"), wanted("Backtick")], report.clone()).is_err());
        assert!(super::bind(&[], report).is_err());
    }

    fn key(vk: u32, scan: u32, extended: bool, down: bool) -> Input {
        Input::Key {
            vk,
            scan,
            extended,
            down,
        }
    }

    const CTRL: u32 = 0xa2;
    const SHIFT: u32 = 0xa0;

    /// Push-to-talk on V, mute on Strg+Umschalt+M, leave on Alt+Maustaste 5.
    fn watcher() -> Watcher {
        let wanted = [
            (CallAction::PushToTalk, "KeyV"),
            (CallAction::Mute, "Control+Shift+KeyM"),
            (CallAction::Leave, "Alt+Mouse5"),
        ]
        .map(|(action, text)| Wanted {
            action,
            shortcut: shortcut(text, ""),
        });
        Watcher::new(hook_triggers(&wanted))
    }

    #[test]
    fn the_hook_watches_every_key_with_its_modifiers() {
        let mut w = watcher();
        assert!(w.keyboard() && w.mouse());
        let m = |down| key(0x4d, 0x32, false, down);
        // M alone, or with Strg only, is no shortcut.
        assert!(w.note(m(true)).is_empty());
        assert!(w.note(m(false)).is_empty());
        assert!(w.note(key(CTRL, 0x1d, false, true)).is_empty());
        assert!(w.note(m(true)).is_empty());
        assert!(w.note(m(false)).is_empty());
        assert!(w.note(key(SHIFT, 0x2a, false, true)).is_empty());
        assert_eq!(w.note(m(true)), [(CallAction::Mute, true)]);
        // Held keys repeat their key-down: only changes count.
        assert!(w.note(m(true)).is_empty());
        // The modifiers go first: the key still lets go with its main key.
        assert!(w.note(key(CTRL, 0x1d, false, false)).is_empty());
        assert_eq!(w.note(m(false)), [(CallAction::Mute, false)]);
        assert!(w.note(key(SHIFT, 0x2a, false, false)).is_empty());
        // Push-to-talk on a key alone takes it with any modifiers held.
        assert!(w.note(key(SHIFT, 0x36, false, true)).is_empty());
        assert_eq!(
            w.note(key(0x56, 0x2f, false, true)),
            [(CallAction::PushToTalk, true)]
        );
        assert!(w.note(key(SHIFT, 0x36, false, false)).is_empty());
        // Alt+Maustaste 5, with the left Alt.
        assert!(
            w.note(Input::Mouse {
                button: 2,
                down: true
            })
            .is_empty()
        );
        assert!(
            w.note(Input::Mouse {
                button: 2,
                down: false
            })
            .is_empty()
        );
        assert!(w.note(key(0xa4, 0x38, false, true)).is_empty());
        assert_eq!(
            w.note(Input::Mouse {
                button: 2,
                down: true
            }),
            [(CallAction::Leave, true)]
        );
        // The hook ends with keys down: they let go.
        assert_eq!(
            w.release_all(),
            [(CallAction::PushToTalk, false), (CallAction::Leave, false)]
        );
        assert!(w.release_all().is_empty());
    }

    /// GEL-256 review: Alt Gr comes as a made-up left Strg (scan 0x21D)
    /// and the right Alt. Typing "@" or "€" with it in another program
    /// must not count as Strg+Alt, nor as Alt; the real left Strg and Alt
    /// still do.
    #[test]
    fn alt_gr_is_neither_strg_nor_alt() {
        let mut w = Watcher::new(hook_triggers(&[
            Wanted {
                action: CallAction::Mute,
                shortcut: shortcut("Control+Alt+F5", ""),
            },
            Wanted {
                action: CallAction::Leave,
                shortcut: shortcut("Alt+F6", ""),
            },
        ]));
        let f5 = |down| key(0x74, 0x3f, false, down);
        let f6 = |down| key(0x75, 0x40, false, down);
        let alt_gr = |down| {
            [
                key(CTRL, ALT_GR_CONTROL_SCAN, false, down),
                key(0xa5, 0x38, true, down),
            ]
        };
        for k in alt_gr(true) {
            assert!(w.note(k).is_empty());
        }
        assert!(w.note(f5(true)).is_empty(), "Alt Gr is no Strg+Alt");
        assert!(w.note(f5(false)).is_empty());
        assert!(w.note(f6(true)).is_empty(), "Alt Gr is no Alt");
        assert!(w.note(f6(false)).is_empty());
        for k in alt_gr(false) {
            assert!(w.note(k).is_empty());
        }
        assert!(w.note(key(CTRL, 0x1d, false, true)).is_empty());
        assert!(w.note(key(0xa4, 0x38, false, true)).is_empty());
        assert_eq!(w.note(f5(true)), [(CallAction::Mute, true)]);
    }

    /// GEL-256 review: the hook misses the key-ups behind the lock screen
    /// (Win+L), a UAC prompt or an elevated window. Read again as the main
    /// key goes down, a Super or Alt it saw go down and never up does not
    /// stay held: F6 alone is F6's action, not Alt+F6's, and keys without
    /// Super work again after Win+L.
    #[test]
    fn modifiers_whose_release_was_missed_do_not_stay_held() {
        let mut w = Watcher::new(hook_triggers(&[
            Wanted {
                action: CallAction::Mute,
                shortcut: shortcut("F6", ""),
            },
            Wanted {
                action: CallAction::Leave,
                shortcut: shortcut("Alt+F6", ""),
            },
        ]));
        let f6 = |down| key(0x75, 0x40, false, down);
        let nothing = |_: u32| false;
        // Win+L: Super goes down, the lock screen takes its release.
        assert!(
            w.note_synced(key(0x5b, 0x5b, true, true), nothing)
                .is_empty()
        );
        assert_eq!(w.note_synced(f6(true), nothing), [(CallAction::Mute, true)]);
        assert_eq!(
            w.note_synced(f6(false), nothing),
            [(CallAction::Mute, false)]
        );
        // Alt's release went to an elevated window.
        assert!(
            w.note_synced(key(0xa4, 0x38, false, true), nothing)
                .is_empty()
        );
        assert_eq!(w.note_synced(f6(true), nothing), [(CallAction::Mute, true)]);
        assert_eq!(
            w.note_synced(f6(false), nothing),
            [(CallAction::Mute, false)]
        );
        // Alt really held: Alt+F6.
        let alt = |vk: u32| vk == 0xa4;
        assert_eq!(w.note_synced(f6(true), alt), [(CallAction::Leave, true)]);
        assert_eq!(w.note_synced(f6(false), alt), [(CallAction::Leave, false)]);
    }

    #[test]
    fn scan_triggers_need_the_extended_flag_to_match() {
        let mut w = Watcher::new(vec![HookTrigger {
            action: CallAction::PushToTalk,
            trigger: windows_trigger("ArrowUp").unwrap(),
            mods: None,
        }]);
        // Numpad 8: same scan code, no extended flag.
        assert!(w.note(key(0x68, 0x48, false, true)).is_empty());
        assert_eq!(
            w.note(key(0x26, 0x48, true, true)),
            [(CallAction::PushToTalk, true)]
        );
        assert_eq!(
            w.note(key(0x26, 0x48, true, false)),
            [(CallAction::PushToTalk, false)]
        );
    }

    /// A side button alone needs no keyboard hook, and a key no mouse hook.
    #[test]
    fn only_the_hooks_the_keys_need() {
        let only = |text: &str| {
            Watcher::new(hook_triggers(&[Wanted {
                action: CallAction::PushToTalk,
                shortcut: shortcut(text, ""),
            }]))
        };
        let side = only("Mouse4");
        assert!(side.mouse() && !side.keyboard());
        let with_ctrl = only("Control+Mouse4");
        assert!(with_ctrl.mouse() && with_ctrl.keyboard());
        let f13 = only("F13");
        assert!(!f13.mouse() && f13.keyboard());
        assert_eq!(
            hook_triggers(&[Wanted {
                action: CallAction::Camera,
                shortcut: shortcut("F13", "")
            }])[0]
                .mods,
            Some(Mods::NONE),
            "only push-to-talk takes any modifiers"
        );
    }
}
