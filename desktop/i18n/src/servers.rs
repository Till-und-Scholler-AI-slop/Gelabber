//! Servers (web/src/i18n/catalogs/servers.ts): adding, creating and joining
//! one, the category and channel dialogs, invite links, the server's
//! overview, the sidebar's voice heading, the toasts of failed server
//! writes and of a deleted channel.

use crate::{Locale, get, plural};

crate::strings! {
    /// The uncategorised voice rooms' heading. A category named after it in
    /// either language takes the rooms instead ([`voice_headings`]).
    voice_heading = "Sprachkanäle" | "Voice channels";

    /// What a new server starts with, beside [`voice_heading`]
    /// ([`starter_name`]). The API stores the creator's language of these
    /// (backend i18n/servers.rs): keep both alike.
    starter_text_channels = "Textkanäle" | "Text channels";
    starter_general = "allgemein" | "general";
    starter_living_room = "Wohnzimmer" | "Living room";

    add_title = "Server hinzufügen" | "Add a server";
    create_title = "Server erstellen" | "Create a server";
    create_hint = "Mit #allgemein und einem Sprachkanal." | "With #general and a voice channel.";
    join_title = "Server beitreten" | "Join a server";
    join_hint = "Mit einem Einladungslink oder Code. Vorlagenlinks gehen auch."
        | "With an invite link or code. Template links work too.";
    join_input_label = "Einladungslink oder Code" | "Invite link or code";
    join_input_placeholder = "Link oder Code einfügen" | "Paste a link or code";
    add_own_requests = "Deine Beitrittsanfragen" | "Your requests to join";
    join_discover = "Keine Einladung? Server entdecken" | "No invite? Browse Discover";
    join_error_empty = "Bitte einen Einladungslink oder Code eingeben."
        | "Enter an invite link or code.";
    join_error_foreign = "Dieser Link gehört zu einem anderen Gelabber-Server."
        | "This link belongs to another Gelabber server.";
    join_error_invalid = "Das sieht nicht wie ein Einladungslink aus."
        | "That doesn’t look like an invite link.";

    /// The starter layouts, and what one or a template link holds
    /// (GEL-142).
    create_layout = "Vorlage" | "Template";
    layout_channels = "Kanäle" | "Channels";
    layout_roles = "Rollen" | "Roles";
    template_title = "Servervorlage" | "Server template";
    template_lead = "Ein Server aus dieser Vorlage bekommt diese Kanäle und Rollen."
        | "A server from this template gets these channels and roles.";
    template_create = "Server aus dieser Vorlage erstellen" | "Create server from this template";
    template_loading = "Lade die Vorlage…" | "Loading the template…";
    template_load_failed = "Vorlage konnte nicht geladen werden"
        | "The template couldn’t be loaded";
    template_dead_title = "Vorlage nicht nutzbar" | "Template can’t be used";

    create_picture = "Serverbild (optional)" | "Server picture (optional)";
    create_pick_picture = "Bild auswählen" | "Choose picture";
    /// The toast when the server exists and its picture does not.
    error_picture_not_saved = "Server erstellt, aber das Bild wurde nicht gespeichert. Du kannst es in den Servereinstellungen festlegen."
        | "Server created, but the picture wasn’t saved. You can set it in the server settings.";

    form_name_label = "Name" | "Name";
    form_create = "Erstellen" | "Create";
    form_creating = "Erstellen…" | "Creating…";

    category_create_title = "Kategorie erstellen" | "Create category";
    category_edit_title = "Kategorie bearbeiten" | "Edit category";
    /// Under the category's "Zugriff" (GEL-95).
    category_access_hint = "Neue Kanäle in dieser Kategorie übernehmen diese Auswahl."
        | "New channels in this category start with this selection.";
    /// The category's second list: who writes in its text channels and
    /// speaks in its voice channels (GEL-95).
    category_talk_label = "Schreiben und Sprechen" | "Write and speak";
    category_talk_hint = "Für neue Kanäle: wer in Textkanälen schreibt und in Sprachkanälen spricht."
        | "For new channels: who writes in text channels and speaks in voice channels.";

    channel_create_title = "Kanal erstellen" | "Create channel";
    channel_edit_title = "Kanal bearbeiten" | "Edit channel";
    channel_kind_legend = "Kanaltyp" | "Channel type";
    channel_kind_text = "Text" | "Text";
    channel_kind_text_hint = "Nachrichten, Dateien" | "Messages, files";
    channel_kind_voice = "Sprache" | "Voice";
    channel_kind_voice_hint = "Reden, Kamera, Live" | "Talk, camera, Live";
    channel_name_in_use = "Es gibt schon einen Kanal mit diesem Namen" | "A channel with this name already exists";
    channel_topic_label = "Thema" | "Topic";
    channel_topic_hint = "Steht oben im Chat des Kanals. Formatierung, Links, @Namen, #Kanäle und Emoji gehen wie in Nachrichten, benachrichtigt wird niemand."
        | "Shown at the top of the channel’s chat. Formatting, links, @names, #channels and emoji work as in messages, and nobody is notified.";
    channel_topic_open = "Ganzes Thema anzeigen" | "Show the whole topic";
    channel_warning_label = "Inhaltswarnung" | "Content warning";
    channel_warning_hint = "Bevor jemand den Kanal zum ersten Mal öffnet, erscheint ein Hinweis."
        | "People see a notice before they open the channel for the first time.";
    channel_warning_none = "Keine" | "None";
    channel_warning_spoiler = "Spoiler" | "Spoiler";
    channel_warning_adult = "18+" | "18+";
    content_notice_spoiler = "Dieser Kanal enthält Spoiler" | "This channel contains spoilers";
    content_notice_spoiler_confirm = "Kanal anzeigen" | "Show channel";
    content_notice_adult = "Diese Inhalte sind nur für Erwachsene" | "This content is for adults only";
    content_notice_adult_confirm = "Ich bin 18 oder älter" | "I am 18 or older";
    content_notice_hidden = "Wird erst angezeigt, wenn du den Kanal öffnest."
        | "Shown once you open the channel.";
    error_content_not_confirmed = "Bestätigung nicht gespeichert." | "Confirmation not saved.";
    channel_category_label = "Kategorie" | "Category";
    channel_no_category = "Ohne Kategorie" | "No category";
    channel_user_limit_label = "Benutzerlimit" | "User limit";
    channel_user_limit_none = "Kein Limit" | "No limit";
    channel_user_limit_hint = "1 bis 99 Personen, leer für kein Limit. Wer Mitglieder moderieren darf, kommt immer hinein."
        | "1 to 99 people, empty for no limit. Whoever may moderate members always gets in.";
    channel_user_limit_invalid = "Gib eine Zahl von 1 bis 99 ein oder lass das Feld leer."
        | "Enter a number from 1 to 99 or leave the field empty.";
    channel_quality_label = "Audioqualität" | "Audio quality";
    channel_quality_standard = "Standard" | "Standard";
    channel_quality_high = "Hoch" | "High";
    channel_quality_music = "Musik" | "Music";
    channel_quality_hint_standard = "Sprache mit bis zu 128 kbit/s." | "Voice at up to 128 kbit/s.";
    channel_quality_hint_high = "Sprache mit bis zu 192 kbit/s. Braucht mehr Bandbreite."
        | "Voice at up to 192 kbit/s. Needs more bandwidth.";
    channel_quality_hint_music = "Sprache mit bis zu 256 kbit/s. Braucht am meisten Bandbreite. Stereo sendet, wer in den eigenen Spracheinstellungen „Original / Musik“ wählt."
        | "Voice at up to 256 kbit/s. Needs the most bandwidth. Stereo is sent by those who choose “Original / Music” in their own voice settings.";
    channel_access_label = "Zugriff" | "Access";
    channel_access_hint = "Nur diese Rollen sehen den Kanal. Mit „Alle Mitglieder“ sieht ihn jeder auf dem Server."
        | "Only these roles see the channel. With “All members” everyone on the server sees it.";
    /// Under the roles of the "Zugriff" checklist: a link to Server
    /// settings > Rollen for whom that section shows (GEL-99).
    channel_access_make_roles = "Rollen legst du in den Servereinstellungen an."
        | "You create roles in the server settings.";
    /// Beside a role in the checklist that members pick for themselves
    /// (GEL-163): limiting the channel to it keeps nobody out.
    channel_access_self_assignable = "Jedes Mitglied kann diese Rolle selbst wählen."
        | "Every member can pick this role.";
    /// The single members a limited channel is opened to (GEL-99).
    channel_members_label = "Einzelne Mitglieder" | "Individual members";
    channel_member_choose = "Mitglied hinzufügen" | "Add member";
    channel_members_none = "Niemand gefunden, der den Kanal noch nicht sieht."
        | "No one found who doesn’t see the channel yet.";
    /// Who sees the channel with the dialog's choice (GEL-99).
    channel_seen_by = "Sehen den Kanal" | "Can see the channel";
    /// Who writes in a text channel (GEL-92).
    channel_write_label = "Schreiben" | "Write";
    channel_write_hint = "Nur diese Rollen schreiben im Kanal. Mit „Alle, die den Kanal sehen“ schreibt jeder, der ihn sieht."
        | "Only these roles write in the channel. With “Everyone who sees the channel” everyone who sees it writes.";
    /// Who speaks in a voice channel (GEL-92).
    channel_speak_label = "Sprechen" | "Speak";
    channel_speak_hint = "Nur diese Rollen sprechen im Kanal. Mit „Alle, die den Kanal sehen“ spricht jeder, der ihn sieht."
        | "Only these roles speak in the channel. With “Everyone who sees the channel” everyone who sees it speaks.";
    /// The first row of "Schreiben" and "Sprechen": nobody held back.
    channel_send_everyone = "Alle, die den Kanal sehen" | "Everyone who sees the channel";
    /// "Schreiben" or "Sprechen" whose roles were all deleted.
    channel_send_admins_only = "Nur Administratoren" | "Administrators only";

    invite_making = "Link wird erstellt…" | "Creating link…";
    invite_copy = "Link kopieren" | "Copy link";
    /// Makes a new link even when an own one from before is shown.
    invite_fresh = "Neuer Link" | "New link";
    invite_replace_failed = "Der neue Link konnte nicht erstellt werden. Der bisherige gilt weiter."
        | "The new link couldn’t be created. The previous one still works.";
    invite_leads_to_request = "Wer diesen Link öffnet, fragt den Beitritt erst an."
        | "Anyone who opens this link requests to join first.";
    invite_terms_editor = "Link-Optionen ändern" | "Change link options";
    invite_expires_after = "Läuft ab nach" | "Expires after";
    invite_uses_label = "Wie oft nutzbar" | "How many uses";
    /// The roles whoever joins through the link gets (GEL-127).
    invite_roles = "Rollen vergeben" | "Give roles";
    invite_roles_warning = "Wer diesen Link hat, bekommt diese Rollen."
        | "Anyone with this link gets these roles.";
    /// Only where new members wait (GEL-157).
    invite_roles_no_wait = "Mitglieder mit einer Rolle haben keine Wartezeit."
        | "Members with a role have no waiting period.";
    /// The friends in the invite dialog (GEL-123).
    invite_friends = "An Freunde senden" | "Send to friends";
    invite_send = "Senden" | "Send";
    invite_sent = "Gesendet" | "Sent";
    /// A friend who is in the server already.
    invite_member = "Mitglied" | "Member";

    terms_expiry_hour = "1 Stunde" | "1 hour";
    terms_expiry_day = "24 Stunden" | "24 hours";
    terms_expiry_week = "7 Tage" | "7 days";
    terms_expiry_never = "Nie" | "Never";
    terms_uses_unlimited = "Unbegrenzt" | "Unlimited";
    terms_valid_forever = "unbegrenzt gültig" | "never expires";
    terms_uses_unlimited_note = "unbegrenzt nutzbar" | "unlimited uses";

    overview_label = "Übersicht" | "Overview";
    overview_invite = "Einladen" | "Invite";
    first_steps_title = "Erste Schritte" | "First steps";
    first_steps_invite = "Leute einladen" | "Invite people";
    first_steps_picture = "Serverbild festlegen" | "Set a server picture";
    first_steps_channel = "Kanal erstellen" | "Create a channel";
    first_steps_settings = "Einstellungen öffnen" | "Open the settings";
    first_steps_done = "Erledigt" | "Done";
    first_steps_hide = "Ausblenden" | "Hide";
    /// The server's welcome text (GEL-156), also as one of the first steps.
    welcome_text_add = "Willkommenstext hinzufügen" | "Add a welcome text";
    welcome_text_collapse = "Einklappen" | "Collapse";
    welcome_text_expand = "Willkommenstext anzeigen" | "Show the welcome text";
    welcome_text_more = "Mehr anzeigen" | "Show more";
    welcome_text_less = "Weniger anzeigen" | "Show less";
    overview_alone = "Noch keine weiteren Mitglieder." | "No other members yet.";
    /// The "@" on a "Verpasst" card.
    overview_mentioned = "Du wurdest erwähnt" | "You were mentioned";
    overview_missed = "Verpasst" | "Missed";
    overview_shared = "Geteilt" | "Shared";
    /// A "Verpasst" card: mark the channel read.
    overview_mark_read = "Als gelesen markieren" | "Mark as read";
    overview_open = "Öffnen" | "Open";
    /// Beside the greeting when nothing was missed.
    overview_all_read = "Alles gelesen" | "All caught up";
    /// A Live card's button.
    overview_watch_short = "Zuschauen" | "Watch";
    /// The own stream's name and the own messages' author.
    overview_you = "Du" | "You";
    /// The requests to join that wait for an answer, and the way to them
    /// (GEL-146).
    overview_join_requests = "Beitrittsanfragen" | "Join requests";
    overview_join_requests_open = "Ansehen" | "View";
    /// "Im Anruf": who sits in which voice channel.
    overview_calls = "Im Anruf" | "In a call";
    /// A voice channel's row in "Im Anruf": into that call.
    overview_join = "Beitreten" | "Join";
    /// The row of the call the user is in.
    overview_call_here = "Du bist hier" | "You’re here";

    /// What the server plans (GEL-280).
    events_heading = "Events" | "Events";
    events_create = "Event erstellen" | "Create event";
    events_none = "Es ist kein Event geplant." | "No event is planned.";
    events_going = "Dabei" | "Going";
    events_going_not_saved = "Nicht gespeichert." | "Not saved.";
    events_running = "Läuft" | "Now";
    events_by_you = "von dir" | "by you";
    events_edit = "Bearbeiten" | "Edit";
    events_edit_title = "Event bearbeiten" | "Edit event";
    events_title = "Titel" | "Title";
    events_start = "Beginn" | "Start";
    events_end = "Ende (optional)" | "End (optional)";
    events_start_day = "Tag des Beginns" | "Start day";
    events_end_day = "Tag des Endes" | "End day";
    events_channel = "Sprachkanal" | "Voice channel";
    events_description = "Beschreibung (optional)" | "Description (optional)";
    events_cancel = "Event absagen" | "Cancel event";
    events_cancel_title = "Event absagen?" | "Cancel event?";
    events_start_too_soon = "Der Beginn muss in der Zukunft liegen."
        | "The start must be in the future.";
    events_end_too_soon = "Das Ende muss nach dem Beginn und in der Zukunft liegen."
        | "The end must be after the start and in the future.";
    events_start_too_late = "Du kannst höchstens ein Jahr im Voraus planen."
        | "You can plan up to one year ahead.";
    events_end_too_late = "Ein Event dauert höchstens 14 Tage."
        | "An event can last up to 14 days.";
    error_events_full = "Dieser Server hat schon 100 geplante Events. Sage zuerst eines ab."
        | "This server already has 100 planned events. Cancel one first.";
    overview_own_screen = "Dein Bildschirm" | "Your screen";

    load_server = "Der Server konnte nicht geladen werden." | "The server couldn’t be loaded.";
    /// The open channel was deleted; the page moved to the server's first
    /// channel (GEL-278).
    channel_deleted = "Dieser Kanal wurde gelöscht." | "This channel was deleted.";

    error_server_not_saved = "Server nicht gespeichert." | "Server not saved.";
    error_server_not_deleted = "Server nicht gelöscht." | "Server not deleted.";
    error_server_not_left = "Server nicht verlassen." | "Couldn’t leave the server.";
    error_category_not_created = "Kategorie nicht erstellt." | "Category not created.";
    error_category_not_saved = "Kategorie nicht gespeichert." | "Category not saved.";
    error_category_not_deleted = "Kategorie nicht gelöscht." | "Category not deleted.";
    error_channel_not_created = "Kanal nicht erstellt." | "Channel not created.";
    error_channel_not_saved = "Kanal nicht gespeichert." | "Channel not saved.";
    error_not_moved = "Nicht verschoben." | "Not moved.";
    error_channel_not_deleted = "Kanal nicht gelöscht." | "Channel not deleted.";
    error_invite_not_revoked = "Einladung nicht widerrufen." | "Invite not revoked.";
    error_member_not_kicked = "Mitglied nicht entfernt." | "Member not removed.";
    error_member_not_banned = "Mitglied nicht gesperrt." | "Member not banned.";
    error_member_not_unbanned = "Mitglied nicht entsperrt." | "Member not unbanned.";
    error_member_not_timed_out = "Auszeit nicht gegeben." | "Timeout not given.";
    error_timeout_not_lifted = "Auszeit nicht aufgehoben." | "Timeout not lifted.";
    /// A moderator's reset of someone's nickname in the server (GEL-91).
    error_nickname_not_reset = "Spitzname nicht zurückgesetzt." | "Nickname not reset.";
    /// The rules (GEL-160): the dialog after joining, also on the overview
    /// and in the server menu, and the notice until they are accepted.
    rules_label = "Regeln" | "Rules";
    rules_own = "Akzeptiere die Regeln, um mitzumachen." | "Accept the rules to take part.";
    rules_show = "Regeln ansehen" | "View rules";
    rules_accept = "Akzeptieren" | "Accept";
    rules_later = "Später" | "Later";
    error_rules_not_accepted = "Regeln nicht akzeptiert." | "Rules not accepted.";
    error_rules_not_asked_again = "Mitglieder nicht erneut gefragt." | "Members not asked again.";
    /// The roles members pick for themselves (GEL-163), from the server menu
    /// and once after joining.
    role_choice_title = "Rollen wählen" | "Choose roles";
    role_choice_text = "Du kannst deine Auswahl jederzeit im Servermenü ändern."
        | "You can change your choice in the server menu at any time.";
    role_choice_none = "Dieser Server hat keine Rollen zum Auswählen."
        | "This server has no roles to choose.";
    role_choice_skip = "Überspringen" | "Skip";
    /// "Serverprofil bearbeiten" (GEL-91, GEL-94): what the user shows in
    /// one server in place of their account's values.
    server_profile_title = "Serverprofil bearbeiten" | "Edit server profile";
    server_profile_label = "Spitzname" | "Nickname";
    server_profile_hint = "Nur auf diesem Server. Was du nicht setzt, zeigt den Wert deines Kontos."
        | "Only on this server. What you do not set shows your account’s value.";
    server_profile_use_account = "Kontowert verwenden" | "Use account value";
    server_profile_saved = "Gespeichert." | "Saved.";
    server_profile_load_failed = "Serverprofil nicht geladen." | "Server profile not loaded.";
    server_profile_saving = "Speichert…" | "Saving…";
    server_profile_too_long = "Höchstens 64 Zeichen." | "64 characters at most.";
    server_profile_invalid = "Der Spitzname enthält Steuerzeichen."
        | "The nickname contains control characters.";
    server_profile_reserved = "Namen, die auf „(Operator)“ enden, sind den Betreibern vorbehalten."
        | "Names ending in “(Operator)” are reserved for the operators.";
    error_joins_not_paused = "Beitritte nicht pausiert." | "Joins not paused.";
    error_joins_not_resumed = "Beitritte nicht fortgesetzt." | "Joins not resumed.";
    /// The pause of every way in (GEL-157): its dialog, its choices and
    /// the banner while it runs.
    pause_joins_title = "Beitritte pausieren" | "Pause joins";
    pause_joins_message = "Solange die Pause läuft, kommt niemand neu auf den Server: keine Einladungen, kein Beitritt über das Verzeichnis und keine Beitrittsanfragen."
        | "While the pause runs, nobody new gets into the server: no invites, no joining from the directory and no join requests.";
    pause_joins_duration = "Wie lange" | "For how long";
    pause_joins_1h = "1 Stunde" | "1 hour";
    pause_joins_6h = "6 Stunden" | "6 hours";
    pause_joins_24h = "24 Stunden" | "24 hours";
    pause_joins_until_resumed = "Bis zum Fortsetzen" | "Until resumed";
    pause_joins_dms = "Auch neue Direktnachrichten zwischen Mitgliedern pausieren, die nicht befreundet sind"
        | "Also pause new direct messages between members who are not friends";
    pause_joins_confirm = "Pausieren" | "Pause";
    joins_paused_open = "Beitritte pausiert, bis du sie fortsetzt" | "Joins paused until you resume them";
    joins_paused_open_dms = "Beitritte und neue Direktnachrichten pausiert, bis du sie fortsetzt"
        | "Joins and new direct messages paused until you resume them";
    joins_resume = "Fortsetzen" | "Resume";
    error_members_not_pruned = "Inaktive Mitglieder nicht entfernt." | "Inactive members not removed.";
    error_role_not_created = "Rolle nicht erstellt." | "Role not created.";
    error_role_not_saved = "Rolle nicht gespeichert." | "Role not saved.";
    error_role_not_deleted = "Rolle nicht gelöscht." | "Role not deleted.";
    error_member_roles_not_saved = "Rollen nicht gespeichert." | "Roles not saved.";
}

