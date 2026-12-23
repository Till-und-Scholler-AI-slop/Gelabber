//! The call (web/src/i18n/catalogs/voice.ts): the voice room and its
//! stage, tiles, the call bar and the voice controls in the sidebar, Live,
//! and the call's notices and errors. The desktop app's own texts follow
//! the web's entries.

use crate::{Locale, get, plural};

crate::strings! {
    state_icons_deafened = "Taub"
        | "Deafened";
    state_icons_muted = "Stumm"
        | "Muted";
    state_icons_in_voice = "Im Sprachkanal"
        | "In a voice channel";
    user_volume_volume = "Lautstärke"
        | "Volume";
    user_volume_mute_locally = "Lokal stummschalten"
        | "Mute for me";
    user_volume_reset = "Zurücksetzen"
        | "Reset";
    user_volume_hint = "Nur für dich hörbar. Live-Ton bleibt unverändert."
        | "Only you hear this. Live audio stays as it is.";
    user_volume_locally_muted = "Lokal stummgeschaltet"
        | "Muted for me";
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
    controls_speak_not_allowed = "Du darfst in diesem Server nicht sprechen."
        | "You may not speak in this server.";
    controls_afk_channel = "Im AFK-Kanal kann niemand sprechen."
        | "Nobody can speak in the AFK channel.";
    controls_deafened = "Taub"
        | "Deafened";
    controls_ptt_badge = "PTT"
        | "PTT";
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
    camera_preview_hint = "Nur du siehst dieses Bild. Die anderen sehen es, sobald du die Kamera einschaltest."
        | "Only you can see this picture. The others see it once you turn the camera on.";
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
    mic_blocked = "Der Browser blockiert das Mikrofon. Erlaube den Zugriff in den Website-Einstellungen."
        | "Your browser is blocking the microphone. Allow access in the site settings.";
    mic_choose = "Mikrofon wählen"
        | "Choose microphone";
    live_badge = "Live"
        | "Live";
    live_go_live = "Live gehen"
        | "Go Live";
    live_end = "Live beenden"
        | "End Live";
    live_switch_source = "Quelle wechseln"
        | "Switch source";
    live_you_are_live = "Du bist live"
        | "You’re live";
    live_hint = "Sehen alle im Sprachkanal"
        | "Everyone in the voice channel sees it";
    live_not_allowed = "In diesem Server darfst du nicht live gehen."
        | "You can’t go live on this server.";
    live_rejoin_needed = "Dein Recht, live zu gehen, gilt erst nach einem neuen Beitritt."
        | "Your permission to go live applies once you rejoin.";
    live_rejoin = "Neu beitreten"
        | "Rejoin";
    live_rejoin_hint = "Der Ton setzt dabei kurz aus."
        | "The sound cuts out for a moment.";
    live_rejoining = "Du trittst gerade neu bei …"
        | "Rejoining…";
    live_end_short = "Beenden"
        | "End";
    live_to_own = "Zum Live"
        | "Go to your Live";
    live_share_sound = "Ton mitsenden"
        | "Share sound";
    live_sound_hint = "Wähle den Ton im Freigabedialog des Browsers aus."
        | "Pick the sound in your browser’s sharing dialog.";
    live_sound_hint_next_live = "Wähle den Ton im Freigabedialog des Browsers aus. Ab dem nächsten Live."
        | "Pick the sound in your browser’s sharing dialog. From your next Live.";
    live_keep_sharp = "Text scharf halten"
        | "Keep text sharp";
    live_keep_sharp_on = "Bei schwacher Verbindung sinkt zuerst die Bildrate. Gut für Office und Terminal."
        | "On a weak connection the frame rate drops first. Good for office work and terminals.";
    live_keep_sharp_off = "Bei schwacher Verbindung sinkt zuerst die Auflösung. Gut für Spiele und Videos."
        | "On a weak connection the resolution drops first. Good for games and videos.";
    live_nobody_receives = "Niemand empfängt das Live"
        | "Nobody receives the Live";
    live_sending_nothing = "Sendet gerade kein Bild"
        | "Sending no picture right now";
    live_sending_measuring = "Das gesendete Bild wird gemessen …"
        | "Measuring the picture being sent…";
    live_preview = "Vorschaubild zeigen"
        | "Show a preview image";
    live_preview_hint = "Mitglieder des Servers, die dem Kanal beitreten dürfen, sehen ein Bild deines Bildschirms, jede Minute ein neues."
        | "Members of the server who may join the channel see a picture of your screen, a new one every minute.";
    live_preview_visible = "Vorschau sichtbar für Mitglieder"
        | "Preview visible to members";
    live_sound_volume = "Lautstärke"
        | "Volume";
    live_sound_volume_one = "Lautstärke dieses Lives"
        | "Volume of this Live";
    live_sound_off = "Ton aus"
        | "Sound off";
    live_sound_on = "Ton wieder einschalten"
        | "Turn the sound back on";
    live_sound_all_muted = "Der Live-Ton ist für alle Lives stummgeschaltet."
        | "Live audio is muted for all Lives.";
    live_sound_all_on = "Live-Ton für alle Lives wieder einschalten"
        | "Unmute Live audio for all Lives";
    view_label = "Ton und Bild"
        | "Sound and picture";
    view_options = "Bildoptionen"
        | "Picture options";
    view_quality = "Bildqualität"
        | "Picture quality";
    view_auto = "Wie gesendet"
        | "As sent";
    view_auto_hint = "Wie beim Senden eingestellt."
        | "As the sender set it.";
    view_sharp = "Text scharf"
        | "Sharp text";
    view_sharp_hint = "Bei schwacher Verbindung sinkt zuerst die Bildrate."
        | "On a weak connection the frame rate drops first.";
    view_smooth = "Flüssig"
        | "Smooth";
    view_smooth_hint = "Bei schwacher Verbindung sinkt zuerst die Auflösung."
        | "On a weak connection the resolution drops first.";
    stats_label = "Technische Angaben"
        | "Technical details";
    stats_hint = "Auflösung, Bildrate, Codec und Bitrate auf allen großen Bildern."
        | "Resolution, frame rate, codec and bitrate on every large picture.";
    stats_measuring = "Wird gemessen …"
        | "Measuring…";
    hold_to_talk_hold = "Zum Sprechen gedrückt halten"
        | "Hold to talk";
    hold_to_talk_talking = "Du sprichst"
        | "You’re talking";
    push_to_talk_mouse4 = "Maustaste 4"
        | "Mouse button 4";
    push_to_talk_mouse5 = "Maustaste 5"
        | "Mouse button 5";
    push_to_talk_space = "Leertaste"
        | "Space";
    dock_label = "Aktive Medien"
        | "Active media";
    dock_dismiss_notice = "Hinweis schließen"
        | "Dismiss notice";
    dock_playback_blocked = "Der Browser blockiert den Ton."
        | "Your browser is blocking the sound.";
    dock_start_playback = "Ton starten"
        | "Start sound";
    call_voice_channel = "Sprachkanal"
        | "Voice channel";
    call_connected = "Verbunden"
        | "Connected";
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
    call_move_here = "Hierher holen"
        | "Move here";
    /// The same, and the other device stays in the call too.
    call_join_as_well = "Zusätzlich beitreten"
        | "Join as well";
    /// The question before a join while someone the user blocks is in the
    /// channel (GEL-155). It names no one.
    call_blocked_inside = "Eine Person, die du blockiert hast, ist in diesem Kanal."
        | "Someone you blocked is in this channel.";
    call_blocked_inside_call = "Eine Person, die du blockiert hast, ist in diesem Anruf."
        | "Someone you blocked is in this call.";
    call_blocked_inside_hint = "Ihr werdet euch gegenseitig hören."
        | "You will hear each other.";
    call_join_anyway = "Trotzdem beitreten"
        | "Join anyway";
    /// On the device the call was taken from (GEL-304).
    call_moved_away = "Der Anruf läuft jetzt auf einem anderen Gerät."
        | "The call is now on another device.";
    quality_measuring = "Verbindung: wird gemessen …"
        | "Connection: measuring…";
    quality_popover_label = "Verbindung"
        | "Connection";
    quality_sending = "Du sendest"
        | "You send";
    quality_receiving = "Du empfängst"
        | "You receive";
    quality_settings = "Einstellungen"
        | "Settings";
    quality_all_details = "Alle Details"
        | "All details";
    people_title = "Im Anruf"
        | "In the call";
    people_speaking = "spricht"
        | "speaking";
    people_someone = "Jemand"
        | "Someone";
    notice_sound_unavailable = "Der Browser hat keinen Live-Ton freigegeben. Das Video läuft weiter."
        | "Your browser didn’t share any Live audio. The video keeps going.";
    notice_sound_unsupported = "Dieser Medienserver unterstützt Live-Ton noch nicht. Das Video läuft weiter."
        | "This media server doesn’t support Live audio yet. The video keeps going.";
    notice_sound_ended = "Der Live-Ton wurde beendet. Das Video läuft weiter."
        | "The Live audio has ended. The video keeps going.";
    notice_sound_next_live = "Ton ab dem nächsten Live."
        | "Sound from your next Live.";
    notice_mic_silent = "Niemand hört dich: Dein Mikrofon sendet keinen Ton. Prüfe den Stummschalter am Headset oder wähle ein anderes."
        | "Nobody can hear you: your microphone isn’t picking up any sound. Check your headset’s mute switch or choose another one.";
    notice_choose_mic = "Mikrofon wählen"
        | "Choose microphone";
    notice_mic_back = "Mikrofon sendet wieder"
        | "Microphone is sending again";
    announce_lost = "Verbindung verloren"
        | "Connection lost";
    announce_disconnected = "Getrennt"
        | "Disconnected";
    announce_restored = "Verbindung wiederhergestellt"
        | "Reconnected";
    announce_connected_to_voice = "Mit dem Sprachkanal verbunden"
        | "Connected to the voice channel";
    announce_reconnecting = "Verbindung wird wiederhergestellt"
        | "Reconnecting";
    names_you = "Du"
        | "You";
    summary_only_you = "Nur du bist im Kanal."
        | "It’s just you in the channel.";
    summary_nobody = "Niemand im Kanal."
        | "Nobody in the channel.";
    watch_watch = "Zuschauen"
        | "Watch";
    watch_to_channel = "Zum Kanal"
        | "Go to channel";
    watch_joined_muted = "Stumm beigetreten"
        | "Joined muted";
    people_member = "Mitglied"
        | "Member";
    room_sound_not_shared = "Kein Live-Ton freigegeben · Video läuft weiter"
        | "No Live audio shared · Video keeps going";
    room_sound_ended = "Live-Ton beendet · Video läuft weiter"
        | "Live audio ended · Video keeps going";
    room_sound_sharing = "Ton wird mitgesendet"
        | "Sharing sound";
    room_camera_on = "Kamera an"
        | "Camera on";
    room_view_label = "Ansicht"
        | "View";
    room_view_grid = "Raster"
        | "Grid";
    room_view_focus = "Fokus"
        | "Focus";
    room_view_room = "Raum"
        | "Room";
    room_seats = "Plätze im Raum"
        | "Seats in the room";
    room_seat_limited = "Du hast gerade zu oft den Platz gewechselt. Warte einen Moment."
        | "You changed seats too often just now. Wait a moment.";
    room_seat_refused = "Der Platz wurde nicht gewechselt."
        | "Your seat was not changed.";
    room_cinema = "Kino"
        | "Cinema";
    room_cinema_title = "Kino (K)"
        | "Cinema (K)";
    room_leave_cinema = "Kino verlassen"
        | "Leave Cinema";
    room_esc_key = "Esc"
        | "Esc";
    room_stage = "Bühne"
        | "Stage";
    room_without_camera = "Ohne Kamera"
        | "Without camera";
    room_camera_hidden = "Kamera ausgeblendet"
        | "Camera hidden";
    room_stage_options = "Bühne anpassen"
        | "Adjust the stage";
    room_stage_fullscreen = "Bühne im Vollbild"
        | "Stage in full screen";
    room_hide_own_picture = "Eigenes Bild ausblenden"
        | "Hide own picture";
    room_only_with_picture = "Nur Personen mit Bild"
        | "Only people with a picture";
    room_own_camera_on_hint = "Deine Kamera sendet. Nur du siehst dein Bild hier nicht."
        | "Your camera is sending. Only you don’t see your picture here.";
    room_participants = "Teilnehmer im Sprachkanal"
        | "People in the voice channel";
    room_switch_note_unnamed = "Du verlässt dabei deinen Sprachkanal."
        | "This leaves your voice channel.";
    room_join = "Beitreten"
        | "Join";
    room_switch_here = "Hierher wechseln"
        | "Switch here";
    room_no_permission = "Keine Berechtigung für Sprachkanäle."
        | "No permission for voice channels.";
    /// A voice channel's page during a preview (GEL-110), in place of
    /// "Beitreten".
    room_preview = "Vorschau: Sprachkanäle lassen sich nicht betreten."
        | "Preview: voice channels can’t be joined.";
    room_test_microphone = "Mikrofon testen"
        | "Test microphone";
    /// The call of a DM or group (GEL-322): the header's button, the card of
    /// who is called, and the line of a running call.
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
    call_only_you = "Nur du bist im Anruf."
        | "It’s just you in the call.";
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
    ring_open = "Leute holen"
        | "Call people in";
    ring_search = "Mitglied"
        | "Member";
    ring_search_placeholder = "Mitglied suchen"
        | "Search for a member";
    ring_none = "Es gibt niemanden, der noch beitreten kann."
        | "There is nobody else who can join.";
    ring_failed = "Die Mitglieder konnten nicht geladen werden."
        | "The members could not be loaded.";
    ring_asked = "Angefragt"
        | "Asked";
    ring_invite = "Per Link einladen"
        | "Invite by link";
    ring_join = "Beitreten"
        | "Join";
    ring_later = "Später"
        | "Later";
    participant_deafened = "Taub"
        | "Deafened";
    participant_muted = "Stumm"
        | "Muted";
    participant_speaking = "Spricht"
        | "Speaking";
    participant_present = "Im Raum"
        | "In the room";
    participant_self = "(du)"
        | "(you)";
    participant_hide_camera = "Kamera ausblenden"
        | "Hide camera";
    participant_show_camera = "Kamera einblenden"
        | "Show camera";
    participant_local_volume = "Lokale Lautstärke"
        | "Volume for you";
    tile_playback_blocked = "Die Videowiedergabe ist blockiert."
        | "Video playback is blocked.";
    tile_start_playback = "Wiedergabe starten"
        | "Start playback";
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
    tile_pin = "Anheften"
        | "Pin";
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
    slow_encoder = "Die Videokodierung deiner Hardware ist ausgefallen"
        | "Your hardware’s video encoding has failed";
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
    error_failed = "Die Sprachverbindung ist fehlgeschlagen."
        | "The voice connection failed.";
    error_slow = "Der Sprachserver antwortet nicht. Bitte noch einmal versuchen."
        | "The voice server isn’t responding. Please try again.";
    error_busy = "Die Sprachverbindung ist überlastet. Bitte noch einmal versuchen."
        | "The voice connection is overloaded. Please try again.";
    error_update = "Bitte Gelabber aktualisieren und den Sprachkanal erneut betreten."
        | "Please update Gelabber and join the voice channel again.";
    error_forbidden = "Dafür fehlt dir in diesem Sprachkanal die Berechtigung."
        | "You don’t have permission for that in this voice channel.";
    error_unsupported_codec = "Dein Browser kann kein Format senden, das dieser Sprachkanal empfängt."
        | "Your browser can’t send any format this voice channel receives.";
    error_unavailable = "Kein freier Sprachplatz."
        | "No free voice seat.";
    error_unauthorized = "Der Sprachserver hat die Verbindung nicht zugelassen."
        | "The voice server refused the connection.";
    error_gone = "Der Sprachserver ist gerade nicht erreichbar."
        | "The voice server can’t be reached right now.";
    error_connection_closed = "Die Verbindung zum Sprachserver ist abgebrochen."
        | "The connection to the voice server dropped.";
    error_sdk_load_failed = "Die Anruffunktion konnte nicht geladen werden. Bitte Gelabber neu laden und den Sprachkanal erneut betreten."
        | "Calls could not be loaded. Please reload Gelabber and join the voice channel again.";
    error_sdk_load_timeout = "Die Anruffunktion lädt gerade sehr langsam. Bitte gleich den Sprachkanal erneut betreten."
        | "Calls are loading very slowly right now. Please join the voice channel again in a moment.";
    error_reconnect_failed = "Die Sprachverbindung konnte nicht wiederhergestellt werden. Bitte erneut beitreten."
        | "The voice connection could not be restored. Please join again.";
    error_stream_failed = "Der Stream konnte nicht verbunden werden. Der Sprachkanal bleibt aktiv."
        | "The stream could not be connected. The voice channel stays active.";
    error_room_load_failed = "Der Sprachkanal konnte nicht geladen werden."
        | "The voice channel could not be loaded.";
    video_profile_fallback = "Dieses Streamprofil wird nicht unterstützt. Es läuft eine sicherere Auflösung."
        | "This stream profile isn’t supported. A safer resolution is running.";
    video_camera_profile_unsupported = "Die Kamera unterstützt das Streamprofil nicht."
        | "The camera doesn’t support the stream profile.";
    video_screen_profile_unsupported = "Die Bildschirmaufnahme unterstützt das Streamprofil nicht."
        | "Screen capture doesn’t support the stream profile.";
    video_camera_switch_failed = "Kamerawechsel fehlgeschlagen; bisherige Kamera bleibt aktiv"
        | "Couldn’t switch camera; the previous one stays on";
    video_camera_unavailable = "Die Kamera ist nicht verfügbar."
        | "The camera isn’t available.";
    video_screen_failed = "Die Bildschirmaufnahme konnte nicht gestartet werden."
        | "Screen capture could not be started.";
    mic_processor_fallback = "Der Rauschfilter ist ausgefallen; die Filter des Browsers springen ein. Über den Pfeil am Mikrofon kannst du es erneut versuchen."
        | "The noise filter stopped working; your browser’s filters stand in. Try again from the arrow next to the microphone.";
    mic_processor_failed_before_switch = "Der Rauschfilter ist beim Mikrofonwechsel ausgefallen; die Filter des Browsers springen ein. Über den Pfeil am Mikrofon kannst du es erneut versuchen."
        | "The noise filter stopped working while switching microphones; your browser’s filters stand in. Try again from the arrow next to the microphone.";
    mic_lost = "Mikrofon getrennt – Standardgerät wird verwendet"
        | "Microphone disconnected – using the default device";
    mic_switch_failed = "Mikrofonwechsel fehlgeschlagen; bisheriges Mikrofon bleibt aktiv"
        | "Couldn’t switch microphone; the previous one stays on";
    mic_gain_failed = "Mikrofonverstärkung konnte nicht aktiviert werden; bisheriges Mikrofon bleibt aktiv"
        | "Microphone gain could not be turned on; the previous microphone stays on";
    mic_gain_lost = "Mikrofonverstärkung ausgefallen; bisheriges Mikrofon bleibt aktiv"
        | "Microphone gain failed; the previous microphone stays on";
    mic_consequence_listen = "du hörst nur zu"
        | "you’re only listening";
    mic_consequence_switch = "der Wechsel hat nicht geklappt"
        | "the switch didn’t work";

    // The desktop app's own.
    window_failed = "Das Videofenster konnte nicht geöffnet werden."
        | "The video window could not be opened.";
    room_sound_not_captured = "Live-Ton nicht aufgenommen · Video läuft weiter"
        | "Live audio not captured · Video keeps going";
    tile_in_window = "Läuft im eigenen Fenster." | "Playing in its own window.";
    tile_close_window = "Fenster schließen" | "Close window";
    tile_own_window = "Eigenes Fenster" | "Own window";
    tile_more_actions = "Weitere Aktionen" | "More actions";
    // The floating view (GEL-147), as the web's `float.*`.
    float_back_call = "Zurück zum Anruf" | "Back to the call";
    float_hide = "Ausblenden" | "Hide";
    float_hide_title = "Bild ausblenden, der Ton läuft weiter" | "Hide the picture; the sound keeps playing";
    float_show = "Bild einblenden" | "Show the picture";
    float_place = "Position und Größe" | "Position and size";
    float_corner_top_left = "Oben links" | "Top left";
    float_corner_top_right = "Oben rechts" | "Top right";
    float_corner_bottom_left = "Unten links" | "Bottom left";
    float_corner_bottom_right = "Unten rechts" | "Bottom right";
    float_size_small = "Klein" | "Small";
    float_size_large = "Groß" | "Large";
    float_previous = "Vorheriges Live" | "Previous Live";
    float_next = "Nächstes Live" | "Next Live";
    // What the desktop says keeps the screen on (KDE's battery applet,
    // `gnome-session-inhibit --list`).
    screen_awake_reason = "Ein Live oder eine Kamera wird angesehen."
        | "A Live or a camera is being watched.";
    notice_sound_failed = "Der Live-Ton konnte nicht aufgenommen werden. Das Video läuft weiter."
        | "The Live audio could not be captured. The video keeps going.";
    notice_sound_all_apps = "Dein Stream sendet den Ton aller Anwendungen außer Gelabber."
        | "Your stream sends the sound of every application except Gelabber.";
    mic_blocked_system = "Kein Zugriff auf das Mikrofon. Erlaube ihn in den Systemeinstellungen."
        | "No access to the microphone. Allow it in your system settings.";
    // Under "Ton von: …" in the Live menus (GEL-230).
    live_sound_of_window = "Die Anwendung des geteilten Fensters."
        | "The application of the shared window.";
    live_sound_source_unnamed = "Das System nennt keine Anwendung zu dieser Quelle. Es gilt deine gespeicherte Auswahl."
        | "The system names no application for this source. Your saved choice applies.";
    live_sound_window_decides = "Teilst du ein Fenster, gilt dessen Anwendung, wenn Gelabber sie erkennt."
        | "If you share a window, its application applies when Gelabber recognizes it.";
    members_show = "Mitgliederliste einblenden" | "Show member list";
    members_hide = "Mitgliederliste ausblenden" | "Hide member list";
    // The chat of the voice channel (GEL-211, web `chat.*`; its title
    // and close button are chat's `voice_chat_*`).
    chat_show = "Chat öffnen (C)" | "Open chat (C)";
    chat_hide = "Chat schließen (C)" | "Close chat (C)";
    chat_edge_label = "Breite des Chats" | "Chat width";
    chat_preview_mentioned = "hat dich erwähnt" | "mentioned you";
    chat_preview_close = "Vorschau schließen" | "Close preview";
    chat_preview_off = "Vorschau ausschalten" | "Turn off preview";
    watchers_title_none = "Niemand schaut zu"
        | "Nobody’s watching";
    watchers_count_label_none = "Niemand schaut zu – Liste anzeigen"
        | "Nobody’s watching – show list";
    watchers_not_watching = "Im Kanal, schaut nicht zu"
        | "In the channel, not watching";
    strip_is_live = "Ist live"
        | "Live now";
    strip_watching = "Schaut zu"
        | "Watching";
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
    participant_move_loading = "Lädt …"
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

/// The stage header's view menu button (GEL-512): "Ansicht: Raster".
pub fn room_view_menu(view: &str) -> String {
    match get() {
        Locale::De => format!("Ansicht: {view}"),
        Locale::En => format!("View: {view}"),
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
        Locale::De => format!("Sendet {picture} · niemand empfängt es"),
        Locale::En => format!("Sending {picture} · nobody receives it"),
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
        Locale::De => format!("{name} holt dich in {channel}"),
        Locale::En => format!("{name} is calling you into {channel}"),
    }
}

/// [`ring_notice`] while notifications hide what they are about.
pub fn ring_notice_hidden(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} holt dich in einen Sprachkanal"),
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

/// How many people are in a conversation's running call.
pub fn call_people(count: usize) -> String {
    match get() {
        Locale::De => format!("{count} {}", plural(count as u64, "Person", "Personen")),
        Locale::En => format!("{count} {}", plural(count as u64, "person", "people")),
    }
}

/// What "Wechseln" leaves: the channel or the conversation `name`.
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
        Locale::De => format!("Du bist auf einem anderen Gerät im Anruf: {name}."),
        Locale::En => format!("You are on another device in the call: {name}."),
    }
}

