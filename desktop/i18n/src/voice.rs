//! The call (web/src/i18n/catalogs/voice.ts): the voice room and its
//! stage, tiles, the call bar and the voice controls in the sidebar, Live,
//! and the call's notices and errors. The desktop app's own texts follow
//! the web's entries.

use crate::{Locale, get, plural};

crate::strings! {
    user_volume_volume = "Lautstärke"
        | "Volume";
    controls_mute = "Stummschalten"
        | "Mute";
    controls_unmute = "Stummschaltung aufheben"
        | "Unmute";
    controls_deafen = "Taubschalten"
        | "Deafen";
    controls_undeafen = "Taubschaltung aufheben"
        | "Undeafen";
    controls_muted = "Stumm"
        | "Muted";
    controls_speak_not_allowed = "Du darfst auf diesem Server nicht sprechen." | "You may not speak on this server.";
    controls_afk_channel = "Im Kanal für Abwesende kann niemand sprechen." | "Nobody can speak in the AFK channel.";
    controls_deafened = "Taub"
        | "Deafened";
    controls_ptt_badge = "Push-to-Talk" | "Push to talk";
    /// The same where the bar has no room for words.
    controls_ptt_short = "PTT" | "PTT";
    controls_mic_silent = "Dein Mikrofon sendet keinen Ton"
        | "Your microphone isn’t picking up any sound";
    /// The mark on the call bar's microphone where another noise filter
    /// runs than the one chosen (GEL-233).
    controls_filter_mismatch = "Rauschfilter läuft nicht wie gewählt"
        | "Noise filter isn’t running as chosen";
    controls_input_settings = "Eingabeeinstellungen"
        | "Input settings";
    controls_output_settings = "Ausgabeeinstellungen"
        | "Output settings";
    controls_camera = "Kamera"
        | "Camera";
    controls_camera_on = "Kamera einschalten"
        | "Turn camera on";
    controls_camera_off = "Kamera ausschalten"
        | "Turn camera off";
    /// The call bar's microphone while the microphone test mutes the call.
    controls_test_muted = "Stumm, solange der Mikrofontest läuft"
        | "Muted while the microphone test runs";
    camera_preview_title = "Kamera einschalten"
        | "Turn camera on";
    /// Prevents: fearing that others are watching.
    camera_preview_hint = "Nur du siehst dieses Bild."
        | "Only you see this picture.";
    camera_preview_picture = "Vorschau deiner Kamera"
        | "Preview of your camera";
    camera_preview_starting = "Die Kamera startet …"
        | "The camera is starting…";
    camera_preview_no_background = "Hintergrund ausschalten"
        | "Turn background off";
    camera_preview_dont_ask = "Nicht mehr fragen"
        | "Don’t ask again";
    mic_none = "Kein Mikrofon"
        | "No microphone";
    mic_not_found = "Mikrofon nicht gefunden oder belegt."
        | "Microphone not found or in use.";
    live_badge = "Live"
        | "Live";
    live_go_live = "Live gehen"
        | "Go Live";
    live_end = "Live beenden"
        | "End Live";
    live_switch_source = "Quelle wechseln"
        | "Switch source";
    live_not_allowed = "Auf diesem Server darfst du nicht live gehen." | "You may not go live on this server.";
    live_rejoin_needed = "Tritt neu bei, um live zu gehen."
        | "Rejoin to go live.";
    live_rejoin = "Neu beitreten"
        | "Rejoin";
    live_rejoining = "Du trittst gerade neu bei …"
        | "Rejoining…";
    live_to_own = "Zum Live"
        | "Go to your Live";
    hint_close = "Ausblenden"
        | "Hide";
    live_share_sound = "Ton mitsenden"
        | "Share sound";
    live_keep_sharp = "Text scharf halten"
        | "Keep text sharp";
    live_nobody_receives = "Niemand empfängt das Live"
        | "Nobody receives the Live";
    live_sending_nothing = "Sendet gerade kein Bild"
        | "Sending no picture right now";
    live_sending_measuring = "Das gesendete Bild wird gemessen …"
        | "Measuring the picture being sent…";
    live_preview = "Vorschaubild zeigen"
        | "Show a preview image";
    /// Prevents: sharing something private in the picture.
    live_preview_hint = "Mitglieder sehen jede Minute ein Bild deines Bildschirms."
        | "Members see a picture of your screen every minute.";
    live_preview_visible = "Vorschau sichtbar für Mitglieder"
        | "Preview visible to members";
    live_sound_volume_one = "Lautstärke dieses Lives"
        | "Volume of this Live";
    live_sound_off = "Ton aus"
        | "Sound off";
    live_sound_on = "Ton wieder einschalten"
        | "Turn the sound back on";
    live_sound_all_on = "Ton aller Lives einschalten" | "Unmute all Lives";
    view_quality = "Bei schwacher Verbindung" | "On a weak connection";
    view_auto = "Automatisch"
        | "Automatic";
    view_sharp = "Text scharf"
        | "Sharp text";
    view_smooth = "Bewegung flüssig" | "Smooth motion";
    stats_label = "Technische Angaben"
        | "Technical details";
    stats_measuring = "Wird gemessen …"
        | "Measuring…";
    dock_dismiss_notice = "Hinweis schließen"
        | "Dismiss notice";
    call_voice_channel = "Sprachkanal"
        | "Voice channel";
    call_connecting = "Verbinde …"
        | "Connecting…";
    call_reconnecting = "Verbindung wird wiederhergestellt …"
        | "Reconnecting…";
    call_lost = "Verbindung verloren"
        | "Connection lost";
    call_leave = "Verlassen"
        | "Leave";
    /// The account sits in a call on another device (GEL-304): join here
    /// and the other device leaves.
    call_move_here = "Hierher wechseln" | "Switch here";
    /// The same, and the other device stays in the call too.
    call_join_as_well = "Zusätzlich beitreten"
        | "Join as well";
    /// The question before a join while someone the user blocks is in the
    /// channel (GEL-155). It names no one.
    call_blocked_inside = "In diesem Kanal ist jemand, den du blockierst." | "Someone you blocked is in this channel.";
    call_blocked_inside_call = "In diesem Anruf ist jemand, den du blockierst." | "Someone you blocked is in this call.";
    call_join_anyway = "Trotzdem beitreten"
        | "Join anyway";
    /// On the device the call was taken from (GEL-304).
    call_moved_away = "Der Anruf läuft jetzt auf einem anderen Gerät."
        | "The call is now on another device.";
    quality_sending = "Du sendest"
        | "You send";
    quality_receiving = "Du empfängst"
        | "You receive";
    quality_settings = "Einstellungen"
        | "Settings";
    quality_all_details = "Alle Details"
        | "All details";
    people_someone = "Jemand"
        | "Someone";
    notice_sound_ended = "Live-Ton beendet. Das Bild läuft weiter."
        | "Live audio ended. The picture goes on.";
    notice_choose_mic = "Mikrofon wählen"
        | "Choose microphone";
    notice_mic_back = "Mikrofon sendet wieder"
        | "Microphone is sending again";
    names_you = "Du"
        | "You";
    watch_watch = "Zuschauen"
        | "Watch";
    watch_to_channel = "Zum Kanal"
        | "Go to channel";
    watch_joined_muted = "Stumm beigetreten"
        | "Joined muted";
    people_member = "Mitglied"
        | "Member";
    room_sound_sharing = "Ton wird mitgesendet"
        | "Sharing sound";
    room_camera_on = "Kamera an"
        | "Camera on";
    room_view_label = "Ansicht"
        | "View";
    room_view_even = "Alle gleich groß"
        | "All the same size";
    room_view_room = "Raum"
        | "Room";
    room_seats = "Plätze im Raum"
        | "Seats in the room";
    room_seat_limited = "Zu oft gewechselt. Warte kurz."
        | "Switched too often. Wait a moment.";
    room_seat_refused = "Platz nicht gewechselt." | "Seat not changed.";
    room_camera_hidden = "Kamera ausgeblendet"
        | "Camera hidden";
    room_hide_own_picture = "Eigenes Bild ausblenden"
        | "Hide own picture";
    room_only_with_picture = "Nur Personen mit Bild"
        | "Only people with a picture";
    /// Prevents: taking the own hidden picture for a fault.
    room_own_camera_on_hint = "Nur du siehst dein Bild nicht."
        | "Only you don’t see your picture.";
    room_join_watch = "Beitreten und zuschauen"
        | "Join and watch";
    room_copy_link = "Link kopieren"
        | "Copy link";
    /// The own place before joining.
    place_own = "Dein Platz"
        | "Your place";
    /// Asks somebody into the call.
    place_fetch = "Anrufen" | "Call";
    room_join = "Beitreten"
        | "Join";
    room_switch_here = "Hierher wechseln"
        | "Switch here";
    room_no_permission = "Dir fehlt das Recht für Sprachkanäle." | "You don’t have the permission for voice channels.";
    /// A voice channel's page during a preview (GEL-110), in place of
    /// "Beitreten".
    room_preview = "Vorschau: Sprachkanäle lassen sich nicht betreten."
        | "Preview: voice channels can’t be joined.";
    /// The call of a DM or group (GEL-322): the header's button, the card of
    /// who is called, and the line of a running call.
    come_along = "Dazukommen"
        | "Join";
    call_start = "Anrufen"
        | "Call";
    call_accept = "Annehmen"
        | "Accept";
    call_decline = "Ablehnen"
        | "Decline";
    call_running = "Anruf läuft"
        | "Call in progress";
    /// How each person called answers, on the caller's side.
    call_ringing = "Klingelt …"
        | "Ringing…";
    call_no_answer = "Keine Antwort"
        | "No answer";
    call_declined = "Abgelehnt"
        | "Declined";
    call_limited = "Gerade erst angerufen"
        | "Called a moment ago";
    /// [`participant_present`] in the call of a conversation.
    participant_present_in_call = "Im Anruf"
        | "In the call";
    /// A block, or the user left the group: the server ended their call.
    call_closed = "Du bist nicht mehr im Anruf."
        | "You are no longer in the call.";
    /// Before a join that leaves the running call, when either is a
    /// conversation's.
    call_switch = "Anruf wechseln?"
        | "Switch calls?";
    call_switch_confirm = "Wechseln"
        | "Switch";
    ring_open = "Mitglieder anrufen" | "Call members";
    ring_search = "Mitglied"
        | "Member";
    ring_search_placeholder = "Mitglied suchen"
        | "Search for a member";
    ring_none = "Niemand mehr zum Anrufen da." | "Nobody left to call.";
    ring_failed = "Mitglieder nicht geladen."
        | "Members not loaded.";
    ring_asked = "Angefragt"
        | "Asked";
    ring_invite = "Per Link einladen"
        | "Invite by link";
    ring_join = "Beitreten"
        | "Join";
    ring_later = "Nicht jetzt"
        | "Not now";
    participant_deafened = "Taub"
        | "Deafened";
    participant_muted = "Stumm"
        | "Muted";
    participant_speaking = "Spricht"
        | "Speaking";
    participant_present = "Im Raum"
        | "In the room";
    participant_hide_camera = "Kamera ausblenden"
        | "Hide camera";
    participant_show_camera = "Kamera einblenden"
        | "Show camera";
    tile_loading = "Video wird geladen …"
        | "Loading video…";
    tile_no_picture = "Kein Bild empfangen"
        | "No picture received";
    tile_reload = "Neu laden"
        | "Reload";
    tile_with_sound = "Mit Ton"
        | "With sound";
    tile_without_sound = "Ohne Ton"
        | "No sound";
    tile_stop_watching = "Nicht mehr zuschauen"
        | "Stop watching";
    tile_fullscreen = "Vollbild"
        | "Full screen";
    tile_fullscreen_title = "Vollbild (auch per Doppelklick)"
        | "Full screen (or double-click)";
    tile_exit_fullscreen = "Vollbild beenden"
        | "Exit full screen";
    tile_zoom_reset = "Ganze Ansicht" | "Whole picture";
    tile_mute_live_sound = "Live-Ton stummschalten"
        | "Mute Live audio";
    tile_unmute_live_sound = "Live-Ton wieder einschalten"
        | "Unmute Live audio";
    /// Why a Live stutters, on its picture (GEL-226), and what helps.
    slow_encoder = "Videokodierung ausgefallen"
        | "Video encoding failed";
    slow_cpu = "Dein Gerät kommt nicht mit"
        | "Your device can’t keep up";
    slow_upload = "Deine Leitung bremst das Live"
        | "Your connection is slowing the Live down";
    slow_download = "Deine Verbindung bremst das Bild"
        | "Your connection is slowing the picture down";
    slow_lower_quality = "Qualität senken"
        | "Lower the quality";
    slow_smooth = "Flüssig statt scharf"
        | "Smooth instead of sharp";
    slow_smooth_view = "Bildqualität: Flüssig"
        | "Picture quality: Smooth";
    tile_live_sound_volume = "Live-Ton-Lautstärke"
        | "Live audio volume";

    // The desktop app's own.
    window_failed = "Videofenster nicht geöffnet."
        | "Video window not opened.";
    room_sound_not_captured = "Ohne Ton"
        | "No sound";
    tile_in_window = "Läuft im eigenen Fenster." | "Playing in its own window.";
    tile_close_window = "Fenster schließen" | "Close window";
    tile_own_window = "Eigenes Fenster" | "Own window";
    tile_more_actions = "Weitere Aktionen" | "More actions";
    // The floating view (GEL-147), as the web's `float.*`.
    float_back_call = "Zurück zum Anruf" | "Back to the call";
    float_hide = "Ausblenden" | "Hide";
    float_hide_title = "Bild ausblenden, Ton läuft weiter" | "Hide picture, sound goes on";
    float_show = "Bild einblenden" | "Show the picture";
    float_place = "Position" | "Position";
    float_corner_top_left = "Oben links" | "Top left";
    float_corner_top_right = "Oben rechts" | "Top right";
    float_corner_bottom_left = "Unten links" | "Bottom left";
    float_corner_bottom_right = "Unten rechts" | "Bottom right";
    float_size = "Größe" | "Size";
    float_previous = "Vorheriges Live" | "Previous Live";
    float_next = "Nächstes Live" | "Next Live";
    // What the desktop says keeps the screen on (KDE's battery applet,
    // `gnome-session-inhibit --list`).
    screen_awake_reason = "Ein Live oder eine Kamera wird angesehen."
        | "A Live or a camera is being watched.";
    notice_sound_failed = "Kein Live-Ton. Das Bild läuft weiter."
        | "No Live audio. The picture goes on.";
    notice_sound_all_apps = "Dein Live sendet den Ton aller anderen Programme."
        | "Your Live sends the sound of all other programs.";
    mic_blocked_system = "Erlaube Gelabber das Mikrofon in den Systemeinstellungen."
        | "Allow Gelabber the microphone in the system settings.";
    members_show = "Mitgliederliste einblenden" | "Show member list";
    members_hide = "Mitgliederliste ausblenden" | "Hide member list";
    // The chat of the voice channel (GEL-211, web `chat.*`; its title
    // and close button are chat's `voice_chat_*`).
    chat_show = "Chat öffnen" | "Open chat";
    chat_hide = "Chat schließen" | "Close chat";
    chat_edge_label = "Breite des Chats" | "Chat width";
    chat_preview_mentioned = "hat dich erwähnt" | "mentioned you";
    chat_preview_close = "Vorschau schließen" | "Close preview";
    chat_preview_off = "Vorschau ausschalten" | "Turn off preview";
    watchers_title_none = "Niemand schaut zu"
        | "Nobody’s watching";
    watchers_count_label_none = "Niemand schaut zu. Liste anzeigen" | "Nobody is watching. Show list";
    /// The participant menu's moderation (GEL-145), for a moderator who
    /// ranks above the person.
    participant_disconnect = "Trennen"
        | "Disconnect";
    participant_mute_everyone = "Für alle stummschalten"
        | "Mute for everyone";
    participant_unmute_everyone = "Stummschaltung für alle aufheben"
        | "Unmute for everyone";
    participant_deafen_everyone = "Für alle taub schalten"
        | "Deafen for everyone";
    participant_undeafen_everyone = "Taubschaltung für alle aufheben"
        | "Undeafen for everyone";
    participant_move_to = "Verschieben nach …"
        | "Move to…";
    /// The list of "Verschieben nach …" while it loads, and without a
    /// channel to go to.
    participant_move_loading = "Wird geladen …"
        | "Loading…";
    participant_move_none = "Kein anderer Sprachkanal"
        | "No other voice channel";
    /// A moderator's mute and deafen (GEL-145) on the person's tile and
    /// the own locked controls.
    moderator_muted = "Von einem Moderator stummgeschaltet"
        | "Muted by a moderator";
    moderator_deafened = "Von einem Moderator taub geschaltet"
        | "Deafened by a moderator";
    error_not_disconnected = "Nicht getrennt."
        | "Not disconnected.";
    error_not_moved = "Nicht verschoben."
        | "Not moved.";
    error_mute_not_changed = "Stummschaltung nicht geändert."
        | "Mute not changed.";
    error_deafen_not_changed = "Taubschaltung nicht geändert."
        | "Deafen not changed.";
    controls_microphone = "Mikrofon"
        | "Microphone";
    controls_more = "Mehr"
        | "More";
    mic_open_settings = "Systemeinstellungen öffnen"
        | "Open system settings";
    notice_nobody_hears = "Niemand hört dich"
        | "Nobody hears you";
    live_settings = "Live-Einstellungen"
        | "Live settings";
    mixer_all = "Alle"
        | "Everyone";
    mixer_muted = "stumm für dich"
        | "muted for you";
    participant_moderate = "Moderieren"
        | "Moderate";
}