/// "{name} wurde entfernt": a kick went through (GEL-126).
pub fn member_kicked(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} wurde entfernt"),
        Locale::En => format!("{name} was removed"),
    }
}

/// "{name} wurde gesperrt": a ban went through (GEL-126).
pub fn member_banned(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} wurde gesperrt"),
        Locale::En => format!("{name} was banned"),
    }
}

/// "3 Mitglieder entfernt": a prune went through (GEL-126).
pub fn members_pruned(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            "1 Mitglied entfernt".to_owned(),
            format!("{n} Mitglieder entfernt"),
        ),
        Locale::En => plural(
            count,
            "1 member removed".to_owned(),
            format!("{n} members removed"),
        ),
    }
}

/// The name to show for a channel or category with this `starter_key`
/// (GEL-115): the reader's language for the ones a new server starts with,
/// the stored name for every other, also with a key only a newer server
/// knows.
pub fn starter_name<'a>(stored: &'a str, key: Option<&str>) -> &'a str {
    match key {
        Some("text_channels") => starter_text_channels(),
        Some("general") => starter_general(),
        Some("voice_channels") => voice_heading(),
        Some("living_room") => starter_living_room(),
        _ => stored,
    }
}

/// [`voice_heading`] in both languages, lower case: a server keeps the
/// names its creator's language gave it, and every viewer merges them.
pub fn voice_headings() -> [String; 2] {
    let (_, de, en) = ALL
        .iter()
        .find(|(key, _, _)| *key == "voice_heading")
        .copied()
        .unwrap_or(("", "", ""));
    [de.to_lowercase(), en.to_lowercase()]
}

