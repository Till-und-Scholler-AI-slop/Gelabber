//! Keys for the call's actions (GEL-256): what settings.json keeps under
//! `shortcuts`, the defaults, the keys an action may not take, which other
//! action has a key already, and how the window and the settings name and
//! match a key. The window (`call_bar`), the global binding
//! (`platform::ptt`) and Settings › Tastenkürzel read it.
//!
//! Stored per action: missing is the default, `null` cleared by the user,
//! `{ "key": "Control+Shift+KeyM", "label": "M" }` assigned by the user.
//! Only what the user assigned works outside the window.

use gelabber_i18n::{Locale, settings as texts, shell as keys};
use serde_json::{Map, Value, json};

pub use crate::platform::call_control::CallAction;

/// The modifiers held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Super, the Windows key; ⌘ on a Mac.
    pub meta: bool,
}

impl Mods {
    pub const NONE: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
        meta: false,
    };

    pub fn any(self) -> bool {
        self != Self::NONE
    }

    /// Strg on Linux and Windows, ⌘ on a Mac: what the defaults and the
    /// app's own shortcuts use.
    pub fn command() -> Self {
        if cfg!(target_os = "macos") {
            Self {
                meta: true,
                ..Self::NONE
            }
        } else {
            Self {
                ctrl: true,
                ..Self::NONE
            }
        }
    }

    fn with_shift(self) -> Self {
        Self {
            shift: true,
            ..self
        }
    }

    fn with_alt(self) -> Self {
        Self { alt: true, ..self }
    }

    /// What egui reports for an event, with Super from the keys held:
    /// egui names Super only on a Mac (`mac_cmd`, its `command`); elsewhere
    /// `command` is Strg, and Super's keys arrive as `SuperLeft` and
    /// `SuperRight`.
    pub fn of(modifiers: egui::Modifiers, super_held: bool) -> Self {
        let mac = cfg!(target_os = "macos");
        Self {
            ctrl: modifiers.ctrl || (!mac && modifiers.command),
            alt: modifiers.alt,
            shift: modifiers.shift,
            meta: modifiers.mac_cmd || (mac && modifiers.command) || super_held,
        }
    }
}

/// Whether a Super key is down in this frame's input.
pub fn super_held(i: &egui::InputState) -> bool {
    i.key_down(egui::Key::SuperLeft) || i.key_down(egui::Key::SuperRight)
}

/// A key with the modifiers held for it, as `Control+Alt+Shift+Meta+<code>`
/// (that order, so equal bindings are equal strings).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Binding {
    pub mods: Mods,
    /// The main key: a `KeyboardEvent.code` (`KeyM`, `F13`, `ControlLeft`),
    /// `Mouse4`/`Mouse5`, or an egui name an older version stored for
    /// push-to-talk (`Backtick`, `Up`).
    pub code: String,
}

const MODIFIER_NAMES: [&str; 4] = ["Control", "Alt", "Shift", "Meta"];

impl Binding {
    /// `code` without modifiers.
    pub fn key(code: &str) -> Self {
        Self {
            mods: Mods::NONE,
            code: code.to_owned(),
        }
    }

    pub fn with(mods: Mods, code: &str) -> Self {
        Self {
            mods,
            code: code.to_owned(),
        }
    }

    /// `None` for a string that names no key or repeats a modifier.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let code = parts.pop()?;
        if !known_code(code) {
            return None;
        }
        let mut mods = Mods::NONE;
        for part in parts {
            let flag = match part {
                "Control" => &mut mods.ctrl,
                "Alt" => &mut mods.alt,
                "Shift" => &mut mods.shift,
                "Meta" => &mut mods.meta,
                _ => return None,
            };
            if std::mem::replace(flag, true) {
                return None;
            }
        }
        Some(Self::with(mods, code))
    }

    /// A modifier key on its own (`ShiftLeft`, `MetaRight`).
    pub fn is_lone_modifier(&self) -> bool {
        !self.mods.any() && is_modifier_code(&self.code)
    }
}

impl std::fmt::Display for Binding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Mods {
            ctrl,
            alt,
            shift,
            meta,
        } = self.mods;
        for (on, name) in [ctrl, alt, shift, meta].into_iter().zip(MODIFIER_NAMES) {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&self.code)
    }
}

fn known_code(code: &str) -> bool {
    !code.is_empty() && (crate::platform::ptt::known(code) || egui::Key::from_name(code).is_some())
}

/// The modifier keys, left and right (`KeyboardEvent.code`).
pub fn is_modifier_code(code: &str) -> bool {
    matches!(
        code,
        "ShiftLeft"
            | "ShiftRight"
            | "ControlLeft"
            | "ControlRight"
            | "AltLeft"
            | "AltRight"
            | "MetaLeft"
            | "MetaRight"
    )
}

