//! Personal settings (web/src/i18n/catalogs/settings.ts): the settings
//! frame and its areas. The sound and video texts are worded as the desktop
//! app has them: its native core filters, not a browser. Themes and
//! notifications have namespaces of their own.

use crate::{Locale, get, plural};

crate::strings! {
    title = "Einstellungen" | "Settings";
    close_label = "Einstellungen schließen" | "Close settings";
    search_label = "Suchen" | "Search";
    search_nothing = "Nichts gefunden" | "Nothing found";

    group_account = "Konto" | "Account";
    group_app = "App" | "App";
    area_profile_label = "Profil" | "Profile";
    area_security_label = "Anmeldung & Sicherheit" | "Sign-in & security";
    area_devices_label = "Geräte" | "Devices";
    area_appearance_label = "Darstellung" | "Appearance";
    area_themes_label = "Themes" | "Themes";
    area_sounds_label = "Signaltöne" | "Call sounds";
    area_media_label = "Ton & Video" | "Sound & video";
    area_diagnostics_label = "Diagnose" | "Diagnostics";
    area_shortcuts_label = "Tastenkürzel" | "Shortcuts";
    area_notifications_label = "Benachrichtigungen" | "Notifications";
    area_privacy_label = "Privatsphäre" | "Privacy";
    area_advanced_label = "Erweitert" | "Advanced";
    area_app_label = "App & Hilfe" | "App & help";
    area_about_label = "Über" | "About";
    /// While the instance takes feedback (#542).
    area_feedback_label = "Feedback" | "Feedback";
    /// The nav row's accessible suffix while a reply is unread.
    area_feedback_unread = "neue Antwort" | "new reply";

    advanced_account_id = "Konto-ID" | "Account ID";

    /// Who may send the account requests (GEL-320), kept in the account.
    privacy_requests_title = "Wer dich erreicht" | "Who can reach you";
    privacy_requests_messages = "Nachrichtenanfragen von Servermitgliedern"
        | "Message requests from server members";
    /// Prevents: expecting friends to be shut out too.
    privacy_requests_messages_hint = "Aus: Nur Freunde können dir neu schreiben."
        | "Off: only friends can start a chat with you.";
    privacy_requests_friends = "Freundschaftsanfragen von" | "Friend requests from";
    privacy_requests_friends_everyone = "Allen" | "Everyone";
    privacy_requests_friends_servers = "Mitgliedern gemeinsamer Server" | "Members of shared servers";
    privacy_requests_friends_code = "Nur mit meinem Freundescode" | "Only with my friend code";
    privacy_requests_friends_none = "Niemandem" | "Nobody";
    /// Who sees the whole profile card (GEL-102).
    privacy_card_friends_only = "Ganzes Profil nur Freunden" | "Full profile for friends only";
    /// Prevents: expecting the card to be hidden altogether.
    privacy_card_friends_only_hint = "Andere sehen Name, Bild, Status, Rollen und Kontoalter." | "Others see name, picture, status, roles and account age.";
    privacy_requests_failed = "Nicht gespeichert. Versuche es noch einmal."
        | "Not saved. Try again.";

    /// The domains whose links open without the question (GEL-161).
    privacy_trusted_title = "Links ohne Nachfrage" | "Links opened without asking";
    privacy_trusted_empty = "Noch keine." | "None yet.";
    privacy_blocked_title = "Blockiert" | "Blocked";

    appearance_color_scheme = "Farbschema" | "Colour scheme";
    appearance_mode_light = "Hell" | "Light";
    appearance_mode_dark = "Dunkel" | "Dark";
    appearance_mode_system = "System" | "System";
    appearance_more_themes = "Alle Themes" | "All themes";
    appearance_reading = "Lesen" | "Reading";
    appearance_lists = "Listen" | "Lists";
    appearance_text_size = "Textgröße" | "Text size";
    appearance_scale_75 = "75 %" | "75%";
    appearance_scale_90 = "90 %" | "90%";
    appearance_scale_compact = "Normal (100 %)" | "Normal (100%)";
    appearance_scale_standard = "112,5 %" | "112.5%";
    appearance_scale_large = "125 %" | "125%";
    appearance_scale_150 = "150 %" | "150%";
    appearance_scale_175 = "175 %" | "175%";
    appearance_scale_200 = "200 %" | "200%";
    appearance_message_display = "Nachrichtenanzeige" | "Message display";
    appearance_message_display_cozy = "Gemütlich" | "Cozy";
    appearance_message_display_compact = "Kompakt" | "Compact";
    appearance_message_scale = "Textgröße der Nachrichten" | "Message text size";
    appearance_scale_87 = "87,5 %" | "87.5%";
    appearance_density = "Abstände" | "Spacing";
    appearance_density_compact = "Kompakt" | "Compact";
    appearance_density_comfortable = "Komfortabel" | "Comfortable";
    appearance_density_spacious = "Geräumig" | "Spacious";
    appearance_participant_names = "Teilnehmernamen immer anzeigen" | "Always show participant names";
    /// Prevents: looking for the names in a full channel.
    appearance_participant_names_hint = "Sonst ab 9 Personen im Sprachkanal nur Profilbilder." | "Otherwise only profile pictures from 9 people.";
    appearance_saturation = "Farbsättigung" | "Colour saturation";
    appearance_saturation_s100 = "100 %" | "100%";
    appearance_saturation_s75 = "75 %" | "75%";
    appearance_saturation_s50 = "50 %" | "50%";
    appearance_saturation_s0 = "0 % (Graustufen)" | "0% (greyscale)";
    appearance_reduced_motion = "Bewegung reduzieren" | "Reduce motion";
    appearance_motion_system = "System" | "System";
    appearance_motion_reduce = "An" | "On";
    appearance_motion_full = "Aus" | "Off";
    appearance_messages = "Nachrichten" | "Messages";
    appearance_autoplay_gifs = "GIFs automatisch abspielen" | "Play GIFs automatically";
    /// Prevents: expecting GIFs never to play.
    appearance_autoplay_gifs_hint = "Aus: GIFs spielen beim Darüberzeigen."
        | "Off: GIFs play when you point at them.";
    appearance_link_previews = "Link-Vorschauen anzeigen" | "Show link previews";
    appearance_show_reactions = "Reaktionen anzeigen" | "Show reactions";
    appearance_app_icon = "App-Symbol" | "App icon";
    appearance_app_icon_amber = "Bernstein" | "Amber";
    appearance_app_icon_light = "Hell" | "Light";
    appearance_app_icon_dark = "Dunkel" | "Dark";
    appearance_dm_preview = "Vorschau in Direktnachrichten" | "Preview in direct messages";

    chat_emoticons = "Emoticons wie :) in Emojis umwandeln" | "Convert emoticons like :) to emoji";
    chat_typing_style = "Meine Tippanzeige" | "My typing indicator";
    chat_typing_style_dots = "Punkte" | "Dots";
    chat_typing_style_pulse = "Pulsieren" | "Pulse";
    chat_typing_style_still = "Stehende Punkte" | "Still dots";
    chat_spoilers = "Spoiler anzeigen" | "Show spoilers";
    chat_spoilers_click = "Beim Anklicken" | "On click";
    chat_spoilers_moderated = "Auf Servern, die ich moderiere" | "On servers I moderate";
    chat_spoilers_always = "Immer" | "Always";
    /// Prevents: expecting it to work on every server.
    chat_spoilers_hint = "Server, auf denen du Nachrichten anderer löschen darfst."
        | "Servers where you may delete other people’s messages.";

    profile_upload = "Bild hochladen" | "Upload picture";
    profile_uploading = "Wird hochgeladen …" | "Uploading…";
    profile_saving = "Wird gespeichert …" | "Saving…";
    profile_from_address = "Von Webadresse" | "From web address";
    profile_address = "Webadresse des Bildes" | "Web address of the picture";
    profile_address_placeholder = "https://…" | "https://…";
    /// Prevents: giving away one's visitors to a foreign page unknowingly.
    profile_address_hint = "Andere laden das Bild direkt von dieser Seite."
        | "Others load the picture straight from this site.";
    profile_pick_label = "Profilbild auswählen" | "Choose profile picture";
    profile_name = "Name" | "Name";
    /// Prevents: using up the changes on a try.
    profile_username_hint = "Zweimal in 7 Tagen änderbar." | "Can change twice in 7 days.";
    profile_picture = "Profilbild" | "Profile picture";
    /// The earlier uploads under the picture (GEL-332).
    profile_recent = "Frühere Bilder" | "Earlier pictures";
    profile_recent_not_removed = "Bild nicht entfernt." | "Picture not removed.";
    /// A picked or dropped picture that is too large (web auth avatarImage).
    image_too_large = "Das Bild ist zu groß (höchstens 20 MB)." | "The image is too large (at most 20 MB).";
    /// A picture the desktop app cannot read (web auth avatarImage, with
    /// Gelabber reading it instead of a browser).
    image_unreadable = "Nur PNG, JPEG, WebP oder GIF." | "Only PNG, JPEG, WebP or GIF.";
    /// An animated GIF or WebP picked as the avatar (GEL-330): within the
    /// server's limits it uploads as it is, outside them its first frame
    /// can be cropped instead.
    animated_avatar_title = "Animiertes Bild" | "Animated picture";
    animated_avatar_fits = "Animierte Bilder müssen quadratisch sein."
        | "Animated pictures must be square.";
    animated_avatar_upload = "Hochladen" | "Upload";
    animated_avatar_outside = "Quadratisch, höchstens 512 × 512 Pixel, 2 MB, 200 Bilder." | "Square, at most 512 × 512 pixels, 2 MB, 200 frames.";
    animated_avatar_first_frame = "Erstes Bild verwenden" | "Use first frame";

    security_current_password = "Aktuelles Passwort" | "Current password";
    security_new_password = "Neues Passwort" | "New password";
    /// Prevents: wondering why the other devices are signed out.
    security_new_password_hint = "Andere Geräte werden dabei abgemeldet."
        | "This signs out your other devices.";
    security_change = "Passwort ändern" | "Change password";
    security_email_label = "E-Mail" | "Email";
    security_changing = "Ändern …" | "Changing…";
    security_changed = "Geändert. Andere Geräte sind abgemeldet."
        | "Changed. Your other devices are signed out.";
    /// `security.email.*` (GEL-273): the address stays masked until
    /// "Anzeigen".
    security_email_show = "Anzeigen" | "Show";
    security_email_hide = "Verbergen" | "Hide";
    security_email_title = "E-Mail ändern" | "Change email";
    security_email_new = "Neue E-Mail-Adresse" | "New email address";
    security_email_lead_mail = "Wir schicken einen Bestätigungslink an die neue Adresse." | "We send a confirmation link to the new address.";
    security_email_send_link = "Bestätigungslink senden" | "Send confirmation link";
    /// Without account mail, over the new address in full before it is sent.
    /// Prevents: losing the account to a typing error.
    security_email_check_lead = "Diese Adresse wird nicht bestätigt. Stimmt sie?"
        | "This address is not confirmed. Is it right?";
    security_email_submit = "E-Mail ändern" | "Change email";
    /// Split with [`crate::pieces`]; `{email}` is filled in afterwards.
    security_email_sent = "Link an <b>{email}</b> gesendet. Er gilt 24 Stunden."
        | "Link sent to <b>{email}</b>. It is valid for 24 hours.";
    /// Split with [`crate::pieces`]; `{email}` is filled in afterwards.
    security_email_changed = "Deine E-Mail-Adresse ist jetzt <b>{email}</b>."
        | "Your email address is now <b>{email}</b>.";

    card_discard_title = "Ungespeicherte Änderungen verwerfen?" | "Discard unsaved changes?";
    card_discard_message = "Deine Änderungen am Profil gehen verloren."
        | "Your changes to your profile will be lost.";
    card_discard = "Verwerfen" | "Discard";
    card_banner = "Banner" | "Banner";
    card_banner_upload = "Bannerbild hochladen" | "Upload banner image";
    card_banner_pick_label = "Bannerbild auswählen" | "Choose banner image";
    card_banner_color = "Bannerfarbe" | "Banner colour";
    card_banner_color_reset_label = "Bannerfarbe zurücksetzen" | "Reset banner colour";
    card_accent_color = "Akzentfarbe" | "Accent colour";
    card_accent_color_reset_label = "Akzentfarbe zurücksetzen" | "Reset accent colour";
    card_color_unset = "Standard" | "Default";
    card_decoration = "Bildrahmen" | "Picture frame";
    card_decoration_none = "Keiner" | "None";
    /// The decorations' names (web shell decoration.*).
    card_decoration_ring = "Ring" | "Ring";
    card_decoration_glow = "Leuchten" | "Glow";
    card_decoration_rainbow = "Regenbogen" | "Rainbow";
    card_decoration_stars = "Sterne" | "Stars";
    /// How one's card is drawn (GEL-335).
    card_effect = "Effekt" | "Effect";
    card_effect_none = "Keiner" | "None";
    card_effect_shimmer = "Schimmer" | "Shimmer";
    card_effect_stars = "Sterne" | "Stars";
    card_effect_confetti = "Konfetti" | "Confetti";
    card_frame = "Kartenrahmen" | "Card frame";
    card_frame_none = "Keiner" | "None";
    card_frame_line = "Linie" | "Line";
    card_frame_double = "Doppellinie" | "Double line";
    card_frame_gradient = "Farbverlauf" | "Gradient";
    card_tint = "Karte einfärben" | "Colour my card";
    card_tint_no_accent = "Wähle zuerst eine Akzentfarbe." | "Choose an accent colour first.";
    /// How one's name is drawn (GEL-82).
    card_name_font = "Schrift des Namens" | "Name font";
    card_name_font_standard = "Standard" | "Standard";
    card_name_font_italic = "Kursiv" | "Italic";
    card_name_font_bold = "Kräftig" | "Bold";
    card_name_font_light = "Leicht" | "Light";
    card_name_color = "Farbe des Namens" | "Name colour";
    card_name_color_none = "Keine" | "None";
    /// Prevents: expecting the colour on servers.
    card_name_color_hint = "Auf Servern gilt die Rollenfarbe."
        | "On servers your role’s colour applies.";
    /// The server tag after the account's name (GEL-98).
    card_tag_title = "Server-Tag" | "Server tag";
    /// Prevents: showing a membership by accident.
    card_tag_hint = "Zeigt allen, dass du auf diesem Server bist." | "Shows everyone that you are on this server.";
    card_tag_none = "Kein Tag" | "No tag";
    card_tag_hidden = "Zurzeit nicht sichtbar" | "Not visible at the moment";
    /// Prevents: looking for why nobody sees the tag.
    card_tag_hidden_hint = "Gerade unsichtbar: Der Server zeigt kein Tag."
        | "Not visible now: the server shows no tag.";
    card_tag_failed = "Nicht gespeichert. Versuche es noch einmal." | "Not saved. Try again.";
    card_pronouns = "Pronomen" | "Pronouns";
    card_pronouns_placeholder = "z. B. sie/ihr" | "e.g. she/her";
    card_status = "Statustext" | "Status text";
    card_bio = "Über mich" | "About me";
    card_look = "Aussehen der Karte" | "Look of the card";
    card_pronouns_add = "Pronomen hinzufügen" | "Add pronouns";
    card_status_add = "Status hinzufügen" | "Add a status";
    card_bio_add = "Text hinzufügen" | "Add text";

    // Audio and video (web voiceSettings), as the desktop app words them.
    media_speaking_title = "Sprechen" | "Speaking";
    media_input_microphone = "Mikrofon" | "Microphone";
    media_input_test_microphone = "Mikrofon testen" | "Test microphone";
    media_input_gain = "Mikrofonverstärkung" | "Microphone gain";
    media_input_filter = "Rauschfilter" | "Noise filter";
    media_volume_title = "Lautstärke" | "Volume";
    media_output_speaker = "Lautsprecher" | "Speaker";
    media_output_calls = "Anrufe" | "Calls";
    media_output_live_sound = "Live-Ton" | "Live audio";
    media_output_ducking = "Live-Ton absenken, wenn jemand spricht"
        | "Lower Live audio when someone speaks";
    media_output_ducking_off = "Aus" | "Off";
    media_output_ducking_light = "Leicht" | "Light";
    media_output_ducking_medium = "Mittel" | "Medium";
    media_output_ducking_strong = "Stark" | "Strong";
    media_output_ducking_own = "Auch wenn du selbst sprichst" | "Also when you speak yourself";
    media_output_programs = "Andere Programme bei Stimmen absenken" | "Lower other programs during speech";
    media_output_programs_missing = "Unter Linux nur mit PipeWire."
        | "On Linux only with PipeWire.";
    media_output_spatial = "Räumlicher Klang" | "Spatial audio";
    /// Prevents: taking voices from the side for a fault.
    media_output_spatial_hint = "Stimmen kommen aus der Richtung ihres Platzes."
        | "Voices come from the direction of their place.";
    media_output_live_float = "Live auf anderen Seiten" | "Live on other pages";
    /// Prevents: expecting a live to end with its page.
    media_output_live_float_hint = "Lives bleiben in einer Ecke sichtbar."
        | "Lives stay visible in a corner.";
    media_output_call_sounds = "Töne im Anruf" | "Sounds in calls";
    media_output_call_sound_volume = "Lautstärke" | "Volume";
    media_advanced_title = "Weitere Filter" | "More filters";
    media_advanced_echo = "Echo" | "Echo";
    /// Prevents: turning it off with speakers on.
    media_advanced_echo_hint = "Bei Lautsprechern anlassen." | "Leave on with speakers.";
    media_advanced_system_echo = "Echo von Programmen entfernen" | "Remove echo from programs";
    media_advanced_system_echo_failed = "Ton anderer Programme gerade nicht lesbar."
        | "Sound of other programs cannot be read right now.";
    media_advanced_raw = "System-Tonverarbeitung umgehen" | "Bypass system audio processing";
    /// Prevents: hunting for a filter outside of Gelabber.
    media_advanced_raw_hint = "Schaltet die Filter von Windows und Hersteller aus."
        | "Turns off the filters of Windows and the manufacturer.";
    media_advanced_raw_missing = "Für dieses Mikrofon nicht verfügbar." | "Not available for this microphone.";
    media_advanced_noise = "Rauschfilter" | "Noise filter";
    media_advanced_auto_gain = "Lautstärke angleichen" | "Even out volume";
    /// Prevents: taking it for the volume.
    media_advanced_auto_gain_hint = "Macht leise und laute Stimmen gleich laut."
        | "Makes quiet and loud voices equally loud.";
    media_camera_title = "Kamera" | "Camera";
    media_camera_quality = "Kameraqualität" | "Camera quality";
    media_camera_test = "Kamera testen" | "Test camera";
    media_camera_test_stop = "Kameratest beenden" | "Stop camera test";
    /// Prevents: fearing that others are watching.
    media_camera_preview_hint = "Nur du siehst dieses Bild."
        | "Only you can see this picture.";
    /// What is behind one in the own camera's picture (GEL-184).
    media_camera_background = "Hintergrund" | "Background";
    media_camera_background_off = "Aus" | "Off";
    media_camera_background_blur = "Weichzeichnen" | "Blur";
    media_camera_background_dusk = "Dämmerung" | "Dusk";
    media_camera_background_sea = "Meer" | "Sea";
    media_camera_background_forest = "Wald" | "Forest";
    media_camera_background_sand = "Sand" | "Sand";
    /// The device setting that has the camera button show the own picture
    /// first.
    media_camera_ask_first = "Vorschau vor dem Einschalten"
        | "Preview before turning on";
    media_quality_label = "Qualität" | "Quality";
    media_quality_resolution = "Auflösung" | "Resolution";
    media_quality_resolution_auto = "Auto (bis 1080p)" | "Auto (up to 1080p)";
    media_quality_frame_rate = "Bildrate" | "Frame rate";
    media_quality_frame_rate_auto = "Auto (bis 30 FPS)" | "Auto (up to 30 FPS)";
    media_video_title = "Video" | "Video";
    media_live_title = "Live" | "Live";
    media_live_quality = "Live-Qualität" | "Live quality";
    media_live_quality_waits = "Gilt ab dem nächsten Live." | "Applies from your next Live.";
    media_live_auto_watch = "Neue Lives automatisch ansehen" | "Watch new Lives automatically";
    /// Prevents: expecting all of them in a large channel.
    media_live_auto_watch_hint = "Höchstens vier zugleich." | "At most four at once.";
    media_live_keep_sharp = "Text scharf" | "Sharp text";
    media_live_keep_smooth = "Bewegung flüssig" | "Smooth motion";
    media_live_weak = "Bei schwacher Verbindung" | "On a weak connection";
    media_live_share_sound = "Ton mitsenden" | "Share sound";
    /// Prevents: fearing an echo of the call.
    media_live_share_sound_hint = "Nie dein Mikrofon oder der Anruf."
        | "Never your microphone or the call.";
    media_live_sound_from = "Ton von" | "Sound from";
    media_live_sound_all_apps = "Alle außer Gelabber" | "All except Gelabber";
    media_quality_title = "Videoqualität" | "Video quality";
    media_quality_automatic = "Automatisch" | "Automatic";
    media_quality_adjusted = "Angepasst" | "Adjusted";
    media_upload_economy = "Sparmodus" | "Data saver";
    media_upload_economy_off = "Für langsames Internet." | "For slow internet.";
    media_upload_video_limit = "Video-Limit" | "Video limit";
    media_upload_no_limit = "Ohne Limit" | "No limit";
    media_upload_custom_limit = "Eigenes Limit" | "Custom limit";
    media_upload_custom_limit_unit = "Mbit/s für alle Videos" | "Mbit/s for all videos";
    media_upload_custom_limit_label = "Eigenes gemeinsames Video-Limit (Mbit/s)" | "Custom combined video limit (Mbit/s)";
    media_trouble_title = "Fehlerbehebung" | "Troubleshooting";
    media_trouble_software = "Video ohne Grafikkarte kodieren"
        | "Encode video without the graphics card";
    /// Prevents: turning it on without need, and expecting it at once.
    media_trouble_software_hint = "Braucht mehr Rechenleistung. Gilt ab dem nächsten Live."
        | "Needs more processing power. Applies from the next Live.";
    media_trouble_codec = "Bevorzugter Codec" | "Preferred codec";
    media_trouble_codec_auto = "Automatisch" | "Automatic";
    /// Prevents: expecting it at once.
    media_trouble_codec_hint = "Ab dem nächsten Live, wenn alle ihn empfangen." | "From the next Live, if everyone can receive it.";
    media_trouble_reset = "Auf Standard zurücksetzen" | "Reset to defaults";
    /// Prevents: fearing to set up everything again.
    media_trouble_reset_hint = "Gewählte Geräte und Push-to-Talk bleiben."
        | "Chosen devices and push-to-talk stay.";
    media_trouble_reset_title = "Audio und Video zurücksetzen?" | "Reset audio and video?";
    media_trouble_reset_confirm = "Zurücksetzen" | "Reset";
    media_trouble_reset_done = "Audio- und Videoeinstellungen zurückgesetzt."
        | "Audio and video settings reset.";
    media_mode_enhanced = "Standard" | "Standard";
    media_mode_strong = "Stark" | "Strong";
    /// Prevents: choosing it for music.
    media_mode_strong_hint = "Filtert auch Tippen und Klicken."
        | "Filters typing and clicking too.";
    media_mode_browser = "Einfache Filter" | "Simple filters";
    media_mode_browser_on = "Die einfachen Filter laufen." | "The simple filters are running.";
    media_mode_original = "Aus" | "Off";
    /// Prevents: choosing it for speech.
    media_mode_original_hint = "Für Musik, in Stereo." | "For music, in stereo.";
    media_ptt_send = "Senden" | "Send";
    media_ptt_activity = "Sprachaktivierung" | "Voice activity";
    media_ptt_ptt = "Push-to-Talk" | "Push to talk";
    media_ptt_key = "Taste" | "Key";
    media_ptt_only = "Dieser Server erlaubt nur Push-to-Talk."
        | "This server only allows push-to-talk.";
    media_ptt_recording = "Taste drücken" | "Press a key";
    /// Prevents: speaking while nobody hears it.
    media_ptt_no_key_hint = "Ohne Taste bleibst du stumm." | "Without a key you stay muted.";
    media_ptt_release_delay = "Senden nach dem Loslassen" | "Keep sending after release";
    // Input sensitivity (GEL-27; web voiceSettings `gate.*`).
    media_gate_title = "Empfindlichkeit" | "Sensitivity";
    media_gate_auto = "Automatisch" | "Automatic";
    media_gate_own = "Eigene" | "Custom";
    media_gate_threshold = "Schwelle" | "Threshold";
    /// Prevents: a line above the voice, which mutes it.
    media_gate_threshold_hint = "Die Linie soll knapp unter deiner Stimme liegen." | "The line should lie just below your voice.";
    media_gate_open = "Wird gesendet" | "Sending";
    media_gate_closed = "Unter der Schwelle: Stille" | "Below the threshold: silence";
    media_gate_check = "Pegel prüfen" | "Check level";
    media_gate_stop_check = "Prüfen beenden" | "Stop checking";
    media_gate_check_failed = "Mikrofon nicht geprüft. Versuche es noch einmal." | "Microphone not checked. Try again.";
    /// The key's place in the Hyprland bind line: `bind = , <Taste>, …`.
    media_ptt_hyprland_key = "Taste" | "key";
    media_ptt_global_setting_up = "Die globale Taste wird eingerichtet …" | "Setting up the global key…";

    // Settings › Tastenkürzel (GEL-256): one row per call action.
    shortcuts_push_to_talk = "Push-to-Talk" | "Push to talk";
    shortcuts_mute = "Stummschalten" | "Mute";
    shortcuts_deafen = "Taub schalten" | "Deafen";
    shortcuts_camera = "Kamera" | "Camera";
    shortcuts_live = "Live gehen oder beenden" | "Go live or end Live";
    shortcuts_leave = "Anruf verlassen" | "Leave call";
    shortcuts_voice_input = "Push-to-Talk ein oder aus" | "Push to talk on or off";
    shortcuts_none = "Keine Taste" | "No key";
    shortcuts_move = "Verschieben" | "Move";
    shortcuts_in_call = "Im Anruf" | "In a call";
    shortcuts_all = "Alle Kürzel ansehen" | "See all shortcuts";
    shortcuts_window_only = "Nur im Fenster" | "Only in the window";
    shortcuts_refused_altgr = "Alt Gr geht nicht." | "Alt Gr does not work.";
    shortcuts_fixed_overview = "Tastenkürzel-Übersicht" | "Shortcut overview";
    shortcuts_fixed_text_size = "Textgröße" | "Text size";
    shortcuts_fixed_copy = "Kopieren" | "Copy";
    shortcuts_fixed_paste = "Einfügen" | "Paste";
    shortcuts_fixed_cut = "Ausschneiden" | "Cut";
    shortcuts_fixed_undo = "Rückgängig" | "Undo";
    shortcuts_fixed_back = "Zurück oder vor" | "Back or forward";

    // The desktop app's "App" area.
    app_updates_title = "Updates" | "Updates";
    app_help_title = "Hilfe" | "Help";
    app_support = "Angaben für den Support kopieren" | "Copy details for support";
    app_auto_check = "Automatisch nach Updates suchen" | "Check for updates automatically";
    /// Prevents: losing the call to a restart.
    app_restart_note = "Zum Installieren startet die App neu." | "The app restarts to install.";
    app_installing = "Wird installiert …" | "Installing…";
    app_check_updates = "Nach Updates suchen" | "Check for updates";
    app_checking_updates = "Suche läuft …" | "Checking…";
    app_close_to_tray = "Beim Schließen im Hintergrund weiterlaufen"
        | "Keep running in the background when closed";
    /// Prevents: looking for how to quit.
    app_close_to_tray_hint = "Beenden über das Symbol im Infobereich."
        | "Quit from the icon in the notification area.";
    // Start and drawing (GEL-253).
    app_autostart = "Mit dem System starten" | "Start with the system";
    app_autostart_switched_off = "Im Task-Manager unter Autostart-Apps ausgeschaltet."
        | "Turned off in Task Manager under Startup apps.";
    app_autostart_refused = "Das System verbietet den Autostart." | "The system forbids the autostart.";
    /// The Background portal's question (Flatpak).
    app_autostart_reason = "Gelabber startet mit dem System." | "Gelabber starts with the system.";
    app_start_hidden = "Im Hintergrund starten" | "Start in the background";
    app_wayland_tray = "Unter Wayland nicht möglich." | "Not possible on Wayland.";
    app_software_render = "Ohne Grafikkarte zeichnen" | "Draw without the graphics card";
    /// Prevents: turning it on without need.
    app_software_render_hint = "Hilft, wenn das Fenster schwarz bleibt oder flackert."
        | "Helps if the window stays black or flickers.";
    app_software_render_missing = "Es fehlt vulkan-swrast (Arch) oder ein ähnlicher Treiber."
        | "vulkan-swrast (Arch) or a similar driver is missing.";
    app_software_now_option = "Wegen --software-render gerade an."
        | "On right now because of --software-render.";
    app_software_now_fallback = "Grafikkarte beim Start ausgefallen, Fehler steht im Log."
        | "Graphics card failed at start, the log has the error.";
    app_log_title = "Log" | "Log";
    app_log_open = "Log-Ordner öffnen" | "Open log folder";
    app_log_verbose = "Ausführliches Log" | "Verbose log";
    /// Prevents: expecting it to stay on.
    app_log_verbose_hint = "Bis zum nächsten Start." | "Until the next start.";
    app_log_from_env = "Die Umgebungsvariable RUST_LOG bestimmt, was im Log steht."
        | "The environment variable RUST_LOG decides what the log holds.";
    app_setting_failed = "Nicht gespeichert. Versuche es noch einmal." | "Not saved. Try again.";

    // Über (GEL-197).
    about_app_title = "Diese App" | "This app";
    about_app_older = "Ältere Versionen" | "Older versions";
    about_app_copy_failed = "Nicht kopiert." | "Not copied.";
    // What changed for members in the latest versions (GEL-286).
    about_instance_address = "Adresse" | "Address";
    about_licences_title = "Lizenzen Dritter" | "Third-party licences";

    // Sicherheit → Anmeldung (#518): the password and one row per provider.
    security_sign_in_title = "Anmeldung" | "Sign-in";
    security_sign_in_load_failed = "Anmeldemethoden nicht geladen." | "Sign-in methods not loaded.";
    security_sign_in_password = "Passwort" | "Password";
    security_sign_in_password_none = "Noch keins gesetzt." | "None set yet.";
    security_sign_in_password_change = "Ändern" | "Change";
    security_sign_in_password_set = "Festlegen" | "Set";
    security_sign_in_password_set_title = "Passwort festlegen" | "Set a password";
    security_sign_in_password_set_submit = "Passwort festlegen" | "Set password";
    security_sign_in_password_setting = "Festlegen …" | "Setting…";
    security_sign_in_password_set_done = "Festgelegt. Andere Geräte sind abgemeldet."
        | "Set. Your other devices are signed out.";
    security_sign_in_provider_not_connected = "Nicht verbunden." | "Not connected.";
    security_sign_in_provider_connect = "Verbinden" | "Connect";
    /// Prevents: typing the password of the other account.
    security_sign_in_connect_lead = "Bestätige mit deinem Passwort."
        | "Confirm with your password.";
    security_sign_in_provider_disconnect = "Trennen" | "Disconnect";
    security_sign_in_provider_disconnect_needs_password =
        "Erst ein Passwort festlegen" | "Set a password first";
    security_sign_in_provider_disconnect_needs_password_or_passkey = "Erst Passwort oder Passkey hinzufügen" | "Add a password or passkey first";
    security_sign_in_provider_disconnecting = "Trennen …" | "Disconnecting…";
    security_sign_in_provider_disconnected = "Getrennt." | "Disconnected.";
    security_sign_in_disconnect_confirm_label = "Trennen" | "Disconnect";

    // Sicherheit → Anmeldung → Authenticator-App (`security.twoFactor.*`).
    security_two_factor = "Authenticator-App" | "Authenticator app";
    security_two_factor_off = "Fragt beim Anmelden zusätzlich nach einem Code."
        | "Also asks for a code when you sign in.";
    security_two_factor_set_up = "Einrichten" | "Set up";
    security_two_factor_new_codes = "Neue Codes" | "New codes";
    security_two_factor_turn_off = "Ausschalten" | "Turn off";
    security_two_factor_turned_off = "Ausgeschaltet." | "Turned off.";
    security_two_factor_set_up_title = "Authenticator-App einrichten" | "Set up authenticator app";
    /// Prevents: waiting for a code by text message.
    security_two_factor_set_up_lead = "Nimm eine App wie Aegis oder Google Authenticator." | "Use an app such as Aegis or Google Authenticator.";
    security_two_factor_set_up_next = "Weiter" | "Continue";
    security_two_factor_set_up_loading = "Wird geladen …" | "Loading…";
    security_two_factor_set_up_scan = "Scanne den Code oder gib den Schlüssel ein."
        | "Scan the code or enter the key.";
    security_two_factor_set_up_qr = "QR-Code für die Authenticator-App"
        | "QR code for the authenticator app";
    security_two_factor_set_up_secret = "Schlüssel" | "Key";
    security_two_factor_set_up_copy_secret = "Schlüssel kopieren" | "Copy key";
    security_two_factor_set_up_code = "Code aus der App" | "Code from the app";
    security_two_factor_set_up_submit = "Einrichten" | "Set up";
    security_two_factor_set_up_submitting = "Einrichten …" | "Setting up…";
    security_two_factor_code = "Code aus der Authenticator-App" | "Code from the authenticator app";
    /// Prevents: giving up without the phone.
    security_two_factor_code_hint = "Ohne die App geht auch ein Wiederherstellungscode."
        | "Without the app, a recovery code works too.";
    // "Gerät anmelden" under the signed-in devices (GEL-266): the code a new
    // device shows, what waits with it, and the approval.
    security_device_approve = "Gerät anmelden" | "Sign in a device";
    security_device_approve_row = "Neues Gerät" | "New device";
    security_device_approve_open = "Anmelden" | "Sign in";
    /// Prevents: typing the code of the authenticator app.
    security_device_approve_hint = "Gib den Code vom neuen Gerät ein."
        | "Enter the code from the new device.";
    security_device_approve_code = "Code des Geräts" | "Device code";
    security_device_approve_continue = "Weiter" | "Continue";
    security_device_approve_checking = "Prüfen …" | "Checking…";
    security_device_approve_question = "Dieses Gerät anmelden?" | "Sign in this device?";
    security_device_approve_warning = "Gib nie Codes ein, die dir jemand schickt." | "Never enter codes that someone sends you.";
    security_device_approve_submit = "Anmelden" | "Sign in";
    security_device_approve_submitting = "Anmelden …" | "Signing in…";
    security_device_approve_done = "Das Gerät ist angemeldet." | "The device is signed in.";
    security_two_factor_codes_title = "Wiederherstellungscodes" | "Recovery codes";
    /// Prevents: closing the dialog without the codes.
    security_two_factor_codes_lead = "Nur jetzt sichtbar. Jeder Code geht einmal." | "Visible only now. Each code works once.";
    security_two_factor_codes_download = "Herunterladen" | "Download";
    security_two_factor_codes_copy = "Kopieren" | "Copy";
    security_two_factor_codes_done = "Fertig" | "Done";
    security_two_factor_codes_file_name = "gelabber-wiederherstellungscodes"
        | "gelabber-recovery-codes";
    security_two_factor_new_codes_title = "Neue Wiederherstellungscodes" | "New recovery codes";
    /// Prevents: keeping the old printout.
    security_two_factor_new_codes_lead = "Die alten Codes gehen danach nicht mehr."
        | "The old codes stop working after that.";
    security_two_factor_new_codes_submit = "Codes erstellen" | "Create codes";
    security_two_factor_new_codes_submitting = "Codes werden erstellt …" | "Creating codes…";
    security_two_factor_turn_off_title = "Authenticator-App ausschalten" | "Turn off authenticator app";
    /// Prevents: taking it for a pause.
    security_two_factor_turn_off_lead = "Beim Anmelden reicht dann dein Passwort."
        | "Your password is then enough to sign in.";
    security_two_factor_turn_off_submitting = "Ausschalten …" | "Turning off…";

    // Sicherheit → Anmeldung → Passkeys (`security.passkeys.*`, GEL-262).
    // The app adds them in the browser, which asks the authenticator.
    security_passkeys = "Passkeys" | "Passkeys";
    /// Prevents: passing over a word nobody knows.
    security_passkeys_lead = "Anmelden ohne Passwort, etwa mit Fingerabdruck."
        | "Sign in without a password, for example with a fingerprint.";
    security_passkeys_add_in_browser = "Im Browser hinzufügen" | "Add in the browser";
    security_passkey_remove = "Entfernen" | "Remove";
    security_passkey_removing = "Entfernen …" | "Removing…";
    security_passkey_removed = "Entfernt." | "Removed.";

    /// Today's uploads against the daily limit (`uploadQuota.*`, GEL-227).
    upload_quota_title = "Hochgeladene Dateien" | "Uploaded files";
    upload_quota_kept = "Gelöschte Dateien zählen weiter mit." | "Deleted files still count.";
    upload_quota_load_failed = "Tageslimit nicht geladen." | "Daily limit not loaded.";
    media_ptt_press = "Taste drücken" | "Press a key";
}