/// A moderator disconnected the user from `channel` (GEL-145).
pub fn moderator_disconnected_you(channel: &str) -> String {
    match get() {
        Locale::De => format!("Ein Moderator hat dich von {channel} getrennt."),
        Locale::En => format!("A moderator disconnected you from {channel}."),
    }
}

/// The server moved the idle user to its AFK channel (GEL-198).
pub fn call_moved_idle(channel: &str) -> String {
    match get() {
        Locale::De => format!("Du wurdest wegen Inaktivität in {channel} verschoben."),
        Locale::En => format!("You were moved to {channel} for inactivity."),
    }
}

/// A moderator moved the user to `channel` (GEL-145); the call goes on
/// there.
pub fn moderator_moved_you(channel: &str) -> String {
    match get() {
        Locale::De => format!("Ein Moderator hat dich nach {channel} verschoben."),
        Locale::En => format!("A moderator moved you to {channel}."),
    }
}

/// A free seat of the room view (GEL-205): "Platz 4 nehmen".
pub fn room_take_seat(seat: usize) -> String {
    match get() {
        Locale::De => format!("Platz {seat} nehmen"),
        Locale::En => format!("Take seat {seat}"),
    }
}

/// What the own Live sends: "Sendet 1280×720 · 30 fps".
pub fn live_sending(picture: &str) -> String {
    match get() {
        Locale::De => format!("Sendet {picture}"),
        Locale::En => format!("Sending {picture}"),
    }
}

