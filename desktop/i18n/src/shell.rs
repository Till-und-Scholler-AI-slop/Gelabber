//! The app's frame (web/src/i18n/catalogs/shell.ts): the sidebars' frame,
//! server rail, user panel, quick switcher, shortcuts, row menus,
//! connection notices, the welcome page and the typing line. The client
//! crate's own lines (connection errors, a kick or ban) are here too.
//! Direct messages have `dms`, servers and channels `servers`.

use crate::{Locale, get, plural};

crate::strings! {
    sidebar_label = "Navigation" | "Navigation";
    sidebar_loading_label = "Navigation wird geladen" | "Loading navigation";

    channel_list_toggle = "Kanalliste" | "Channel list";
    channel_list_show = "Kanalliste einblenden" | "Show channel list";
    channel_list_hide = "Kanalliste ausblenden" | "Hide channel list";
    edge_channels_label = "Breite der Kanalliste" | "Channel list width";
    edge_members_label = "Breite der Mitgliederliste" | "Member list width";
    edge_hint = "Ziehen zum Ändern der Breite, Doppelklick für die Standardbreite"
        | "Drag to change the width, double-click for the default width";

    logout_title = "Von Gelabber abmelden?" | "Sign out of Gelabber?";
    logout_ends_call = "Du verlässt dabei den Sprachkanal."
        | "This makes you leave the voice channel.";
    logout_loses_unsent = "Noch nicht gesendete Nachrichten gehen verloren."
        | "Messages you haven’t sent yet will be lost.";
    logout_loses_edit = "Deine offene Bearbeitung geht verloren."
        | "Your open edit will be lost.";
    logout_loses_settings = "Deine ungespeicherten Änderungen in den Servereinstellungen gehen verloren."
        | "Your unsaved changes in the server settings will be lost.";
    logout_dont_ask = "Auf diesem Gerät nicht mehr fragen" | "Don’t ask again on this device";
    logout_confirm = "Abmelden" | "Sign out";

    connection_offline = "Keine Verbindung – dein Gerät ist offline"
        | "No connection – your device is offline";
    connection_reconnecting = "Keine Verbindung – wird wiederhergestellt…"
        | "No connection – reconnecting…";
    connection_restored = "Verbindung wiederhergestellt" | "Connection restored";
    /// The desktop app's own: TLS turned the connection down.
    connection_certificate = "Keine Verbindung – das Zertifikat des Servers wird nicht akzeptiert"
        | "No connection – the server’s certificate is not accepted";
    /// The desktop app's own: the server turned the upgrade down.
    connection_refused = "Keine Verbindung – vom Server abgelehnt"
        | "No connection – refused by the server";
    /// The account is over its socket limit (GEL-541).
    connection_too_many = "In diesem Konto sind zu viele Gelabber-Fenster offen. Schließ eines, um dich zu verbinden."
        | "Too many Gelabber windows are open for this account. Close one to connect.";

    // The operator's notice for everyone (GEL-308): its title when it
    // names no time, and its close button.
    operator_notice_maintenance = "Wartung" | "Maintenance";
    operator_notice_outage = "Störung" | "Outage";
    operator_notice_close = "Hinweis schließen" | "Close notice";

    user_panel_settings = "Einstellungen" | "Settings";

    // Manual presence (#590), web shell `presenceMode.*`.
    presence_mode_label = "Anwesenheit" | "Presence";
    presence_mode_auto = "Automatisch" | "Automatic";
    presence_mode_idle = "Abwesend" | "Away";
    presence_mode_dnd = "Nicht stören" | "Do not disturb";
    presence_mode_invisible = "Unsichtbar" | "Invisible";
    presence_mode_for = "Wie lange?" | "For how long?";
    presence_mode_hint_dnd = "Keine Töne, Hinweise und Pushes. Ungelesenes zählt weiter."
        | "No sounds, pop-ups or pushes. Unread messages still count.";
    presence_mode_hint_invisible = "Andere sehen dich offline. In einem Sprachkanal sieht dich jeder, der den Kanal sieht."
        | "Others see you offline. In a voice channel, everyone who can see it sees you.";
    presence_mode_not_saved = "Anwesenheit nicht geändert." | "Presence not changed.";
    user_panel_menu_label = "Benutzermenü" | "User menu";
    /// The avatar's popover: the status card and the account's entries.
    user_panel_account_label = "Benutzerkonto" | "User account";
    user_panel_edit_profile = "Profil bearbeiten" | "Edit profile";
    user_panel_sign_out = "Abmelden" | "Sign out";
    user_panel_status = "Statustext" | "Status text";
    user_panel_saving = "Speichert…" | "Saving…";
    /// The status editor (GEL-111) of the account menu and Settings › Profil.
    status_emoji_choose = "Status-Emoji wählen" | "Choose status emoji";
    status_emoji_change = "Status-Emoji ändern" | "Change status emoji";
    /// The emoji picker's title; picking the chosen emoji again removes it.
    status_emoji_pick = "Emoji für deinen Status" | "Emoji for your status";
    status_clear_after = "Löschen nach" | "Clear after";
    status_clear_today = "Heute" | "Today";
    status_clear_never = "Nicht löschen" | "Don't clear";
    /// The desktop app's own menu item: back to the instance setup.
    user_panel_switch_server = "Instanz wechseln …" | "Switch instance…";

    /// Several accounts of one instance signed in at once (GEL-281).
    accounts_switch = "Konto wechseln" | "Switch account";
    accounts_add = "Konto hinzufügen" | "Add account";
    accounts_full = "Höchstens 5 Konten" | "At most 5 accounts";
    accounts_sign_out_all = "Von allen Konten abmelden" | "Sign out of all accounts";
    accounts_switch_title = "Konto wechseln?" | "Switch account?";
    accounts_switch_confirm = "Wechseln" | "Switch";
    accounts_sign_out_all_title = "Von allen Konten abmelden?" | "Sign out of all accounts?";
    accounts_sign_out_all_confirm = "Alle abmelden" | "Sign out of all";
    accounts_signed_in = "Angemeldete Konten" | "Signed-in accounts";
    accounts_gone = "Das Konto ist nicht mehr angemeldet." | "That account is no longer signed in.";

    row_menu_not_saved = "Nicht gespeichert." | "Not saved.";
    row_menu_mark_read = "Als gelesen markieren" | "Mark as read";
    row_menu_mark_all_dms_read = "Alle Direktnachrichten als gelesen markieren"
        | "Mark all direct messages as read";
    /// Every conversation, from the DM button's menu and the quick
    /// switcher (GEL-225).
    mark_everything_read = "Alles als gelesen markieren" | "Mark everything as read";
    row_menu_not_marked_read = "Nicht als gelesen markiert." | "Not marked as read.";
    row_menu_unmute = "Stummschaltung aufheben" | "Unmute";
    row_menu_mute = "Stummschalten" | "Mute";
    /// A channel muted through its server (GEL-199).
    row_menu_unmute_server = "Server-Stummschaltung aufheben" | "Unmute server";
    row_menu_unmute_category = "Stummschaltung der Kategorie aufheben" | "Unmute category";
    /// The level submenu; its second line names the level that holds.
    row_menu_notify_about = "Benachrichtigen bei" | "Notify me about";
    row_menu_unmute_chat = "Chat-Stummschaltung aufheben" | "Unmute chat";
    row_menu_mute_chat = "Chat stummschalten" | "Mute chat";
    row_menu_chat_notifications = "Chat-Benachrichtigungen" | "Chat notifications";
    row_menu_notification_settings = "Benachrichtigungseinstellungen…" | "Notification settings…";
    row_menu_create_channel_here = "Kanal hier erstellen" | "Create channel here";
    row_menu_edit_category = "Kategorie bearbeiten" | "Edit category";
    /// The channel menu's (GEL-182); the server is not asked.
    row_menu_pin_channel = "Kanal anheften" | "Pin channel";
    row_menu_unpin_channel = "Lösen" | "Unpin";
    row_menu_edit_channel = "Kanal bearbeiten" | "Edit channel";
    row_menu_duplicate_channel = "Kanal duplizieren" | "Duplicate channel";
    row_menu_join = "Beitreten" | "Join";
    row_menu_open_channel = "Kanal öffnen" | "Open channel";

    /// The inbox (GEL-221): the account's mentions and its unread
    /// conversations across servers and DMs.
    inbox_title = "Posteingang" | "Inbox";
    inbox_tab_mentions = "Erwähnungen" | "Mentions";
    inbox_tab_unread = "Ungelesen" | "Unread";
    inbox_mentions_empty = "Keine Erwähnungen in den letzten 30 Tagen."
        | "No mentions in the last 30 days.";
    inbox_mentions_failed = "Die Erwähnungen konnten nicht geladen werden."
        | "The mentions could not be loaded.";
    inbox_unread_empty = "Keine ungelesenen Nachrichten." | "No unread messages.";
    inbox_remove_filter = "Filter entfernen" | "Remove filter";

    switcher_dm_detail = "Direktnachricht" | "Direct message";
    switcher_server_detail = "Server" | "Server";
    /// Every control that opens the quick switcher (GEL-196).
    switcher_open = "Springen zu …" | "Jump to …";
    switcher_title = "Wechseln zu" | "Switch to";
    switcher_label = "Server, Kanal, Person oder Einstellung"
        | "Server, channel, person or setting";
    switcher_placeholder = "Server, Kanal, Person oder Einstellung suchen"
        | "Search servers, channels, people or settings";
    switcher_prefixes = "Beginne mit # für Textkanäle und Foren, ! für Sprachkanäle, * für Server oder @ für Personen."
        | "Start with # for text channels and forums, ! for voice channels, * for servers or @ for people.";
    switcher_open_invite = "Einladung öffnen" | "Open invite";
    switcher_open_template = "Vorlage öffnen" | "Open template";
    switcher_hint = "↑ ↓ auswählen · Enter öffnen · Esc schließen"
        | "↑ ↓ select · Enter open · Esc close";

    keys_ctrl = "Strg" | "Ctrl";
    keys_alt = "Alt" | "Alt";
    keys_shift = "Umschalt" | "Shift";
    /// The Windows or Super key, in a shortcut (GEL-256).
    keys_super = "Super" | "Super";
    keys_enter = "Eingabe" | "Enter";
    keys_home = "Pos1" | "Home";
    keys_end = "Ende" | "End";
    keys_page_up = "Bild ↑" | "Page Up";
    keys_page_down = "Bild ↓" | "Page Down";
    keys_delete = "Entf" | "Delete";
    keys_backspace = "Rücktaste" | "Backspace";
    keys_menu = "Menütaste" | "Menu key";
    keys_space = "Leertaste" | "Space";

    shortcuts_title = "Tastenkürzel" | "Keyboard shortcuts";
    shortcuts_general = "Allgemein" | "General";
    shortcuts_inbox = "Posteingang öffnen" | "Open inbox";
    shortcuts_writing = "Beim Schreiben" | "While writing";
    shortcuts_send = "Nachricht senden oder Bearbeitung speichern"
        | "Send the message or save the edit";
    shortcuts_new_line = "Neue Zeile" | "New line";
    shortcuts_cancel_writing = "Antwort oder Bearbeitung abbrechen"
        | "Cancel the reply or the edit";
    shortcuts_edit_last = "Im leeren Eingabefeld: letzte eigene Nachricht bearbeiten"
        | "In the empty message field: edit your last message";
    shortcuts_emoji = "Emoji einfügen" | "Insert an emoji";
    shortcuts_gif = "GIF suchen" | "Search for a GIF";
    shortcuts_attach = "Datei anhängen" | "Attach a file";
    shortcuts_bold = "Markierten Text fett setzen" | "Make the selected text bold";
    shortcuts_italic = "Markierten Text kursiv setzen, ohne Markierung: Posteingang"
        | "Make the selected text italic, without a selection: inbox";
    shortcuts_underline = "Markierten Text unterstreichen" | "Underline the selected text";
    shortcuts_switcher = "Server, Kanal oder Unterhaltung öffnen"
        | "Open a server, channel or conversation";
    shortcuts_search = "In der Unterhaltung suchen" | "Search the conversation";
    shortcuts_search_wide = "Auf dem Server oder in allen Direktnachrichten suchen"
        | "Search the server or all direct messages";
    shortcuts_channel_list = "Kanalliste ein- oder ausblenden" | "Show or hide the channel list";
    shortcuts_member_list = "Mitgliederliste oder Profil ein- oder ausblenden"
        | "Show or hide the member list or the profile";
    shortcuts_channel = "Vorheriger oder nächster Kanal" | "Previous or next channel";
    shortcuts_unread_channel = "Vorheriger oder nächster ungelesener Kanal"
        | "Previous or next unread channel";
    shortcuts_mention_channel = "Vorheriger oder nächster Kanal mit Erwähnung"
        | "Previous or next channel with a mention";
    shortcuts_server = "Vorheriger oder nächster Server" | "Previous or next server";
    shortcuts_move_server = "Angewählten Server nach oben oder unten schieben"
        | "Move the focused server up or down";
    shortcuts_move_channel = "Angewählten Kanal oder Kategorie nach oben oder unten schieben"
        | "Move the focused channel or category up or down";
    shortcuts_escape = "Schließen, sonst Unterhaltung als gelesen markieren"
        | "Close, otherwise mark the conversation as read";
    shortcuts_server_read = "Ganzen Server als gelesen markieren" | "Mark the whole server as read";
    shortcuts_settings = "Einstellungen öffnen" | "Open settings";
    shortcuts_help = "Diese Übersicht" | "This overview";
    /// The desktop app's own: Alt+←/→.
    shortcuts_history = "Zurück oder vorwärts" | "Back or forward";
    /// The desktop app's own (GEL-259): the text size of Darstellung.
    shortcuts_text_larger = "Text größer" | "Larger text";
    shortcuts_text_smaller = "Text kleiner" | "Smaller text";
    shortcuts_text_normal = "Text in normaler Größe (100 %)" | "Text at normal size (100%)";
    shortcuts_messages = "In der Nachrichtenliste" | "In the message list";
    shortcuts_message = "Vorherige oder nächste Nachricht" | "Previous or next message";
    shortcuts_message_page = "Einen Bildschirm nach oben oder unten" | "One screen up or down";
    shortcuts_message_reply = "Antworten" | "Reply";
    shortcuts_message_reply_quiet = "Antworten ohne Benachrichtigung"
        | "Reply without a notification";
    shortcuts_message_edit = "Eigene Nachricht bearbeiten" | "Edit your own message";
    shortcuts_message_react = "Reaktion auswählen" | "Pick a reaction";
    shortcuts_message_copy = "Text kopieren" | "Copy the text";
    shortcuts_message_delete = "Nachricht löschen" | "Delete the message";
    shortcuts_message_delete_now = "Nachricht ohne Nachfrage löschen"
        | "Delete the message without asking";
    shortcuts_message_controls = "Zu Links, Reaktionen und Aktionen der Nachricht"
        | "To the message's links, reactions and actions";
    shortcuts_message_back = "Zurück zur Nachricht" | "Back to the message";
    shortcuts_message_ends = "Erste oder letzte geladene Nachricht" | "First or last loaded message";
    shortcuts_messages_leave = "Von der Nachricht zum Eingabefeld"
        | "From the message to the message field";
    shortcuts_first_unread = "Zur ersten ungelesenen Nachricht" | "Jump to the first unread message";
    shortcuts_latest = "Zur neuesten Nachricht" | "Jump to the newest message";
    shortcuts_lists = "In Menüs und Listen" | "In menus and lists";
    shortcuts_entry_menu = "Menü des Eintrags oder der Nachricht öffnen"
        | "Open the menu of the entry or message";
    shortcuts_entry = "Vorheriger oder nächster Eintrag" | "Previous or next entry";
    shortcuts_entry_ends = "Im Menü: erster oder letzter Eintrag" | "In a menu: first or last entry";
    shortcuts_entry_side = "Im Menü: Untermenü schließen oder öffnen, in Listen: zwischen Eintrag und Aktionen wechseln"
        | "In a menu: close or open the submenu, in lists: move between an entry and its actions";
    shortcuts_viewer = "In der Bildansicht" | "In the image viewer";
    shortcuts_picture = "Vorheriges oder nächstes Bild" | "Previous or next picture";
    shortcuts_picture_zoom = "Vergrößern oder verkleinern" | "Zoom in or out";
    shortcuts_picture_whole = "Ganzes Bild zeigen" | "Show the whole picture";
    shortcuts_picture_close = "Bildansicht schließen" | "Close the image viewer";
    shortcuts_voice = "Im Sprachkanal" | "In a voice channel";
    shortcuts_mute = "Stummschaltung ein oder aus" | "Mute on or off";
    shortcuts_deafen = "Taubschaltung ein oder aus" | "Deafen on or off";
    shortcuts_live = "Live gehen oder Live beenden" | "Go live or end your Live";
    shortcuts_push_to_talk = "Zum Sprechen gedrückt halten" | "Hold to talk";
    shortcuts_camera = "Kamera ein oder aus" | "Camera on or off";
    shortcuts_leave = "Anruf verlassen" | "Leave the call";
    shortcuts_voice_input = "Zwischen Sprachaktivierung und Push-to-Talk wechseln"
        | "Switch between voice activity and push to talk";
    shortcuts_call_channel = "Zum Sprachkanal deines Anrufs" | "Go to your call’s voice channel";
    shortcuts_cinema = "Kino ein oder aus" | "Cinema on or off";
    shortcuts_voice_chat = "Chat öffnen oder schließen" | "Open or close the chat";
    shortcuts_fullscreen_mute = "Im Vollbild: Stummschaltung ein oder aus"
        | "In full screen: mute on or off";
    /// The desktop app's own shortcut, as "Instanz wechseln …".
    shortcuts_switch_server = "Mit einer anderen Gelabber-Instanz verbinden"
        | "Connect to another Gelabber instance";

    someone = "Jemand" | "Someone";
    overview = "Übersicht" | "Overview";

    server_menu_muted = "Stummgeschaltet" | "Muted";
    server_menu_invite = "Leute einladen" | "Invite people";
    server_menu_create_channel = "Kanal erstellen" | "Create channel";
    server_menu_create_category = "Kategorie erstellen" | "Create category";
    /// What each member arranges for themselves (GEL-182).
    server_menu_hide_muted = "Stumme Kanäle ausblenden" | "Hide muted channels";
    server_menu_avatars_only = "Teilnehmer nur als Avatare"
        | "Show people as avatars only";
    /// The dialog for the name the user goes by in this server (GEL-91).
    server_menu_profile = "Serverprofil bearbeiten" | "Edit server profile";
    server_menu_settings = "Servereinstellungen" | "Server settings";
    server_menu_members = "Mitglieder" | "Members";
    server_menu_move_up = "Nach oben" | "Move up";
    server_menu_move_down = "Nach unten" | "Move down";
    server_menu_leave = "Server verlassen" | "Leave server";
    server_menu_report = "Server melden" | "Report server";
    /// For `manage_server` or `moderate_members` (GEL-157).
    server_menu_pause_joins = "Beitritte pausieren…" | "Pause joins…";

    channels_empty = "Noch keine Kanäle." | "No channels yet.";
    channels_empty_member = "Für dich gibt es hier noch keine Kanäle." | "There are no channels for you here yet.";
    channels_no_view = "Keine deiner Rollen erlaubt dir, Kanäle zu sehen. Frag jemanden, der den Server verwaltet."
        | "None of your roles lets you view channels. Ask someone who manages the server.";
    /// The heading over the channels the user pinned (GEL-182).
    channels_pinned = "Angeheftet" | "Pinned";
    /// Every channel is muted, and the user hides those.
    channels_all_hidden = "Alle Kanäle sind stumm und ausgeblendet. Im Servermenü blendest du sie wieder ein."
        | "All channels are muted and hidden. Show them again in the server menu.";
    channels_empty_category = "Leer" | "Empty";
    /// The bar at an edge of the channel list: unread channels lie beyond
    /// it, with a mention or without (GEL-213).
    channels_new_messages = "Neue Nachrichten" | "New messages";
    channels_new_mentions = "Neue Erwähnungen" | "New mentions";
    channels_key_hint_actions = "Pfeiltasten hoch und runter wechseln zwischen den Einträgen, links und rechts zwischen einem Eintrag und seinen Aktionen. Pos1 und Ende springen an den Anfang und das Ende der Zeile."
        | "The up and down arrow keys move between entries, left and right between an entry and its actions. Home and End jump to the start and end of the row.";
    channels_key_hint = "Pfeiltasten hoch und runter wechseln zwischen den Einträgen."
        | "The up and down arrow keys move between entries.";
    channels_delete_channel_message = "Alle Nachrichten darin werden gelöscht."
        | "All messages in it will be deleted.";
    channels_delete_channel_confirm = "Kanal löschen" | "Delete channel";
    channels_delete_category_message = "Die Kanäle darin bleiben erhalten." | "The channels in it stay.";
    channels_delete_category_confirm = "Kategorie löschen" | "Delete category";

    participant_crowd_fold = "Als Avatare anzeigen" | "Show as avatars";
    participant_crowd_open = "Alle mit Namen anzeigen" | "Show everyone by name";
    participant_deafened = "taub" | "deafened";
    participant_muted = "stumm" | "muted";
    participant_own_profile = "Dein Profil" | "Your profile";
    participant_profile = "Profil" | "Profile";
    participant_profile_and_volume = "Profil und Lautstärke" | "Profile and volume";
    participant_speaking = "spricht" | "speaking";

    channel_draft = "Entwurf" | "Draft";
    /// A voice channel at its user limit (GEL-158).
    channel_full = "Voll" | "Full";

    rail_add_server = "Server hinzufügen" | "Add server";
    rail_dms = "Direktnachrichten" | "Direct messages";
    rail_mentions_over99 = "Mehr als 99 Erwähnungen" | "More than 99 mentions";
    rail_unread = "Ungelesene Nachrichten" | "Unread messages";
    /// A server tile's marker, for a screen reader: someone is in one of
    /// its voice channels, or live there (GEL-173).
    rail_voice_label = "Im Sprachkanal" | "In voice";
    rail_live_label = "Live im Sprachkanal" | "Live in a voice channel";
    /// The own call's marker: this device sits in one of its voice channels.
    rail_own_label = "Du bist hier im Sprachkanal" | "You are in a voice channel here";
    /// The last line of a server tile's tooltip: where a click leads.
    rail_opens_overview = "Öffnet die Übersicht" | "Opens the overview";
    rail_opens_last = "Öffnet den zuletzt geöffneten Kanal"
        | "Opens the channel you last had open";
    /// The same in the tooltip, short: it shows on every hover (GEL-508).
    rail_to_overview = "→ Übersicht" | "→ Overview";
    rail_to_last = "→ Zuletzt geöffneter Kanal" | "→ Last channel you opened";
    /// The edge bands' buttons (GEL-173): a mention or a Live on a server
    /// out of view.
    rail_mentions_above_over99 = "Mehr als 99 Erwähnungen weiter oben"
        | "More than 99 mentions further up";
    rail_mentions_below_over99 = "Mehr als 99 Erwähnungen weiter unten"
        | "More than 99 mentions further down";
    channels_access_stays = "Wer den Kanal sieht, ändert sich nicht."
        | "Who sees the channel does not change.";
    rail_not_saved = "Anordnung nicht gespeichert." | "Arrangement not saved.";
    rail_folder_add_to = "Zu Ordner hinzufügen…" | "Add to folder…";
    rail_folder_new = "Neuer Ordner" | "New folder";
    rail_folder_remove = "Aus Ordner entfernen" | "Remove from folder";
    rail_folder_rename = "Umbenennen" | "Rename";
    rail_folder_color = "Farbe" | "Colour";
    rail_folder_ungroup = "Ordner auflösen" | "Ungroup";
    rail_folder_rename_title = "Ordner umbenennen" | "Rename folder";
    rail_folder_name = "Name (optional)" | "Name (optional)";
    rail_folder_name_hint = "Ohne Namen heißt der Ordner nach seinen Servern."
        | "Without a name, the folder is called after its servers.";
    rail_folder_create = "Ordner erstellen" | "Create folder";
    rail_live_above = "Live weiter oben" | "Live further up";
    rail_live_below = "Live weiter unten" | "Live further down";

    removed_banned = "Du wurdest vom Server gesperrt." | "You were banned from the server.";
    removed_kicked = "Du wurdest vom Server entfernt." | "You were removed from the server.";

    welcome_title = "Willkommen" | "Welcome";
    welcome_load_failed = "Die Server konnten nicht geladen werden." | "Couldn’t load the servers.";
    welcome_create_title = "Eigenen Server erstellen" | "Create your own server";
    welcome_create_lead = "Mit #allgemein und einem Sprachkanal."
        | "With #general and a voice channel.";
    welcome_create_action = "Server erstellen" | "Create server";
    welcome_join_title = "Server beitreten" | "Join a server";

    no_servers = "Keine Server. Erstelle einen über + in der Serverleiste oder öffne einen Einladungslink."
        | "No servers. Create one with + in the server bar or open an invite link.";
    server_gone = "Server nicht gefunden oder kein Zugriff."
        | "Server not found, or you have no access.";
    channels_load_failed = "Die Kanäle konnten nicht geladen werden." | "Couldn’t load the channels.";
    dms_load_failed = "Die Direktnachrichten konnten nicht geladen werden."
        | "Couldn’t load your direct messages.";

    /// The desktop app's own: a stored notification level this version
    /// does not know cannot be saved back.
    notify_unknown_level = "Diese Stufe kennt diese Version von Gelabber nicht. Bitte wähle zuerst eine Stufe."
        | "This version of Gelabber doesn’t know this level. Please pick a level first.";

    /// The desktop app's own: a request that found no server (refused, no
    /// such host, no route), GEL-540.
    network_unreachable = "Der Server ist nicht erreichbar. Prüfe die Verbindung."
        | "The server can’t be reached. Check the connection.";
    /// The desktop app's own: the secure connection to the server failed.
    network_tls = "Die sichere Verbindung zum Server ist fehlgeschlagen."
        | "The secure connection to the server failed.";
    /// The desktop app's own: the connection broke off mid-request.
    network_interrupted = "Die Verbindung zum Server ist abgebrochen. Bitte noch einmal versuchen."
        | "The connection to the server broke off. Please try again.";

    /// The desktop app's own: an attachment upload the storage turned down.
    error_upload_failed = "Der Upload ist fehlgeschlagen." | "The upload failed.";
    /// The desktop app's own: an older page of history had nothing readable.
    error_unreadable_page = "keine lesbare Nachricht auf der älteren Seite"
        | "no readable message on the older page";
    /// The user menu's way to the operator area (operators only).
    user_panel_operator = "Betrieb" | "Operations";
    /// The rail's tile to the directory, while the instance runs one.
    rail_discover = "Entdecken" | "Discover";
    /// The user menu's item to the feedback dialog, while the instance
    /// takes feedback (#542).
    user_panel_feedback = "Feedback geben" | "Give feedback";
    /// The help pages in the browser (GEL-206).
    user_panel_help = "Hilfe" | "Help";
    /// The item's accessible suffix while a reply is unread.
    user_panel_feedback_unread = "neue Antwort auf dein Feedback" | "new reply to your feedback";
    /// Ends the preview of a server as a role (GEL-110).
    preview_end = "Beenden" | "End";
}