/// The preferred codec is not one everyone in the call receives.
pub fn media_trouble_codec_not_possible(codec: &str) -> String {
    match get() {
        Locale::De => format!("{codec} geht in diesem Anruf nicht."),
        Locale::En => format!("{codec} does not work in this call."),
    }
}

/// "Früheres Bild {n} verwenden", an earlier picture's accessible name.
pub fn profile_recent_use(n: usize) -> String {
    match get() {
        Locale::De => format!("Früheres Bild {n} verwenden"),
        Locale::En => format!("Use earlier picture {n}"),
    }
}

/// "Früheres Bild {n} entfernen", its "Entfernen" button's accessible name.
pub fn profile_recent_remove(n: usize) -> String {
    match get() {
        Locale::De => format!("Früheres Bild {n} entfernen"),
        Locale::En => format!("Remove earlier picture {n}"),
    }
}

/// `uploadQuota.used`: today's uploads, the daily limit and the local clock
/// time it resets at.
pub fn upload_quota_used(used: &str, limit: &str, time: &str) -> String {
    match get() {
        Locale::De => format!("Heute {used} von {limit}, neu ab {time}"),
        Locale::En => format!("Today {used} of {limit}, resets at {time}"),
    }
}

/// `uploadQuota.unlimited`: today's uploads where the instance sets no
/// daily limit.
pub fn upload_quota_unlimited(used: &str) -> String {
    match get() {
        Locale::De => format!("Heute hochgeladen: {used}. Kein Tageslimit."),
        Locale::En => format!("Uploaded today: {used}. No daily limit."),
    }
}