/// [`live_sending`] while nobody watches.
pub fn live_sending_to_nobody(picture: &str) -> String {
    match get() {
        Locale::De => format!("Sendet {picture}, niemand empfängt es"),
        Locale::En => format!("Sending {picture}, nobody receives it"),
    }
}

/// A frame rate on a picture: "30 fps" in both languages.
pub fn stats_fps(fps: u32) -> String {
    format!("{fps} fps")
}

/// The line on a picture for a screen reader: "Technische Angaben: …".
pub fn stats_line(figures: &str) -> String {
    format!("{}: {figures}", stats_label())
}

/// "{percent} %".
pub fn percent(percent: &str) -> String {
    match get() {
        Locale::De => format!("{percent} %"),
        Locale::En => format!("{percent}%"),
    }
}

/// The camera went off rather than show the room (GEL-184); the notice
/// offers [`camera_without_background`].
pub fn camera_off_for_background(reason: &str) -> String {
    match get() {
        Locale::De => format!("Deine Kamera ist aus. {reason}"),
        Locale::En => format!("Your camera is off. {reason}"),
    }
}

pub fn camera_without_background() -> &'static str {
    match get() {
        Locale::De => "Ohne Effekt einschalten",
        Locale::En => "Turn on without effect",
    }
}

/// After a crash or an update restart the app joined the call again
/// (GEL-290); the notice offers "Verlassen".
pub fn call_resumed(channel: &str) -> String {
    match get() {
        Locale::De => format!("Anruf in {channel} fortgesetzt."),
        Locale::En => format!("Call in {channel} resumed."),
    }
}

