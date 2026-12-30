//! The shortcut sheet (Strg+/, "Tastenkürzel" in the account menu) and the
//! one table of the fixed keys it lists, as on the web
//! (`shortcutSheet.ts`). What handles a key takes it from here
//! ([`take`], [`keys_of`]), or its test does, so a key that changes or
//! appears in the code without its row fails a test.

use egui::{Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2, pos2};
use gelabber_i18n::{Locale, shell};

use crate::screens::shell::common;
use crate::shortcuts::{CallAction, System};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{self, Modal, ModalWidth, TextField, scroll};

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
    line_of(row).keys
}

fn line_of(row: Row) -> &'static Line {
    SHEET
        .iter()
        .flat_map(|group| group.lines)
        .find(|line| line.row == row)
        .expect("every row stands in the sheet")
}

impl Line {
    /// The keys as `system` writes them. Which ones a German keyboard has
    /// follows the interface language: the layout is not known.
    fn shown(&self, system: System) -> String {
        let german = self.german.filter(|_| gelabber_i18n::get() == Locale::De);
        let (held, on) = german.unwrap_or(self.keys);
        let on: Vec<&str> = on.iter().map(|key| system.printed(*key)).collect();
        system.written(system.mods(held), &on.join(" / "))
    }
}

/// The keys of `row` as this system writes them: "Strg+K", "⌘K".
pub fn shown(row: Row) -> String {
    line_of(row).shown(System::current())
}

/// A tooltip that names the keys: "Posteingang (Strg+I)".
pub fn tip(label: &str, row: Row) -> String {
    format!("{label} ({})", shown(row))
}

/// One shortcut: its keys and what they do.
pub type Shortcut = (String, &'static str);

/// What does it, to find a shortcut again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    Row(Row),
    Call(CallAction),
}

/// What people use every day: it leads the sheet and is not repeated in its
/// own group.
const FIRST: [Does; 10] = [
    Does::Row(Row::Switcher),
    Does::Row(Row::Search),
    Does::Row(Row::Inbox),
    Does::Row(Row::UnreadChannel),
    Does::Row(Row::EditLast),
    Does::Row(Row::Emoji),
    Does::Call(CallAction::Mute),
    Does::Call(CallAction::Deafen),
    Does::Call(CallAction::Live),
    Does::Row(Row::Settings),
];

/// What the sheet shows (`shortcutGroups`). The call's actions show the
/// keys they have (GEL-256), none where there are none; push-to-talk's
/// only while `ptt_on`. No Mac keyboard has a menu key.
pub fn shortcut_groups(
    system: System,
    keys_of: &crate::shortcuts::Shortcuts,
    ptt_on: bool,
) -> Vec<(&'static str, Vec<Shortcut>)> {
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
                Some((Does::Call(a), (keys_of.effective(a)?.text_on(system), what)))
            })
    };
    let mut groups: Vec<(&'static str, Vec<(Does, Shortcut)>)> = SHEET
        .iter()
        .map(|group| {
            let call = group.call.then(chosen).into_iter().flatten();
            let fixed = group.lines.iter();
            let fixed = fixed.filter(|l| system != System::Mac || l.row != Row::EntryMenuKey);
            let fixed = fixed.map(|l| (Does::Row(l.row), (l.shown(system), (l.label)())));
            ((group.title)(), call.chain(fixed).collect())
        })
        .collect();
    let first = FIRST.into_iter().filter_map(|wanted| {
        groups.iter_mut().find_map(|(_, rows)| {
            let at = rows.iter().position(|(does, _)| *does == wanted)?;
            Some(rows.remove(at).1)
        })
    });
    let first = (shell::shortcuts_first(), first.collect());
    let rest = groups.into_iter().map(|(title, rows)| {
        let rows = rows.into_iter().map(|(_, shortcut)| shortcut);
        (title, rows.collect())
    });
    std::iter::once(first).chain(rest).collect()
}