/// Über → "Was ist neu": the title of one version's entry (GEL-286).
pub fn about_whats_new_version(version: &str) -> String {
    match get() {
        Locale::De => format!("Version {version}"),
        Locale::En => format!("Version {version}"),
    }
}

/// Under "Textgröße" while the window is too narrow for the chosen size
/// (GEL-259): both are step labels.
pub fn appearance_text_size_narrow(chosen: &str, drawn: &str) -> String {
    match get() {
        Locale::De => format!("Fenster zu schmal: {drawn} statt {chosen}."),
        Locale::En => format!("Window too narrow: {drawn} instead of {chosen}."),
    }
}

/// What screen readers hear after Strg+Plus, Strg+Minus or Strg+0 (GEL-259).
pub fn appearance_text_size_now(size: &str) -> String {
    match get() {
        Locale::De => format!("Textgröße: {size}"),
        Locale::En => format!("Text size: {size}"),
    }
}

/// `security.signIn.reauth`: sign in again through the provider.
pub fn security_sign_in_reauth(provider: &str) -> String {
    match get() {
        Locale::De => format!("Mit {provider} bestätigen"),
        Locale::En => format!("Confirm with {provider}"),
    }
}

/// `security.signIn.provider.connected`.
pub fn security_sign_in_provider_connected(email: &str) -> String {
    match get() {
        Locale::De => format!("Verbunden mit {email}"),
        Locale::En => format!("Connected to {email}"),
    }
}