/// The roles of a starter layout: "Rollen: Moderation, Stammgäste".
pub fn layout_role_names(names: &str) -> String {
    match get() {
        Locale::De => format!("Rollen: {names}"),
        Locale::En => format!("Roles: {names}"),
    }
}

/// When a template link was last saved: "Stand vom 22.12.2026".
pub fn template_updated(date: &str) -> String {
    match get() {
        Locale::De => format!("Stand vom {date}"),
        Locale::En => format!("As of {date}"),
    }
}

/// "Wird gespeichert als #{name}".
pub fn channel_saved_as(name: &str) -> String {
    match get() {
        Locale::De => format!("Wird gespeichert als #{name}"),
        Locale::En => format!("Will be saved as #{name}"),
    }
}

/// "Zu {server} einladen".
pub fn invite_title(server: &str) -> String {
    match get() {
        Locale::De => format!("Zu {server} einladen"),
        Locale::En => format!("Invite to {server}"),
    }
}

/// "Neuer Link · {terms}".
pub fn invite_new_link(terms: &str) -> String {
    match get() {
        Locale::De => format!("Neuer Link · {terms}"),
        Locale::En => format!("New link · {terms}"),
    }
}

/// "Der Einladungslink konnte nicht erstellt werden. {reason}".
pub fn invite_create_failed(reason: &str) -> String {
    match get() {
        Locale::De => format!("Der Einladungslink konnte nicht erstellt werden. {reason}"),
        Locale::En => format!("The invite link couldn’t be created. {reason}"),
    }
}