pub fn ring_empty(query: &str) -> String {
    match get() {
        Locale::De => format!("Niemand gefunden für „{query}“."),
        Locale::En => format!("Nobody found for “{query}”."),
    }
}

/// Someone rings the account into a voice channel (GEL-202).
pub fn ring_notice(name: &str, channel: &str) -> String {
    match get() {
        Locale::De => format!("{name} ruft dich in {channel}"),
        Locale::En => format!("{name} is calling you into {channel}"),
    }
}

/// [`ring_notice`] while notifications hide what they are about.
pub fn ring_notice_hidden(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} ruft dich in einen Sprachkanal"),
        Locale::En => format!("{name} is calling you into a voice channel"),
    }
}

/// Someone calls in a DM or group the account is in (GEL-322), worded as
/// the server's push.
pub fn call_notice(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} ruft an"),
        Locale::En => format!("{name} is calling"),
    }
}

/// Somebody or something and how it is: "Lena, Stumm".
pub fn place_state(name: &str, state: &str) -> String {
    if state.is_empty() {
        name.to_owned()
    } else {
        format!("{name}, {state}")
    }
}

/// The button that asks `name` into the call.
pub fn place_fetch_name(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} anrufen"),
        Locale::En => format!("Call {name}"),
    }
}

/// The small picture that opens the Live of `name`.
pub fn watch_live_of(name: &str) -> String {
    match get() {
        Locale::De => format!("Live von {name} ansehen"),
        Locale::En => format!("Watch {name}’s Live"),
    }
}