/// "Bis 18:30": "Löschen nach" for the end a saved status keeps (web
/// `status.end.kept`, GEL-111); `when` is formatted already.
pub fn status_clear_kept(when: &str) -> String {
    match get() {
        Locale::De => format!("Bis {when}"),
        Locale::En => format!("Until {when}"),
    }
}

/// "Betrieb (3 offen)": the user menu's way to the operator area while
/// `count` reports and feedback entries are open (GEL-172).
pub fn user_panel_operator_open(count: i64) -> String {
    match get() {
        Locale::De => format!("Betrieb ({count} offen)"),
        Locale::En => format!("Operations ({count} open)"),
    }
}

/// "Weiter als Lena": a signed-in account on the sign-in page (web
/// `accounts.continueAs`, GEL-281).
pub fn accounts_continue_as(name: &str) -> String {
    match get() {
        Locale::De => format!("Weiter als {name}"),
        Locale::En => format!("Continue as {name}"),
    }
}

/// "Du wurdest aus Lounge entfernt." (web `removed.kickedFrom`).
pub fn removed_kicked_from(server: &str) -> String {
    match get() {
        Locale::De => format!("Du wurdest aus {server} entfernt."),
        Locale::En => format!("You were removed from {server}."),
    }
}

/// "Du wurdest in Lounge gesperrt." (web `removed.bannedFrom`).
pub fn removed_banned_from(server: &str) -> String {
    match get() {
        Locale::De => format!("Du wurdest in {server} gesperrt."),
        Locale::En => format!("You were banned from {server}."),
    }
}