/// Keys that type nothing: alone they cannot trigger an action while
/// someone writes.
fn types_nothing(code: &str) -> bool {
    let function = code
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=24).contains(&n));
    function
        || matches!(
            code,
            "Mouse4" | "Mouse5" | "Pause" | "ScrollLock" | "Insert" | "ContextMenu" | "CapsLock"
        )
}

/// A key as stored: the binding and what the main key typed when it was
/// recorded (`pttKeyLabel`: QWERTZ's "Z" at `KeyY`), or its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub binding: Binding,
    pub label: String,
}

impl Shortcut {
    pub fn new(binding: Binding, label: &str) -> Self {
        Self {
            binding,
            label: label.to_owned(),
        }
    }

    /// The character on the main key, upper case: the label the user saw,
    /// else the letter or digit of its place.
    fn character(&self) -> Option<char> {
        let mut chars = self.label.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return Some(c.to_ascii_uppercase());
        }
        let code = &self.binding.code;
        let rest = code
            .strip_prefix("Key")
            .or_else(|| code.strip_prefix("Digit"))?;
        let mut chars = rest.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        }
    }

    /// The same keys: the same modifiers, and the same place or the same
    /// character typed (a default's `KeyM` is the key labelled M wherever
    /// it sits).
    pub fn same_keys(&self, other: &Self) -> bool {
        self.binding.mods == other.binding.mods
            && (self.binding.code == other.binding.code
                || self
                    .character()
                    .is_some_and(|c| other.character() == Some(c)))
    }

    /// The keys as the settings and tooltips name them: "Strg+Umschalt+M",
    /// and "⇧⌘M" on a Mac.
    pub fn text(&self) -> String {
        self.text_on(System::current())
    }

    /// [`Self::text`] as `system` writes it.
    pub fn text_on(&self, system: System) -> String {
        let key = shown_key_label(&self.binding.code, &self.label);
        system.written(self.binding.mods, &key)
    }

    /// Each key on its own, for the settings' key caps.
    pub fn parts(&self) -> Vec<String> {
        let held = held_names(self.binding.mods);
        let mut out: Vec<String> = held.map(str::to_owned).collect();
        out.push(shown_key_label(&self.binding.code, &self.label));
        out
    }

    /// How the window tells the main key (Maustaste 4/5 aside).
    pub fn window_key(&self) -> Option<WindowKey> {
        window_key(&self.binding.code, &self.label)
    }

    /// Whether a press of `key` (at `physical`) with `mods` held is this
    /// shortcut: the main key with exactly its modifiers. Push-to-talk on
    /// a key alone takes it with any modifiers, as before GEL-256 (a game
    /// held Shift meanwhile).
    pub fn pressed_by(
        &self,
        action: CallAction,
        key: egui::Key,
        physical: Option<egui::Key>,
        mods: Mods,
    ) -> bool {
        let ours = match self.window_key() {
            Some(WindowKey::Logical(k)) => key == k,
            Some(WindowKey::Place(k)) => physical == Some(k),
            None => false,
        };
        ours && self.modifiers_match(action, mods)
    }

    /// Whether `mods` held fit this shortcut (see [`Self::pressed_by`]).
    pub fn modifiers_match(&self, action: CallAction, mods: Mods) -> bool {
        self.binding.mods == mods || (action == CallAction::PushToTalk && !self.binding.mods.any())
    }

    /// The side mouse button it is, if it is one.
    pub fn mouse_button(&self) -> Option<egui::PointerButton> {
        match self.binding.code.as_str() {
            "Mouse4" => Some(egui::PointerButton::Extra1),
            "Mouse5" => Some(egui::PointerButton::Extra2),
            _ => None,
        }
    }
}

