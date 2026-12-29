//! The conversation (web/src/i18n/catalogs/chat.ts): message list, rows,
//! composer, attachments, link previews, reactions, GIFs, search, message
//! toasts and the texts of message notifications. Batch N3 also keeps here
//! what the chat files and the shared widgets need from other web
//! namespaces (the header's bell and member toggle, the password field,
//! the discard question), with the web's wording.

use crate::{Locale, get, plural};

crate::strings! {
    /// The name of an account deleted for good (GEL-291), as author, in a
    /// reply and as a DM's other person.
    deleted_user = "Gelöschtes Konto" | "Deleted user";
    // Message list and its header.
    pane_search_hint = "Wörter, eine Phrase in Anführungszeichen oder Filter wie from: und has:"
        | "Words, a phrase in quotes, or filters like from: and has:";
    pane_search_placeholder = "Suchen" | "Search";
    pane_search_label = "In dieser Unterhaltung suchen" | "Search this conversation";
    pane_read_not_saved = "Lesestatus nicht gespeichert." | "Read status not saved.";
    pane_jump = "Springen" | "Jump";
    pane_mark_read = "Als gelesen markieren" | "Mark as read";
    pane_back_to_chat = "Zurück zum Chat" | "Back to chat";
    pane_to_latest = "Zu den neuesten Nachrichten" | "Jump to the latest messages";
    pane_to_previous = "Zurück zur vorherigen Stelle" | "Back to where you were";
    list_label = "Nachrichten" | "Messages";
    list_failed = "Nachrichten konnten nicht geladen werden." | "Couldn’t load messages.";
    list_older_failed = "Ältere Nachrichten konnten nicht geladen werden." | "Couldn’t load older messages.";
    list_reload = "Erneut laden" | "Reload";
    list_loading_older = "Ältere Nachrichten…" | "Older messages…";
    list_new_divider_label = "Neue Nachrichten" | "New messages";
    list_new_divider = "Neu" | "New";
    list_empty = "Noch keine Nachrichten. Schreib die erste." | "No messages yet. Write the first one.";
    list_start_of_dm = "Anfang der Unterhaltung." | "Start of the conversation.";
    list_start_of_channel = "Anfang des Kanals." | "Start of the channel.";
    list_start_of_voice_chat = "Anfang des Chats dieses Sprachkanals."
        | "Start of this voice channel’s chat.";
    list_start_owner_only = "Dieser Kanal ist nur für den Inhaber." | "This channel is only for the owner.";
    list_start_edit_channel = "Kanal bearbeiten" | "Edit channel";
    list_start_invite = "Leute einladen" | "Invite people";
    // A DM's start (GEL-289).
    list_start_outgoing = "Anfrage gesendet." | "Request sent.";
    list_start_profile = "Profil" | "Profile";
    list_start_wave = "👋 Winken" | "👋 Wave";
    day_today = "Heute" | "Today";
    day_yesterday = "Gestern" | "Yesterday";
    day_tomorrow = "Morgen" | "Tomorrow";
    delete_title_own = "Nachricht löschen?" | "Delete message?";
    delete_message = "Das lässt sich nicht rückgängig machen." | "This can’t be undone.";
    delete_skip_hint = "Halte Umschalt gedrückt, um diese Frage zu überspringen."
        | "Hold Shift to skip this question.";
    // Pinned messages (GEL-116).
    pins_title = "Angepinnte Nachrichten" | "Pinned messages";
    pins_title_new = "Angepinnte Nachrichten, neu angepinnt" | "Pinned messages, newly pinned";
    pins_question_title = "Nachricht anpinnen?" | "Pin message?";
    pins_question = "Alle in dieser Unterhaltung finden sie dann unter „Angepinnte Nachrichten“."
        | "Everyone in this conversation then finds it under “Pinned messages”.";
    pins_pin = "Anpinnen" | "Pin";
    pins_unpin = "Abpinnen" | "Unpin";
    pins_loading = "Angepinnte Nachrichten werden geladen…" | "Loading pinned messages…";
    pins_failed = "Die angepinnten Nachrichten konnten nicht geladen werden."
        | "Couldn’t load the pinned messages.";
    pins_none = "Hier ist noch keine Nachricht angepinnt." | "No message is pinned here yet.";
    pins_not_pinned = "Nachricht nicht angepinnt." | "Message not pinned.";
    pins_not_unpinned = "Nachricht nicht abgepinnt." | "Message not unpinned.";
    error_pins_full = "Dieser Kanal hat schon 50 angepinnte Nachrichten. Pinne zuerst eine ab."
        | "This channel already has 50 pinned messages. Unpin one first.";
    // What a conversation shares (GEL-148).
    details_title = "Details" | "Details";
    details_media = "Medien" | "Media";
    details_files = "Dateien" | "Files";
    details_links = "Links" | "Links";
    details_pins = "Angepinnt" | "Pinned";
    details_loading = "Wird geladen…" | "Loading…";
    details_failed = "Die Liste konnte nicht geladen werden." | "Couldn’t load the list.";
    details_no_media = "Hier wurden noch keine Bilder oder Videos geteilt."
        | "No images or videos have been shared here yet.";
    details_no_files = "Hier wurden noch keine Dateien geteilt."
        | "No files have been shared here yet.";
    details_no_links = "Hier wurden noch keine Links geteilt."
        | "No links have been shared here yet.";
    delete_failed = "Nachricht nicht gelöscht." | "Message not deleted.";
    unread_messages = "Ungelesene Nachrichten" | "Unread messages";
    unread_notifications_many = "Mehr als 99 ungelesene Benachrichtigungen" | "More than 99 unread notifications";

    // A message row.
    row_reply = "Antworten" | "Reply";
    row_reply_hint = "Antworten (Umschalt: ohne Benachrichtigung)" | "Reply (Shift: without notifying)";
    row_edit_label = "Nachricht bearbeiten" | "Edit message";
    row_more_label = "Weitere Aktionen" | "More actions";
    row_edited = "(bearbeitet)" | "(edited)";
    row_copied = "Text kopiert." | "Text copied.";
    row_copy_failed = "Der Text konnte nicht kopiert werden." | "Couldn’t copy the text.";
    row_edit_hint = "Esc bricht ab · Enter speichert" | "Esc cancels · Enter saves";
    /// A file of the message being edited that goes once it is saved.
    row_file_removed = "Wird beim Speichern entfernt" | "Removed when you save";
    row_keep_file = "Anhang behalten" | "Keep attachment";
    row_edit_failed = "Änderung nicht gespeichert." | "Change not saved.";
    row_sending = "Wird gesendet…" | "Sending…";
    row_not_sent = "Nicht gesendet" | "Not sent";
    /// A send that waits for the connection; it goes by itself (GEL-306).
    row_queued = "Wird gesendet, sobald die Verbindung steht" | "Will be sent once connected";
    row_resend = "Erneut senden" | "Send again";
    row_edit = "Bearbeiten" | "Edit";
    row_discard = "Verwerfen" | "Discard";
    row_reply_deleted = "Die ursprüngliche Nachricht wurde gelöscht." | "The original message was deleted.";
    row_reply_attachment = "Anhang" | "Attachment";
    /// A quoted line that its author joined the server, after their name.
    row_reply_joined = "ist dem Server beigetreten" | "joined the server";

    // A forwarded message and the dialog that forwards one (GEL-151).
    forward_action = "Weiterleiten" | "Forward";
    forward_label = "Weitergeleitet" | "Forwarded";
    forward_dm = "Direktnachricht" | "Direct message";
    forward_open = "Zum Original" | "Go to original";
    forward_title = "Nachricht weiterleiten" | "Forward message";
    forward_search = "Kanal oder Person" | "Channel or person";
    forward_search_placeholder = "Kanal oder Person suchen" | "Search for a channel or person";
    forward_none = "Es gibt keine Unterhaltung, in der du schreiben kannst."
        | "There is no conversation you can write in.";
    forward_limit = "Höchstens 5 Unterhaltungen." | "At most 5 conversations.";
    forward_comment = "Kommentar (optional)" | "Comment (optional)";
    forward_done = "Weitergeleitet." | "Forwarded.";
    forward_refused = "Diese Nachricht lässt sich nicht weiterleiten." | "This message can’t be forwarded.";
    forward_gone = "Diese Nachricht gibt es nicht mehr." | "This message no longer exists.";

    // The message menu (right click, "Mehr", long press).
    menu_react = "Reagieren" | "React";
    /// Saved messages and their reminders (GEL-120): the entries of a
    /// message's menu, the question when to remind, and the list.
    bookmarks_save = "Für später speichern" | "Save for later";
    bookmarks_unsave = "Aus „Gespeichert“ entfernen" | "Remove from Saved";
    bookmarks_remind_me = "Erinnern…" | "Remind me…";
    bookmarks_change_reminder = "Erinnerung ändern…" | "Change reminder…";
    bookmarks_remind_title = "Erinnerung" | "Reminder";
    bookmarks_in_30_minutes = "In 30 Minuten" | "In 30 minutes";
    bookmarks_in_3_hours = "In 3 Stunden" | "In 3 hours";
    bookmarks_remind = "Erinnern" | "Remind me";
    bookmarks_too_late = "Du kannst dich höchstens ein Jahr im Voraus erinnern lassen."
        | "You can set a reminder up to one year ahead.";
    bookmarks_title = "Gespeichert" | "Saved";
    bookmarks_empty = "Keine gespeicherten Nachrichten." | "No saved messages.";
    bookmarks_done = "Erledigt" | "Done";
    bookmarks_remove = "Entfernen" | "Remove";
    bookmarks_gone = "Nachricht nicht mehr verfügbar" | "Message no longer available";
    bookmarks_not_saved = "Nachricht nicht gespeichert." | "Message not saved.";
    bookmarks_not_removed = "Nachricht nicht entfernt." | "Message not removed.";
    bookmarks_reminder_not_done = "Erinnerung nicht beendet." | "Reminder not ended.";
    error_bookmarks_full = "Du kannst bis zu 500 Nachrichten speichern. Entferne zuerst einige."
        | "You can save up to 500 messages. Remove some first.";
    menu_other_reaction = "Andere Reaktion auswählen" | "Choose another reaction";
    /// Who reacted (GEL-100).
    menu_view_reactions = "Reaktionen ansehen" | "View reactions";
    menu_copy_text = "Text kopieren" | "Copy text";
    /// The read position goes to just before the message (GEL-225).
    menu_pin = "Nachricht anpinnen" | "Pin message";
    menu_unpin = "Nachricht abpinnen" | "Unpin message";
    menu_mark_unread = "Als ungelesen markieren" | "Mark unread";
    menu_report = "Nachricht melden" | "Report message";
    /// To the server's moderators, not the operator (GEL-136).
    menu_flag = "An Moderation melden" | "Flag to moderators";
    /// A moderator's ban of the author of a message who is no member any
    /// more (GEL-121).
    menu_ban_account = "Konto sperren" | "Ban account";
    /// The address of the link that was right-clicked (GEL-310: "Link
    /// kopieren" is the message's own link).
    menu_copy_link = "Linkadresse kopieren" | "Copy link address";
    menu_open_link = "Link öffnen" | "Open link";
    /// The message's own link, beside "Link kopieren" of the file that was
    /// right-clicked (GEL-132).
    menu_copy_message_link = "Nachrichtenlink kopieren" | "Copy message link";
    menu_open_original = "Original öffnen" | "Open original";
    menu_delete_hint = "Löschen (Umschalt: ohne Nachfrage)" | "Delete (Shift: without asking)";

    // The question before a link to another site opens (GEL-161).
    leave_title = "Gelabber verlassen?" | "Leave Gelabber?";
    leave_message = "Dieser Link führt zu einer anderen Website:" | "This link leads to another site:";
    leave_open = "Link öffnen" | "Open link";

    // Composer.
    composer_read_only = "Du kannst in diesem Kanal nicht schreiben." | "You can’t write in this channel.";
    /// The composer of a channel the previewed role writes in (GEL-110):
    /// nothing is sent during a preview.
    composer_preview = "Vorschau: Hier wird nichts gesendet." | "Preview: nothing is sent here.";
    composer_show_unsent = "Anzeigen" | "Show";
    /// The question before `@everyone` in a large server (GEL-340).
    composer_notifies_send = "Senden" | "Send";
    composer_notifies_edit = "Bearbeiten" | "Edit";
    /// The reply strip: `{name}` goes into the `<b>` piece.
    composer_reply_to = "Antwort an <b>{name}</b>" | "Replying to <b>{name}</b>";
    composer_reply_hint = "· Esc bricht ab" | "· Esc cancels";
    composer_cancel_reply_label = "Antworten abbrechen" | "Cancel reply";
    composer_drop_hint = "Loslassen zum Anhängen" | "Drop to attach";
    composer_attachments_label = "Anhänge" | "Attachments";
    composer_remove_file = "Anhang entfernen" | "Remove attachment";
    /// The pencil on an attached file (GEL-307): its name, a picture's alt
    /// text.
    composer_edit_file = "Anhang bearbeiten" | "Edit attachment";
    composer_file_name = "Dateiname" | "File name";
    composer_file_name_required = "Gib einen Dateinamen ein." | "Enter a file name.";
    composer_alt_text = "Beschreibung (Alt-Text)" | "Description (alt text)";
    /// Files dragged over, and dropped on, what does not take them
    /// (GEL-307).
    drop_hint = "Zieh Dateien auf den Chat, um sie anzuhängen." | "Drop files on the chat to attach them";
    drop_not_attached = "Nichts angehängt. Zieh Dateien auf den Chat."
        | "Nothing attached. Drop files on the chat.";
    composer_dismiss_file_error = "Hinweis schließen" | "Dismiss note";
    composer_attach_file = "Datei anhängen" | "Attach file";
    format_bold = "Fett" | "Bold";
    format_italic = "Kursiv" | "Italic";
    format_underline = "Unterstrichen" | "Underline";
    format_strike = "Durchgestrichen" | "Strikethrough";
    format_spoiler = "Spoiler" | "Spoiler";
    format_code = "Code" | "Code";
    format_quote = "Zitat" | "Quote";
    composer_insert_emoji = "Emoji einfügen" | "Insert emoji";
    composer_send_gif = "GIF senden" | "Send GIF";
    composer_gif_with_files = "Ein GIF geht nicht zusammen mit Dateien." | "A GIF can’t go together with files.";
    composer_files_with_gif = "Dateien gehen nicht zusammen mit einem GIF. Entferne zuerst das GIF."
        | "Files can’t go together with a GIF. Remove the GIF first.";
    /// "Bearbeiten" on an unsent message whose GIF or files have no room
    /// beside what the composer holds.
    composer_take_back_blocked = "Sende oder entferne zuerst, was hier angehängt ist."
        | "Send or remove what is attached here first.";
    composer_remove_gif = "GIF entfernen" | "Remove GIF";
    composer_gifs_off = "GIFs sind auf dieser Instanz ausgeschaltet." | "GIFs are switched off on this instance.";
    composer_send = "Senden" | "Send";
    composer_attach_as_text_file = "Als Textdatei anhängen" | "Attach as text file";

    // Voice messages (GEL-309): the recorder in the composer and the player
    // in the chat.
    voice_message_record = "Sprachnachricht aufnehmen" | "Record voice message";
    voice_message_in_call = "Während eines Anrufs kannst du keine Sprachnachricht aufnehmen."
        | "You can’t record a voice message during a call.";
    voice_message_recording = "Aufnahme läuft" | "Recording";
    voice_message_limit = "Das Limit von 10 Minuten ist erreicht." | "You’ve reached the 10-minute limit.";
    voice_message_failed = "Die Aufnahme ist fehlgeschlagen." | "The recording failed.";
    /// A recording's file name, before ".ogg".
    voice_message_file_name = "Sprachnachricht" | "Voice message";
    audio_play = "Abspielen" | "Play";
    audio_pause = "Pausieren" | "Pause";
    /// The slider of a voice message or an audio file.
    audio_position = "Position" | "Position";
    audio_play_failed = "Die Datei konnte nicht abgespielt werden." | "Couldn’t play the file.";

    // Sending.
    send_running = "Dieser Sendeversuch läuft bereits oder ist nicht mehr vorhanden."
        | "This send is already running or no longer exists.";
    send_wrong_channel = "Falscher Kanal für den Sendeversuch." | "Wrong channel for this send.";
    send_presign_failed = "Dateifreigabe fehlgeschlagen." | "Preparing the upload failed.";
    send_upload_failed = "Dateiübertragung fehlgeschlagen." | "File upload failed.";
    send_upload_stopped = "Der Upload wurde abgebrochen." | "The upload was cancelled.";
    send_bind_failed = "Nachricht speichern fehlgeschlagen." | "Saving the message failed.";
    send_gif_gone = "Dieses GIF ist nicht mehr verfügbar." | "This GIF is no longer available.";
    send_gif_rate_limited = "Zu viele GIFs. Warte einen Moment." | "Too many GIFs. Wait a moment.";
    send_rate_limited = "Zu viele Nachrichten. Warte einen Moment." | "Too many messages. Wait a moment.";
    send_forbidden = "Du darfst hier keine Nachrichten senden." | "You can't send messages here.";
    send_gone = "Diesen Kanal oder diese Unterhaltung gibt es nicht mehr, oder du hast keinen Zugriff mehr."
        | "This channel or conversation no longer exists, or you no longer have access to it.";
    send_too_long = "Die Nachricht ist zu lang." | "The message is too long.";
    /// Why "s/old/new" or "+👍" did nothing (GEL-340).
    text_command_no_own = "Nichts geändert: In den geladenen Nachrichten ist keine von dir."
        | "Nothing changed: none of the loaded messages is yours.";
    text_command_no_match = "Nichts geändert: Dieser Text steht nicht in deiner letzten Nachricht."
        | "Nothing changed: your last message does not contain this text.";
    text_command_empty = "Nichts geändert: Die Nachricht wäre danach leer."
        | "Nothing changed: the message would be empty.";
    text_command_unsent = "Die letzte Nachricht ist noch nicht gesendet."
        | "The last message has not been sent yet.";
    text_command_no_message = "Hier ist noch keine Nachricht zum Reagieren."
        | "There is no message to react to yet.";
    text_command_no_reactions = "Du kannst hier nicht reagieren." | "You can't react here.";
    /// An instance cap the server applied to a sent or edited message
    /// (`dropped_mentions`, GEL-154).
    send_dropped_named = "Nur die ersten 100 Erwähnungen wurden gesendet."
        | "Only the first 100 mentions were sent.";
    send_dropped_everyone = "@everyone und @here gehen 3-mal in 10 Minuten. Diese Nachricht wurde ohne sie gesendet."
        | "@everyone and @here work 3 times per 10 minutes. This message went out without them.";
    /// The hourly upload limit without a wait (`send.uploadRateLimited`).
    send_upload_rate_limited = "Upload-Limit erreicht. Versuch es später noch mal."
        | "Upload limit reached. Try again later.";
    /// A dropped or chosen folder (`composer.folder`).
    composer_folder = "Ordner können nicht angehängt werden. Häng die Dateien darin an."
        | "Folders can't be attached. Attach the files inside.";
    upload_timed_out = "Der Upload hat zu lange gedauert und wurde abgebrochen."
        | "The upload took too long and was cancelled.";
    upload_aborted = "Der Upload wurde abgebrochen." | "The upload was cancelled.";
    upload_failed = "Der Upload ist fehlgeschlagen." | "The upload failed.";

    // Scheduled messages (GEL-96).
    schedule_open = "Planen…" | "Schedule…";
    schedule_menu = "Nachricht planen" | "Schedule message";
    schedule_in_hour = "In 1 Stunde" | "In 1 hour";
    schedule_pick = "Datum und Uhrzeit wählen…" | "Pick date and time…";
    schedule_pick_title = "Nachricht planen" | "Schedule message";
    schedule_confirm = "Planen" | "Schedule";
    schedule_move_title = "Nachricht verschieben" | "Reschedule message";
    schedule_move_confirm = "Verschieben" | "Reschedule";
    schedule_too_soon = "Wähle eine Zeit, die mindestens eine Minute in der Zukunft liegt."
        | "Choose a time at least one minute from now.";
    schedule_too_late = "Du kannst höchstens 30 Tage im Voraus planen."
        | "You can schedule up to 30 days ahead.";
    schedule_no_gif = "Ein GIF lässt sich nicht planen." | "A GIF cannot be scheduled.";
    schedule_title = "Geplante Nachrichten" | "Scheduled messages";
    schedule_empty = "Keine geplanten Nachrichten." | "No scheduled messages.";
    schedule_is_reply = "Antwort" | "Reply";
    /// A conversation of a kind this client does not know.
    schedule_conversation = "Unterhaltung" | "Conversation";
    schedule_gone_dm = "Gelöschte Unterhaltung" | "Deleted conversation";
    schedule_group = "Gruppe" | "Group";
    schedule_send_now = "Jetzt senden" | "Send now";
    schedule_reschedule = "Verschieben" | "Reschedule";
    schedule_delete_title = "Geplante Nachricht löschen?" | "Delete scheduled message?";
    schedule_delete_message = "Sie wird nicht gesendet." | "It will not be sent.";
    schedule_gone = "Die Nachricht wurde inzwischen gesendet oder gelöscht."
        | "The message was sent or deleted in the meantime.";
    schedule_reason_no_access = "Du hast keinen Zugriff mehr auf diese Unterhaltung."
        | "You no longer have access to this conversation.";
    schedule_reason_no_permission = "Du durftest dort nicht schreiben."
        | "You were not allowed to write there.";
    schedule_reason_blocked = "Du hast diese Person blockiert." | "You have blocked this person.";
    schedule_reason_message_request = "Deine Nachrichtenanfrage wurde noch nicht angenommen."
        | "Your message request has not been accepted yet.";
    schedule_reason_account_inactive = "Dein Konto war zu dieser Zeit nicht aktiv."
        | "Your account was not active at that time.";
    schedule_reason_files = "Eine Datei fehlt oder ist nicht erlaubt."
        | "A file is missing or not allowed.";
    schedule_reason_too_late = "Der Server war zu lange nicht erreichbar."
        | "The server was unavailable for too long.";
    schedule_reason_rejected = "Der Server hat sie abgelehnt." | "The server refused it.";
    error_scheduled_full = "Du hast schon 25 geplante Nachrichten. Sende oder lösche zuerst eine."
        | "You already have 25 scheduled messages. Send or delete one first.";

    // Attachments and the picture viewer.
    attachment_download = "Herunterladen" | "Download";
    attachment_download_started = "Download gestartet" | "Download started";
    attachment_waiting = "Wartet" | "Waiting";
    attachment_image_failed = "Bild konnte nicht geladen werden." | "Couldn’t load the image.";
    attachment_reload = "Erneut laden" | "Reload";
    attachment_preview_failed = "Vorschau nicht verfügbar." | "Preview not available.";
    attachment_preview_loading = "Vorschau wird geladen…" | "Loading preview…";
    attachment_expand = "Ausklappen" | "Expand";
    attachment_collapse = "Einklappen" | "Collapse";
    attachment_open = "Öffnen" | "Open";
    /// How fast videos play (GEL-128), the button's tooltip and its menu.
    attachment_speed = "Wiedergabegeschwindigkeit" | "Playback speed";
    /// Under a video row whose video does not play in the app (GEL-271).
    video_unplayable = "Dieses Video kann hier nicht abgespielt werden."
        | "This video can’t be played here.";
    video_mute = "Stummschalten" | "Mute";
    video_unmute = "Stummschaltung aufheben" | "Unmute";
    video_volume = "Lautstärke" | "Volume";
    video_full_screen = "Vollbild" | "Full screen";
    video_exit_full_screen = "Vollbild beenden" | "Exit full screen";
    attachment_wrap_lines = "Zeilenumbruch" | "Wrap lines";
    attachment_rendered = "Formatiert" | "Rendered";
    attachment_source = "Quelltext" | "Source";
    /// The desktop app's save dialog for a downloaded file.
    attachment_save_title = "Datei speichern" | "Save file";
    attachment_animated = "GIF" | "GIF";
    lightbox_previous = "Vorheriges Bild" | "Previous picture";
    lightbox_next = "Nächstes Bild" | "Next picture";
    lightbox_jump = "Zur Nachricht springen" | "Jump to message";
    image_copy = "Bild kopieren" | "Copy image";
    image_copied = "Bild kopiert." | "Image copied.";
    image_copy_failed = "Das Bild konnte nicht kopiert werden." | "Could not copy the image.";
    image_save = "Bild speichern" | "Save image";
    alt_badge = "ALT" | "ALT";
    alt_show = "Alt-Text anzeigen" | "Show alt text";
    alt_add = "Alt-Text hinzufügen" | "Add alt text";
    alt_title = "Bild beschreiben" | "Describe this picture";
    alt_hint = "Für alle, die das Bild nicht sehen können, etwa mit Screenreader." | "For everyone who can’t see the picture, for example with a screen reader.";
    alt_save_failed = "Alt-Text nicht gespeichert." | "Alt text not saved.";
    composer_filter_pictures = "Bilder" | "Pictures";
    composer_filter_all = "Alle Dateien" | "All files";
    /// An animation too large to play, shown as its first frame.
    attachment_animation_too_large = "Animation zu groß" | "Animation too large";

    // Link previews.
    preview_enlarge = "Bild vergrößern" | "Enlarge image";
    preview_remove = "Vorschauen entfernen" | "Remove previews";
    preview_youtube_title = "YouTube-Video" | "YouTube video";
    preview_play_label = "Video abspielen" | "Play video";
    preview_play_audio_label = "Audio abspielen" | "Play audio";

    // Message text.
    content_show_spoiler_label = "Spoiler anzeigen" | "Show spoiler";
    attachment_spoiler = "Spoiler" | "Spoiler";
    attachment_mark_spoiler = "Als Spoiler markieren" | "Mark as spoiler";
    content_copy_failed = "Kopieren nicht möglich" | "Can’t copy";

    // Reactions.
    reactions_label = "Reaktionen" | "Reactions";
    reactions_add = "Reaktion hinzufügen" | "Add reaction";
    reactions_pick = "Reaktion auswählen" | "Choose a reaction";
    reactions_you = "du" | "you";
    reactions_not_saved = "Reaktion nicht gespeichert." | "Reaction not saved.";
    reactions_gone = "Die Nachricht gibt es nicht mehr." | "That message no longer exists.";
    reactions_not_removed = "Reaktion nicht entfernt." | "Reaction not removed.";
    reactions_remove_user = "Entfernen" | "Remove";
    /// Someone who reacted and left, or deleted their account.
    reactions_former_member = "Ehemaliges Mitglied" | "Former member";

    // Mentions and typing.
    commands_about_gif = "Nach einem GIF suchen" | "Search for a GIF";
    commands_about_spoiler = "Text als Spoiler senden" | "Send text as a spoiler";
    commands_about_me = "Text kursiv senden" | "Send text in italics";
    commands_about_shrug = "¯\\_(ツ)_/¯ an den Text anhängen" | "Add ¯\\_(ツ)_/¯ to the text";
    commands_about_msg = "Direktnachricht an eine Person öffnen" | "Open a direct message with someone";
    commands_unknown = "Diesen Befehl gibt es nicht" | "No such command";
    commands_literal = "Mit // am Anfang wird der Text gesendet" | "Start with // to send the text";
    mention_list_label = "Erwähnen" | "Mention";
    mention_everyone = "Alle Mitglieder" | "All members";
    mention_here = "Alle, die gerade online sind" | "Everyone online right now";
    mention_here_reached = "Alle, die gerade online waren" | "Everyone who was online then";
    mention_unknown = "Unbekannt" | "Unknown";
    /// A role token of a role the server no longer has (GEL-107).
    mention_unknown_role = "unbekannte Rolle" | "unknown role";
    /// A channel a message links that the reader does not see (GEL-338).
    channel_unknown = "#unbekannter Kanal" | "#unknown channel";
    time_insert = "Zeit einfügen" | "Insert time";
    time_insert_button = "Einfügen" | "Insert";
    time_hint = "Alle sehen die Zeit in ihrer eigenen Zeitzone."
        | "Everyone sees the time in their own time zone.";
    time_date = "Datum" | "Date";
    time_clock = "Uhrzeit" | "Time";
    time_clock_invalid_h23 = "Schreib die Uhrzeit wie 20:00." | "Write the time like 20:00.";
    time_clock_invalid_h12 = "Schreib die Uhrzeit wie 8:00 PM." | "Write the time like 8:00 pm.";
    time_previous_month = "Vorheriger Monat" | "Previous month";
    time_next_month = "Nächster Monat" | "Next month";
    time_style = "Anzeige" | "Shown as";
    time_style_date = "Datum und Uhrzeit" | "Date and time";
    time_style_relative = "Abstand zu jetzt" | "Time from now";
    typing_someone = "Jemand" | "Someone";

    // GIFs.
    gif_search = "GIF suchen" | "Search GIFs";
    gif_grid_label = "GIF-Auswahl" | "GIF picker";
    gif_loading_more = "Lädt …" | "Loading…";
    gif_more = "Weitere GIFs anzeigen" | "Show more GIFs";
    gif_loading = "GIFs werden geladen …" | "Loading GIFs…";
    gif_failed = "GIFs konnten nicht geladen werden." | "Couldn’t load GIFs.";
    gif_more_failed = "Weitere GIFs konnten nicht geladen werden." | "Couldn’t load more GIFs.";
    gif_none = "Keine GIFs gefunden." | "No GIFs found.";
    // Favourites and topics (GEL-351).
    gif_favourites = "Favoriten" | "Favourites";
    gif_fewer_favourites = "Weniger anzeigen" | "Show fewer";
    gif_topics = "Themen" | "Topics";
    gif_trending_title = "Angesagt" | "Trending";
    /// The topics: the word is the search it runs.
    gif_topic_hello = "Hallo" | "Hello";
    gif_topic_lol = "lol" | "lol";
    gif_topic_love = "Liebe" | "Love";
    gif_topic_yes = "Ja" | "Yes";
    gif_topic_no = "Nein" | "No";
    gif_topic_thanks = "Danke" | "Thanks";
    gif_topic_party = "Party" | "Party";
    gif_topic_sad = "Traurig" | "Sad";
    gif_star = "Zu Favoriten hinzufügen" | "Add to favourites";
    gif_unstar = "Aus Favoriten entfernen" | "Remove from favourites";
    gif_star_failed = "Der Favorit wurde nicht gespeichert." | "Couldn’t save the favourite.";

    // Search in a conversation, and a found message in its context.
    search_label = "Nachrichten suchen" | "Search messages";
    /// The switch above the hits: a server's whole or the open channel.
    search_this_server = "Dieser Server" | "This server";
    search_this_channel = "Dieser Kanal" | "This channel";
    /// The same in a DM.
    search_all_dms = "Alle Direktnachrichten" | "All DMs";
    search_this_conversation = "Diese Unterhaltung" | "This conversation";
    search_running = "Suche läuft…" | "Searching…";
    search_failed = "Die Suche konnte nicht geladen werden." | "Couldn’t load the search.";
    search_none = "Keine Nachrichten gefunden." | "No messages found.";
    search_open_in_context = "Nachricht im Kontext öffnen" | "Open message in context";
    search_loading_more = "Lädt…" | "Loading…";
    search_older = "Ältere Treffer" | "Older results";
    search_newer = "Neuere Treffer" | "Newer results";
    search_newest = "Neueste" | "Newest";
    search_oldest = "Älteste" | "Oldest";
    /// What the search filters by: the row above the hits and the
    /// suggestions under the field.
    search_filter_from = "Von" | "From";
    search_filter_mentions = "Erwähnt" | "Mentions";
    search_filter_has = "Enthält" | "Has";
    search_filter_date = "Datum" | "Date";
    search_filter_before = "Vor" | "Before";
    search_filter_during = "Am" | "On";
    search_filter_after = "Nach" | "After";
    search_has_file = "Datei" | "File";
    search_has_image = "Bild" | "Image";
    search_has_video = "Video" | "Video";
    search_has_link = "Link" | "Link";
    search_no_people = "Niemand mit diesem Namen" | "Nobody with this name";
    search_use_day = "Übernehmen" | "Apply";
    context_label = "Nachrichtenkontext" | "Message context";
    context_back_to_results = "Zurück zu den Treffern" | "Back to results";
    context_loading = "Nachrichtenkontext wird geladen…" | "Loading message context…";
    context_missing = "Diese Nachricht ist nicht mehr verfügbar oder du hast keinen Zugriff mehr."
        | "This message is no longer available, or you no longer have access to it.";
    context_failed = "Der Nachrichtenkontext konnte nicht geladen werden." | "Couldn’t load the message context.";

    // Message toasts and notifications.
    toast_mentioned_you = "hat dich erwähnt" | "mentioned you";
    /// `{voice}` goes after the `<b>` piece.
    toast_live = "<b>Live</b> in {voice}" | "<b>Live</b> in {voice}";
    toast_direct_message = "Direktnachricht" | "Direct message";
    toast_channel = "Kanal" | "Channel";
    // The chat of a voice channel (web voice `chat.*`).
    voice_chat_title = "Chat" | "Chat";
    voice_chat_close = "Chat schließen" | "Close chat";
    notify_new_message = "Neue Nachricht" | "New message";
    notify_file = "Datei" | "File";

    // The conversation header (web notifications `bell.*`, members
    // `toggle.*`, shell `keys.ctrl`).
    header_bell_title = "Benachrichtigungen" | "Notifications";
    header_bell_title_muted = "Stummgeschaltet" | "Muted";
    header_members_show = "Mitgliederliste einblenden" | "Show member list";
    header_members_hide = "Mitgliederliste ausblenden" | "Hide member list";
    /// The search field's shortcut, as the keys are labelled.
    header_search_shortcut = "Strg F" | "Ctrl F";

    // A page that could not load (web servers `load.channel`, dms
    // `conversation.loadFailed`).
    load_channel = "Dieser Kanal konnte nicht geladen werden." | "This channel couldn’t be loaded.";
    load_dm = "Diese Unterhaltung konnte nicht geladen werden." | "Couldn’t load this conversation.";

    // The invite link's copy line (web servers `invite.copyFailed`).
    link_copy_failed = "Kopieren fehlgeschlagen. Kopiere den Link manuell." | "Couldn’t copy. Copy the link by hand.";

    // The link to a channel or a message (GEL-310): the message menu and a
    // channel row's menu copy it, a link to a place without access says so.
    place_link_copy = "Link kopieren" | "Copy link";
    place_link_copied = "Link kopiert." | "Link copied.";
    place_link_copy_failed = "Der Link konnte nicht kopiert werden." | "Couldn’t copy the link.";
    no_access_title = "Kein Zugriff" | "No access";
    no_access_line = "Du hast keinen Zugriff auf diesen Kanal oder diese Unterhaltung."
        | "You don’t have access to this channel or conversation.";

    // The card under a message with an invite link of this instance
    // (GEL-310); join, members and "Kein Zutritt" are the invite page's.
    invite_card_open = "Öffnen" | "Open";
    invite_card_invalid = "Einladung ungültig" | "Invalid invite";

    // Shared widgets (web shell `password.*`, `discard.*`, `presence.i`).
    password_show = "Passwort anzeigen" | "Show password";
    password_hide = "Passwort verbergen" | "Hide password";
    password_caps_lock = "Feststelltaste ist an" | "Caps Lock is on";
    discard_title = "Änderungen verwerfen?" | "Discard changes?";
    discard_message = "Deine Eingaben gehen verloren." | "What you entered will be lost.";
    discard_confirm = "Verwerfen" | "Discard";
    presence_away = "Abwesend" | "Away";
    /// Manual presence (#590), web shell `presence.d`, `presence.v`.
    presence_dnd = "Nicht stören" | "Do not disturb";
    presence_invisible = "Unsichtbar" | "Invisible";
}