/// "Senden an {name}": the button in a friend's row, read out.
pub fn invite_send_to(name: &str) -> String {
    match get() {
        Locale::De => format!("Senden an {name}"),
        Locale::En => format!("Send to {name}"),
    }
}

/// "Einladung an {name} nicht gesendet. {reason}": once the dialog that
/// sent it is closed.
pub fn invite_not_sent_to(name: &str, reason: &str) -> String {
    match get() {
        Locale::De => format!("Einladung an {name} nicht gesendet. {reason}"),
        Locale::En => format!("Invite to {name} not sent. {reason}"),
    }
}

/// "gültig {duration}".
pub fn terms_valid_for(duration: &str) -> String {
    match get() {
        Locale::De => format!("gültig {duration}"),
        Locale::En => format!("valid for {duration}"),
    }
}

/// "{count}-mal nutzbar".
pub fn terms_uses_limited(count: u64) -> String {
    match get() {
        Locale::De => format!("{count}-mal nutzbar"),
        Locale::En => plural(count, format!("{count} use"), format!("{count} uses")),
    }
}

/// "vergibt {count} Rollen": the roles a link gives (GEL-127).
pub fn terms_roles(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("vergibt {count} Rolle"),
            format!("vergibt {count} Rollen"),
        ),
        Locale::En => plural(
            count,
            format!("gives {count} role"),
            format!("gives {count} roles"),
        ),
    }
}