/// The desktop app's own: the server turned the upgrade down, with why
/// ("HTTP 403").
pub fn connection_refused_with(reason: &str) -> String {
    match get() {
        Locale::De => format!("Keine Verbindung – vom Server abgelehnt ({reason})"),
        Locale::En => format!("No connection – refused by the server ({reason})"),
    }
}

/// A scheduled maintenance's title (GEL-308): on `date` from `start` to
/// `end`, both times of that day.
pub fn operator_notice_scheduled(date: &str, start: &str, end: &str) -> String {
    match get() {
        Locale::De => format!("Geplante Wartung am {date} von {start} bis {end}"),
        Locale::En => format!("Scheduled maintenance on {date} from {start} to {end}"),
    }
}

/// A scheduled maintenance's title without an end (GEL-308).
pub fn operator_notice_scheduled_open(date: &str, start: &str) -> String {
    match get() {
        Locale::De => format!("Geplante Wartung am {date} ab {start}"),
        Locale::En => format!("Scheduled maintenance on {date} from {start}"),
    }
}

/// A scheduled maintenance's title over more than one day (GEL-308):
/// `start` and `end` each with date and time.
pub fn operator_notice_scheduled_span(start: &str, end: &str) -> String {
    match get() {
        Locale::De => format!("Geplante Wartung vom {start} bis {end}"),
        Locale::En => format!("Scheduled maintenance from {start} to {end}"),
    }
}