/// `security.signIn.provider.justConnected`.
pub fn security_sign_in_provider_just_connected(provider: &str) -> String {
    match get() {
        Locale::De => format!("{provider} ist jetzt verbunden."),
        Locale::En => format!("{provider} is now connected."),
    }
}

/// When a passkey was used last, else since when it is there; the dates as
/// `formatDate` writes them.
/// Prevents: removing the passkey still in use.
pub fn security_passkey_hint(added: &str, last_used: Option<&str>) -> String {
    match (get(), last_used) {
        (Locale::De, Some(used)) => format!("Zuletzt verwendet am {used}"),
        (Locale::De, None) => format!("Hinzugefügt am {added}"),
        (Locale::En, Some(used)) => format!("Last used {used}"),
        (Locale::En, None) => format!("Added {added}"),
    }
}

/// `security.passkeys.removeConfirm`: the dialog's title.
pub fn security_passkey_remove_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Passkey „{name}“ entfernen?"),
        Locale::En => format!("Remove passkey “{name}”?"),
    }
}

/// `security.twoFactor.on`: the recovery codes left.
pub fn security_two_factor_on(count: u64) -> String {
    match get() {
        Locale::De => format!(
            "Noch {count} {}",
            plural(count, "Wiederherstellungscode", "Wiederherstellungscodes")
        ),
        Locale::En => format!("{count} recovery {} left", plural(count, "code", "codes")),
    }
}