/// The header's button for the member list, with how many are in the
/// channel; without `word` where there is no room for it, and without a
/// zero.
pub fn header_members(count: usize, word: bool) -> String {
    match (get(), word) {
        (_, false) if count == 0 => String::new(),
        (Locale::De, true) if count == 0 => "Mitglieder".into(),
        (Locale::En, true) if count == 0 => "Members".into(),
        (_, false) => count.to_string(),
        (Locale::De, true) => format!("Mitglieder {count}"),
        (Locale::En, true) => format!("Members {count}"),
    }
}

/// How many people are in a conversation's running call.
pub fn call_people(count: usize) -> String {
    match get() {
        Locale::De => format!("{count} {}", plural(count as u64, "Person", "Personen")),
        Locale::En => format!("{count} {}", plural(count as u64, "person", "people")),
    }
}

/// What "Wechseln" leaves: the channel or the conversation `name`.
/// Prevents: dropping out of the call by accident.
pub fn call_switch_hint(name: &str) -> String {
    match get() {
        Locale::De => format!("Du verlässt damit den laufenden Anruf ({name})."),
        Locale::En => format!("This leaves the call you are in ({name})."),
    }
}

/// [`call_resumed`] for the call of a conversation (GEL-322).
pub fn call_resumed_conversation(name: &str) -> String {
    match get() {
        Locale::De => format!("Wieder im Anruf: {name}"),
        Locale::En => format!("Back in the call: {name}"),
    }
}