/// The key an action has until the user assigns or clears one: Strg (⌘ on
/// a Mac) with Umschalt and M, D or L; the others have none.
pub fn default_shortcut(action: CallAction) -> Option<Shortcut> {
    let (code, label) = match action {
        CallAction::Mute => ("KeyM", "M"),
        CallAction::Deafen => ("KeyD", "D"),
        CallAction::Live => ("KeyL", "L"),
        _ => return None,
    };
    Some(Shortcut::new(
        Binding::with(Mods::command().with_shift(), code),
        label,
    ))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Slot {
    #[default]
    Default,
    Cleared,
    Assigned(Shortcut),
}

/// Every action's key as the user left it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shortcuts([Slot; 7]);

impl Shortcuts {
    /// The key that works now: the user's, else the default.
    pub fn effective(&self, action: CallAction) -> Option<Shortcut> {
        match &self.0[action.index()] {
            Slot::Default => default_shortcut(action),
            Slot::Cleared => None,
            Slot::Assigned(shortcut) => Some(shortcut.clone()),
        }
    }

    /// The key the user assigned: only such a key works outside the window.
    pub fn user_assigned(&self, action: CallAction) -> Option<&Shortcut> {
        match &self.0[action.index()] {
            Slot::Assigned(shortcut) => Some(shortcut),
            _ => None,
        }
    }

    pub fn assign(&mut self, action: CallAction, shortcut: Shortcut) {
        self.0[action.index()] = Slot::Assigned(shortcut);
    }

    /// "Leeren": no key, not even the default.
    pub fn clear(&mut self, action: CallAction) {
        self.0[action.index()] = Slot::Cleared;
    }

    /// The other action whose key `shortcut` is now, if any.
    pub fn holder(&self, action: CallAction, shortcut: &Shortcut) -> Option<CallAction> {
        CallAction::ALL.into_iter().find(|other| {
            *other != action
                && self
                    .effective(*other)
                    .is_some_and(|their| their.same_keys(shortcut))
        })
    }

    /// From settings.json: `shortcuts`, and push-to-talk from the older
    /// `pttKey` and `pttKeyLabel` while `shortcuts` has none for it.
    pub fn from_json(stored: Option<&Value>, ptt_key: &str, ptt_label: &str) -> Self {
        let mut out = Self::default();
        let stored = stored.and_then(Value::as_object);
        for action in CallAction::ALL {
            let slot = match stored.and_then(|m| m.get(action.id())) {
                None => continue,
                Some(Value::Null) => Slot::Cleared,
                Some(v) => {
                    let key = v.get("key").and_then(Value::as_str).unwrap_or_default();
                    let label = v.get("label").and_then(Value::as_str).unwrap_or_default();
                    match Binding::parse(key) {
                        Some(binding) => Slot::Assigned(Shortcut::new(binding, label)),
                        None => continue,
                    }
                }
            };
            out.0[action.index()] = slot;
        }
        let ptt = CallAction::PushToTalk.index();
        if out.0[ptt] == Slot::Default
            && let Some(binding) = Binding::parse(ptt_key)
        {
            out.0[ptt] = Slot::Assigned(Shortcut::new(binding, ptt_label));
        }
        out
    }

    /// `shortcuts` for settings.json: only what differs from the defaults.
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        for action in CallAction::ALL {
            let value = match &self.0[action.index()] {
                Slot::Default => continue,
                Slot::Cleared => Value::Null,
                Slot::Assigned(s) => json!({ "key": s.binding.to_string(), "label": s.label }),
            };
            m.insert(action.id().to_owned(), value);
        }
        Value::Object(m)
    }
}

/// Why a key cannot be assigned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Esc, Enter and Rücktaste.
    Reserved,
    /// With Alt Gr, which types characters.
    AltGr,
    /// A key that types, without Strg, Alt or Super: writing would trigger
    /// it. Push-to-talk alone may have such a key.
    NeedsModifier,
    /// Something Gelabber does with these keys anyway.
    Fixed(Fixed),
}

impl Refusal {
    /// The line the settings show for it.
    pub fn text(self, keys: &str) -> String {
        match self {
            Self::Reserved => texts::shortcuts_refused_reserved(keys),
            Self::AltGr => texts::shortcuts_refused_altgr().into(),
            Self::NeedsModifier => {
                let [ctrl, alt, _, meta] = System::current().names();
                texts::shortcuts_refused_modifier(ctrl, alt, meta)
            }
            Self::Fixed(fixed) => texts::shortcuts_refused_fixed(keys, fixed.name()),
        }
    }
}

/// What Gelabber does with keys of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fixed {
    Overview,
    TextSize,
    Copy,
    Paste,
    Cut,
    Undo,
    Switcher,
    Inbox,
    Search,
    SearchWide,
    ChannelList,
    MemberList,
    Settings,
    CallChannel,
    Emoji,
    Gif,
    Attach,
    SwitchServer,
    Bold,
    Underline,
    Channel,
    BackForward,
}

impl Fixed {
    pub fn name(self) -> &'static str {
        match self {
            Self::Overview => texts::shortcuts_fixed_overview(),
            Self::TextSize => texts::shortcuts_fixed_text_size(),
            Self::Copy => texts::shortcuts_fixed_copy(),
            Self::Paste => texts::shortcuts_fixed_paste(),
            Self::Cut => texts::shortcuts_fixed_cut(),
            Self::Undo => texts::shortcuts_fixed_undo(),
            Self::Switcher => keys::shortcuts_switcher(),
            Self::Inbox => keys::shortcuts_inbox(),
            Self::Search => keys::shortcuts_search(),
            Self::SearchWide => keys::shortcuts_search_wide(),
            Self::ChannelList => keys::shortcuts_channel_list(),
            Self::MemberList => keys::shortcuts_member_list(),
            Self::Settings => keys::shortcuts_settings(),
            Self::CallChannel => keys::shortcuts_call_channel(),
            Self::Emoji => keys::shortcuts_emoji(),
            Self::Gif => keys::shortcuts_gif(),
            Self::Attach => keys::shortcuts_attach(),
            Self::SwitchServer => keys::shortcuts_switch_server(),
            Self::Bold => keys::shortcuts_bold(),
            Self::Underline => keys::shortcuts_underline(),
            Self::Channel => keys::shortcuts_channel(),
            Self::BackForward => texts::shortcuts_fixed_back(),
        }
    }
}