/// The question before a join while the account sits in `channel` on
/// another device (GEL-304), with "Hierher holen" and "Zusätzlich
/// beitreten".
pub fn call_elsewhere(channel: &str) -> String {
    match get() {
        Locale::De => format!("Du bist auf einem anderen Gerät im Sprachkanal {channel}."),
        Locale::En => format!("You are in the voice channel {channel} on another device."),
    }
}

/// "Taub in {channel}".
pub fn state_icons_deafened_in(channel: &str) -> String {
    match get() {
        Locale::De => format!("Taub in {channel}"),
        Locale::En => format!("Deafened in {channel}"),
    }
}

/// "Stumm in {channel}".
pub fn state_icons_muted_in(channel: &str) -> String {
    match get() {
        Locale::De => format!("Stumm in {channel}"),
        Locale::En => format!("Muted in {channel}"),
    }
}

/// "In {channel}".
pub fn state_icons_in_channel(channel: &str) -> String {
    match get() {
        Locale::De => format!("In {channel}"),
        Locale::En => format!("In {channel}"),
    }
}

/// "Lautstärke von {name}".
pub fn user_volume_section_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Lautstärke von {name}"),
        Locale::En => format!("Volume of {name}"),
    }
}

/// "Push-to-Talk: {key}", the mute tooltip's line without a mute key.
pub fn controls_push_to_talk_key(key: &str) -> String {
    match get() {
        Locale::De => format!("Push-to-Talk: {key}"),
        Locale::En => format!("Push to talk: {key}"),
    }
}

