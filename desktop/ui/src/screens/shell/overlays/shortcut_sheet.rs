//! The shortcut sheet (Strg+/, "Tastenkürzel" in the account menu) and the
//! one table of the fixed keys it lists, as on the web
//! (`shortcutSheet.ts`). What handles a key takes it from here
//! ([`take`], [`keys_of`]), or its test does, so a key that changes or
//! appears in the code without its row fails a test.

use egui::{Key, Modifiers, Rect, Stroke, StrokeKind, Ui, Vec2, pos2};
use gelabber_i18n::{Locale, shell};

use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Modal, hairline_h};

/// A row of the table, but for the call's actions, whose keys the user
/// picks (`crate::shortcuts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Switcher,
    Inbox,
    Search,
    SearchWide,
    ChannelList,
    MemberList,
    Channel,
    UnreadChannel,
    MentionChannel,
    Server,
    MoveServer,
    MoveChannel,
    Escape,
    ServerRead,
    Settings,
    SwitchInstance,
    History,
    TextLarger,
    TextSmaller,
    TextNormal,
    Help,
    CallChannel,
    Fullscreen,
    VoiceChat,
    FullscreenMute,
    Send,
    NewLine,
    CancelWriting,
    EditLast,
    Emoji,
    Gif,
    Attach,
    Bold,
    Italic,
    Underline,
    Message,
    MessagePage,
    MessageEnds,
    MessageReply,
    MessageReplyQuiet,
    MessageEdit,
    MessageReact,
    MessageCopy,
    MessageDelete,
    MessageDeleteNow,
    MarkUnread,
    MessageControls,
    MessageBack,
    MessagesLeave,
    FirstUnread,
    Latest,
    LatestEnd,
    EntryMenu,
    EntryMenuKey,
    Entry,
    EntryEnds,
    EntrySide,
    Picture,
    PictureZoom,
    PictureWhole,
    PictureClose,
}