/// What the app's own keys do with `shortcut`, if anything (the shortcut
/// overview, GEL-259's text size, the clipboard and the workspace's keys).
fn fixed(shortcut: &Shortcut) -> Option<Fixed> {
    let mods = shortcut.binding.mods;
    let code = shortcut.binding.code.as_str();
    let c = shortcut.character();
    let command = Mods::command();
    let command_or_shifted = mods == command || mods == command.with_shift();
    if command_or_shifted && (code == "Slash" || c == Some('/')) {
        return Some(Fixed::Overview);
    }
    let size_keys = [
        "Equal",
        "NumpadAdd",
        "Minus",
        "NumpadSubtract",
        "Digit0",
        "Numpad0",
    ];
    if command_or_shifted && (size_keys.contains(&code) || c.is_some_and(|c| "+-0=".contains(c))) {
        return Some(Fixed::TextSize);
    }
    let alt_arrows = mods.alt && !mods.meta;
    if alt_arrows && matches!(code, "ArrowUp" | "ArrowDown") {
        return Some(Fixed::Channel);
    }
    if mods == command.with_alt() {
        return match c? {
            'S' => Some(Fixed::ChannelList),
            'Y' => Some(Fixed::MemberList),
            'V' => Some(Fixed::CallChannel),
            'O' => Some(Fixed::Emoji),
            'G' => Some(Fixed::Gif),
            'A' => Some(Fixed::Attach),
            _ => None,
        };
    }
    if mods
        == (Mods {
            alt: true,
            ..Mods::NONE
        })
        && matches!(code, "ArrowLeft" | "ArrowRight")
    {
        return Some(Fixed::BackForward);
    }
    if mods == command.with_shift() {
        return match c? {
            'F' => Some(Fixed::SearchWide),
            'S' => Some(Fixed::SwitchServer),
            _ => None,
        };
    }
    if mods != command {
        return None;
    }
    Some(match c? {
        'C' => Fixed::Copy,
        'V' => Fixed::Paste,
        'X' => Fixed::Cut,
        'Z' => Fixed::Undo,
        'K' => Fixed::Switcher,
        'I' => Fixed::Inbox,
        'F' => Fixed::Search,
        'B' => Fixed::Bold,
        'U' => Fixed::Underline,
        ',' => Fixed::Settings,
        _ => return None,
    })
}

/// Whether `binding` is Alt Gr on Windows: there Strg+Alt is Alt Gr, so
/// with a key that types it types "@", "€" or "{" on a German keyboard
/// instead of being a shortcut.
pub fn alt_gr_on_windows(binding: &Binding) -> bool {
    let m = binding.mods;
    m.ctrl && m.alt && !m.meta && !binding.is_lone_modifier() && !types_nothing(&binding.code)
}

/// Why `action` may not have `shortcut`, if it may not (Alt Gr aside,
/// which only the recorder sees).
pub fn refusal(action: CallAction, shortcut: &Shortcut) -> Option<Refusal> {
    let binding = &shortcut.binding;
    if matches!(
        binding.code.as_str(),
        "Escape" | "Enter" | "NumpadEnter" | "Backspace"
    ) {
        return Some(Refusal::Reserved);
    }
    if let Some(fixed) = fixed(shortcut) {
        return Some(Refusal::Fixed(fixed));
    }
    let Mods {
        ctrl, alt, meta, ..
    } = binding.mods;
    let safe = ctrl || alt || meta || (types_nothing(&binding.code) && !binding.is_lone_modifier());
    if action != CallAction::PushToTalk && !safe {
        return Some(Refusal::NeedsModifier);
    }
    None
}

// ------------------------------------------------------------- key names

/// Whose names the keys go by. Every shortcut the app shows is written by
/// [`System::written`], so one system has one notation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Mac,
    Windows,
    Linux,
}

impl System {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// Strg, Alt, Umschalt and Super as this system's keyboards show them.
    fn names(self) -> [&'static str; 4] {
        match self {
            Self::Mac => ["⌃", "⌥", "⇧", "⌘"],
            Self::Windows | Self::Linux => [
                keys::keys_ctrl(),
                keys::keys_alt(),
                keys::keys_shift(),
                if self == Self::Windows {
                    "Windows"
                } else {
                    "Super"
                },
            ],
        }
    }