/// "{shortcut} · Push-to-Talk: {key}".
pub fn controls_push_to_talk_detail(shortcut: &str, key: &str) -> String {
    match get() {
        Locale::De => format!("{shortcut} · Push-to-Talk: {key}"),
        Locale::En => format!("{shortcut} · Push to talk: {key}"),
    }
}

/// "{key} links".
pub fn push_to_talk_left(key: &str) -> String {
    match get() {
        Locale::De => format!("{key} links"),
        Locale::En => format!("Left {key}"),
    }
}

/// "{key} rechts".
pub fn push_to_talk_right(key: &str) -> String {
    match get() {
        Locale::De => format!("{key} rechts"),
        Locale::En => format!("Right {key}"),
    }
}

/// "{summary} – Details anzeigen".
pub fn quality_show_details(summary: &str) -> String {
    match get() {
        Locale::De => format!("{summary} – Details anzeigen"),
        Locale::En => format!("{summary} – show details"),
    }
}

/// "Im Anruf: {names}".
pub fn people_label(names: &str) -> String {
    match get() {
        Locale::De => format!("Im Anruf: {names}"),
        Locale::En => format!("In the call: {names}"),
    }
}

/// "{name} (du)".
pub fn people_you(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} (du)"),
        Locale::En => format!("{name} (you)"),
    }
}