/// "Nicht stören bis 18:30" (web `presenceMode.until`).
pub fn presence_mode_until(mode: &str, when: &str) -> String {
    match get() {
        Locale::De => format!("{mode} bis {when}"),
        Locale::En => format!("{mode} until {when}"),
    }
}

/// "Stumm über Wohnzimmer": why a channel is silent while its server or
/// category is muted (web `rowMenu.mutedThrough`, GEL-199).
pub fn row_menu_muted_through(name: &str) -> String {
    match get() {
        Locale::De => format!("Stumm über {name}"),
        Locale::En => format!("Muted through {name}"),
    }
}

/// "Kategorie {name}": a category's row menu.
pub fn row_menu_category_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Kategorie {name}"),
        Locale::En => format!("Category {name}"),
    }
}

/// "Nichts gefunden für „{query}“."
pub fn switcher_empty(query: &str) -> String {
    match get() {
        Locale::De => format!("Nichts gefunden für „{query}“."),
        Locale::En => format!("Nothing found for “{query}”."),
    }
}

/// The picker's match count, read out as the list changes (web
/// `picker.matches`).
pub fn picker_matches(count: u64) -> String {
    match get() {
        Locale::De => format!("{count} Treffer"),
        Locale::En => plural(count, format!("{count} match"), format!("{count} matches")),
    }
}