/// "Guten Morgen, {name}" (05:00–10:59).
pub fn overview_greeting_morning(name: &str) -> String {
    match get() {
        Locale::De => format!("Guten Morgen, {name}"),
        Locale::En => format!("Good morning, {name}"),
    }
}

/// "Guten Tag, {name}" (11:00–17:59).
pub fn overview_greeting_day(name: &str) -> String {
    match get() {
        Locale::De => format!("Guten Tag, {name}"),
        Locale::En => format!("Good afternoon, {name}"),
    }
}

/// "Guten Abend, {name}" (18:00–04:59).
pub fn overview_greeting_evening(name: &str) -> String {
    match get() {
        Locale::De => format!("Guten Abend, {name}"),
        Locale::En => format!("Good evening, {name}"),
    }
}

/// A "Verpasst" card's unread count: "{count} neu".
pub fn overview_new(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} neu"),
        Locale::En => format!("{n} new"),
    }
}

/// "Sehen den Kanal" for a channel everyone sees: "Alle {count} Mitglieder".
pub fn channel_seen_by_all(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            format!("{n} Mitglied"),
            format!("Alle {n} Mitglieder"),
        ),
        Locale::En => plural(count, format!("{n} member"), format!("All {n} members")),
    }
}

/// The rows "Sehen den Kanal" leaves out: "und {count} weitere".
pub fn channel_seen_by_more(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("und {n} weitere"),
        Locale::En => format!("and {n} more"),
    }
}