/// [`call_elsewhere`] for the call of a conversation (GEL-322).
pub fn call_elsewhere_conversation(name: &str) -> String {
    match get() {
        Locale::De => format!("Anruf auf einem anderen Gerät: {name}"),
        Locale::En => format!("Call on another device: {name}"),
    }
}

/// The question before a join while the account sits in `channel` on
/// another device (GEL-304), with "Hierher wechseln" and "Zusätzlich
/// beitreten".
pub fn call_elsewhere(channel: &str) -> String {
    match get() {
        Locale::De => format!("Anruf auf einem anderen Gerät: {channel}"),
        Locale::En => format!("Call on another device: {channel}"),
    }
}

/// "Push-to-Talk: {key}", the mute tooltip's line without a mute key.
pub fn controls_push_to_talk_key(key: &str) -> String {
    match get() {
        Locale::De => format!("Push-to-Talk: {key}"),
        Locale::En => format!("Push to talk: {key}"),
    }
}

/// "{shortcut}, Push-to-Talk: {key}".
pub fn controls_push_to_talk_detail(shortcut: &str, key: &str) -> String {
    match get() {
        Locale::De => format!("{shortcut}, Push-to-Talk: {key}"),
        Locale::En => format!("{shortcut}, Push to talk: {key}"),
    }
}

/// "{summary}. Details anzeigen".
pub fn quality_show_details(summary: &str) -> String {
    match get() {
        Locale::De => format!("{summary}. Details anzeigen"),
        Locale::En => format!("{summary}. Show details"),
    }
}

/// "{name} (du)".
pub fn people_you(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} (du)"),
        Locale::En => format!("{name} (you)"),
    }
}

/// "{a} und {b}".
pub fn names_two(a: &str, b: &str) -> String {
    match get() {
        Locale::De => format!("{a} und {b}"),
        Locale::En => format!("{a} and {b}"),
    }
}

/// "{a}, {b} und {c}".
pub fn names_three(a: &str, b: &str, c: &str) -> String {
    match get() {
        Locale::De => format!("{a}, {b} und {c}"),
        Locale::En => format!("{a}, {b} and {c}"),
    }
}

/// "{a}, {b} und {more} weitere".
pub fn names_more(a: &str, b: &str, more: &str) -> String {
    match get() {
        Locale::De => format!("{a}, {b} und {more} weitere"),
        Locale::En => format!("{a}, {b} and {more} more"),
    }
}

/// "{a}, {b} und {more} weiteren": the names after "mit" (dative).
pub fn names_more_dative(a: &str, b: &str, more: &str) -> String {
    match get() {
        Locale::De => format!("{a}, {b} und {more} weiteren"),
        Locale::En => format!("{a}, {b} and {more} more"),
    }
}

/// "{names} ist live".
pub fn is_live_one(names: &str) -> String {
    match get() {
        Locale::De => format!("{names} ist live"),
        Locale::En => format!("{names} is live"),
    }
}

/// "{names} sind live".
pub fn is_live_many(names: &str) -> String {
    match get() {
        Locale::De => format!("{names} sind live"),
        Locale::En => format!("{names} are live"),
    }
}