/// `security.twoFactor.codes.fileTitle`: the first line of the saved codes.
pub fn security_two_factor_codes_file_title(email: &str) -> String {
    match get() {
        Locale::De => format!("Gelabber: Wiederherstellungscodes für {email}"),
        Locale::En => format!("Gelabber: recovery codes for {email}"),
    }
}

/// `security.signIn.connect.title`.
pub fn security_sign_in_connect_title(provider: &str) -> String {
    match get() {
        Locale::De => format!("{provider} verbinden"),
        Locale::En => format!("Connect {provider}"),
    }
}

/// `security.signIn.connect.submit`.
pub fn security_sign_in_connect_submit(provider: &str) -> String {
    match get() {
        Locale::De => format!("Weiter zu {provider}"),
        Locale::En => format!("Continue to {provider}"),
    }
}

/// `security.signIn.disconnect.confirmTitle`.
pub fn security_sign_in_disconnect_confirm_title(provider: &str) -> String {
    match get() {
        Locale::De => format!("{provider} trennen?"),
        Locale::En => format!("Disconnect {provider}?"),
    }
}

/// `security.signIn.disconnect.confirmMessage`.
pub fn security_sign_in_disconnect_confirm_message(provider: &str) -> String {
    match get() {
        Locale::De => format!("Du kannst {provider} später wieder verbinden."),
        Locale::En => format!("You can connect {provider} again later."),
    }
}