/// A member the search of "Einzelne Mitglieder" offers: "{name} hinzufügen".
pub fn channel_member_add(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} hinzufügen"),
        Locale::En => format!("Add {name}"),
    }
}

/// Beside "Mitglied hinzufügen" once the channel has them:
/// "Höchstens {max} einzelne Mitglieder."
pub fn channel_members_max(max: u64) -> String {
    let max = crate::intl::count(max);
    match get() {
        Locale::De => format!("Höchstens {max} einzelne Mitglieder."),
        Locale::En => format!("{max} individual members at most."),
    }
}

/// The member list's header in a limited channel: "Zugriff: {summary}".
pub fn channel_access_header(summary: &str) -> String {
    match get() {
        Locale::De => format!("Zugriff: {summary}"),
        Locale::En => format!("Access: {summary}"),
    }
}

/// The unread messages a card does not show: "{count} weitere".
pub fn overview_more(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} weitere"),
        Locale::En => format!("{n} more"),
    }
}

/// The same with only one channel unread: "{count} ältere anzeigen".
pub fn overview_older(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} ältere anzeigen"),
        Locale::En => format!("Show {n} older"),
    }
}

/// The unread channels past the shown cards: "{count} weitere Kanäle".
pub fn overview_more_channels(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            format!("{n} weiterer Kanal"),
            format!("{n} weitere Kanäle"),
        ),
        Locale::En => plural(
            count,
            format!("{n} more channel"),
            format!("{n} more channels"),
        ),
    }
}