/// "Kanal „{name}“ löschen?"
pub fn channels_delete_channel_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Kanal „{name}“ löschen?"),
        Locale::En => format!("Delete channel “{name}”?"),
    }
}

/// "Kategorie „{name}“ löschen?"
pub fn channels_delete_category_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Kategorie „{name}“ löschen?"),
        Locale::En => format!("Delete category “{name}”?"),
    }
}

/// A category's "…" button.
pub fn category_actions_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Aktionen für Kategorie „{name}“"),
        Locale::En => format!("Actions for category “{name}”"),
    }
}

/// A category's "+" button.
pub fn category_create_channel_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Kanal in „{name}“ erstellen"),
        Locale::En => format!("Create channel in “{name}”"),
    }
}

/// How full a voice channel with a user limit is, read out (GEL-158).
pub fn channel_seats(people: usize, limit: u8) -> String {
    match get() {
        Locale::De => format!("{people} von {limit} Plätzen belegt"),
        Locale::En => format!("{people} of {limit} places taken"),
    }
}

/// [`channel_seats`] once nobody else fits in.
pub fn channel_seats_full(people: usize, limit: u8) -> String {
    match get() {
        Locale::De => format!("Voll, {people} von {limit} Plätzen belegt"),
        Locale::En => format!("Full, {people} of {limit} places taken"),
    }
}