/// The line that someone joined the server (GEL-138).
pub fn system_member_joined(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} ist dem Server beigetreten."),
        Locale::En => format!("{name} joined the server."),
    }
}

/// The question's checkbox: links to `domain` open without asking.
pub fn leave_trust(domain: &str) -> String {
    match get() {
        Locale::De => format!("{domain} immer vertrauen"),
        Locale::En => format!("Always trust {domain}"),
    }
}

/// "seit {when}", after the unread bar's count.
pub fn pane_unread_since(when: &str) -> String {
    match get() {
        Locale::De => format!("seit {when}"),
        Locale::En => format!("since {when}"),
    }
}

/// "Dieser Kanal ist für {summary}.": the start of a limited channel,
/// with its roles and single members as "Zugriff" names them (GEL-103).
pub fn list_start_for(summary: &str) -> String {
    match get() {
        Locale::De => format!("Dieser Kanal ist für {summary}."),
        Locale::En => format!("This channel is for {summary}."),
    }
}

/// "Ihr seid seit {date} befreundet.": a DM's start with a friend
/// (GEL-289), `date` the long local date the friendship began.
pub fn list_start_friends_since(date: &str) -> String {
    match get() {
        Locale::De => format!("Ihr seid seit {date} befreundet."),
        Locale::En => format!("You’ve been friends since {date}."),
    }
}