/// The category dialog's offer to give its channels that differ its lists
/// too (GEL-95): "Auch auf {count} Kanäle übertragen".
pub fn category_apply(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            format!("Auch auf {n} Kanal übertragen"),
            format!("Auch auf {n} Kanäle übertragen"),
        ),
        Locale::En => plural(
            count,
            format!("Also apply to {n} channel"),
            format!("Also apply to {n} channels"),
        ),
    }
}

/// The first card's reply field: "Antworten in {channel}", the channel as
/// the overview names it ("#allgemein", a voice channel's name alone).
pub fn overview_reply(channel: &str) -> String {
    match get() {
        Locale::De => format!("Antworten in {channel}"),
        Locale::En => format!("Reply in {channel}"),
    }
}

/// A stream: "Bildschirm von {name} ansehen".
pub fn overview_watch(name: &str) -> String {
    match get() {
        Locale::De => format!("Bildschirm von {name} ansehen"),
        Locale::En => format!("Watch {name}’s screen"),
    }
}

/// A voice channel's row in "Im Anruf": "{count} Personen".
pub fn overview_call_people(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(count, format!("{n} Person"), format!("{n} Personen")),
        Locale::En => plural(count, format!("{n} person"), format!("{n} people")),
    }
}

/// The people of a row past the shown ones: "+{count}".
pub fn overview_call_more(count: u64) -> String {
    format!("+{}", crate::intl::count(count))
}

/// A stream's viewers: "{count} Zuschauer".
pub fn overview_viewers(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} Zuschauer"),
        Locale::En => plural(count, format!("{n} viewer"), format!("{n} viewers")),
    }
}

/// A shared picture without alt text: "Bild von {name}".
pub fn overview_picture_by(name: &str) -> String {
    match get() {
        Locale::De => format!("Bild von {name}"),
        Locale::En => format!("Picture from {name}"),
    }
}