/// "Mit {channel} verbunden".
pub fn announce_connected_to(channel: &str) -> String {
    match get() {
        Locale::De => format!("Mit {channel} verbunden"),
        Locale::En => format!("Connected to {channel}"),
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

/// "Du bist hier mit {names}.".
pub fn summary_you_with(names: &str) -> String {
    match get() {
        Locale::De => format!("Du bist hier mit {names}."),
        Locale::En => format!("You’re here with {names}."),
    }
}

/// "{names} ist da.".
pub fn summary_there_one(names: &str) -> String {
    match get() {
        Locale::De => format!("{names} ist da."),
        Locale::En => format!("{names} is here."),
    }
}

/// "{names} sind da.".
pub fn summary_there_many(names: &str) -> String {
    match get() {
        Locale::De => format!("{names} sind da."),
        Locale::En => format!("{names} are here."),
    }
}

/// "{there} {live}.".
pub fn summary_there_and_live(there: &str, live: &str) -> String {
    match get() {
        Locale::De => format!("{there} {live}."),
        Locale::En => format!("{there} {live}."),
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

pub fn call_status_hint() -> &'static str {
    match get() {
        Locale::De => {
            "Alle, die den Kanal sehen, lesen ihn unter dem Kanalnamen. Wenn niemand mehr im Kanal ist, verschwindet er."
        }
        Locale::En => {
            "Everyone who sees the channel reads it under the channel’s name. It goes when nobody is in the channel any more."
        }
    }
}

pub fn call_status_limited() -> &'static str {
    match get() {
        Locale::De => "Der Kanalstatus wurde gerade zu oft geändert. Warte einen Moment.",
        Locale::En => "The channel status was changed too often just now. Wait a moment.",
    }
}

pub fn call_status_refused() -> &'static str {
    match get() {
        Locale::De => "Der Kanalstatus wurde nicht geändert.",
        Locale::En => "The channel status was not changed.",
    }
}

/// How long the call runs: "Anrufdauer {time}".
pub fn call_duration_label(time: &str) -> String {
    match get() {
        Locale::De => format!("Anrufdauer {time}"),
        Locale::En => format!("Call duration {time}"),
    }
}

/// "{count} im Anruf": [`facts_people`] in the call of a conversation.
pub fn facts_people_in_call(count: &str) -> String {
    match get() {
        Locale::De => format!("{count} im Anruf"),
        Locale::En => format!("{count} in the call"),
    }
}

/// "{count} im Kanal".
pub fn facts_people(count: &str) -> String {
    match get() {
        Locale::De => format!("{count} im Kanal"),
        Locale::En => format!("{count} in the channel"),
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

/// "{count} Kameras".
pub fn facts_cameras(count: u64) -> String {
    match get() {
        Locale::De => plural(count, format!("{count} Kamera"), format!("{count} Kameras")),
        Locale::En => plural(count, format!("{count} camera"), format!("{count} cameras")),
    }
}

/// "{sentence} in {channel}.".
pub fn live_in_channel(sentence: &str, channel: &str) -> String {
    match get() {
        Locale::De => format!("{sentence} in {channel}."),
        Locale::En => format!("{sentence} in {channel}."),
    }
}

/// "{what} in {channel}".
pub fn hint_in(what: &str, channel: &str) -> String {
    match get() {
        Locale::De => format!("{what} in {channel}"),
        Locale::En => format!("{what} in {channel}"),
    }
}

/// "{sentence}.".
pub fn hint_sentence(sentence: &str) -> String {
    match get() {
        Locale::De => format!("{sentence}."),
        Locale::En => format!("{sentence}."),
    }
}

/// "{sentence} in <link>{channel}</link>.".
pub fn hint_sentence_in(sentence: &str, channel: &str) -> String {
    match get() {
        Locale::De => format!("{sentence} in <link>{channel}</link>."),
        Locale::En => format!("{sentence} in <link>{channel}</link>."),
    }
}

/// "Live von {name} in der schwebenden Ansicht": the floating view, named
/// by whose Live it shows.
pub fn float_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Live von {name} in der schwebenden Ansicht"),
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

/// "Größe: {size}": the floating view's new size, for a screen reader.
pub fn float_resized(size: &str) -> String {
    match get() {
        Locale::De => format!("Größe: {size}"),
        Locale::En => format!("Size: {size}"),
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

/// "{name} — Live".
pub fn room_live_tile(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} — Live"),
        Locale::En => format!("{name} — Live"),
    }
}

/// "Du verlässt dabei {channel}.".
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

/// "Vollbild: {name}".
pub fn tile_fullscreen_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Vollbild: {name}"),
        Locale::En => format!("Full screen: {name}"),
    }
}

/// "Steuerung: {name}".
pub fn tile_controls_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Steuerung: {name}"),
        Locale::En => format!("Controls: {name}"),
    }
}