/// A level or threshold of the input sensitivity: "{db} dB".
pub fn media_gate_db(db: i64) -> String {
    format!("{db} dB")
}

/// "{percent} %" / "{percent}%".
pub fn percent(percent: i64) -> String {
    match get() {
        Locale::De => format!("{percent} %"),
        Locale::En => format!("{percent}%"),
    }
}

/// "{length} / {max} Zeichen".
pub fn card_bio_count(length: usize, max: usize) -> String {
    match get() {
        Locale::De => format!("{length} / {max} Zeichen"),
        Locale::En => format!("{length} / {max} characters"),
    }
}

// The key names (web voice pushToTalk.*) take the language: a name the
// recorder stored in either language is told from a typed character.

/// A key with a name of its own in `locale`: "Maustaste 4", "Maustaste 5",
/// "Leertaste"; `None` for any other code.
pub fn media_key_named(locale: Locale, code: &str) -> Option<&'static str> {
    Some(match (code, locale) {
        ("Mouse4", Locale::De) => "Maustaste 4",
        ("Mouse4", Locale::En) => "Mouse button 4",
        ("Mouse5", Locale::De) => "Maustaste 5",
        ("Mouse5", Locale::En) => "Mouse button 5",
        ("Space", Locale::De) => "Leertaste",
        ("Space", Locale::En) => "Space",
        _ => return None,
    })
}