/// The groups with what matches every word of `query`, by what a shortcut
/// does and by its keys.
fn matching(
    groups: Vec<(&'static str, Vec<Shortcut>)>,
    query: &str,
) -> Vec<(&'static str, Vec<Shortcut>)> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut groups = groups;
    for (_, rows) in &mut groups {
        rows.retain(|(keys, what)| {
            let text = format!("{what} {keys}").to_lowercase();
            words.iter().all(|word| text.contains(word))
        });
    }
    groups.retain(|(_, rows)| !rows.is_empty());
    groups
}

/// From this window width on the groups stand in two columns.
const TWO_COLUMNS: f32 = 900.0;
const ROW: f32 = control::SM;
const HEADING: f32 = 28.0;

/// "Tastenkürzel": a field to search them over the groups, which scroll.
pub fn show(ui: &mut Ui) -> bool {
    let ctx = ui.ctx().clone();
    let p = crate::screens::settings::prefs::get(&ctx);
    let query_id = egui::Id::unique("shortcut-query");
    if widgets::field::mounted(&ctx, query_id.with("mount")) {
        ctx.data_mut(|d| d.remove::<String>(query_id));
    }
    let mut query: String = ctx.data(|d| d.get_temp(query_id)).unwrap_or_default();
    let output = Modal::new("shortcuts", shell::shortcuts_title())
        .width(ModalWidth::Sheet)
        .search()
        .show(
            &ctx,
            |ui| {
                // The field has the focus: these keys move the list.
                let step = ui.input(|i| {
                    let page = i.content_rect().height() * 0.5;
                    let pressed = |key| f32::from(i.key_pressed(key));
                    (pressed(Key::ArrowUp) - pressed(Key::ArrowDown)) * 2.0 * ROW
                        + (pressed(Key::PageUp) - pressed(Key::PageDown)) * page
                });
                TextField::new("shortcut-query", &mut query)
                    .placeholder(shell::switcher_placeholder())
                    .search()
                    .autofocus(true)
                    .show(ui);
                ui.add_space(space::S2);
                let all = shortcut_groups(System::current(), &p.shortcuts, p.voice_input == "ptt");
                let groups = matching(all, &query);
                let color = Theme::of(ui.ctx()).c.elevated;
                let area = egui::ScrollArea::vertical()
                    .id_salt(("shortcuts", &query))
                    .auto_shrink([false, false]);
                scroll::soft(ui, area, color, space::S3, |ui| {
                    if step != 0.0 {
                        ui.scroll_with_delta(Vec2::new(0.0, step));
                    }
                    if groups.is_empty() {
                        let none = shell::switcher_empty(query.trim());
                        let color = Theme::of(ui.ctx()).c.muted;
                        ui.add_space(space::S4);
                        let said = text::label(ui, &none, text::UI, color);
                        widgets::announce(&said, egui::Role::Status, &none);
                        return;
                    }
                    let two = ctx.content_rect().width() >= TWO_COLUMNS && groups.len() > 1;
                    columns(ui, &groups, two);
                });
            },
            None,
        );
    ctx.data_mut(|d| d.insert_temp(query_id, query));
    !output.close_requested
}

/// The groups in one column, or in two of about the same height.
fn columns(ui: &mut Ui, groups: &[(&'static str, Vec<Shortcut>)], two: bool) {
    let height = |(_, rows): &(&str, Vec<Shortcut>)| HEADING + ROW * rows.len() as f32 + space::S4;
    let half = groups.iter().map(height).sum::<f32>() / 2.0;
    let mut taken = 0.0;
    let split = groups
        .iter()
        .position(|group| {
            let before = taken;
            taken += height(group);
            two && before > 0.0 && before + height(group) / 2.0 > half
        })
        .unwrap_or(groups.len());
    let place = ui.available_rect_before_wrap();
    let gap = space::S10;
    let width = if two {
        (place.width() - gap) / 2.0
    } else {
        place.width()
    };
    let mut bottom = place.top();
    for (column, groups) in [&groups[..split], &groups[split..]].into_iter().enumerate() {
        let mut at = pos2(place.left() + column as f32 * (width + gap), place.top());
        for (title, shortcuts) in groups {
            at.y = self::group_at(ui, at, width, title, shortcuts) + space::S4;
        }
        bottom = bottom.max(at.y);
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(place.min, pos2(place.right(), bottom)));
}

/// What it does left, its keys right. Returns where the group ends.
fn group_at(ui: &Ui, at: Pos2, width: f32, title: &str, shortcuts: &[Shortcut]) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter();
    let heading = Block::single(ui, title, text::GROUP, c.muted);
    let head = Rect::from_min_size(at, Vec2::new(width, HEADING));
    heading.paint(
        painter,
        pos2(at.x, head.center().y - heading.height() / 2.0),
    );
    let said = ui.interact(head, ui.scope_id().with(title), Sense::hover());
    widgets::announce(&said, egui::Role::Heading, title);
    let mut y = head.bottom();
    for (n, (keys, what)) in shortcuts.iter().enumerate() {
        // The keys first: the description gets what is left.
        let room = common::kbd_width(ui, keys) + space::S4;
        let words = Block::wrapped(ui, what, text::UI, c.text, width - room);
        let row = Rect::from_min_size(
            pos2(at.x, y),
            Vec2::new(width, (words.height() + space::S3).max(ROW)),
        );
        words.paint(
            painter,
            pos2(row.left(), row.center().y - words.height() / 2.0),
        );
        common::kbd(ui, painter, keys, row.right(), row.center().y, &theme);
        let said = ui.interact(row, ui.scope_id().with((title, n)), Sense::hover());
        widgets::announce(&said, egui::Role::ListItem, &format!("{what}, {keys}"));
        y = row.bottom();
    }
    y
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
        let groups = shortcut_groups(System::Linux, &defaults, false);
        let titles: Vec<&str> = groups.iter().map(|(t, _)| *t).collect();
        assert_eq!(
            titles,
            [
                "Die wichtigsten",
                "Allgemein",
                "Im Sprachkanal",
                "Beim Schreiben",
                "In der Nachrichtenliste",
                "In Menüs und Listen",
                "In der Bildansicht",
            ]
        );
        let first: Vec<String> = groups[0].1.iter().map(|(k, _)| k.clone()).collect();
        // Strg+Umschalt+M, D and L (⌘ for Strg on a Mac).
        let default = |a| default_shortcut(a).unwrap().text_on(System::Linux);
        assert_eq!(
            first,
            [
                "Strg+K".into(),
                "Strg+F".into(),
                "Strg+I".into(),
                "Alt+Umschalt+↑ / ↓".into(),
                "↑".into(),
                "Strg+Alt+O".into(),
                default(CallAction::Mute),
                default(CallAction::Deafen),
                default(CallAction::Live),
                "Strg+,".into(),
            ]
        );
        let voice: Vec<String> = groups[2].1.iter().map(|(k, _)| k.clone()).collect();
        assert_eq!(
            voice,
            ["Strg+Alt+V", "F", "C", "M / Leertaste"],
            "the rest of the call's"
        );
        if !cfg!(target_os = "macos") {
            assert_eq!(first[6], "Strg+Umschalt+M");
        }
        let general: Vec<(String, &str)> =
            groups[1].1.iter().map(|(k, l)| (k.clone(), *l)).collect();
        for row in [
            ("Strg+Umschalt+S", "Adresse wechseln"),
            ("Strg+Alt+Umschalt+↑ / ↓", "Zur nächsten Erwähnung"),
        ] {
            assert!(general.contains(&(row.0.to_owned(), row.1)), "{row:?}");
        }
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
            .text_on(System::Linux);
        type Groups = Vec<(&'static str, Vec<super::Shortcut>)>;
        let has = |groups: &Groups, keys: &str, what: &str| {
            let mut rows = groups.iter().flat_map(|(_, rows)| rows);
            rows.any(|(k, l)| k == keys && *l == what)
        };
        let groups = shortcut_groups(System::Linux, &keys, true);
        let hold = "Zum Sprechen gedrückt halten";
        assert!(has(&groups, "F", hold));
        assert!(has(&groups, &own_camera, "Kamera ein oder aus"));
        let mute = default(CallAction::Mute);
        assert!(has(&groups, &mute, "Stummschaltung ein oder aus"));
        let mut all = groups.iter().flat_map(|(_, rows)| rows);
        assert!(all.all(|(_, l)| *l != "Taubschaltung ein oder aus"));
        // Push-to-talk's key only while it is the voice input.
        assert!(!has(
            &shortcut_groups(System::Linux, &keys, false),
            "F",
            hold
        ));
    }

    /// GEL-909: found by what they do and by their keys, in any order of
    /// the words; a group without a hit goes.
    #[test]
    fn shortcuts_are_searched_by_words_and_keys() {
        let found = |query: &str| -> Vec<String> {
            let all = shortcut_groups(System::Linux, &Default::default(), false);
            let groups = matching(all, query).into_iter();
            groups
                .flat_map(|(title, rows)| {
                    let rows = rows.into_iter();
                    rows.map(move |(_, what)| format!("{title}: {what}"))
                })
                .collect()
        };
        assert_eq!(found("gif"), ["Beim Schreiben: GIF suchen"]);
        assert_eq!(found("strg k")[0], "Die wichtigsten: Schnell wechseln");
        assert_eq!(
            found("wechseln SCHNELL"),
            ["Die wichtigsten: Schnell wechseln"]
        );
        assert!(found("gibt es nicht").is_empty());
        assert_eq!(found("").len(), found(" ").len());
    }

    /// The message list's keys have their group, with the web's
    /// words in both languages (`shortcutGroups`, GEL-438).
    #[test]
    fn the_sheet_lists_the_message_list_keys() {
        let group = |groups: Vec<(&'static str, Vec<Shortcut>)>| {
            let (title, shortcuts) = groups[4].clone();
            let rows: Vec<(String, &str)> = shortcuts
                .into_iter()
                .map(|(keys, label)| (keys, label))
                .collect();
            (title, rows)
        };
        assert_eq!(
            group(shortcut_groups(System::Linux, &Default::default(), false)),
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
            group(shortcut_groups(System::Linux, &Default::default(), false)),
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
            let (keys, label) = shortcut_groups(System::Linux, &Default::default(), false)[1]
                .1
                .last()
                .cloned()
                .unwrap();
            (keys, label)
        };
        assert_eq!(help(), ("Strg+Umschalt+7".into(), "Diese Übersicht"));
        let _english = gelabber_i18n::on_this_thread(Locale::En);
        assert_eq!(help(), ("Ctrl+/".into(), "This overview"));
    }

    /// GEL-206: the message field's keys, those of menus and lists and the
    /// image viewer's, with the web's words, and the app's own Alt+←/→.
    #[test]
    fn the_sheet_lists_the_field_the_lists_and_the_viewer() {
        let groups = shortcut_groups(System::Linux, &Default::default(), false);
        let rows = |at: usize| -> Vec<String> {
            let rows = groups[at].1.iter();
            rows.map(|(k, l)| format!("{k}: {l}")).collect()
        };
        assert!(rows(1).contains(&"Alt+← / →: Zurück oder vorwärts".to_owned()));
        // GEL-210.
        assert!(rows(1).contains(&"Strg+Alt+Y: Mitgliederliste ein oder aus".to_owned()));
        assert!(rows(0).contains(&"Strg+,: Einstellungen öffnen".to_owned()));
        assert_eq!(
            rows(3)[..5],
            [
                "Eingabe: Senden oder speichern",
                "Umschalt+Eingabe: Neue Zeile",
                "Esc: Antwort oder Bearbeitung abbrechen",
                "Strg+Alt+G: GIF suchen",
                "Strg+Alt+A: Datei anhängen",
            ]
        );
        assert_eq!(
            rows(5),
            [
                "Umschalt+F10: Menü des Eintrags oder der Nachricht öffnen",
                "Menütaste: Menü des Eintrags oder der Nachricht öffnen",
                "↑ / ↓: Vorheriger oder nächster Eintrag",
                "Pos1 / Ende: Erster oder letzter Eintrag",
                "← / →: Untermenü öffnen oder schließen",
            ]
        );
        assert_eq!(
            rows(6),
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

    /// GEL-918: every system reads its own keys, in one notation: a Mac's
    /// symbols without a joint, ⌘ for Strg, and no menu key, which no Mac
    /// keyboard has.
    #[test]
    fn a_mac_reads_its_own_keys() {
        let keys = |system: System| -> Vec<String> {
            let groups = shortcut_groups(system, &Default::default(), false);
            let rows = groups.into_iter().flat_map(|(_, rows)| rows);
            rows.map(|(keys, _)| keys).collect()
        };
        let mac = keys(System::Mac);
        for shown in [
            "⌘K",
            "⌥⇧↑ / ↓",
            "⌥⌘O",
            "⌘,",
            "⌥⇧⌘↑ / ↓",
            "⇧↩",
            "⇧⌦ / ⌫",
            "⇧⌘7",
            "↖ / ↘",
            "⇞ / ⇟",
        ] {
            assert!(mac.contains(&shown.to_owned()), "{shown} in {mac:?}");
        }
        for foreign in ["Strg", "Umschalt", "Alt", "Eingabe", "Entf", "Pos1", "Menü"] {
            let found = mac.iter().find(|keys| keys.contains(foreign));
            assert_eq!(found, None, "{foreign} is on no Mac keyboard");
        }
        let windows = keys(System::Windows);
        assert!(windows.contains(&"Strg+K".to_owned()));
        assert!(windows.contains(&"Menütaste".to_owned()));
        for symbol in ["⌘", "⌥", "⇧", "⌃"] {
            assert!(!windows.iter().any(|keys| keys.contains(symbol)));
        }
    }
}