/// "{name} möchte mit dir befreundet sein.": a DM's start while the other
/// person's friend request waits (GEL-289).
pub fn list_start_incoming(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} möchte mit dir befreundet sein."),
        Locale::En => format!("{name} wants to be friends with you."),
    }
}

/// A DM's start on the day a friendship turns `years` old (GEL-289).
pub fn list_start_anniversary(years: u32) -> String {
    match get() {
        Locale::De => plural(
            u64::from(years),
            "Heute vor einem Jahr habt ihr euch angefreundet.".to_owned(),
            format!("Heute vor {years} Jahren habt ihr euch angefreundet."),
        ),
        Locale::En => plural(
            u64::from(years),
            "You became friends a year ago today.".to_owned(),
            format!("You became friends {years} years ago today."),
        ),
    }
}

/// "{n} neue Nachricht(en)": `n` is the count as shown ("99+" past 99),
/// the form follows `count`.
pub fn pane_new_messages(count: u64, n: &str) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{n} neue Nachricht"),
            format!("{n} neue Nachrichten"),
        ),
        Locale::En => plural(
            count,
            format!("{n} new message"),
            format!("{n} new messages"),
        ),
    }
}

/// `send.reference`: a server fault's reference after the stage's text
/// (GEL-216).
pub fn send_reference(reference: &str) -> String {
    match get() {
        Locale::De => format!("Referenz: {reference}"),
        Locale::En => format!("Reference: {reference}"),
    }
}