    /// What stands between two keys written in a line.
    fn joint(self) -> &'static str {
        if self == Self::Mac { "" } else { "+" }
    }

    fn held(self, mods: Mods) -> impl Iterator<Item = &'static str> {
        let on = [mods.ctrl, mods.alt, mods.shift, mods.meta];
        let names = self.names().into_iter().zip(on);
        names.filter_map(|(name, on)| on.then_some(name))
    }

    /// `key` with `mods` held: "Strg+Umschalt+M", and "⇧⌘M" on a Mac.
    pub fn written(self, mods: Mods, key: &str) -> String {
        let mut parts: Vec<&str> = self.held(mods).collect();
        parts.push(key);
        parts.join(self.joint())
    }

    /// The modifiers of one of the app's own keys: its command key is ⌘ on
    /// a Mac and Strg elsewhere.
    pub fn mods(self, held: egui::Modifiers) -> Mods {
        Mods {
            ctrl: held.command && self != Self::Mac,
            alt: held.alt,
            shift: held.shift,
            meta: held.command && self == Self::Mac,
        }
    }

    /// A key as this system's keyboards print it.
    pub fn printed(self, key: egui::Key) -> &'static str {
        use egui::Key;
        let mac = self == Self::Mac;
        match key {
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            Key::Escape => "Esc",
            Key::Plus => "+",
            Key::Minus => "-",
            Key::Slash => "/",
            Key::Comma => ",",
            Key::Enter if mac => "↩",
            Key::Home if mac => "↖",
            Key::End if mac => "↘",
            Key::PageUp if mac => "⇞",
            Key::PageDown if mac => "⇟",
            Key::Delete if mac => "⌦",
            Key::Backspace if mac => "⌫",
            Key::Enter => keys::keys_enter(),
            Key::Home => keys::keys_home(),
            Key::End => keys::keys_end(),
            Key::PageUp => keys::keys_page_up(),
            Key::PageDown => keys::keys_page_down(),
            Key::Delete => keys::keys_delete(),
            Key::Backspace => keys::keys_backspace(),
            Key::Space => keys::keys_space(),
            Key::Menu => keys::keys_menu(),
            other => other.name(),
        }
    }

    /// Umschalt alone, for the hints of what it changes.
    pub fn shift(self) -> &'static str {
        self.names()[2]
    }
}

/// The names of the keys in `mods`, as this system calls them.
pub fn held_names(mods: Mods) -> impl Iterator<Item = &'static str> {
    System::current().held(mods)
}

/// How the window tells a main key (Maustaste 4/5 aside).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKey {
    /// The key that types the stored label, as egui's `key` names it.
    Logical(egui::Key),
    /// The key at the stored place, as egui's `physical_key` names it.
    Place(egui::Key),
}

/// The window's key from what the settings store: the place code and the
/// label the user saw. The key that typed a one-character label is the
/// one that was pressed, whatever the layout (QWERTZ "Z" is stored at the
/// place `KeyY`). An older name (`Backtick`, `Up`) or a label that is only
/// the code's name matches as before, by egui's key. Anything else (Ü, ß,
/// a dead key) matches by place.
pub fn window_key(code: &str, label: &str) -> Option<WindowKey> {
    let typed = {
        let mut chars = label.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_whitespace() => egui::Key::from_name(&c.to_string()),
            _ => None,
        }
    };
    if !crate::platform::ptt::known(code) || label.is_empty() || named_key(code, label) {
        return egui::Key::from_name(code).map(WindowKey::Logical);
    }
    if let Some(key) = typed {
        return Some(WindowKey::Logical(key));
    }
    egui::Key::from_name(code).map(WindowKey::Place)
}

/// The stored key's name: a label the recorder named the key with in
/// either language follows the interface's, a typed character stays.
pub fn shown_key_label(code: &str, label: &str) -> String {
    if label.is_empty() || named_key(code, label) {
        key_label(code)
    } else {
        label.to_owned()
    }
}

/// Whether `label` is the key's own name, in some language.
pub fn named_key(code: &str, label: &str) -> bool {
    Locale::ALL.iter().any(|l| label == key_label_in(*l, code))
}

/// `pushToTalkKeyLabel`.
pub fn key_label(code: &str) -> String {
    key_label_in(gelabber_i18n::get(), code)
}

/// [`key_label`] in `locale`.
fn key_label_in(locale: Locale, code: &str) -> String {
    if let Some(name) = texts::media_key_named(locale, code) {
        return name.into();
    }
    let c = code
        .strip_prefix("Key")
        .filter(|r| r.len() == 1)
        .or_else(|| code.strip_prefix("Digit").filter(|r| r.len() == 1))
        .unwrap_or(code);
    let c = c.replacen("Numpad", "Num ", 1);
    if let Some(side) = c.strip_suffix("Left") {
        texts::media_key_left(locale, side)
    } else if let Some(side) = c.strip_suffix("Right") {
        texts::media_key_right(locale, side)
    } else {
        c
    }
}