/// The voice room you sit in: "{name} · verbunden".
pub fn channel_connected(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} · verbunden"),
        Locale::En => format!("{name} · connected"),
    }
}

/// A channel row's (or a conversation's) "…" button.
pub fn channel_actions_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Aktionen für {name}"),
        Locale::En => format!("Actions for {name}"),
    }
}

/// A channel row's pencil.
pub fn channel_edit_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} bearbeiten"),
        Locale::En => format!("Edit {name}"),
    }
}

/// A voice channel row's button to join it.
pub fn channel_join_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} beitreten"),
        Locale::En => format!("Join {name}"),
    }
}

/// The inbox's filter chip: only the unread of one server (GEL-221).
pub fn inbox_only(server: &str) -> String {
    match get() {
        Locale::De => format!("Nur {server}"),
        Locale::En => format!("Only {server}"),
    }
}

/// An unread conversation's "Als gelesen markieren" in the inbox, as a
/// screen reader hears it.
pub fn inbox_mark_read(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} als gelesen markieren"),
        Locale::En => format!("Mark {name} as read"),
    }
}

/// An unread conversation's count in the inbox; the server counts up to
/// 100.
pub fn inbox_unread_count(count: u64) -> String {
    let n = crate::intl::count(count);
    match (get(), count > 99) {
        (Locale::De, true) => "Mehr als 99 ungelesene Nachrichten".into(),
        (Locale::En, true) => "More than 99 unread messages".into(),
        (Locale::De, false) => plural(
            count,
            format!("{n} ungelesene Nachricht"),
            format!("{n} ungelesene Nachrichten"),
        ),
        (Locale::En, false) => plural(
            count,
            format!("{n} unread message"),
            format!("{n} unread messages"),
        ),
    }
}