/// "Du hast eine Auszeit bis {Zeit}.": in place of the composer, and when a
/// voice channel of the server is joined, while one's own timeout lasts
/// (GEL-113). `time` is local, with the date when it is not today.
pub fn timed_out_until(time: &str) -> String {
    match get() {
        Locale::De => format!("Du hast eine Auszeit bis {time}."),
        Locale::En => format!("You have a timeout until {time}."),
    }
}

/// "Du kannst in 4 Minuten schreiben.": in place of the composer, and when
/// a voice channel of the server is joined, while one's own waiting period
/// as a new member lasts (GEL-157). `when` is relative, "in 4 Minuten".
pub fn waiting_until(when: &str) -> String {
    match get() {
        Locale::De => format!("Du kannst {when} schreiben."),
        Locale::En => format!("You can write {when}."),
    }
}

/// The title of the rules' dialog (GEL-160).
pub fn rules_title(server: &str) -> String {
    match get() {
        Locale::De => format!("Regeln von {server}"),
        Locale::En => format!("Rules of {server}"),
    }
}

/// "Kontowert verwenden" of one field of the server profile, for screen
/// readers: every field has the button (GEL-94).
pub fn server_profile_use_account_for(field: &str) -> String {
    match get() {
        Locale::De => format!("{field}: Kontowert verwenden"),
        Locale::En => format!("{field}: use account value"),
    }
}

/// "Beitritte pausiert bis {Zeit}": the banner while a timed pause of every
/// way in runs (GEL-157).
pub fn joins_paused_until(time: &str) -> String {
    match get() {
        Locale::De => format!("Beitritte pausiert bis {time}"),
        Locale::En => format!("Joins paused until {time}"),
    }
}

/// [`joins_paused_until`] of a pause that covers new direct messages too.
pub fn joins_paused_until_dms(time: &str) -> String {
    match get() {
        Locale::De => format!("Beitritte und neue Direktnachrichten pausiert bis {time}"),
        Locale::En => format!("Joins and new direct messages paused until {time}"),
    }
}

/// The example under the join field.
pub fn join_example(link: &str, code: &str) -> String {
    match get() {
        Locale::De => format!("Zum Beispiel: {link} oder {code}"),
        Locale::En => format!("For example: {link} or {code}"),
    }
}

/// The button for an invite of another instance.
pub fn join_open_foreign(host: &str) -> String {
    match get() {
        Locale::De => format!("{host} im Browser öffnen"),
        Locale::En => format!("Open {host} in browser"),
    }
}

/// `overview.joinRequestsWaiting`.
pub fn overview_join_requests_waiting(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Person möchte beitreten"),
            format!("{count} Personen möchten beitreten"),
        ),
        Locale::En => plural(
            count,
            format!("{count} person wants to join"),
            format!("{count} people want to join"),
        ),
    }
}

/// How many people go to an event.
pub fn events_going_count(count: u64) -> String {
    match get() {
        Locale::De => format!("{count} dabei"),
        Locale::En => format!("{count} going"),
    }
}

/// Who made an event; [`events_by_you`] for the reader.
pub fn events_by(name: &str) -> String {
    match get() {
        Locale::De => format!("von {name}"),
        Locale::En => format!("by {name}"),
    }
}

/// From when to when an event is.
pub fn events_from_to(start: &str, end: &str) -> String {
    format!("{start} – {end}")
}

/// What cancelling an event does.
pub fn events_cancel_hint(title: &str) -> String {
    match get() {
        Locale::De => {
            format!("„{title}“ wird gelöscht. Alle, die dabei sind, bekommen Bescheid.")
        }
        Locale::En => format!("“{title}” will be deleted. Everyone going will be told."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overview_counts_in_both_languages() {
        let _de = crate::on_this_thread(Locale::De);
        assert_eq!(overview_new(5), "5 neu");
        assert_eq!(overview_more_channels(1), "1 weiterer Kanal");
        assert_eq!(overview_more_channels(3), "3 weitere Kanäle");
        assert_eq!(overview_older(2), "2 ältere anzeigen");
        assert_eq!(overview_reply("#allgemein"), "Antworten in #allgemein");
        assert_eq!(overview_reply("Sofa"), "Antworten in Sofa");
        let _en = crate::on_this_thread(Locale::En);
        assert_eq!(overview_more_channels(1), "1 more channel");
        assert_eq!(overview_older(2), "Show 2 older");
    }
}
