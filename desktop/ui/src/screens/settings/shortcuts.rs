//! Settings › Tastenkürzel (GEL-256): one row per call action with the
//! field that holds its keys (GEL-911). A click on the field records a key
//! or a combination with Strg, Alt, Umschalt or Super, its small cross
//! clears them. Stored on this device (`prefs`, `shortcuts`); the model is
//! `crate::shortcuts`. Ton & Video has the field of push-to-talk too.

use egui::{Id, Rect, Response, Sense, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_i18n::settings as texts;

use super::controls::{self, Named};
use super::prefs::{self, Prefs};
use crate::icons::{self, Icon};
use crate::platform::{GlobalShortcuts, GlobalStatus};
use crate::shortcuts::{
    Binding, CallAction, Fixed, Mods, Refusal, Shortcut, is_modifier_code, key_label, refusal,
    silent_key_label,
};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::tooltip::Side;
use crate::widgets::{Button, IconButton, Tooltip};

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

impl State {
    /// Takes the keys while a field records, and the answer to whether one
    /// moves here: once per frame, before the [`row`]s.
    pub(super) fn follow(&mut self, ctx: &egui::Context, p: &mut Prefs) {
        if let Some(yes) = controls::answer(ctx, MOVE)
            && let Some((action, shortcut, other)) = self.moving.take()
            && yes
        {
            p.shortcuts.clear(other);
            p.shortcuts.assign(action, shortcut);
        }
        let Some(action) = self.recording else {
            return;
        };
        let got = listen(ctx, &mut self.lone);
        take(ctx, self, p, action, got);
    }

    fn record(&mut self, action: Option<CallAction>) {
        self.recording = action;
        self.lone = None;
        self.refused = None;
    }
}

/// The page: the keys of the call's actions, then the way to every other.
pub fn area(ui: &mut Ui, s: &mut State) {
    let ctx = ui.ctx().clone();
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    s.follow(&ctx, &mut p);
    controls::group_legend(ui, texts::shortcuts_in_call());
    let global = crate::platform::global_shortcuts(&ctx);
    if let Some(GlobalStatus::Failed { reason }) = global.and_then(|g| g.status) {
        controls::hint(ui, &texts::shortcuts_window_only_note(&reason));
        ui.add_space(space::S2);
    }
    for action in CallAction::ALL {
        row(ui, s, &mut p, action, action.label());
    }
    ui.add_space(space::S4);
    if ui.add(Button::new(texts::shortcuts_all())).clicked() {
        crate::screens::shell::overlays::open_shortcuts(&ctx);
    }
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
}

/// How large a field for keys is, and the mark before it that says where
/// they work.
const FIELD: egui::Vec2 = vec2(controls::SELECT, crate::theme::control::MD);
const MARK: f32 = 16.0;

/// The setting `label` with the keys of `action`.
pub(super) fn row(ui: &mut Ui, s: &mut State, p: &mut Prefs, action: CallAction, label: &str) {
    let keys = p.shortcuts.effective(action);
    let refused = s.refused.as_ref().filter(|(a, _)| *a == action);
    // With push-to-talk on and no key the microphone stays closed.
    let silent = action == CallAction::PushToTalk && p.voice_input == "ptt" && keys.is_none();
    let hint = refused
        .map(|(_, why)| why.clone())
        .or_else(|| silent.then(|| texts::media_ptt_no_key_hint().to_owned()));
    let global = crate::platform::global_shortcuts(ui.ctx());
    let mark = reach(action, p, global.as_ref(), Os::current()).mark(action);
    let size = vec2(MARK + space::S2 + FIELD.x, FIELD.y);
    let left = ui.cursor().left();
    controls::setting_row(ui, Named::new(label).hint(hint.as_deref()), size, |ui| {
        let place = ui.max_rect();
        // Under the name the field begins where the name does.
        let (field, at) = if place.left() > left {
            let field = Rect::from_min_max(place.max - FIELD, place.max);
            (field, place.left())
        } else {
            let field = Rect::from_min_size(place.min, FIELD);
            (field, field.right() + space::S2)
        };
        if let Some((icon, words)) = mark {
            let at = Rect::from_min_size(pos2(at, place.top()), vec2(MARK, FIELD.y));
            reach_mark(ui, at, action, icon, &words);
        }
        key_field(ui, field, s, p, action, label);
    });
}

/// The small mark before the field: where its keys work.
fn reach_mark(ui: &mut Ui, at: Rect, action: CallAction, icon: Icon, words: &str) {
    let color = Theme::of(ui.ctx()).c.muted;
    icons::paint_centered(ui.painter(), icon, at, icons::SM, color);
    let id = controls::scoped(ui.ctx(), Id::unique(("gelabber-key-reach", action.id())));
    let response = ui.interact(at.expand(space::S1), id, Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, words);
    Tooltip::new(words).on_hover(&response, Side::Above);
}

/// The field with the keys, each on a cap. A click records the next ones,
/// another one or Esc stops that; the small cross at its end clears it.
fn key_field(
    ui: &mut Ui,
    rect: Rect,
    s: &mut State,
    p: &mut Prefs,
    action: CallAction,
    label: &str,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let recording = s.recording == Some(action);
    let keys = p.shortcuts.effective(action);
    let id = controls::scoped(ui.ctx(), Id::unique(("gelabber-key-field", action.id())));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let told = match &keys {
        _ if recording => texts::media_ptt_recording().to_owned(),
        Some(keys) => keys.text(),
        None => texts::shortcuts_none().to_owned(),
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_value(told.as_str()));

    let shown = crate::widgets::snap(ui.ctx(), rect);
    let field = &theme.field;
    let edge = if recording {
        field.border_focus
    } else {
        field.border
    };
    ui.painter().rect(
        shown,
        corner(field.radius),
        field.bg,
        crate::widgets::line(ui.ctx(), edge),
        StrokeKind::Inside,
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), shown, field.radius, &theme);
    }
    const CROSS: f32 = 28.0;
    let clears = keys.is_some() && !recording;
    let words = rect.shrink2(vec2(space::S2, 0.0));
    let words = words.with_max_x(rect.right() - if clears { CROSS + 4.0 } else { space::S2 });
    match keys.filter(|_| !recording) {
        Some(keys) => caps(ui, words, &keys),
        None => {
            let color = if recording { c.text } else { c.muted };
            let line = text::line(ui, &told, text::UI, color, words.width() - space::S1);
            let at = pos2(words.left() + space::S1, words.center().y);
            line.paint(ui.painter(), at - vec2(0.0, line.height() / 2.0));
        }
    }
    if clears {
        let at = pos2(rect.right() - 4.0 - CROSS / 2.0, rect.center().y);
        let at = Rect::from_center_size(at, vec2(CROSS, CROSS));
        let name = texts::shortcuts_clear(label);
        let cross = IconButton::new(Icon::Close, &name)
            .icon_size(icons::SM)
            .at(at);
        let builder = UiBuilder::new().max_rect(at).id_salt((id, "clear"));
        if controls::place(ui, builder, |ui| ui.add(cross)).clicked() {
            p.shortcuts.clear(action);
            s.record(None);
            return;
        }
    }
    if response.clicked() {
        s.record((!recording).then_some(action));
    } else if recording && pressed_elsewhere(ui, &response) {
        s.record(None);
    }
}