/// What is held, and each key that does it with that.
type Keys = (Modifiers, &'static [Key]);

struct Line {
    row: Row,
    keys: Keys,
    /// How a German keyboard writes these keys, where it differs.
    german: Option<Keys>,
    label: fn() -> &'static str,
}

const fn line(row: Row, held: Modifiers, on: &'static [Key], label: fn() -> &'static str) -> Line {
    Line {
        row,
        keys: (held, on),
        german: None,
        label,
    }
}

struct Group {
    title: fn() -> &'static str,
    /// The keys of the call's actions come first.
    call: bool,
    lines: &'static [Line],
}

const PLAIN: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT: Modifiers = Modifiers::ALT;
const CTRL: Modifiers = Modifiers::COMMAND;
const UP_DOWN: &[Key] = &[Key::ArrowUp, Key::ArrowDown];
const LEFT_RIGHT: &[Key] = &[Key::ArrowLeft, Key::ArrowRight];

const GENERAL: &[Line] = &[
    line(Row::Switcher, CTRL, &[Key::K], shell::shortcuts_switcher),
    line(Row::Inbox, CTRL, &[Key::I], shell::shortcuts_inbox),
    line(Row::Search, CTRL, &[Key::F], shell::shortcuts_search),
    line(
        Row::SearchWide,
        CTRL.plus(SHIFT),
        &[Key::F],
        shell::shortcuts_search_wide,
    ),
    line(
        Row::ChannelList,
        CTRL.plus(ALT),
        &[Key::S],
        shell::shortcuts_channel_list,
    ),
    line(
        Row::MemberList,
        CTRL.plus(ALT),
        &[Key::Y],
        shell::shortcuts_member_list,
    ),
    line(Row::Channel, ALT, UP_DOWN, shell::shortcuts_channel),
    line(
        Row::UnreadChannel,
        ALT.plus(SHIFT),
        UP_DOWN,
        shell::shortcuts_unread_channel,
    ),
    line(
        Row::MentionChannel,
        CTRL.plus(ALT).plus(SHIFT),
        UP_DOWN,
        shell::shortcuts_mention_channel,
    ),
    line(
        Row::Server,
        CTRL.plus(ALT),
        UP_DOWN,
        shell::shortcuts_server,
    ),
    // On a focused tile of the rail (rail/order.rs, GEL-189).
    line(
        Row::MoveServer,
        CTRL.plus(SHIFT),
        UP_DOWN,
        shell::shortcuts_move_server,
    ),
    // On a focused row of the channel list (channel_moves.rs, GEL-174).
    line(
        Row::MoveChannel,
        CTRL.plus(SHIFT),
        UP_DOWN,
        shell::shortcuts_move_channel,
    ),
    // Whatever is open takes Esc first (chat `overlay_open`).
    line(Row::Escape, PLAIN, &[Key::Escape], shell::shortcuts_escape),
    line(
        Row::ServerRead,
        SHIFT,
        &[Key::Escape],
        shell::shortcuts_server_read,
    ),
    line(
        Row::Settings,
        CTRL,
        &[Key::Comma],
        shell::shortcuts_settings,
    ),
    // The desktop app's own, up to the text size (GEL-259).
    line(
        Row::SwitchInstance,
        CTRL.plus(SHIFT),
        &[Key::S],
        shell::shortcuts_switch_server,
    ),
    line(Row::History, ALT, LEFT_RIGHT, shell::shortcuts_history),
    line(
        Row::TextLarger,
        CTRL,
        &[Key::Plus],
        shell::shortcuts_text_larger,
    ),
    line(
        Row::TextSmaller,
        CTRL,
        &[Key::Minus],
        shell::shortcuts_text_smaller,
    ),
    line(
        Row::TextNormal,
        CTRL,
        &[Key::Num0],
        shell::shortcuts_text_normal,
    ),
    Line {
        // A German keyboard has no key for "/": it writes it with this one.
        german: Some((CTRL.plus(SHIFT), &[Key::Num7])),
        ..line(Row::Help, CTRL, &[Key::Slash], shell::shortcuts_help)
    },
];

const VOICE: &[Line] = &[
    line(
        Row::CallChannel,
        CTRL.plus(ALT),
        &[Key::V],
        shell::shortcuts_call_channel,
    ),
    line(
        Row::Fullscreen,
        PLAIN,
        &[Key::F],
        shell::shortcuts_fullscreen,
    ),
    line(
        Row::VoiceChat,
        PLAIN,
        &[Key::C],
        shell::shortcuts_voice_chat,
    ),
    line(
        Row::FullscreenMute,
        PLAIN,
        &[Key::M, Key::Space],
        shell::shortcuts_fullscreen_mute,
    ),
];

const WRITING: &[Line] = &[
    line(Row::Send, PLAIN, &[Key::Enter], shell::shortcuts_send),
    line(
        Row::NewLine,
        SHIFT,
        &[Key::Enter],
        shell::shortcuts_new_line,
    ),
    line(
        Row::CancelWriting,
        PLAIN,
        &[Key::Escape],
        shell::shortcuts_cancel_writing,
    ),
    line(
        Row::EditLast,
        PLAIN,
        &[Key::ArrowUp],
        shell::shortcuts_edit_last,
    ),
    line(
        Row::Emoji,
        CTRL.plus(ALT),
        &[Key::O],
        shell::shortcuts_emoji,
    ),
    line(Row::Gif, CTRL.plus(ALT), &[Key::G], shell::shortcuts_gif),
    line(
        Row::Attach,
        CTRL.plus(ALT),
        &[Key::A],
        shell::shortcuts_attach,
    ),
    line(Row::Bold, CTRL, &[Key::B], shell::shortcuts_bold),
    line(Row::Italic, CTRL, &[Key::I], shell::shortcuts_italic),
    line(Row::Underline, CTRL, &[Key::U], shell::shortcuts_underline),
];

const MESSAGES: &[Line] = &[
    line(Row::Message, PLAIN, UP_DOWN, shell::shortcuts_message),
    line(
        Row::MessagePage,
        PLAIN,
        &[Key::PageUp, Key::PageDown],
        shell::shortcuts_message_page,
    ),
    line(
        Row::MessageEnds,
        PLAIN,
        &[Key::Home, Key::End],
        shell::shortcuts_message_ends,
    ),
    line(
        Row::MessageReply,
        PLAIN,
        &[Key::R],
        shell::shortcuts_message_reply,
    ),
    line(
        Row::MessageReplyQuiet,
        SHIFT,
        &[Key::R],
        shell::shortcuts_message_reply_quiet,
    ),
    line(
        Row::MessageEdit,
        PLAIN,
        &[Key::E],
        shell::shortcuts_message_edit,
    ),
    line(
        Row::MessageReact,
        PLAIN,
        &[Key::Plus],
        shell::shortcuts_message_react,
    ),
    line(
        Row::MessageCopy,
        PLAIN,
        &[Key::C],
        shell::shortcuts_message_copy,
    ),
    line(
        Row::MessageDelete,
        PLAIN,
        &[Key::Delete, Key::Backspace],
        shell::shortcuts_message_delete,
    ),
    line(
        Row::MessageDeleteNow,
        SHIFT,
        &[Key::Delete, Key::Backspace],
        shell::shortcuts_message_delete_now,
    ),
    line(
        Row::MessageControls,
        PLAIN,
        &[Key::Tab, Key::ArrowRight, Key::Enter],
        shell::shortcuts_message_controls,
    ),
    line(
        Row::MessageBack,
        PLAIN,
        &[Key::ArrowLeft, Key::Escape],
        shell::shortcuts_message_back,
    ),
    line(
        Row::MessagesLeave,
        PLAIN,
        &[Key::Escape],
        shell::shortcuts_messages_leave,
    ),
    line(
        Row::FirstUnread,
        SHIFT,
        &[Key::PageUp],
        shell::shortcuts_first_unread,
    ),
    line(
        Row::Latest,
        SHIFT,
        &[Key::PageDown],
        shell::shortcuts_latest,
    ),
    line(Row::LatestEnd, CTRL, &[Key::End], shell::shortcuts_latest),
];

const LISTS: &[Line] = &[
    line(
        Row::EntryMenu,
        SHIFT,
        &[Key::F10],
        shell::shortcuts_entry_menu,
    ),
    line(
        Row::EntryMenuKey,
        PLAIN,
        &[Key::Menu],
        shell::shortcuts_entry_menu,
    ),
    line(Row::Entry, PLAIN, UP_DOWN, shell::shortcuts_entry),
    line(
        Row::EntryEnds,
        PLAIN,
        &[Key::Home, Key::End],
        shell::shortcuts_entry_ends,
    ),
    line(
        Row::EntrySide,
        PLAIN,
        LEFT_RIGHT,
        shell::shortcuts_entry_side,
    ),
];

const VIEWER: &[Line] = &[
    line(Row::Picture, PLAIN, LEFT_RIGHT, shell::shortcuts_picture),
    line(
        Row::PictureZoom,
        PLAIN,
        &[Key::Plus, Key::Minus],
        shell::shortcuts_picture_zoom,
    ),
    line(
        Row::PictureWhole,
        PLAIN,
        &[Key::Num0],
        shell::shortcuts_picture_whole,
    ),
    line(
        Row::PictureClose,
        PLAIN,
        &[Key::Escape],
        shell::shortcuts_picture_close,
    ),
];

const fn group(title: fn() -> &'static str, lines: &'static [Line]) -> Group {
    Group {
        title,
        call: false,
        lines,
    }
}

const SHEET: &[Group] = &[
    group(shell::shortcuts_general, GENERAL),
    Group {
        call: true,
        ..group(shell::shortcuts_voice, VOICE)
    },
    group(shell::shortcuts_writing, WRITING),
    group(shell::shortcuts_messages, MESSAGES),
    group(shell::shortcuts_lists, LISTS),
    group(shell::shortcuts_viewer, VIEWER),
];

/// Whether a key of `row` was pressed; takes it from the input.
pub fn take(input: &mut egui::InputState, row: Row) -> bool {
    let (held, on) = keys_of(row);
    on.iter().any(|key| input.consume_key(held, *key))
}

/// Presses the `n`th key of `row`, as the sheet names it.
#[cfg(test)]
pub fn press<S>(harness: &mut egui_kittest::Harness<'_, S>, row: Row, n: usize) {
    let (held, on) = keys_of(row);
    harness.key_press_modifiers(held, on[n]);
}

/// The keys of `row`: what is held, and each key that does it with that.
pub fn keys_of(row: Row) -> Keys {
    SHEET
        .iter()
        .flat_map(|group| group.lines)
        .find(|line| line.row == row)
        .expect("every row stands in the sheet")
        .keys
}

/// A key as the keyboard prints it.
fn printed(key: Key) -> &'static str {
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
        Key::Enter => shell::keys_enter(),
        Key::Home => shell::keys_home(),
        Key::End => shell::keys_end(),
        Key::PageUp => shell::keys_page_up(),
        Key::PageDown => shell::keys_page_down(),
        Key::Delete => shell::keys_delete(),
        Key::Backspace => shell::keys_backspace(),
        Key::Space => shell::keys_space(),
        Key::Menu => shell::keys_menu(),
        other => other.name(),
    }
}