/// A refused send with the wait the server named (`send.gifRateLimitedWait`,
/// `send.rateLimitedWait`).
pub fn send_rate_limited_wait(gif: bool, seconds: u64) -> String {
    let n = seconds;
    match (get(), gif) {
        (Locale::De, true) => plural(
            n,
            format!("Zu viele GIFs. Versuch es in {n} Sekunde noch mal."),
            format!("Zu viele GIFs. Versuch es in {n} Sekunden noch mal."),
        ),
        (Locale::De, false) => plural(
            n,
            format!("Zu viele Nachrichten. Versuch es in {n} Sekunde noch mal."),
            format!("Zu viele Nachrichten. Versuch es in {n} Sekunden noch mal."),
        ),
        (Locale::En, true) => plural(
            n,
            format!("Too many GIFs. Try again in {n} second."),
            format!("Too many GIFs. Try again in {n} seconds."),
        ),
        (Locale::En, false) => plural(
            n,
            format!("Too many messages. Try again in {n} second."),
            format!("Too many messages. Try again in {n} seconds."),
        ),
    }
}

/// Tomorrow at a time of day.
pub fn schedule_tomorrow(time: &str) -> String {
    match get() {
        Locale::De => format!("Morgen um {time}"),
        Locale::En => format!("Tomorrow at {time}"),
    }
}