/// A key on the left of the keyboard in `locale`: "{key} links".
pub fn media_key_left(locale: Locale, key: &str) -> String {
    match locale {
        Locale::De => format!("{key} links"),
        Locale::En => format!("Left {key}"),
    }
}

/// A key on the right of the keyboard in `locale`: "{key} rechts".
pub fn media_key_right(locale: Locale, key: &str) -> String {
    match locale {
        Locale::De => format!("{key} rechts"),
        Locale::En => format!("Right {key}"),
    }
}

/// Where Linux desktops take the key from, with the Hyprland line.
pub fn media_ptt_global_linux(bind: &str) -> String {
    match get() {
        Locale::De => {
            format!("KDE und GNOME fragen einmal nach. Hyprland: „{bind}“ in hyprland.conf.")
        }
        Locale::En => format!("KDE and GNOME ask once. Hyprland: “{bind}” in hyprland.conf."),
    }
}

/// The recorded key is one that cannot be assigned: "{key} lässt sich nicht belegen.".
pub fn shortcuts_refused_reserved(key: &str) -> String {
    match get() {
        Locale::De => format!("{key} lässt sich nicht belegen."),
        Locale::En => format!("{key} cannot be assigned."),
    }
}

/// The recorded keys do something fixed in Gelabber.
pub fn shortcuts_refused_fixed(keys: &str, function: &str) -> String {
    match get() {
        Locale::De => format!("{keys} gehört schon zu „{function}“."),
        Locale::En => format!("{keys} already does “{function}” in Gelabber."),
    }
}