/// The rail's inbox button with its shortcut, as its tooltip names it.
pub fn rail_inbox_tip() -> String {
    format!("{} ({}+I)", inbox_title(), keys_ctrl())
}

/// A server icon's mention badge.
pub fn rail_mentions(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Erwähnung"),
            format!("{count} Erwähnungen"),
        ),
        Locale::En => plural(
            count,
            format!("{count} mention"),
            format!("{count} mentions"),
        ),
    }
}

/// A voice channel and who is in it, in a server tile's tooltip:
/// "Lounge: Ada, Bo +2".
pub fn rail_call(channel: &str, people: &str) -> String {
    format!("{channel}: {people}")
}

/// [`rail_call`] while someone is live there.
pub fn rail_call_live(channel: &str, people: &str) -> String {
    format!("Live · {channel}: {people}")
}

/// A call line with a Live: who is live where ([`crate::voice::hint_in`]),
/// then the others there.
pub fn rail_call_live_with(live: &str, people: &str) -> String {
    match get() {
        Locale::De => format!("{live}, mit {people}"),
        Locale::En => format!("{live}, with {people}"),
    }
}

/// The edge band's button for `count` mentions further up.
pub fn rail_mentions_above(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Erwähnung weiter oben"),
            format!("{count} Erwähnungen weiter oben"),
        ),
        Locale::En => plural(
            count,
            format!("{count} mention further up"),
            format!("{count} mentions further up"),
        ),
    }
}

/// The edge band's button for `count` mentions further down.
pub fn rail_mentions_below(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Erwähnung weiter unten"),
            format!("{count} Erwähnungen weiter unten"),
        ),
        Locale::En => plural(
            count,
            format!("{count} mention further down"),
            format!("{count} mentions further down"),
        ),
    }
}

/// The names in [`rail_call`] with the count of the people it leaves out.
pub fn rail_call_people_more(names: &str, count: u64) -> String {
    format!("{names} +{count}")
}

/// How many of a voice channel's people speak, in the name of its row of
/// avatars.
pub fn participant_crowd_speaking(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} spricht"),
            format!("{count} sprechen"),
        ),
        Locale::En => format!("{count} speaking"),
    }
}

/// The people in [`rail_call`] while none of their names is known, and in a
/// voice channel's row of avatars.
pub fn rail_call_count(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Person"),
            format!("{count} Personen"),
        ),
        Locale::En => plural(count, format!("{count} person"), format!("{count} people")),
    }
}

/// The occupied voice channels a server tile's tooltip does not list.
pub fn rail_more_calls(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("+{count} weiterer Sprachkanal"),
            format!("+{count} weitere Sprachkanäle"),
        ),
        Locale::En => plural(
            count,
            format!("+{count} more voice channel"),
            format!("+{count} more voice channels"),
        ),
    }
}

/// A server tile leads to the text channel last open there.
pub fn rail_opens_channel(channel: &str) -> String {
    match get() {
        Locale::De => format!("Öffnet {channel}"),
        Locale::En => format!("Opens {channel}"),
    }
}

/// A server tile leads to the voice channel last open there.
pub fn rail_opens_voice(channel: &str) -> String {
    match get() {
        Locale::De => format!("Öffnet den Sprachkanal {channel}"),
        Locale::En => format!("Opens the voice channel {channel}"),
    }
}

/// `rail_opens_channel` in the tooltip, short (GEL-508).
pub fn rail_to_channel(channel: &str) -> String {
    format!("→ {channel}")
}

/// `rail_opens_voice` in the tooltip, short (GEL-508).
pub fn rail_to_voice(channel: &str) -> String {
    match get() {
        Locale::De => format!("→ Sprachkanal {channel}"),
        Locale::En => format!("→ Voice channel {channel}"),
    }
}

/// An unread direct message on the rail: who and how many.
pub fn rail_dm_label(name: &str, count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{name}, {count} ungelesene Nachricht"),
            format!("{name}, {count} ungelesene Nachrichten"),
        ),
        Locale::En => plural(
            count,
            format!("{name}, {count} unread message"),
            format!("{name}, {count} unread messages"),
        ),
    }
}

/// [`rail_dm_label`] past 99, as the badge shows "99+".
pub fn rail_dm_over99_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name}, mehr als 99 ungelesene Nachrichten"),
        Locale::En => format!("{name}, more than 99 unread messages"),
    }
}

/// "{name} tippt…"
pub fn typing_one(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} tippt…"),
        Locale::En => format!("{name} is typing…"),
    }
}

/// "{first} und {second} tippen…"
pub fn typing_two(first: &str, second: &str) -> String {
    match get() {
        Locale::De => format!("{first} und {second} tippen…"),
        Locale::En => format!("{first} and {second} are typing…"),
    }
}

/// "{first}, {second} und {count} weitere tippen…"
pub fn typing_more(first: &str, second: &str, count: u64) -> String {
    match get() {
        Locale::De => format!("{first}, {second} und {count} weitere tippen…"),
        Locale::En => plural(
            count,
            format!("{first}, {second} and {count} other are typing…"),
            format!("{first}, {second} and {count} others are typing…"),
        ),
    }
}

/// "Willkommen, {name}"
pub fn welcome_title_named(name: &str) -> String {
    match get() {
        Locale::De => format!("Willkommen, {name}"),
        Locale::En => format!("Welcome, {name}"),
    }
}