/// "{names} bist live".
pub fn is_live_self(names: &str) -> String {
    match get() {
        Locale::De => format!("{names} bist live"),
        Locale::En => format!("{names} are live"),
    }
}

/// "{names} seid live".
pub fn is_live_self_and_others(names: &str) -> String {
    match get() {
        Locale::De => format!("{names} seid live"),
        Locale::En => format!("{names} are live"),
    }
}

pub fn call_status_label() -> &'static str {
    match get() {
        Locale::De => "Kanalstatus",
        Locale::En => "Channel status",
    }
}

pub fn call_status_set() -> &'static str {
    match get() {
        Locale::De => "Kanalstatus festlegen",
        Locale::En => "Set channel status",
    }
}

pub fn call_status_clear() -> &'static str {
    match get() {
        Locale::De => "Kanalstatus entfernen",
        Locale::En => "Clear channel status",
    }
}

/// Prevents: leaving something that should stay.
pub fn call_status_hint() -> &'static str {
    match get() {
        Locale::De => "Steht unter dem Kanalnamen, bis alle weg sind.",
        Locale::En => "Shows under the channel’s name until everyone has left.",
    }
}

pub fn call_status_limited() -> &'static str {
    match get() {
        Locale::De => "Zu oft geändert. Warte kurz.",
        Locale::En => "Changed too often. Wait a moment.",
    }
}

pub fn call_status_refused() -> &'static str {
    match get() {
        Locale::De => "Kanalstatus nicht geändert.",
        Locale::En => "Channel status not changed.",
    }
}

/// How long the call runs: "Anrufdauer {time}".
pub fn call_duration_label(time: &str) -> String {
    match get() {
        Locale::De => format!("Anrufdauer {time}"),
        Locale::En => format!("Call duration {time}"),
    }
}

/// Under the stage (GEL-180): "{count} Personen ohne Bild ausgeblendet".
pub fn room_people_hidden(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Person ohne Bild ausgeblendet"),
            format!("{count} Personen ohne Bild ausgeblendet"),
        ),
        Locale::En => plural(
            count,
            format!("{count} person without a picture hidden"),
            format!("{count} people without a picture hidden"),
        ),
    }
}

/// "{what} in {channel}".
pub fn hint_in(what: &str, channel: &str) -> String {
    match get() {
        Locale::De => format!("{what} in {channel}"),
        Locale::En => format!("{what} in {channel}"),
    }
}

/// "Schwebendes Live von {name}": the floating view, named
/// by whose Live it shows.
pub fn float_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Schwebendes Live von {name}"),
        Locale::En => format!("{name}’s Live in the floating view"),
    }
}

/// "Zurück zu {channel}": the floating view's way back to the call.
pub fn float_back(channel: &str) -> String {
    match get() {
        Locale::De => format!("Zurück zu {channel}"),
        Locale::En => format!("Back to {channel}"),
    }
}

/// "Verschoben: {corner}": where the floating view went, for a screen
/// reader.
pub fn float_moved(corner: &str) -> String {
    match get() {
        Locale::De => format!("Verschoben: {corner}"),
        Locale::En => format!("Moved: {corner}"),
    }
}

/// "Live von {name} ist beendet": a Live that ended in the floating view.
pub fn float_ended(name: &str) -> String {
    match get() {
        Locale::De => format!("Live von {name} ist beendet"),
        Locale::En => format!("{name}’s Live has ended"),
    }
}

/// "Live {n} von {total}": which of the watched Lives the floating view
/// shows.
pub fn float_position(n: usize, total: usize) -> String {
    match get() {
        Locale::De => format!("Live {n} von {total}"),
        Locale::En => format!("Live {n} of {total}"),
    }
}

/// The accessible name of a stream tile: "Live von {name}".
pub fn room_live_tile(name: &str) -> String {
    match get() {
        Locale::De => format!("Live von {name}"),
        Locale::En => format!("Live from {name}"),
    }
}

/// "Du verlässt dabei {channel}.".
/// Prevents: dropping out of the call by accident.
pub fn room_switch_note(channel: &str) -> String {
    match get() {
        Locale::De => format!("Du verlässt dabei {channel}."),
        Locale::En => format!("This leaves {channel}."),
    }
}

/// "Profil von {name}".
pub fn participant_profile_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Profil von {name}"),
        Locale::En => format!("{name}’s profile"),
    }
}

/// "Optionen für {name}".
pub fn participant_options_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Optionen für {name}"),
        Locale::En => format!("Options for {name}"),
    }
}