/// The next Monday at a time of day.
pub fn schedule_monday(time: &str) -> String {
    match get() {
        Locale::De => format!("Montag um {time}"),
        Locale::En => format!("Monday at {time}"),
    }
}

/// How to write a time of day, on the account's clock (GEL-260).
pub fn time_clock_invalid() -> &'static str {
    match crate::intl::time_format() {
        crate::intl::TimeFormat::H12 => time_clock_invalid_h12(),
        crate::intl::TimeFormat::Auto | crate::intl::TimeFormat::H23 => time_clock_invalid_h23(),
    }
}

/// The hourly upload limit with the local clock time from which it lets
/// uploads through again (`send.uploadRateLimitedWait`).
pub fn send_upload_rate_limited_wait(time: &str) -> String {
    match get() {
        Locale::De => format!("Upload-Limit erreicht. Versuch es um {time} noch mal."),
        Locale::En => format!("Upload limit reached. Try again at {time}."),
    }
}

/// `schedule.waiting`: the messages of this conversation still to go out
/// (GEL-96).
pub fn schedule_waiting(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            "1 Nachricht geplant".to_owned(),
            format!("{count} Nachrichten geplant"),
        ),
        Locale::En => plural(
            count,
            "1 message scheduled".to_owned(),
            format!("{count} messages scheduled"),
        ),
    }
}