/// A message toast's accessible name (web chat `toast.openLabel`).
pub fn toast_open_label(place: &str, author: &str, preview: &str) -> String {
    match get() {
        Locale::De => format!("Öffnen: {place}, {author}: {preview}"),
        Locale::En => format!("Open: {place}, {author}: {preview}"),
    }
}

/// A toast for a mention (web chat `toast.openMentionedLabel`).
pub fn toast_open_mentioned_label(place: &str, author: &str, preview: &str) -> String {
    match get() {
        Locale::De => format!("Öffnen: {place}, {author} hat dich erwähnt: {preview}"),
        Locale::En => format!("Open: {place}, {author} mentioned you: {preview}"),
    }
}

/// A Live's toast (web chat `toast.openLiveLabel`).
pub fn toast_open_live_label(place: &str, preview: &str) -> String {
    match get() {
        Locale::De => format!("Öffnen: {place}, {preview}"),
        Locale::En => format!("Open: {place}, {preview}"),
    }
}

/// The desktop app's own: an answer the app could not read.
pub fn error_decode(detail: &str) -> String {
    match get() {
        Locale::De => format!("Unerwartete Antwort ({detail})"),
        Locale::En => format!("Unexpected answer ({detail})"),
    }
}

/// The desktop app's own: an error answer without a message.
pub fn error_status(status: u16) -> String {
    match get() {
        Locale::De => format!("Fehler {status}"),
        Locale::En => format!("Error {status}"),
    }
}

/// The desktop app's own: a download over its size cap.
pub fn error_too_large(max: usize) -> String {
    match get() {
        Locale::De => format!("mehr als {max} Bytes"),
        Locale::En => format!("more than {max} bytes"),
    }
}

/// The banner over a server previewed as `role` (GEL-110); "Alle
/// Mitglieder" for the base role alone.
pub fn preview_as(role: &str) -> String {
    match get() {
        Locale::De => format!("Vorschau als {role}"),
        Locale::En => format!("Preview as {role}"),
    }
}

/// A server tile's requests to join that wait for an answer (GEL-146).
pub fn rail_join_requests(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} offene Beitrittsanfrage"),
            format!("{count} offene Beitrittsanfragen"),
        ),
        Locale::En => plural(
            count,
            format!("{count} open join request"),
            format!("{count} open join requests"),
        ),
    }
}

/// Where a moved server went on the rail (GEL-189).
pub fn rail_position(position: usize, count: usize) -> String {
    match get() {
        Locale::De => format!("Position {position} von {count}"),
        Locale::En => format!("Position {position} of {count}"),
    }
}

/// Where a moved channel went (GEL-174), under the heading `category`.
pub fn channels_position_in(position: usize, count: usize, category: &str) -> String {
    match get() {
        Locale::De => format!("Position {position} von {count} in {category}"),
        Locale::En => format!("Position {position} of {count} in {category}"),
    }
}

/// [`channels_position_in`] for a text channel without a category.
pub fn channels_position_loose(position: usize, count: usize) -> String {
    match get() {
        Locale::De => format!("Position {position} von {count} ohne Kategorie"),
        Locale::En => format!("Position {position} of {count} without a category"),
    }
}

/// Where something moved to in a folder (GEL-192).
pub fn rail_folder_position(folder: &str, position: usize, count: usize) -> String {
    match get() {
        Locale::De => format!("Ordner {folder}: Position {position} von {count}"),
        Locale::En => format!("Folder {folder}: position {position} of {count}"),
    }
}

/// `folderLabel` without a name: "Spiele, Familie und 2 weitere".
pub fn rail_folder_unnamed(names: &str, count: usize) -> String {
    match get() {
        Locale::De => format!("{names} und {count} weitere"),
        Locale::En => format!("{names} and {count} more"),
    }
}

pub fn rail_folder_about(count: usize) -> String {
    match get() {
        Locale::De => format!("Ordner mit {count} Servern"),
        Locale::En => format!("Folder with {count} servers"),
    }
}

pub fn rail_folder_inside(folder: &str) -> String {
    match get() {
        Locale::De => format!("Im Ordner {folder}"),
        Locale::En => format!("In the folder {folder}"),
    }
}

/// The servers to choose for a new folder beside the one it is made from.
pub fn rail_folder_with(name: &str) -> String {
    match get() {
        Locale::De => format!("Zusammen mit {name}"),
        Locale::En => format!("Together with {name}"),
    }
}

/// `serverMenu.joinRequests`: the way to their queue.
pub fn server_menu_join_requests(count: u64) -> String {
    match get() {
        Locale::De => format!("Beitrittsanfragen ({count})"),
        Locale::En => format!("Join requests ({count})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The inbox's words (GEL-221), the same as the web client's.
    #[test]
    fn the_inbox_says_its_counts_and_filter() {
        let _de = crate::on_this_thread(Locale::De);
        assert_eq!(inbox_only("Wohnzimmer"), "Nur Wohnzimmer");
        assert_eq!(inbox_mark_read("#spiele"), "#spiele als gelesen markieren");
        assert_eq!(inbox_unread_count(1), "1 ungelesene Nachricht");
        assert_eq!(inbox_unread_count(12), "12 ungelesene Nachrichten");
        assert_eq!(
            inbox_unread_count(100),
            "Mehr als 99 ungelesene Nachrichten"
        );
        assert_eq!(rail_inbox_tip(), "Posteingang (Strg+I)");
        let _en = crate::on_this_thread(Locale::En);
        assert_eq!(inbox_only("Home"), "Only Home");
        assert_eq!(inbox_mark_read("#games"), "Mark #games as read");
        assert_eq!(inbox_unread_count(1), "1 unread message");
        assert_eq!(rail_inbox_tip(), "Inbox (Ctrl+I)");
    }
}