/// "Kein Mikrofon gefunden, {consequence}.".
pub fn mic_failure_not_found(consequence: &str) -> String {
    match get() {
        Locale::De => format!("Kein Mikrofon gefunden, {consequence}."),
        Locale::En => format!("No microphone found, {consequence}."),
    }
}

/// "Mikrofonzugriff nicht erlaubt, {consequence}.".
pub fn mic_failure_not_allowed(consequence: &str) -> String {
    match get() {
        Locale::De => format!("Mikrofonzugriff nicht erlaubt, {consequence}."),
        Locale::En => format!("Microphone access not allowed, {consequence}."),
    }
}

/// "Das Mikrofon ist gerade nicht verfügbar, {consequence}.".
pub fn mic_failure_unavailable(consequence: &str) -> String {
    match get() {
        Locale::De => format!("Das Mikrofon ist gerade nicht verfügbar, {consequence}."),
        Locale::En => format!("The microphone isn’t available right now, {consequence}."),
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
        Locale::De => format!(
            "Der Live-Ton konnte nicht aufgenommen werden ({reason}). Das Video läuft weiter."
        ),
        Locale::En => {
            format!("The Live audio could not be captured ({reason}). The video keeps going.")
        }
    }
}

/// "Kein Ton von „{name}“."
pub fn notice_sound_silent(name: &str) -> String {
    match get() {
        Locale::De => format!("Kein Ton von „{name}“."),
        Locale::En => format!("No sound from “{name}”."),
    }
}