/// `schedule.failedCount`: named as scheduled, to keep them apart from the
/// sends the composer lists as not sent.
pub fn schedule_failed_count(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            "Geplant: 1 Nachricht konnte nicht gesendet werden".to_owned(),
            format!("Geplant: {count} Nachrichten konnten nicht gesendet werden"),
        ),
        Locale::En => plural(
            count,
            "Scheduled: 1 message could not be sent".to_owned(),
            format!("Scheduled: {count} messages could not be sent"),
        ),
    }
}

/// No conversation to forward to has `query` in its name.
pub fn forward_empty(query: &str) -> String {
    match get() {
        Locale::De => format!("Nichts gefunden für „{query}“."),
        Locale::En => format!("Nothing found for “{query}”."),
    }
}

/// The button that takes a chosen conversation back.
pub fn forward_drop(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} entfernen"),
        Locale::En => format!("Remove {name}"),
    }
}

/// The message is there, the comment after it is not.
pub fn forward_comment_failed(name: &str, reason: &str) -> String {
    match get() {
        Locale::De => format!("{name}: Weitergeleitet, aber der Kommentar fehlt. {reason}"),
        Locale::En => format!("{name}: Forwarded, but the comment is missing. {reason}"),
    }
}

pub fn schedule_failed(reason: &str) -> String {
    match get() {
        Locale::De => format!("Konnte nicht gesendet werden: {reason}"),
        Locale::En => format!("Could not be sent: {reason}"),
    }
}

pub fn bookmarks_reminder_set(when: &str) -> String {
    match get() {
        Locale::De => format!("Erinnerung: {when}"),
        Locale::En => format!("Reminder: {when}"),
    }
}

pub fn bookmarks_due(when: &str) -> String {
    match get() {
        Locale::De => format!("Fällig seit: {when}"),
        Locale::En => format!("Due since: {when}"),
    }
}

/// The user panel's button while reminders are due.
pub fn bookmarks_title_due(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            "Gespeichert, 1 Erinnerung fällig".to_owned(),
            format!("Gespeichert, {count} Erinnerungen fällig"),
        ),
        Locale::En => plural(
            count,
            "Saved, 1 reminder due".to_owned(),
            format!("Saved, {count} reminders due"),
        ),
    }
}

/// A send kept across a restart without its files, whose bytes the app
/// does not keep: their names, joined (GEL-306).
pub fn send_files_lost(names: &str) -> String {
    match get() {
        Locale::De => format!("Die Anhänge gingen beim Neustart verloren: {names}."),
        Locale::En => format!("The attachments were lost when the app restarted: {names}."),
    }
}

/// The daily upload limit with the local clock time of the next UTC
/// midnight, when it resets (`send.quotaExceededAt`).
pub fn send_quota_exceeded_at(time: &str) -> String {
    match get() {
        Locale::De => format!("Tageslimit für Uploads erreicht. Es wird um {time} zurückgesetzt."),
        Locale::En => format!("Daily upload limit reached. It resets at {time}."),
    }
}

/// How many files the message to delete has.
pub fn delete_attachments(n: u64) -> String {
    match get() {
        Locale::De => plural(n, format!("{n} Anhang"), format!("{n} Anhänge")),
        Locale::En => plural(n, format!("{n} attachment"), format!("{n} attachments")),
    }
}

/// "Nachricht von {name} löschen?".
pub fn delete_title_other(name: &str) -> String {
    match get() {
        Locale::De => format!("Nachricht von {name} löschen?"),
        Locale::En => format!("Delete message from {name}?"),
    }
}

/// "{count} ungelesene Benachrichtigung(en)".
pub fn unread_notifications(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} ungelesene Benachrichtigung"),
            format!("{count} ungelesene Benachrichtigungen"),
        ),
        Locale::En => plural(
            count,
            format!("{count} unread notification"),
            format!("{count} unread notifications"),
        ),
    }
}

/// A message's accessible name: "{author}, {when}".
pub fn row_article(author: &str, when: &str) -> String {
    format!("{author}, {when}")
}

pub fn row_keep_file_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} behalten"),
        Locale::En => format!("Keep {name}"),
    }
}

/// "Bearbeitet am {when}".
pub fn row_edited_at(when: &str) -> String {
    match get() {
        Locale::De => format!("Bearbeitet am {when}"),
        Locale::En => format!("Edited on {when}"),
    }
}

/// A dropped, pasted or chosen file the app could not read.
pub fn composer_unreadable(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} konnte nicht gelesen werden."),
        Locale::En => format!("{name} couldn't be read."),
    }
}

/// The reply bar's switch (GEL-228): on, the reply reaches the original's
/// author like an @mention.
pub fn composer_reply_notify(name: &str) -> String {
    match get() {
        Locale::De => format!("@ {name} benachrichtigen"),
        Locale::En => format!("@ Notify {name}"),
    }
}

/// A reply's accessible name: "Antwort auf {name}: {summary}. …".
pub fn row_reply_label(name: &str, summary: &str) -> String {
    match get() {
        Locale::De => format!("Antwort auf {name}: {summary}. Zur Nachricht springen"),
        Locale::En => format!("Reply to {name}: {summary}. Jump to message"),
    }
}

/// The message menu's accessible name.
pub fn menu_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Nachricht von {name}"),
        Locale::En => format!("Message from {name}"),
    }
}

/// "Mit {emoji} reagieren".
pub fn menu_react_with(emoji: &str) -> String {
    match get() {
        Locale::De => format!("Mit {emoji} reagieren"),
        Locale::En => format!("React with {emoji}"),
    }
}

/// "Reaktion {emoji} entfernen".
pub fn menu_remove_reaction(emoji: &str) -> String {
    match get() {
        Locale::De => format!("Reaktion {emoji} entfernen"),
        Locale::En => format!("Remove reaction {emoji}"),
    }
}

/// "Das benachrichtigt {count} Personen.", before `@everyone` (GEL-340).
pub fn composer_notifies(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("Das benachrichtigt {count} Person."),
            format!("Das benachrichtigt {count} Personen."),
        ),
        Locale::En => plural(
            count,
            format!("This notifies {count} person."),
            format!("This notifies {count} people."),
        ),
    }
}

/// [`composer_notifies`] where it is at most that many.
pub fn composer_notifies_up_to(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("Das benachrichtigt höchstens {count} Person."),
            format!("Das benachrichtigt bis zu {count} Personen."),
        ),
        Locale::En => plural(
            count,
            format!("This notifies up to {count} person."),
            format!("This notifies up to {count} people."),
        ),
    }
}

/// "{count} Nachricht(en) nicht gesendet".
pub fn composer_unsent(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Nachricht nicht gesendet"),
            format!("{count} Nachrichten nicht gesendet"),
        ),
        Locale::En => plural(
            count,
            format!("{count} message not sent"),
            format!("{count} messages not sent"),
        ),
    }
}