/// The name of a key that typed nothing as it was pressed. The dead keys
/// of a German keyboard show their mark, as the keycap does.
pub fn silent_key_label(code: &str) -> String {
    match code {
        "Backquote" => "^".into(),
        "Equal" => "´".into(),
        _ => key_label(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd() -> Mods {
        Mods::command()
    }

    fn shortcut(text: &str, label: &str) -> Shortcut {
        Shortcut::new(Binding::parse(text).expect(text), label)
    }

    /// GEL-256 review: on Windows Strg+Alt is Alt Gr, so Strg+Alt+Q types
    /// "@" on a German keyboard and is refused; with a key that types
    /// nothing, or with Super, it stays a shortcut.
    #[test]
    fn strg_alt_with_a_typing_key_is_alt_gr_on_windows() {
        let is = |text: &str| alt_gr_on_windows(&Binding::parse(text).expect(text));
        assert!(is("Control+Alt+KeyQ"));
        assert!(is("Control+Alt+Digit7"));
        assert!(is("Control+Alt+Shift+Minus"));
        assert!(!is("Control+Alt+F5"));
        assert!(!is("Control+Alt+Mouse4"));
        assert!(!is("Control+Alt+Meta+KeyQ"));
        assert!(!is("Alt+KeyQ"));
        assert!(!is("Control+KeyQ"));
    }

    #[test]
    fn bindings_read_and_write_in_one_order() {
        let b = Binding::parse("Control+Shift+KeyM").unwrap();
        assert_eq!(
            b,
            Binding::with(
                Mods {
                    ctrl: true,
                    shift: true,
                    ..Mods::NONE
                },
                "KeyM"
            )
        );
        assert_eq!(b.to_string(), "Control+Shift+KeyM");
        // Read in any order, written in the fixed one: equal keys are equal strings.
        assert_eq!(
            Binding::parse("Meta+Shift+Alt+Control+F5")
                .unwrap()
                .to_string(),
            "Control+Alt+Shift+Meta+F5"
        );
        for text in [
            "Mouse4",
            "Alt+Mouse5",
            "ControlLeft",
            "Backquote",
            "Backtick",
        ] {
            assert_eq!(Binding::parse(text).unwrap().to_string(), text);
        }
        for bad in [
            "",
            "Control+",
            "Control+Control+KeyM",
            "Hyper+KeyM",
            "Escap",
            "+",
        ] {
            assert_eq!(Binding::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn mute_deafen_and_live_have_keys_until_cleared_the_others_none() {
        let mut s = Shortcuts::default();
        let with = |code: &str| Binding::with(cmd().with_shift(), code);
        assert_eq!(s.effective(CallAction::Mute).unwrap().binding, with("KeyM"));
        assert_eq!(
            s.effective(CallAction::Deafen).unwrap().binding,
            with("KeyD")
        );
        assert_eq!(s.effective(CallAction::Live).unwrap().binding, with("KeyL"));
        for action in [
            CallAction::PushToTalk,
            CallAction::Camera,
            CallAction::Leave,
            CallAction::VoiceInput,
        ] {
            assert_eq!(s.effective(action), None, "{action:?}");
        }
        // A default is no key of the user's: it works in the window only.
        assert_eq!(s.user_assigned(CallAction::Mute), None);
        s.clear(CallAction::Mute);
        assert_eq!(s.effective(CallAction::Mute), None);
        let f13 = shortcut("F13", "F13");
        s.assign(CallAction::Camera, f13.clone());
        assert_eq!(s.user_assigned(CallAction::Camera), Some(&f13));
        assert_eq!(s.effective(CallAction::Camera), Some(f13));
    }

    #[test]
    fn the_stored_field_keeps_only_what_differs_and_reads_back() {
        let mut s = Shortcuts::default();
        s.clear(CallAction::Deafen);
        s.assign(CallAction::Leave, shortcut("Alt+F4", "F4"));
        s.assign(CallAction::PushToTalk, shortcut("Mouse4", "Maustaste 4"));
        let stored = s.to_json();
        assert_eq!(
            stored,
            json!({
                "pushToTalk": { "key": "Mouse4", "label": "Maustaste 4" },
                "deafen": null,
                "leave": { "key": "Alt+F4", "label": "F4" },
            })
        );
        assert_eq!(Shortcuts::from_json(Some(&stored), "", ""), s);
        // An entry that names no key is the default.
        let odd = json!({ "mute": { "key": "Control+Nope" }, "live": 3 });
        assert_eq!(
            Shortcuts::from_json(Some(&odd), "", ""),
            Shortcuts::default()
        );
    }

    #[test]
    fn the_old_push_to_talk_key_moves_in() {
        // Before GEL-256: only pttKey and pttKeyLabel.
        let s = Shortcuts::from_json(None, "KeyY", "Z");
        let ptt = s.user_assigned(CallAction::PushToTalk).unwrap();
        assert_eq!(ptt, &shortcut("KeyY", "Z"));
        // An egui name stored long ago is kept as it is.
        let old = Shortcuts::from_json(None, "Backtick", "Backtick");
        let ptt = old.user_assigned(CallAction::PushToTalk).unwrap();
        assert_eq!(
            (ptt.binding.code.as_str(), ptt.label.as_str()),
            ("Backtick", "Backtick")
        );
        // `shortcuts` wins, also a cleared key.
        let cleared = json!({ "pushToTalk": null });
        let s = Shortcuts::from_json(Some(&cleared), "KeyY", "Z");
        assert_eq!(s.effective(CallAction::PushToTalk), None);
        assert_eq!(Shortcuts::from_json(None, "", ""), Shortcuts::default());
    }

    #[test]
    fn a_key_taken_by_another_action_names_it() {
        let mut s = Shortcuts::default();
        let mute = default_shortcut(CallAction::Mute).unwrap();
        assert_eq!(s.holder(CallAction::Camera, &mute), Some(CallAction::Mute));
        // Its own key is no conflict.
        assert_eq!(s.holder(CallAction::Mute, &mute), None);
        // The key labelled M at another place (AZERTY's M) is the same key.
        let azerty = Shortcut::new(Binding::with(cmd().with_shift(), "Semicolon"), "M");
        assert_eq!(s.holder(CallAction::Leave, &azerty), Some(CallAction::Mute));
        // Other modifiers are another key.
        let alt_m = Shortcut::new(Binding::with(cmd().with_alt(), "KeyM"), "M");
        assert_eq!(s.holder(CallAction::Leave, &alt_m), None);
        s.clear(CallAction::Mute);
        assert_eq!(s.holder(CallAction::Camera, &mute), None);
        let f13 = shortcut("F13", "F13");
        s.assign(CallAction::PushToTalk, f13.clone());
        assert_eq!(
            s.holder(CallAction::Leave, &f13),
            Some(CallAction::PushToTalk)
        );
    }

    #[test]
    fn keys_that_type_or_do_something_else_are_refused() {
        let refused = |action, text: &str, label: &str| refusal(action, &shortcut(text, label));
        let cmd_text = |rest: &str| {
            let b = Binding::with(cmd(), rest);
            b.to_string()
        };
        // Writing would trigger these.
        assert_eq!(
            refused(CallAction::Mute, "KeyM", "M"),
            Some(Refusal::NeedsModifier)
        );
        assert_eq!(
            refused(CallAction::Mute, "Shift+KeyM", "M"),
            Some(Refusal::NeedsModifier)
        );
        assert_eq!(
            refused(CallAction::Mute, "ShiftLeft", "Shift links"),
            Some(Refusal::NeedsModifier)
        );
        // Push-to-talk keeps its single keys.
        assert_eq!(refused(CallAction::PushToTalk, "KeyV", "V"), None);
        assert_eq!(
            refused(CallAction::PushToTalk, "ControlLeft", "Control links"),
            None
        );
        // Keys that type nothing, and real combinations, are fine.
        for ok in ["F13", "Mouse4", "Pause", "Alt+KeyM", "Control+Alt+KeyM"] {
            assert_eq!(refused(CallAction::Leave, ok, ""), None, "{ok}");
        }
        assert_eq!(
            refused(CallAction::PushToTalk, "Enter", ""),
            Some(Refusal::Reserved)
        );
        assert_eq!(
            refused(CallAction::Mute, "Control+Backspace", ""),
            Some(Refusal::Reserved)
        );
        // Gelabber's own keys, named.
        let fixed = |text: &str, label: &str| match refused(CallAction::Camera, text, label) {
            Some(Refusal::Fixed(f)) => Some(f),
            _ => None,
        };
        assert_eq!(fixed(&cmd_text("Slash"), "/"), Some(Fixed::Overview));
        assert_eq!(fixed(&cmd_text("Equal"), "´"), Some(Fixed::TextSize));
        assert_eq!(fixed(&cmd_text("BracketRight"), "+"), Some(Fixed::TextSize));
        assert_eq!(fixed(&cmd_text("Digit0"), "0"), Some(Fixed::TextSize));
        assert_eq!(fixed(&cmd_text("KeyC"), "C"), Some(Fixed::Copy));
        assert_eq!(fixed(&cmd_text("KeyV"), "V"), Some(Fixed::Paste));
        // QWERTZ's Z sits at KeyY: the label decides.
        assert_eq!(fixed(&cmd_text("KeyY"), "Z"), Some(Fixed::Undo));
        assert_eq!(fixed(&cmd_text("KeyK"), "K"), Some(Fixed::Switcher));
        assert_eq!(fixed("Alt+ArrowUp", ""), Some(Fixed::Channel));
        assert_eq!(fixed("Alt+ArrowLeft", ""), Some(Fixed::BackForward));
        let shifted = Binding::with(cmd().with_shift(), "KeyS").to_string();
        assert_eq!(fixed(&shifted, "S"), Some(Fixed::SwitchServer));
        // GEL-210. QWERTZ's Y sits at KeyZ.
        let with_alt = |code: &str| Binding::with(cmd().with_alt(), code).to_string();
        assert_eq!(fixed(&with_alt("KeyZ"), "Y"), Some(Fixed::MemberList));
        assert_eq!(fixed(&with_alt("KeyV"), "V"), Some(Fixed::CallChannel));
        assert_eq!(fixed(&with_alt("KeyO"), "O"), Some(Fixed::Emoji));
        assert_eq!(fixed(&with_alt("KeyG"), "G"), Some(Fixed::Gif));
        assert_eq!(fixed(&with_alt("KeyA"), "A"), Some(Fixed::Attach));
        assert_eq!(fixed(&cmd_text("Comma"), ","), Some(Fixed::Settings));
        // Not those with other modifiers.
        let other = Binding::with(cmd().with_alt(), "KeyC").to_string();
        assert_eq!(refused(CallAction::Camera, &other, "C"), None);
        assert_eq!(
            Refusal::Fixed(Fixed::Copy).text("Strg+C"),
            "Strg+C gehört in Gelabber schon zu „Kopieren“."
        );
    }

    #[test]
    fn keys_are_named_with_the_platforms_modifiers_and_the_label() {
        let s = Shortcut::new(
            Binding::with(
                Mods {
                    ctrl: true,
                    shift: true,
                    meta: true,
                    ..Mods::NONE
                },
                "KeyY",
            ),
            "Z",
        );
        let mods = s.binding.mods;
        let named = |system: System| system.written(mods, "Z");
        assert_eq!(named(System::Linux), "Strg+Umschalt+Super+Z");
        assert_eq!(named(System::Windows), "Strg+Umschalt+Windows+Z");
        assert_eq!(named(System::Mac), "⌃⇧⌘Z");
        assert_eq!(s.text(), named(System::current()));
        assert_eq!(shortcut("Mouse4", "Maustaste 4").text(), "Maustaste 4");
    }

    #[test]
    fn the_window_takes_a_press_with_exactly_its_modifiers() {
        use egui::Key;
        let mute = shortcut("Control+Shift+KeyM", "M");
        let both = Mods {
            ctrl: true,
            shift: true,
            ..Mods::NONE
        };
        assert!(mute.pressed_by(CallAction::Mute, Key::M, Some(Key::M), both));
        assert!(!mute.pressed_by(CallAction::Mute, Key::M, Some(Key::M), Mods::NONE));
        let all = Mods { alt: true, ..both };
        assert!(!mute.pressed_by(CallAction::Mute, Key::M, Some(Key::M), all));
        // Push-to-talk on a key alone, with whatever is held.
        let v = shortcut("KeyV", "V");
        assert!(v.pressed_by(CallAction::PushToTalk, Key::V, Some(Key::V), both));
        assert!(!v.pressed_by(CallAction::Camera, Key::V, Some(Key::V), both));
    }

    #[test]
    fn the_window_matches_what_was_pressed_and_old_keys_as_before() {
        use egui::Key;
        // QWERTZ: Z recorded at the place KeyY is the key that types Z.
        assert_eq!(window_key("KeyY", "Z"), Some(WindowKey::Logical(Key::Z)));
        // Recorded before places: the stored names match as they did.
        assert_eq!(window_key("KeyZ", "Z"), Some(WindowKey::Logical(Key::Z)));
        assert_eq!(window_key("KeyA", ""), Some(WindowKey::Logical(Key::A)));
        assert_eq!(
            window_key("Backtick", "Backtick"),
            Some(WindowKey::Logical(Key::Backtick))
        );
        assert_eq!(
            window_key("Up", "Up"),
            Some(WindowKey::Logical(Key::ArrowUp))
        );
        assert_eq!(
            window_key("Minus", "Minus"),
            Some(WindowKey::Logical(Key::Minus))
        );
        assert_eq!(
            window_key("Space", "Leertaste"),
            Some(WindowKey::Logical(Key::Space))
        );
        // Keys without a character of their own in egui go by place.
        assert_eq!(
            window_key("BracketLeft", "Ü"),
            Some(WindowKey::Place(Key::OpenBracket))
        );
        assert_eq!(
            window_key("Backquote", "^"),
            Some(WindowKey::Place(Key::Backtick))
        );
        assert_eq!(
            window_key("Minus", "SS"),
            Some(WindowKey::Place(Key::Minus))
        );
        assert_eq!(window_key("", ""), None);
    }

    #[test]
    fn key_names_follow_the_interface() {
        assert_eq!(key_label("KeyV"), "V");
        assert_eq!(key_label("ControlLeft"), "Control links");
        assert_eq!(key_label("Numpad0"), "Num 0");
        // A name stored in either language is the key's own, whatever the
        // interface shows now; a typed character is not.
        assert!(named_key("Mouse4", "Maustaste 4"));
        assert!(named_key("Mouse4", "Mouse button 4"));
        assert!(named_key("ShiftLeft", "Left Shift"));
        assert!(!named_key("KeyZ", "Y"));
    }
}