impl Line {
    /// The keys as a non-Mac keyboard prints them. Which one follows the
    /// interface language: the layout is not known.
    fn shown(&self) -> Vec<String> {
        let german = self.german.filter(|_| gelabber_i18n::get() == Locale::De);
        let (held, on) = german.unwrap_or(self.keys);
        let on: Vec<&str> = on.iter().map(|key| printed(*key)).collect();
        [
            (held.command, shell::keys_ctrl()),
            (held.alt, shell::keys_alt()),
            (held.shift, shell::keys_shift()),
        ]
        .into_iter()
        .filter(|(held, _)| *held)
        .map(|(_, name)| name.to_owned())
        .chain([on.join(" / ")])
        .collect()
    }
}

/// One shortcut: its keys and what they do.
pub type Shortcut = (Vec<String>, &'static str);

/// What the sheet shows (`shortcutGroups`). The call's actions show the
/// keys they have (GEL-256), none where there are none; push-to-talk's
/// only while `ptt_on`.
pub fn shortcut_groups(
    keys_of: &crate::shortcuts::Shortcuts,
    ptt_on: bool,
) -> Vec<(&'static str, Vec<Shortcut>)> {
    use crate::shortcuts::CallAction;
    let chosen = || {
        CallAction::ALL
            .into_iter()
            .filter(|a| *a != CallAction::PushToTalk || ptt_on)
            .filter_map(|a| {
                let what = match a {
                    CallAction::PushToTalk => shell::shortcuts_push_to_talk(),
                    CallAction::Mute => shell::shortcuts_mute(),
                    CallAction::Deafen => shell::shortcuts_deafen(),
                    CallAction::Camera => shell::shortcuts_camera(),
                    CallAction::Live => shell::shortcuts_live(),
                    CallAction::Leave => shell::shortcuts_leave(),
                    CallAction::VoiceInput => shell::shortcuts_voice_input(),
                };
                Some((keys_of.effective(a)?.parts(), what))
            })
    };
    SHEET
        .iter()
        .map(|group| {
            let call = group.call.then(chosen).into_iter().flatten();
            let fixed = group.lines.iter().map(|l| (l.shown(), (l.label)()));
            ((group.title)(), call.chain(fixed).collect())
        })
        .collect()
}

const KBD: TextStyle = TextStyle::new(12.0, 600.0, 1.4);

/// "Tastenkürzel": each group under its caps heading (`.shortcut-group-title`,
/// gap 20 between groups), description left, keys right, a hairline
/// between rows.
pub fn show(ui: &mut Ui) -> bool {
    let ctx = ui.ctx().clone();
    let p = crate::screens::settings::prefs::get(&ctx);
    let groups = shortcut_groups(&p.shortcuts, p.voice_input == "ptt");
    let output = Modal::new("shortcuts", shell::shortcuts_title()).show(
        &ctx,
        |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            let width = ui.available_width();
            for (g, (title, shortcuts)) in groups.iter().enumerate() {
                if g > 0 {
                    ui.add_space(20.0);
                }
                let heading = Block::single(ui, &title.to_uppercase(), text::CAPS, c.muted);
                let (head, response) = ui.allocate_exact_size(
                    Vec2::new(width, heading.height() + 2.0),
                    egui::Sense::hover(),
                );
                heading.paint(ui.painter(), head.min);
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, *title));
                for (i, (keys, label)) in shortcuts.iter().enumerate() {
                    // The keys first: the description gets what is left.
                    let blocks: Vec<Block> = keys
                        .iter()
                        .map(|k| Block::single(ui, k, KBD, c.text))
                        .collect();
                    let kbd_w: Vec<f32> = blocks
                        .iter()
                        .map(|b| (b.width() + 16.0).max(26.0))
                        .collect();
                    let keys_w = kbd_w.iter().sum::<f32>() + 4.0 * (blocks.len() - 1) as f32;
                    let desc = Block::wrapped(ui, label, text::UI, c.text, width - keys_w - 16.0);
                    let kbd_h = KBD.line_px() + 4.0 + 3.0;
                    let h = 20.0 + desc.height().max(kbd_h);
                    let last = i + 1 == shortcuts.len();
                    let (row, _) = ui.allocate_exact_size(
                        Vec2::new(width, h + if last { 0.0 } else { 1.0 }),
                        egui::Sense::hover(),
                    );
                    let mid = row.top() + h / 2.0;
                    let painter = ui.painter();
                    desc.paint(painter, pos2(row.left(), mid - desc.height() / 2.0));
                    let mut x = row.right() - keys_w;
                    for (b, w) in blocks.iter().zip(&kbd_w) {
                        let r =
                            Rect::from_min_size(pos2(x, mid - kbd_h / 2.0), Vec2::new(*w, kbd_h));
                        let r = crate::widgets::snap(ui.ctx(), r);
                        painter.rect(
                            r,
                            corner(theme.radius.xs),
                            c.border_strong,
                            Stroke::NONE,
                            StrokeKind::Inside,
                        );
                        // 1px sides and top, a 2px bottom edge.
                        let face = Rect::from_min_max(
                            r.min + Vec2::splat(1.0),
                            r.max - Vec2::new(1.0, 2.0),
                        );
                        painter.rect_filled(face, corner(theme.radius.xs - 1.0), c.surface);
                        b.paint(painter, pos2(r.center().x - b.width() / 2.0, r.top() + 3.0));
                        x += w + 4.0;
                    }
                    if !last {
                        hairline_h(
                            painter,
                            &theme,
                            row.left()..=row.right(),
                            row.bottom() - 1.0,
                        );
                    }
                }
            }
        },
        None,
    );
    !output.close_requested
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sheet lists what the keys do: the call's in their own group,
    /// push-to-talk only with a key, as `shortcutGroups` on the web.
    #[test]
    fn the_sheet_groups_the_call_keys() {
        use crate::shortcuts::{Binding, CallAction, Shortcuts, default_shortcut};
        type Keys = crate::shortcuts::Shortcut;
        let defaults = Shortcuts::default();
        let groups = shortcut_groups(&defaults, false);
        let titles: Vec<&str> = groups.iter().map(|(t, _)| *t).collect();
        assert_eq!(
            titles,
            [
                "Allgemein",
                "Im Sprachkanal",
                "Beim Schreiben",
                "In der Nachrichtenliste",
                "In Menüs und Listen",
                "In der Bildansicht",
            ]
        );
        let voice: Vec<String> = groups[1].1.iter().map(|(k, _)| k.join("+")).collect();
        // Strg+Umschalt+M, D and L (⌘ for Strg on a Mac).
        let default = |a| default_shortcut(a).unwrap().parts().join("+");
        assert_eq!(
            voice,
            [
                default(CallAction::Mute),
                default(CallAction::Deafen),
                default(CallAction::Live),
                "Strg+Alt+V".into(),
                "F".into(),
                "C".into(),
                "M / Leertaste".into()
            ]
        );
        if !cfg!(target_os = "macos") {
            assert_eq!(voice[0], "Strg+Umschalt+M");
        }
        assert!(
            groups[0]
                .1
                .iter()
                .any(|(k, _)| k.join("+") == "Strg+Umschalt+S")
        );
        // GEL-221: the inbox right after the switcher.
        let first: Vec<String> = groups[0]
            .1
            .iter()
            .take(2)
            .map(|(k, _)| k.join("+"))
            .collect();
        assert_eq!(first, ["Strg+K", "Strg+I"]);
        assert_eq!(groups[0].1[1].1, "Posteingang öffnen");
        // GEL-213: the mention step right after the unread one.
        let general: Vec<(String, &str)> =
            groups[0].1.iter().map(|(k, l)| (k.join("+"), *l)).collect();
        let unread = general
            .iter()
            .position(|(k, _)| k == "Alt+Umschalt+↑ / ↓")
            .expect("the unread step");
        assert_eq!(
            general[unread + 1],
            (
                "Strg+Alt+Umschalt+↑ / ↓".to_owned(),
                "Vorheriger oder nächster Kanal mit Erwähnung"
            )
        );
        // GEL-259: the text size's keys, the desktop app's own.
        let at = general
            .iter()
            .position(|(k, _)| k == "Strg++")
            .expect("the text size");
        assert_eq!(
            general[at..at + 3],
            [
                ("Strg++".to_owned(), "Text größer"),
                ("Strg+-".to_owned(), "Text kleiner"),
                ("Strg+0".to_owned(), "Text in normaler Größe (100 %)"),
            ]
        );
        // GEL-256: the keys the user assigned, none for a cleared one.
        let mut keys = Shortcuts::default();
        keys.assign(CallAction::PushToTalk, Keys::new(Binding::key("KeyF"), "F"));
        keys.assign(
            CallAction::Camera,
            Keys::new(Binding::parse("Alt+F13").unwrap(), "F13"),
        );
        keys.clear(CallAction::Deafen);
        let own_camera = keys
            .effective(CallAction::Camera)
            .unwrap()
            .parts()
            .join("+");
        let rows = |groups: &[(&str, Vec<super::Shortcut>)]| -> Vec<(String, &'static str)> {
            groups[1]
                .1
                .iter()
                .take(4)
                .map(|(k, l)| (k.join("+"), *l))
                .collect()
        };
        assert_eq!(
            rows(&shortcut_groups(&keys, true)),
            [
                ("F".into(), "Zum Sprechen gedrückt halten"),
                (default(CallAction::Mute), "Stummschaltung ein oder aus"),
                (own_camera.clone(), "Kamera ein oder aus"),
                (default(CallAction::Live), "Live gehen oder Live beenden"),
            ]
        );
        // Push-to-talk's key only while it is the voice input.
        assert_eq!(
            rows(&shortcut_groups(&keys, false))[0],
            (default(CallAction::Mute), "Stummschaltung ein oder aus")
        );
    }

    /// The message list's keys have their group, with the web's
    /// words in both languages (`shortcutGroups`, GEL-438).
    #[test]
    fn the_sheet_lists_the_message_list_keys() {
        let group = |groups: Vec<(&'static str, Vec<Shortcut>)>| {
            let (title, shortcuts) = groups[3].clone();
            let rows: Vec<(String, &str)> = shortcuts
                .into_iter()
                .map(|(keys, label)| (keys.join("+"), label))
                .collect();
            (title, rows)
        };
        assert_eq!(
            group(shortcut_groups(&Default::default(), false)),
            (
                "In der Nachrichtenliste",
                vec![
                    ("↑ / ↓".into(), "Vorherige oder nächste Nachricht"),
                    (
                        "Bild ↑ / Bild ↓".into(),
                        "Einen Bildschirm nach oben oder unten"
                    ),
                    ("Pos1 / Ende".into(), "Erste oder letzte geladene Nachricht"),
                    ("R".into(), "Antworten"),
                    ("Umschalt+R".into(), "Antworten ohne Benachrichtigung"),
                    ("E".into(), "Eigene Nachricht bearbeiten"),
                    ("+".into(), "Reaktion auswählen"),
                    ("C".into(), "Text kopieren"),
                    ("Entf / Rücktaste".into(), "Nachricht löschen"),
                    (
                        "Umschalt+Entf / Rücktaste".into(),
                        "Nachricht ohne Nachfrage löschen"
                    ),
                    (
                        "Tab / → / Eingabe".into(),
                        "Zu Links, Reaktionen und Aktionen der Nachricht"
                    ),
                    ("← / Esc".into(), "Zurück zur Nachricht"),
                    ("Esc".into(), "Von der Nachricht zum Eingabefeld"),
                    ("Umschalt+Bild ↑".into(), "Zur ersten ungelesenen Nachricht"),
                    ("Umschalt+Bild ↓".into(), "Zur neuesten Nachricht"),
                    ("Strg+Ende".into(), "Zur neuesten Nachricht"),
                ]
            )
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            group(shortcut_groups(&Default::default(), false)),
            (
                "In the message list",
                vec![
                    ("↑ / ↓".into(), "Previous or next message"),
                    ("Page Up / Page Down".into(), "One screen up or down"),
                    ("Home / End".into(), "First or last loaded message"),
                    ("R".into(), "Reply"),
                    ("Shift+R".into(), "Reply without a notification"),
                    ("E".into(), "Edit your own message"),
                    ("+".into(), "Pick a reaction"),
                    ("C".into(), "Copy the text"),
                    ("Delete / Backspace".into(), "Delete the message"),
                    (
                        "Shift+Delete / Backspace".into(),
                        "Delete the message without asking"
                    ),
                    (
                        "Tab / → / Enter".into(),
                        "To the message's links, reactions and actions"
                    ),
                    ("← / Esc".into(), "Back to the message"),
                    ("Esc".into(), "From the message to the message field"),
                    ("Shift+Page Up".into(), "Jump to the first unread message"),
                    ("Shift+Page Down".into(), "Jump to the newest message"),
                    ("Ctrl+End".into(), "Jump to the newest message"),
                ]
            )
        );
    }

    /// The sheet's own key follows the interface language, not the
    /// keyboard's layout (GEL-206).
    #[test]
    fn the_sheet_names_its_own_key_per_language() {
        let help = || {
            let (keys, label) = shortcut_groups(&Default::default(), false)[0]
                .1
                .last()
                .cloned()
                .unwrap();
            (keys.join("+"), label)
        };
        assert_eq!(help(), ("Strg+Umschalt+7".into(), "Diese Übersicht"));
        let _english = gelabber_i18n::on_this_thread(Locale::En);
        assert_eq!(help(), ("Ctrl+/".into(), "This overview"));
    }

    /// GEL-206: the message field's keys, those of menus and lists and the
    /// image viewer's, with the web's words, and the app's own Alt+←/→.
    #[test]
    fn the_sheet_lists_the_field_the_lists_and_the_viewer() {
        let groups = shortcut_groups(&Default::default(), false);
        let rows = |at: usize| -> Vec<String> {
            let rows = groups[at].1.iter();
            rows.map(|(k, l)| format!("{}: {l}", k.join("+"))).collect()
        };
        assert!(rows(0).contains(&"Alt+← / →: Zurück oder vorwärts".to_owned()));
        // GEL-210.
        for row in [
            "Strg+Alt+Y: Mitgliederliste oder Profil ein- oder ausblenden",
            "Strg+,: Einstellungen öffnen",
        ] {
            assert!(rows(0).contains(&row.to_owned()), "{row}");
        }
        assert_eq!(
            rows(2)[..7],
            [
                "Eingabe: Nachricht senden oder Bearbeitung speichern",
                "Umschalt+Eingabe: Neue Zeile",
                "Esc: Antwort oder Bearbeitung abbrechen",
                "↑: Im leeren Eingabefeld: letzte eigene Nachricht bearbeiten",
                "Strg+Alt+O: Emoji einfügen",
                "Strg+Alt+G: GIF suchen",
                "Strg+Alt+A: Datei anhängen",
            ]
        );
        assert_eq!(
            rows(4),
            [
                "Umschalt+F10: Menü des Eintrags oder der Nachricht öffnen",
                "Menütaste: Menü des Eintrags oder der Nachricht öffnen",
                "↑ / ↓: Vorheriger oder nächster Eintrag",
                "Pos1 / Ende: Im Menü: erster oder letzter Eintrag",
                "← / →: Im Menü: Untermenü schließen oder öffnen, in Listen: zwischen Eintrag und Aktionen wechseln",
            ]
        );
        assert_eq!(
            rows(5),
            [
                "← / →: Vorheriges oder nächstes Bild",
                "+ / -: Vergrößern oder verkleinern",
                "0: Ganzes Bild zeigen",
                "Esc: Bildansicht schließen",
            ]
        );
    }

    /// Every key with every set of modifiers that `handles` takes and no
    /// line of these groups names.
    fn unlisted(groups: &[&[Line]], handles: impl Fn(Key, Modifiers) -> bool) -> Vec<String> {
        // Handled with Umschalt as without it: some keyboards need it.
        let either_shift = [Key::Slash, Key::Plus, Key::Minus, Key::Num0];
        // The same key as "+" on many keyboards.
        let named = |key| if key == Key::Equals { Key::Plus } else { key };
        let mut missing = Vec::new();
        for key in Key::ALL {
            for held in 0..8 {
                let held = Modifiers {
                    alt: held & 1 != 0,
                    shift: held & 2 != 0,
                    ctrl: held & 4 != 0,
                    command: held & 4 != 0,
                    mac_cmd: false,
                };
                let listed = groups.iter().copied().flatten().any(|line| {
                    let (with, on) = line.keys;
                    on.contains(&named(*key))
                        && with.command == held.command
                        && with.alt == held.alt
                        && (with.shift == held.shift || either_shift.contains(&named(*key)))
                });
                if handles(*key, held) && !listed {
                    missing.push(format!("{held:?} {key:?}"));
                }
            }
        }
        missing
    }

    #[test]
    fn every_key_of_the_workspace_has_a_row() {
        use crate::screens::chat::pane::{Focus, conversation_key};
        use crate::screens::settings::text_size;
        use crate::screens::shell;
        let nothing: Vec<String> = Vec::new();
        let opens = |key, held| super::super::opens(key, held, false).is_some();
        assert_eq!(unlisted(&[GENERAL], opens), nothing);
        let steps = |key, held| shell::shell_key(key, held).is_some();
        assert_eq!(unlisted(&[GENERAL, VOICE, WRITING], steps), nothing);
        let sizes = |key, held| {
            let press = egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: held,
            };
            text_size::step_of(&press).is_some()
        };
        assert_eq!(unlisted(&[GENERAL], sizes), nothing);
        let jumps = |key, held| conversation_key(key, held, Focus::Elsewhere).is_some();
        assert_eq!(unlisted(&[MESSAGES], jumps), nothing);
    }

    #[test]
    fn every_key_of_a_message_and_the_format_bar_has_a_row() {
        use crate::screens::chat::{format_bar, message_keys::message_key};
        let nothing: Vec<String> = Vec::new();
        let does = |key, held| message_key(key, held).is_some();
        assert_eq!(unlisted(&[MESSAGES], does), nothing);
        let formats = |key, held| format_bar::format_key(key, held).is_some();
        assert_eq!(unlisted(&[WRITING], formats), nothing);
    }

    /// And the other way round: the keys the sheet names do it.
    #[test]
    fn the_rows_name_the_keys_that_work() {
        use super::super::Opens;
        use crate::screens::chat::composer::Tool;
        use crate::screens::shell::{ShellKey, Step, shell_key};
        let key = |row, n: usize| {
            let (held, on) = keys_of(row);
            (on[n], held)
        };
        for (row, what) in [
            (Row::Switcher, Opens::Switcher),
            (Row::Inbox, Opens::Inbox),
            (Row::Help, Opens::Shortcuts),
        ] {
            let (on, held) = key(row, 0);
            assert_eq!(super::super::opens(on, held, false), Some(what));
        }
        for (row, does) in [
            (Row::ChannelList, ShellKey::Fold),
            (Row::MemberList, ShellKey::Members),
            (Row::Settings, ShellKey::Settings),
            (Row::CallChannel, ShellKey::Call),
            (Row::Emoji, ShellKey::Tool(Tool::Emoji)),
            (Row::Gif, ShellKey::Tool(Tool::Gif)),
            (Row::Attach, ShellKey::Tool(Tool::Attach)),
        ] {
            let (on, held) = key(row, 0);
            assert_eq!(shell_key(on, held), Some(does));
        }
        for (row, step) in [
            (Row::Channel, Step::Channel),
            (Row::UnreadChannel, Step::Unread),
            (Row::MentionChannel, Step::Mention),
            (Row::Server, Step::Server),
        ] {
            for (n, by) in [(0, -1), (1, 1)] {
                let (on, held) = key(row, n);
                assert_eq!(shell_key(on, held), Some(ShellKey::Step(step, by)));
            }
        }
    }
}