/// The field's hint in a voice channel's narrow chat column (GEL-512).
pub fn composer_message() -> &'static str {
    match get() {
        Locale::De => "Nachricht",
        Locale::En => "Message",
    }
}

/// The composer's placeholder; `target` is "#channel" or "@person".
pub fn composer_message_to(target: &str) -> String {
    match get() {
        Locale::De => format!("Nachricht an {target}"),
        Locale::En => format!("Message {target}"),
    }
}

/// "{name} entfernen", a picked file's remove button.
pub fn composer_remove_file_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} entfernen"),
        Locale::En => format!("Remove {name}"),
    }
}

/// "Anhang bearbeiten: {name}", a picked file's pencil.
pub fn composer_edit_file_label(name: &str) -> String {
    format!("{}: {name}", composer_edit_file())
}

/// "{count} Zeichen übrig".
pub fn composer_chars_left(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} Zeichen übrig"),
        Locale::En => plural(
            count,
            format!("{n} character left"),
            format!("{n} characters left"),
        ),
    }
}

/// "{count} Zeichen zu viel".
pub fn composer_chars_over(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} Zeichen zu viel"),
        Locale::En => plural(
            count,
            format!("{n} character too many"),
            format!("{n} characters too many"),
        ),
    }
}

/// A file of no bytes, left out before any upload (`composer.empty`).
pub fn composer_empty(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} ist leer."),
        Locale::En => format!("{name} is empty."),
    }
}

/// Files left out, with the reason.
pub fn composer_not_attached(names: &str, reason: &str) -> String {
    match get() {
        Locale::De => format!("Nicht angehängt: {names}. {reason}"),
        Locale::En => format!("Not attached: {names}. {reason}"),
    }
}

/// A pasted picture's name without the extension: "Bild-{stamp}".
pub fn composer_pasted_image_name(stamp: &str) -> String {
    match get() {
        Locale::De => format!("Bild-{stamp}"),
        Locale::En => format!("Image-{stamp}"),
    }
}

/// "Wird hochgeladen … {percent} %", the file going up.
pub fn attachment_uploading(percent: u8) -> String {
    match get() {
        Locale::De => format!("Wird hochgeladen … {percent} %"),
        Locale::En => format!("Uploading … {percent} %"),
    }
}

/// "Wird geladen … {percent} %", a file fetched to open in another program
/// (GEL-271); "Wird geladen …" while its size is unknown.
pub fn attachment_loading(percent: Option<u8>) -> String {
    match (get(), percent) {
        (Locale::De, Some(percent)) => format!("Wird geladen … {percent} %"),
        (Locale::De, None) => "Wird geladen …".to_owned(),
        (Locale::En, Some(percent)) => format!("Loading … {percent} %"),
        (Locale::En, None) => "Loading …".to_owned(),
    }
}

/// A video's speed as the web writes it (`formatNumber` and "×"): "1,25×" /
/// "1.25×".
pub fn attachment_speed_value(speed: f32) -> String {
    format!("{}×", crate::intl::format_number(f64::from(speed), 0, 2))
}

/// The speed button's name: "Wiedergabegeschwindigkeit: 1,5×".
pub fn attachment_speed_label(speed: f32) -> String {
    format!("{}: {}", attachment_speed(), attachment_speed_value(speed))
}

/// A video's place and length under its picture: "0:12 / 1:30".
pub fn video_time(place: &str, length: &str) -> String {
    format!("{place} / {length}")
}

/// "{name} vergrößern", a picture's accessible name.
pub fn attachment_enlarge_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} vergrößern"),
        Locale::En => format!("Enlarge {name}"),
    }
}

/// "Lädt von {host}": where a video or audio link loads from once played.
pub fn preview_loads_from(host: &str) -> String {
    match get() {
        Locale::De => format!("Lädt von {host}"),
        Locale::En => format!("Loads from {host}"),
    }
}

/// "{count} weitere Bilder" on the last tile of a mosaic.
pub fn attachment_more(count: usize) -> String {
    match get() {
        Locale::De => format!("{count} weitere Bilder"),
        Locale::En => format!("{count} more pictures"),
    }
}

/// "{count} weitere Zeile(n)": what a text file's preview leaves out.
pub fn attachment_more_lines(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            "1 weitere Zeile".to_owned(),
            format!("{count} weitere Zeilen"),
        ),
        Locale::En => plural(
            count,
            "1 more line".to_owned(),
            format!("{count} more lines"),
        ),
    }
}

/// The desktop app decodes pictures itself and leaves out those over
/// `megapixels`.
pub fn attachment_image_too_large(megapixels: u64) -> String {
    match get() {
        Locale::De => format!(
            "Bilder über {megapixels} Megapixel können hier nicht angezeigt werden. Lade es herunter, um es anzusehen."
        ),
        Locale::En => format!(
            "Pictures over {megapixels} megapixels can't be shown here. Download it to view."
        ),
    }
}

/// "Alt-Text für {name}", the alt text field's label.
pub fn alt_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Alt-Text für {name}"),
        Locale::En => format!("Alt text for {name}"),
    }
}

/// The composer of a text channel that lets only some roles write
/// (GEL-92): `roles` in the server's role order; none left, only
/// administrators.
pub fn composer_only_roles(roles: &[String]) -> String {
    let names = crate::intl::and_list(roles);
    match (get(), roles.is_empty()) {
        (Locale::De, true) => "Nur Administratoren können hier schreiben.".to_owned(),
        (Locale::De, false) => format!("Nur {names} können hier schreiben."),
        (Locale::En, true) => "Only administrators can write here.".to_owned(),
        (Locale::En, false) => format!("Only {names} can write here."),
    }
}

/// "{count} / {max}" under the alt text field.
pub fn alt_count(count: usize, max: usize) -> String {
    format!("{count} / {max}")
}

/// "{n} / {total}" in the lightbox.
pub fn lightbox_count(n: usize, total: usize) -> String {
    format!("{n} / {total}")
}

/// "Bild {n} von {total}: {name}", the lightbox's accessible name.
pub fn lightbox_label(n: usize, total: usize, name: &str) -> String {
    match get() {
        Locale::De => format!("Bild {n} von {total}: {name}"),
        Locale::En => format!("Picture {n} of {total}: {name}"),
    }
}

/// A failed download's toast: "Datei nicht heruntergeladen. {reason}".
pub fn attachment_download_failed(reason: &str) -> String {
    match get() {
        Locale::De => format!("Datei nicht heruntergeladen. {reason}"),
        Locale::En => format!("File not downloaded. {reason}"),
    }
}

/// A GIF with a title: "GIF: {title}".
pub fn attachment_gif_title(title: &str) -> String {
    match get() {
        Locale::De => format!("GIF: {title}"),
        Locale::En => format!("GIF: {title}"),
    }
}

/// "Vorschau: {name}".
pub fn preview_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Vorschau: {name}"),
        Locale::En => format!("Preview: {name}"),
    }
}

/// "Bild vergrößern: {name}".
pub fn preview_enlarge_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Bild vergrößern: {name}"),
        Locale::En => format!("Enlarge image: {name}"),
    }
}

/// "Bild {n} von {total} vergrößern: {name}".
pub fn preview_enlarge_nth_label(n: usize, total: usize, name: &str) -> String {
    match get() {
        Locale::De => format!("Bild {n} von {total} vergrößern: {name}"),
        Locale::En => format!("Enlarge image {n} of {total}: {name}"),
    }
}

/// "Video abspielen: {title}".
pub fn preview_play_titled_label(title: &str) -> String {
    match get() {
        Locale::De => format!("Video abspielen: {title}"),
        Locale::En => format!("Play video: {title}"),
    }
}

/// A voice message of `millis` where another file is named: "Sprachnachricht
/// (0:42)".
pub fn voice_message(millis: u32) -> String {
    let length = audio_length(millis.into());
    match get() {
        Locale::De => format!("Sprachnachricht ({length})"),
        Locale::En => format!("Voice message ({length})"),
    }
}

/// How long a recording is, "0:42": to the nearest second, at least one.
pub fn audio_length(millis: u64) -> String {
    audio_clock(((millis + 500) / 1000).max(1))
}