/// The question before the keys move from another call action.
pub fn shortcuts_taken(keys: &str, action: &str) -> String {
    match get() {
        Locale::De => format!("{keys} gehört schon zu „{action}“. Hierher verschieben?"),
        Locale::En => format!("{keys} already belongs to “{action}”. Move it here?"),
    }
}

/// A key that types was recorded alone: what to hold with it.
pub fn shortcuts_refused_modifier(ctrl: &str, alt: &str, meta: &str) -> String {
    match get() {
        Locale::De => format!("Nimm {ctrl}, {alt} oder {meta} dazu."),
        Locale::En => format!("Add {ctrl}, {alt} or {meta}."),
    }
}

/// The small cross in the field with the keys of `action`.
pub fn shortcuts_clear(action: &str) -> String {
    match get() {
        Locale::De => format!("Taste für „{action}“ entfernen"),
        Locale::En => format!("Remove the key for “{action}”"),
    }
}

/// The key the desktop (Linux) reports for a global shortcut.
pub fn shortcuts_desktop_key(trigger: &str) -> String {
    match get() {
        Locale::De => format!("Der Desktop meldet: {trigger}"),
        Locale::En => format!("The desktop reports: {trigger}"),
    }
}

/// No global shortcuts here (no portal, hook refused), and why.
/// Prevents: expecting the keys to work in a game.
pub fn shortcuts_window_only_note(reason: &str) -> String {
    match get() {
        Locale::De => format!("Tastenkürzel wirken hier nur im Fenster: {reason}"),
        Locale::En => format!("Shortcuts only work in the window here: {reason}"),
    }
}

/// A saved application that is quiet now: "{name} (gerade still)".
pub fn media_live_sound_quiet(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} (gerade still)"),
        Locale::En => format!("{name} (quiet right now)"),
    }
}

/// The custom video limit's field holds no value it accepts: the range
/// (Mbit/s, without grouping, as the web's) and the limit that still
/// applies (`upload.customLimitError`).
pub fn media_upload_custom_limit_error(min: f64, max: f64, limit: &str) -> String {
    match get() {
        Locale::De => {
            let (min, max) = (
                min.to_string().replace('.', ","),
                max.to_string().replace('.', ","),
            );
            format!("{min} bis {max} Mbit/s. Bis dahin gilt {limit}.")
        }
        Locale::En => format!("{min} to {max} Mbit/s. Until then, {limit} applies."),
    }
}

/// "Sparmodus ({limit})".
pub fn media_upload_economy_limit(limit: &str) -> String {
    match get() {
        Locale::De => format!("Sparmodus ({limit})"),
        Locale::En => format!("Data saver ({limit})"),
    }
}

/// A bitrate in Mbit/s, with the language's decimal comma or point.
pub fn mbit(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded.fract() == 0.0 {
        format!("{} Mbit/s", rounded as i64)
    } else {
        let number = format!("{rounded:.1}");
        match get() {
            Locale::De => format!("{} Mbit/s", number.replace('.', ",")),
            Locale::En => format!("{number} Mbit/s"),
        }
    }
}

/// App › Start: the autostart entry could not be written or removed.
pub fn app_autostart_failed(detail: &str) -> String {
    match get() {
        Locale::De => format!("Autostart nicht geändert: {detail}"),
        Locale::En => format!("Autostart not changed: {detail}"),
    }
}