/// "Ton von: {app}": whose sound the Live sends, "Alle Anwendungen außer
/// Gelabber" included.
pub fn live_sound_from(app: &str) -> String {
    match get() {
        Locale::De => format!("Ton von: {app}"),
        Locale::En => format!("Sound from: {app}"),
    }
}

/// "Das Gerät von {name} kommt nicht mit": on their Live (GEL-226).
pub fn slow_owner_cpu(name: &str) -> String {
    match get() {
        Locale::De => format!("Das Gerät von {name} kommt nicht mit"),
        Locale::En => format!("{name}’s device can’t keep up"),
    }
}

/// "Die Leitung von {name} bremst das Live": on their Live (GEL-226).
pub fn slow_owner_upload(name: &str) -> String {
    match get() {
        Locale::De => format!("Die Leitung von {name} bremst das Live"),
        Locale::En => format!("{name}’s connection is slowing the Live down"),
    }
}

/// "{count} Live": the header's facts while a Live runs.
pub fn facts_live(count: &str) -> String {
    match get() {
        Locale::De => format!("{count} Live"),
        Locale::En => format!("{count} live"),
    }
}

/// "{a}, {b} und {more} weiteren": the names after "mit" (dative).
pub fn names_more_dative(a: &str, b: &str, more: &str) -> String {
    match get() {
        Locale::De => format!("{a}, {b} und {more} weiteren"),
        Locale::En => format!("{a}, {b} and {more} more"),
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
            format!("{n} schaut zu – Liste anzeigen"),
            format!("{n} schauen zu – Liste anzeigen"),
        ),
        Locale::En => plural(
            count,
            format!("{n} watching – show list"),
            format!("{n} watching – show list"),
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

/// "Du bist live · {watchers}": the own Live button's tooltip.
pub fn live_you_are_live_watchers(watchers: &str) -> String {
    match get() {
        Locale::De => format!("Du bist live · {watchers}"),
        Locale::En => format!("You’re live · {watchers}"),
    }
}

/// "Chat in {channel}": the chat's region beside the stage.
pub fn chat_region(channel: &str) -> String {
    match get() {
        Locale::De | Locale::En => format!("Chat in {channel}"),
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