/// "Kein Ton von „{app}“": the chosen application plays nothing.
pub fn room_sound_silent(app: &str) -> String {
    match get() {
        Locale::De => format!("Kein Ton von „{app}“"),
        Locale::En => format!("No sound from “{app}”"),
    }
}

/// "Der Live-Ton konnte nicht aufgenommen werden ({reason}). …"
pub fn notice_sound_failed_because(reason: &str) -> String {
    match get() {
        Locale::De => format!("Kein Live-Ton ({reason}). Das Bild läuft weiter."),
        Locale::En => format!("No Live audio ({reason}). The picture goes on."),
    }
}

/// "Kein Ton von „{name}“."
pub fn notice_sound_silent(name: &str) -> String {
    match get() {
        Locale::De => format!("Kein Ton von „{name}“."),
        Locale::En => format!("No sound from “{name}”."),
    }
}

/// "Gerät von {name} kommt nicht mit": on their Live (GEL-226).
pub fn slow_owner_cpu(name: &str) -> String {
    match get() {
        Locale::De => format!("Gerät von {name} kommt nicht mit"),
        Locale::En => format!("{name}’s device can’t keep up"),
    }
}

/// "Leitung von {name} bremst das Live": on their Live (GEL-226).
pub fn slow_owner_upload(name: &str) -> String {
    match get() {
        Locale::De => format!("Leitung von {name} bremst das Live"),
        Locale::En => format!("{name}’s connection is slowing the Live down"),
    }
}

/// "{count} schaut zu" / "{count} schauen zu": who watches a Live.
pub fn watchers_title(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(count, format!("{n} schaut zu"), format!("{n} schauen zu")),
        Locale::En => plural(count, format!("{n} watching"), format!("{n} watching")),
    }
}

/// "{count} schauen zu – Liste anzeigen": the count on a Live's caption.
pub fn watchers_count_label(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            format!("{n} schaut zu. Liste anzeigen"),
            format!("{n} schauen zu. Liste anzeigen"),
        ),
        Locale::En => plural(
            count,
            format!("{n} watching. Show list"),
            format!("{n} watching. Show list"),
        ),
    }
}

/// "Dein Live in {channel}".
pub fn watchers_own_subtitle(channel: &str) -> String {
    match get() {
        Locale::De => format!("Dein Live in {channel}"),
        Locale::En => format!("Your Live in {channel}"),
    }
}

/// "Live von {name} in {channel}".
pub fn watchers_subtitle(name: &str, channel: &str) -> String {
    match get() {
        Locale::De => format!("Live von {name} in {channel}"),
        Locale::En => format!("{name}’s Live in {channel}"),
    }
}

/// "Chat öffnen: {author}: {preview}": the preview over the stage.
pub fn chat_preview_label(author: &str, preview: &str) -> String {
    match get() {
        Locale::De => format!("Chat öffnen: {author}: {preview}"),
        Locale::En => format!("Open chat: {author}: {preview}"),
    }
}

/// "Chat öffnen: {author} hat dich erwähnt: {preview}".
pub fn chat_preview_mentioned_label(author: &str, preview: &str) -> String {
    match get() {
        Locale::De => format!("Chat öffnen: {author} hat dich erwähnt: {preview}"),
        Locale::En => format!("Open chat: {author} mentioned you: {preview}"),
    }
}

/// The locked microphone's hint in a voice channel that lets only some
/// roles speak (GEL-92): `roles` in the server's role order; none left,
/// only administrators.
pub fn controls_speak_only_roles(roles: &[String]) -> String {
    let names = crate::intl::and_list(roles);
    match (get(), roles.is_empty()) {
        (Locale::De, true) => "Nur Administratoren können hier sprechen.".to_owned(),
        (Locale::De, false) => format!("Nur {names} können hier sprechen."),
        (Locale::En, true) => "Only administrators can speak here.".to_owned(),
        (Locale::En, false) => format!("Only {names} can speak here."),
    }
}

/// "{name}: Lautstärke", the name of a slider of the mixer.
pub fn mixer_volume(name: &str) -> String {
    match get() {
        Locale::De => format!("{name}: Lautstärke"),
        Locale::En => format!("{name}: volume"),
    }
}

/// "{name}: für dich stumm", the switch at the end of the slider.
pub fn mixer_mute(name: &str) -> String {
    match get() {
        Locale::De => format!("{name}: für dich stumm"),
        Locale::En => format!("{name}: muted for you"),
    }
}

/// "Live {name}": someone's Live in the mixer.
pub fn mixer_live(name: &str) -> String {
    match get() {
        Locale::De => format!("Live {name}"),
        Locale::En => format!("Live {name}"),
    }
}