/// The primary button went down outside `field`.
fn pressed_elsewhere(ui: &Ui, field: &Response) -> bool {
    let at = ui.input(|i| {
        i.pointer
            .primary_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    at.is_some_and(|at| !field.rect.contains(at))
}

/// The keys side by side, each on a cap of its own; as one line where they
/// do not fit.
fn caps(ui: &Ui, rect: Rect, keys: &Shortcut) {
    const HEIGHT: f32 = 22.0;
    const PAD: f32 = 7.0;
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let style = text::META.weight(600.0);
    let blocks: Vec<Block> = keys
        .parts()
        .iter()
        .map(|key| Block::single(ui, key, style, c.text))
        .collect();
    let wide = |block: &Block| (block.width() + 2.0 * PAD).max(HEIGHT);
    let gaps = space::S1 * (blocks.len() - 1) as f32;
    if blocks.iter().map(wide).sum::<f32>() + gaps > rect.width() {
        let line = text::line(ui, &keys.text(), style, c.text, rect.width());
        let at = pos2(rect.left(), rect.center().y - line.height() / 2.0);
        line.paint(ui.painter(), at);
        return;
    }
    let mut x = rect.left();
    for block in &blocks {
        let top = rect.center().y - HEIGHT / 2.0;
        let cap = Rect::from_min_size(pos2(x, top), vec2(wide(block), HEIGHT));
        let shown = crate::widgets::snap(ui.ctx(), cap);
        ui.painter()
            .rect_filled(shown, corner(theme.radius.xs), controls::raised(&theme).0);
        block.paint(ui.painter(), cap.center() - block.size() / 2.0);
        x = cap.right() + space::S1;
    }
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
        crate::widgets::float::note(ui, texts::media_ptt_recording(), egui::Role::Status);
    } else {
        if let Some((_, why)) = &s.refused {
            crate::widgets::float::note(ui, why, egui::Role::Status);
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

/// Where the keys of an action work.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Reach {
    /// It has none.
    NoKeys,
    /// A default, a key the system binding cannot take, or a binding that
    /// failed.
    Window,
    /// The system is being asked.
    SettingUp,
    Everywhere,
    /// Everywhere, with the key the desktop reports.
    Desktop(String),
    /// Everywhere, once the Linux desktop agreed.
    Linux,
}

impl Reach {
    /// The mark before the field, where there is something to know.
    fn mark(self, action: CallAction) -> Option<(Icon, String)> {
        match self {
            Self::NoKeys | Self::Everywhere => None,
            Self::Window => Some((Icon::Screen, texts::shortcuts_window_only().to_owned())),
            Self::SettingUp => {
                let words = texts::media_ptt_global_setting_up();
                Some((Icon::Info, words.to_owned()))
            }
            Self::Desktop(keys) => Some((Icon::Info, texts::shortcuts_desktop_key(&keys))),
            Self::Linux => {
                let words = texts::media_ptt_global_linux(&hyprland_bind(action));
                Some((Icon::Info, words))
            }
        }
    }
}

fn reach(action: CallAction, p: &Prefs, global: Option<&GlobalShortcuts>, os: Os) -> Reach {
    if p.shortcuts.effective(action).is_none() {
        return Reach::NoKeys;
    }
    let Some(own) = p.shortcuts.user_assigned(action) else {
        return Reach::Window;
    };
    if os == Os::Other || !crate::platform::ptt::known(&own.binding.code) {
        return Reach::Window;
    }
    let bound = global.filter(|g| g.actions.contains(&action));
    match bound.map(|g| (g, &g.status)) {
        Some((_, None)) => Reach::SettingUp,
        Some((_, Some(GlobalStatus::Failed { .. }))) => Reach::Window,
        Some((g, Some(GlobalStatus::Bound { .. }))) if let Some(keys) = g.trigger(action) => {
            Reach::Desktop(keys.to_owned())
        }
        // Bound, or not now: outside a call, or push-to-talk while voice
        // activity is the input.
        _ if os == Os::Linux => Reach::Linux,
        _ => Reach::Everywhere,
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

    /// Where the keys of each row work: a default in the window only, a key
    /// of the user's everywhere, with what the desktop reports.
    #[test]
    fn each_row_says_where_its_key_works() {
        let p = assigned("Alt+F13", "F13");
        let of = |action, global, os| reach(action, &p, global, os);
        assert_eq!(of(CallAction::Mute, None, Os::Linux), Reach::Window);
        assert_eq!(of(CallAction::Leave, None, Os::Linux), Reach::NoKeys);
        let camera = CallAction::Camera;
        assert_eq!(of(camera, None, Os::Windows), Reach::Everywhere);
        assert_eq!(of(camera, None, Os::Linux), Reach::Linux);
        let (_, words) = Reach::Linux.mark(camera).expect("a mark");
        assert!(words.contains("„bind = , <Taste>, global, gelabber:camera“"));
        let bound = |status| GlobalShortcuts {
            actions: vec![camera],
            status,
        };
        let reported = bound(Some(GlobalStatus::Bound {
            triggers: vec![(camera, "Alt+F13".into())],
        }));
        assert_eq!(
            of(camera, Some(&reported), Os::Linux),
            Reach::Desktop("Alt+F13".into())
        );
        let asked = bound(None);
        assert_eq!(of(camera, Some(&asked), Os::Linux), Reach::SettingUp);
        let failed = bound(Some(GlobalStatus::Failed {
            reason: "kein Portal".into(),
        }));
        assert_eq!(of(camera, Some(&failed), Os::Linux), Reach::Window);
        // Where the app binds nothing outside the window.
        assert_eq!(of(camera, None, Os::Other), Reach::Window);
        assert_eq!(
            Reach::Window.mark(camera),
            Some((Icon::Screen, "Nur im Fenster".into()))
        );
    }
}