/// A place in a recording, "0:42" or "1:02:03".
pub fn audio_clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// A reaction chip's accessible name; `mine`: I reacted too.
pub fn reactions_chip_label(emoji: &str, count: u64, mine: bool) -> String {
    match (get(), mine) {
        (Locale::De, false) => plural(
            count,
            format!("{emoji}: {count} Reaktion"),
            format!("{emoji}: {count} Reaktionen"),
        ),
        (Locale::De, true) => plural(
            count,
            format!("{emoji}: {count} Reaktion, du hast reagiert"),
            format!("{emoji}: {count} Reaktionen, du hast reagiert"),
        ),
        (Locale::En, false) => plural(
            count,
            format!("{emoji}: {count} reaction"),
            format!("{emoji}: {count} reactions"),
        ),
        (Locale::En, true) => plural(
            count,
            format!("{emoji}: {count} reaction, you reacted"),
            format!("{emoji}: {count} reactions, you reacted"),
        ),
    }
}

/// A moderator's "Alle {emoji}-Reaktionen entfernen" (GEL-149).
pub fn reactions_remove_all(emoji: &str) -> String {
    match get() {
        Locale::De => format!("Alle {emoji}-Reaktionen entfernen"),
        Locale::En => format!("Remove all {emoji} reactions"),
    }
}

/// "{names} und {last}".
pub fn reactions_names_and(names: &str, last: &str) -> String {
    match get() {
        Locale::De => format!("{names} und {last}"),
        Locale::En => format!("{names} and {last}"),
    }
}

/// "{names} und {rest} weitere".
pub fn reactions_names_and_more(names: &str, rest: u64) -> String {
    match get() {
        Locale::De => format!("{names} und {rest} weitere"),
        Locale::En => format!("{names} and {rest} more"),
    }
}

/// "{label}, Animation", a GIF's accessible name.
pub fn gif_animation_label(label: &str) -> String {
    match get() {
        Locale::De => format!("{label}, Animation"),
        Locale::En => format!("{label}, animation"),
    }
}

/// "Alle {count} Favoriten anzeigen".
pub fn gif_all_favourites(count: u64) -> String {
    match get() {
        Locale::De => format!("Alle {count} Favoriten anzeigen"),
        Locale::En => format!("Show all {count} favourites"),
    }
}

/// "{label}, Favorit", a star's accessible name.
pub fn gif_star_label(label: &str) -> String {
    match get() {
        Locale::De => format!("{label}, Favorit"),
        Locale::En => format!("{label}, favourite"),
    }
}

/// Too many GIF requests, with the wait in seconds.
pub fn gif_rate_limited(seconds: u64) -> String {
    match get() {
        Locale::De => {
            format!("Zu viele GIF-Anfragen. Bitte in {seconds} s noch einmal versuchen.")
        }
        Locale::En => format!("Too many GIF requests. Try again in {seconds} s."),
    }
}

/// The server's GIF quota is used up; `wait` is [`gif_wait_seconds`] or
/// [`gif_wait_minutes`].
pub fn gif_quota(wait: &str) -> String {
    match get() {
        Locale::De => format!(
            "Dieser Server hat sein GIF-Kontingent gerade aufgebraucht. Bitte in {wait} noch einmal versuchen."
        ),
        Locale::En => {
            format!("This server has used up its GIF quota for now. Try again in {wait}.")
        }
    }
}

/// "{seconds} s".
pub fn gif_wait_seconds(seconds: u64) -> String {
    format!("{seconds} s")
}

/// "{minutes} Min.".
pub fn gif_wait_minutes(minutes: u64) -> String {
    match get() {
        Locale::De => format!("{minutes} Min."),
        Locale::En => format!("{minutes} min"),
    }
}

/// "{count} GIFs zu „{query}“".
pub fn gif_found(count: u64, query: &str) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} GIF zu „{query}“"),
            format!("{count} GIFs zu „{query}“"),
        ),
        Locale::En => plural(
            count,
            format!("{count} GIF for “{query}”"),
            format!("{count} GIFs for “{query}”"),
        ),
    }
}

/// "{count} angesagte GIFs".
pub fn gif_trending(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} angesagtes GIF"),
            format!("{count} angesagte GIFs"),
        ),
        Locale::En => plural(
            count,
            format!("{count} trending GIF"),
            format!("{count} trending GIFs"),
        ),
    }
}

/// A search hit's accessible name.
pub fn search_hit_label(name: &str, text: &str) -> String {
    match get() {
        Locale::De => format!("Zur Nachricht von {name}: {text}"),
        Locale::En => format!("Go to the message from {name}: {text}"),
    }
}

/// How many messages the search found; `n` is the count as shown ("1000+").
pub fn search_results(count: u32, n: &str) -> String {
    match get() {
        Locale::De => format!("{n} Treffer"),
        Locale::En if count == 1 => format!("{n} result"),
        Locale::En => format!("{n} results"),
    }
}

/// The cross of a set filter.
pub fn search_filter_remove(filter: &str) -> String {
    match get() {
        Locale::De => format!("Filter „{filter}“ entfernen"),
        Locale::En => format!("Remove the filter “{filter}”"),
    }
}

/// [`search_hit_label`] with the channel or DM the hit is in.
pub fn search_hit_label_in(name: &str, place: &str, text: &str) -> String {
    match get() {
        Locale::De => format!("Zur Nachricht von {name} in {place}: {text}"),
        Locale::En => format!("Go to the message from {name} in {place}: {text}"),
    }
}

/// "Gefundene Nachricht von {name}".
pub fn context_found_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Gefundene Nachricht von {name}"),
        Locale::En => format!("Found message from {name}"),
    }
}

/// "Chat in {voice}": where a message of a voice channel's chat landed.
pub fn toast_voice_chat(voice: &str) -> String {
    match get() {
        Locale::De | Locale::En => format!("Chat in {voice}"),
    }
}

/// "{where} · {count} neu".
pub fn toast_new_count(place: &str, count: u64) -> String {
    match get() {
        Locale::De => format!("{place} · {count} neu"),
        Locale::En => format!("{place} · {count} new"),
    }
}

/// "{n} Mitglieder": how many members hold a mentioned role (GEL-107).
pub fn mention_role_members(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(count, format!("{n} Mitglied"), format!("{n} Mitglieder")),
        Locale::En => plural(count, format!("{n} member"), format!("{n} members")),
    }
}

/// "{author} hat dich erwähnt · {label}".
pub fn notify_mentioned_title(author: &str, label: &str) -> String {
    match get() {
        Locale::De => format!("{author} hat dich erwähnt · {label}"),
        Locale::En => format!("{author} mentioned you · {label}"),
    }
}

/// "Neue Nachricht von {author}".
pub fn notify_new_message_from(author: &str) -> String {
    match get() {
        Locale::De => format!("Neue Nachricht von {author}"),
        Locale::En => format!("New message from {author}"),
    }
}

/// A timestamp's tooltip: the full date "um" / "at" the time
/// (`dateStyle: "full", timeStyle: "short"`).
pub fn time_full(date: &str, time: &str) -> String {
    match get() {
        Locale::De => format!("{date} um {time}"),
        Locale::En => format!("{date} at {time}"),
    }
}

/// The conversation bell's accessible name; `name` is "#channel" or the
/// person.
pub fn header_bell_label(name: &str, muted: bool) -> String {
    match (get(), muted) {
        (Locale::De, false) => format!("Benachrichtigungen für {name}"),
        (Locale::De, true) => format!("Benachrichtigungen für {name} (stumm)"),
        (Locale::En, false) => format!("Notifications for {name}"),
        (Locale::En, true) => format!("Notifications for {name} (muted)"),
    }
}

/// The person's avatar in a DM's header: "Profil von {name}".
pub fn header_profile_of(name: &str) -> String {
    match get() {
        Locale::De => format!("Profil von {name}"),
        Locale::En => format!("{name}’s profile"),
    }
}

/// The invite link went to the clipboard: "Link kopiert · {terms}".
pub fn link_copied(terms: &str) -> String {
    match get() {
        Locale::De => format!("Link kopiert · {terms}"),
        Locale::En => format!("Link copied · {terms}"),
    }
}
