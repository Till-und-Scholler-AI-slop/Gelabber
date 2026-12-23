//! Personal settings (web/src/i18n/catalogs/settings.ts): the settings
//! frame and its areas (Profil, Sicherheit, Darstellung, Audio,
//! Video, App). The Audio and Video areas keep the web's audio and video
//! settings wording (voiceSettings), as the desktop app words them: its
//! native core filters, not a browser. The desktop app's own area ("App":
//! updates and the window) is written in the same tone. Themes and
//! notifications have namespaces of their own.

use crate::{Locale, get, plural};

crate::strings! {
    title = "Einstellungen" | "Settings";
    close_label = "Einstellungen schließen" | "Close settings";

    group_account = "Konto" | "Account";
    group_app = "App" | "App";
    area_profile_label = "Profil" | "Profile";
    area_profile_description = "Name, Bild und Profilkarte: so sehen dich andere."
        | "Name, picture and profile card: how others see you.";
    area_security_label = "Sicherheit" | "Security";
    area_security_description = "Anmeldung, Geräte, Uploads und Kontodaten."
        | "Sign-in, devices, uploads and account data.";
    area_blocked_label = "Blockiert" | "Blocked";
    area_blocked_description = "Wen du blockierst." | "People you block.";
    area_appearance_label = "Darstellung" | "Appearance";
    area_appearance_description = "Sprache, Farbschema, Textgröße und Bewegung."
        | "Language, colour scheme, text size and motion.";
    area_chat_label = "Chat" | "Chat";
    area_chat_description = "Nachrichten schreiben und lesen." | "Writing and reading messages.";
    area_themes_label = "Themes" | "Themes";
    area_themes_description = "Farbpaletten und eigene Themes." | "Colour palettes and custom themes.";
    area_audio_label = "Audio" | "Audio";
    area_audio_description = "Mikrofon, Lautsprecher und Lautstärke."
        | "Microphone, speakers and volume.";
    area_video_label = "Video" | "Video";
    area_video_description = "Kamera, Live gehen und Bildqualität."
        | "Camera, Go Live and picture quality.";
    area_shortcuts_label = "Tastenkürzel" | "Shortcuts";
    area_shortcuts_description = "Tasten für Aktionen im Anruf." | "Keys for actions in a call.";
    area_notifications_label = "Benachrichtigungen" | "Notifications";
    area_notifications_description = "Hinweise auf neue Nachrichten." | "Alerts for new messages.";
    area_privacy_label = "Datenschutz" | "Privacy";
    area_privacy_description = "Wer dir Anfragen schicken darf, wer dein ganzes Profil sieht und welchen Domains du vertraust."
        | "Who may send you requests, who sees your full profile and which domains you trust.";
    area_advanced_label = "Erweitert" | "Advanced";
    area_advanced_description = "Konto-ID für Support-Anfragen." | "Account ID for support requests.";
    area_app_label = "App" | "App";
    /// The desktop app's "App" area: its updates, its window and its log.
    area_app_description_desktop = "Updates, Start, Fenster und Log dieser App."
        | "Updates, start, window and log of this app.";
    /// The desktop app's "App" area without updates.
    area_app_description_window = "Start, Fenster und Log dieser App."
        | "Start, window and log of this app.";
    /// The "App" area with updates outside the desktop app.
    area_app_description_updates = "Updates und Log dieser App." | "Updates and log of this app.";
    area_app_description_log = "Log dieser App." | "Log of this app.";
    area_about_label = "Über" | "About";
    area_about_description = "Version, Instanz und rechtliche Seiten."
        | "Version, instance and legal pages.";
    /// While the instance takes feedback (#542).
    area_feedback_label = "Feedback" | "Feedback";
    area_feedback_description = "Was du geschickt hast und die Antworten darauf."
        | "What you sent and the replies to it.";
    /// The nav row's accessible suffix while a reply is unread.
    area_feedback_unread = "neue Antwort" | "new reply";

    advanced_account_id = "Konto-ID" | "Account ID";
    advanced_account_id_hint = "Gib sie an, wenn du dich an den Support wendest."
        | "Include it when you contact support.";
    advanced_account_id_copy = "Konto-ID kopieren" | "Copy account ID";

    /// Who may send the account requests (GEL-320), kept in the account.
    privacy_requests_title = "Anfragen und Profil" | "Requests and profile";
    privacy_requests_messages = "Nachrichtenanfragen von Mitgliedern gemeinsamer Server"
        | "Message requests from members of shared servers";
    privacy_requests_messages_hint = "Aus: Nur Freunde können dir eine neue Direktnachricht schreiben. Bestehende Unterhaltungen und Anfragen bleiben."
        | "Off: only friends can start a new direct message with you. Existing conversations and requests stay.";
    privacy_requests_friends = "Freundschaftsanfragen von" | "Friend requests from";
    privacy_requests_friends_hint = "Wer dich bereits angefragt hat, kannst du immer zurück anfragen."
        | "You can always ask back someone who has already asked you.";
    privacy_requests_friends_everyone = "Allen" | "Everyone";
    privacy_requests_friends_servers = "Mitgliedern gemeinsamer Server" | "Members of shared servers";
    privacy_requests_friends_code = "Nur mit meinem Freundescode" | "Only with my friend code";
    privacy_requests_friends_none = "Niemandem" | "Nobody";
    /// Who sees the whole profile card (GEL-102).
    privacy_card_friends_only = "Vollständige Profilkarte nur Freunden zeigen"
        | "Show my full profile card only to friends";
    privacy_card_friends_only_hint = "Alle anderen sehen weiter deinen Namen, dein Bild, ob du online bist, deine Rollen und seit wann es dein Konto gibt. Status, Pronomen, „Über mich“, Banner, Akzentfarbe und gemeinsame Server und Freunde sehen sie nicht."
        | "Everyone else still sees your name, your picture, whether you are online, your roles and when your account was created. They do not see your status, pronouns, “About me”, banner, accent colour or the servers and friends you share.";
    privacy_requests_failed = "Die Einstellung konnte nicht gespeichert werden. Versuche es erneut."
        | "The setting could not be saved. Try again.";

    /// The domains whose links open without the question (GEL-161).
    privacy_trusted_title = "Vertrauenswürdige Domains" | "Trusted domains";
    privacy_trusted_hint = "Links zu diesen Domains öffnen sich ohne Rückfrage."
        | "Links to these domains open without asking.";
    privacy_trusted_empty = "Noch keine. Im Dialog vor einem Link kannst du einer Domain vertrauen."
        | "None yet. You can trust a domain in the dialog before a link opens.";

    appearance_color_scheme = "Farbschema" | "Colour scheme";
    appearance_mode_light = "Hell" | "Light";
    appearance_mode_dark = "Dunkel" | "Dark";
    appearance_mode_system = "System" | "System";
    appearance_mode_system_hint = "Folgt dem Gerät" | "Follows your device";
    appearance_retry_apply = "Erneut anwenden" | "Apply again";
    appearance_more_themes = "Weitere Themes" | "More themes";
    appearance_view = "Ansicht" | "View";
    appearance_text_size = "Textgröße" | "Text size";
    appearance_text_size_hint = "Gilt für die ganze Oberfläche." | "Applies to the whole interface.";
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
    appearance_message_display_cozy_hint = "Mit Avatar, Name und Zeit über dem Text."
        | "With the avatar, and the name and time above the text.";
    appearance_message_display_compact = "Kompakt" | "Compact";
    appearance_message_display_compact_hint = "Zeit, Name und Text in einer Zeile, ohne Avatare."
        | "Time, name and text on one line, without avatars.";
    appearance_message_scale = "Textgröße der Nachrichten" | "Message text size";
    appearance_message_scale_hint = "Gilt nur für den Text der Nachrichten, zusätzlich zur Textgröße der Oberfläche."
        | "Applies only to the text of messages, on top of the interface’s text size.";
    appearance_scale_87 = "87,5 %" | "87.5%";
    appearance_density = "Dichte" | "Density";
    appearance_density_hint = "Zeilenhöhe und Abstände der Server-, Kanal- und Mitgliederliste. „Kompakt“ macht auch Sprachkanäle enger."
        | "Row height and spacing of the server, channel and member lists. “Compact” also tightens voice channels.";
    appearance_density_compact = "Kompakt" | "Compact";
    appearance_density_comfortable = "Komfortabel" | "Comfortable";
    appearance_density_spacious = "Geräumig" | "Spacious";
    appearance_participant_names = "Teilnehmernamen immer anzeigen" | "Always show participant names";
    appearance_participant_names_hint = "Sonst zeigt die Kanalliste ab 9 Personen in einem Sprachkanal nur ihre Avatare."
        | "Otherwise the channel list shows only avatars once a voice channel has 9 people.";
    appearance_saturation = "Farbsättigung" | "Colour saturation";
    appearance_saturation_hint = "Macht die Farben jedes Themes blasser, auch die für Online, Warnungen, Fehler, Live und Rollen."
        | "Makes the colours of every theme paler, including those for online, warnings, errors, Live and roles.";
    appearance_saturation_s100 = "100 %" | "100%";
    appearance_saturation_s75 = "75 %" | "75%";
    appearance_saturation_s50 = "50 %" | "50%";
    appearance_saturation_s0 = "0 % (Graustufen)" | "0% (greyscale)";
    appearance_reduced_motion = "Bewegung reduzieren" | "Reduce motion";
    appearance_motion_system = "Dem System folgen" | "Follow system";
    appearance_motion_reduce = "Reduzieren" | "Reduce";
    appearance_motion_full = "Nicht reduzieren" | "Don’t reduce";
    appearance_motion_system_hint = "Animationen richten sich nach der Einstellung deines Geräts."
        | "Animations follow your device’s setting.";
    appearance_motion_system_unknown_hint = "Gelabber kann die Einstellung deines Geräts hier nicht lesen, deshalb laufen Animationen."
        | "Gelabber can’t read your device’s setting here, so animations play.";
    appearance_motion_reduce_hint = "Animationen stehen still, auch wenn dein Gerät sie erlaubt."
        | "Animations stay still, even if your device allows them.";
    appearance_motion_full_hint = "Animationen laufen, auch wenn dein Gerät sie reduziert."
        | "Animations play, even if your device reduces them.";
    appearance_messages = "Nachrichten" | "Messages";
    appearance_autoplay_gifs = "GIFs automatisch abspielen" | "Play GIFs automatically";
    appearance_autoplay_gifs_hint = "Wenn aus, spielen GIFs und animierte Bilder erst, wenn du auf sie zeigst oder sie startest."
        | "When off, GIFs and animated images play only when you point at them or start them.";
    appearance_link_previews = "Link-Vorschauen anzeigen" | "Show link previews";
    appearance_link_previews_hint = "Wenn aus, siehst du nur den Link." | "When off, you see only the link.";
    appearance_show_reactions = "Reaktionen anzeigen" | "Show reactions";
    appearance_show_reactions_hint = "Wenn aus, siehst du unter Nachrichten keine Reaktionen, auch deine eigenen nicht. Reagieren kannst du weiterhin."
        | "When off, you see no reactions under messages, not even your own. You can still react.";
    appearance_app_icon = "App-Symbol" | "App icon";
    appearance_app_icon_amber = "Bernstein" | "Amber";
    appearance_app_icon_light = "Hell" | "Light";
    appearance_app_icon_dark = "Dunkel" | "Dark";
    appearance_app_icon_hint = "Gilt für das Logo beim Start und beim Anmelden und, wo das System es zulässt, für das Fenster und den Infobereich."
        | "Applies to the logo at the start and on the sign-in pages and, where the system allows it, to the window and the tray.";
    appearance_dm_preview = "Nachrichtenvorschau in der DM-Liste" | "Message preview in the DM list";
    appearance_dm_preview_hint = "Ohne sie zeigt die Liste unter dem Namen den Status der Person."
        | "Without it the list shows the person’s status under their name.";

    chat_writing = "Beim Schreiben" | "While writing";
    chat_emoticons = "Emoticons wie :) in Emojis umwandeln" | "Convert emoticons like :) to emoji";
    chat_emoticons_hint = "Beim Senden, für :) :D ;) :( und <3." | "When sending, for :) :D ;) :( and <3.";
    chat_typing_style = "Meine Tippanzeige" | "My typing indicator";
    chat_typing_style_dots = "Punkte" | "Dots";
    chat_typing_style_pulse = "Pulsieren" | "Pulse";
    chat_typing_style_still = "Stehende Punkte" | "Still dots";
    chat_typing_style_hint = "So sehen andere, dass du schreibst." | "How others see that you are typing.";
    chat_spoilers = "Spoiler anzeigen" | "Show spoilers";
    chat_spoilers_click = "Beim Anklicken" | "On click";
    chat_spoilers_moderated = "Auf Servern, die ich moderiere" | "On servers I moderate";
    chat_spoilers_always = "Immer" | "Always";
    chat_spoilers_hint = "Du moderierst einen Server, wenn du dort Nachrichten anderer löschen darfst."
        | "You moderate a server if you can delete other people’s messages there.";

    profile_upload = "Bild hochladen" | "Upload picture";
    profile_uploading = "Lädt hoch…" | "Uploading…";
    profile_removing = "Entfernt…" | "Removing…";
    profile_pick_label = "Avatar-Bild auswählen" | "Choose avatar picture";
    /// Beside the picture's and the banner's upload buttons: a file dropped
    /// on the page uploads too (GEL-326).
    profile_drop_hint = "oder Bild hierher ziehen" | "or drop an image here";
    profile_name = "Name" | "Name";
    profile_username_hint = "Andere finden dich damit. Du kannst ihn zweimal in 7 Tagen ändern. Der alte bleibt 30 Tage für dich reserviert."
        | "Others find you by it. You can change it twice in 7 days. The old one stays reserved for you for 30 days.";
    profile_avatar_url = "Avatar-URL" | "Avatar URL";
    profile_avatar_url_uploaded = "Hochgeladenes Bild" | "Uploaded picture";
    profile_avatar_url_replaces_upload = "Eine URL hier ersetzt das hochgeladene Bild."
        | "A URL here replaces the uploaded picture.";
    profile_avatar_url_hint = "Wird bei jedem Aufruf von der fremden Seite geladen."
        | "Loaded from the other site every time it is shown.";
    profile_saving = "Speichern…" | "Saving…";
    profile_picture = "Profilbild" | "Profile picture";
    profile_picture_saved = "Profilbild gespeichert." | "Profile picture saved.";
    /// The earlier uploads under the picture (GEL-332).
    profile_recent = "Frühere Bilder" | "Earlier pictures";
    profile_recent_hint = "Nur du siehst diese Bilder." | "Only you can see these pictures.";
    profile_recent_not_removed = "Bild nicht entfernt." | "Picture not removed.";
    /// The avatar URL field's placeholder.
    profile_avatar_url_placeholder = "https://…" | "https://…";
    /// A picked or dropped picture that is too large (web auth avatarImage).
    image_too_large = "Das Bild ist zu groß (höchstens 20 MB)." | "The image is too large (at most 20 MB).";
    /// A picture the desktop app cannot read (web auth avatarImage, with
    /// Gelabber reading it instead of a browser).
    image_unreadable = "Dieses Bild kann Gelabber nicht lesen. PNG, JPEG, WebP oder GIF gehen."
        | "Gelabber can’t read this image. PNG, JPEG, WebP or GIF work.";
    /// An animated GIF or WebP picked as the avatar (GEL-330): within the
    /// server's limits it uploads as it is, outside them its first frame
    /// can be cropped instead.
    animated_avatar_title = "Animiertes Bild" | "Animated picture";
    animated_avatar_fits = "Animierte Bilder werden nicht zugeschnitten, sondern so verwendet, wie sie sind. Deshalb müssen sie quadratisch sein."
        | "Animated pictures are not cropped but used as they are, so they must be square.";
    animated_avatar_upload = "Hochladen" | "Upload";
    animated_avatar_outside = "Dieses animierte Bild passt nicht. Animierte Bilder müssen quadratisch sein und dürfen höchstens 512 × 512 Pixel, 2 MB und 200 Einzelbilder haben. Du kannst stattdessen das erste Bild verwenden und zuschneiden."
        | "This animated picture doesn’t fit. Animated pictures must be square and at most 512 × 512 pixels, 2 MB and 200 frames. You can use its first frame instead and crop it.";
    animated_avatar_first_frame = "Erstes Bild verwenden" | "Use first frame";

    /// Split with [`crate::pieces`]; `{email}` is filled in afterwards.
    security_signed_in_as = "Angemeldet als <b>{email}</b>" | "Signed in as <b>{email}</b>";
    security_current_password = "Aktuelles Passwort" | "Current password";
    security_new_password = "Neues Passwort" | "New password";
    security_new_password_hint = "Andere Geräte werden dabei abgemeldet."
        | "This signs out your other devices.";
    security_change = "Passwort ändern" | "Change password";
    security_changing = "Ändern…" | "Changing…";
    security_changed = "Geändert. Andere Geräte sind abgemeldet."
        | "Changed. Your other devices are signed out.";
    /// `security.email.*` (GEL-273): the address stays masked until
    /// "Anzeigen".
    security_email_show = "Anzeigen" | "Show";
    security_email_hide = "Verbergen" | "Hide";
    security_email_change = "E-Mail ändern" | "Change email";
    security_email_title = "E-Mail-Adresse ändern" | "Change email address";
    security_email_new = "Neue E-Mail-Adresse" | "New email address";
    security_email_lead_mail = "An die neue Adresse geht ein Link. Erst wenn du ihn öffnest, ändert sich deine Adresse."
        | "We send a link to the new address. Your address changes only once you open it.";
    security_email_send_link = "Link senden" | "Send link";
    /// Without account mail, over the new address in full before it is sent.
    security_email_check_lead = "Dieser Server verschickt keine E-Mails, die neue Adresse wird also nicht bestätigt. Stimmt sie?"
        | "This server sends no email, so the new address is not confirmed. Is it right?";
    security_email_submit = "Adresse ändern" | "Change address";
    /// Split with [`crate::pieces`]; `{email}` is filled in afterwards.
    security_email_sent = "Wir haben einen Link an <b>{email}</b> geschickt. Er gilt 24 Stunden. Bis du ihn öffnest, bleibt deine bisherige Adresse."
        | "We sent a link to <b>{email}</b>. It is valid for 24 hours. Until you open it, your current address stays.";
    /// Split with [`crate::pieces`]; `{email}` is filled in afterwards.
    security_email_changed = "Deine E-Mail-Adresse ist jetzt <b>{email}</b>."
        | "Your email address is now <b>{email}</b>.";

    card_discard_title = "Ungespeicherte Änderungen verwerfen?" | "Discard unsaved changes?";
    card_discard_message = "Deine Änderungen am Profil gehen verloren."
        | "Your changes to the profile will be lost.";
    card_discard = "Verwerfen" | "Discard";
    card_banner = "Banner" | "Banner";
    card_banner_upload = "Bannerbild hochladen" | "Upload banner image";
    card_banner_remove = "Bannerbild entfernen" | "Remove banner image";
    card_banner_saved = "Banner gespeichert." | "Banner saved.";
    card_banner_pick_label = "Bannerbild auswählen" | "Choose banner image";
    card_banner_hint = "Wird auf 3 : 1 zugeschnitten und sofort gespeichert."
        | "Cropped to 3 : 1 and saved straight away.";
    card_banner_color = "Bannerfarbe" | "Banner colour";
    card_banner_color_reset_label = "Bannerfarbe zurücksetzen" | "Reset banner colour";
    card_accent_color = "Akzentfarbe" | "Accent colour";
    card_accent_color_reset_label = "Akzentfarbe zurücksetzen" | "Reset accent colour";
    card_color_unset = "Standard" | "Default";
    card_decoration = "Avatar-Rahmen" | "Avatar frame";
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
    card_effect_hint = "Läuft einmal, wenn jemand dein Profil öffnet."
        | "Plays once when someone opens your profile.";
    card_frame = "Kartenrahmen" | "Card frame";
    card_frame_none = "Keiner" | "None";
    card_frame_line = "Linie" | "Line";
    card_frame_double = "Doppellinie" | "Double line";
    card_frame_gradient = "Verlauf" | "Gradient";
    card_tint = "Karte einfärben" | "Colour my card";
    card_tint_hint = "Mischt deine Akzentfarbe in Hintergrund und Rand."
        | "Mixes your accent colour into background and border.";
    card_tint_no_accent = "Wirkt erst, wenn du oben eine Akzentfarbe gewählt hast."
        | "Has no effect until you choose an accent colour above.";
    /// How one's name is drawn (GEL-82).
    card_name_font = "Schrift des Namens" | "Name font";
    card_name_font_standard = "Standard" | "Standard";
    card_name_font_italic = "Kursiv" | "Italic";
    card_name_font_bold = "Kräftig" | "Bold";
    card_name_font_light = "Leicht" | "Light";
    card_name_color = "Farbe des Namens" | "Name colour";
    card_name_color_none = "Keine" | "None";
    card_name_color_hint = "Auf Servern gilt die Farbe deiner höchsten Rolle."
        | "On servers, the colour of your highest role applies.";
    card_name_preview = "Vorschau" | "Preview";
    /// The server tag after the account's name (GEL-98).
    card_tag_title = "Server-Tag" | "Server tag";
    card_tag_label = "Tag hinter deinem Namen" | "Tag after your name";
    card_tag_hint = "Es steht in Nachrichten, in der Mitgliederliste und in deinem Profil. Alle, die deinen Namen dort sehen, sehen damit auch, dass du zu diesem Server gehörst."
        | "It shows in messages, in the member list and on your profile. Everyone who sees your name there also sees that you belong to this server.";
    card_tag_none = "Kein Tag" | "No tag";
    card_tag_hidden = "Zurzeit nicht sichtbar" | "Not visible at the moment";
    card_tag_hidden_hint = "Der Server deines Tags steht gerade nicht im Verzeichnis oder hat kein Tag mehr. Das Tag erscheint wieder, sobald sich das ändert."
        | "The server of your tag is not in the directory at the moment or no longer has a tag. Your tag shows again once that changes.";
    card_tag_failed = "Die Auswahl konnte nicht gespeichert werden." | "The choice couldn’t be saved.";
    card_pronouns = "Pronomen" | "Pronouns";
    card_pronouns_placeholder = "z. B. sie/ihr" | "e.g. she/her";
    card_status = "Statustext" | "Status text";
    card_status_hint = "Steht in der Mitgliederliste unter deinem Namen."
        | "Shown under your name in the member list.";
    card_bio = "Über mich" | "About me";
    card_unsaved = "Ungespeicherte Änderungen" | "Unsaved changes";

    // Audio and video (web voiceSettings), as the desktop app words them.
    media_input_title = "Eingabe" | "Input";
    media_input_microphone = "Mikrofon" | "Microphone";
    media_input_test_microphone = "Mikrofon testen" | "Test microphone";
    media_input_gain = "Mikrofonverstärkung" | "Microphone gain";
    media_input_gain_hint = "100 % fügt keine Verstärkung hinzu." | "100% adds no gain.";
    media_input_filter = "Rauschfilter" | "Noise filter";
    media_output_title = "Ausgabe" | "Output";
    media_output_speaker = "Lautsprecher" | "Speaker";
    media_output_calls = "Anrufe" | "Calls";
    media_output_calls_hint = "Über 100 % wird der Ton digital verstärkt."
        | "Above 100%, sound is boosted digitally.";
    media_output_live_sound = "Live-Ton" | "Live audio";
    media_output_live_sound_hint = "Der Ton von Lives hat eine eigene Lautstärke. Taub schaltet auch diesen Ton aus."
        | "Live audio has its own volume. Deafen turns it off too.";
    media_output_mute_live_sound = "Live-Ton stummschalten" | "Mute Live audio";
    media_output_ducking = "Live-Ton absenken, wenn jemand spricht"
        | "Lower Live audio when someone speaks";
    media_output_ducking_hint = "Lives werden leiser, solange du jemanden im Anruf sprechen hörst. Stimmen und Signaltöne bleiben gleich laut."
        | "Lives get quieter while you hear someone speak in the call. Voices and call sounds stay as loud as they are.";
    media_output_ducking_light = "Leicht" | "Light";
    media_output_ducking_medium = "Mittel" | "Medium";
    media_output_ducking_strong = "Stark" | "Strong";
    media_output_ducking_own = "Auch wenn du selbst sprichst" | "Also when you speak yourself";
    media_output_programs = "Andere Programme leiser stellen, wenn jemand spricht"
        | "Turn other programs down when someone speaks";
    media_output_programs_hint = "Spiele, Musik und andere Programme werden leiser, solange du jemanden im Anruf sprechen hörst. Danach sind sie wieder so laut wie vorher. Ein Programm, dessen Ton du in deinem Live zeigst, bleibt gleich laut."
        | "Games, music and other programs get quieter while you hear someone speak in the call. Afterwards they are as loud as before. A program whose sound is in your Live keeps its volume.";
    media_output_programs_missing = "Nicht verfügbar. Unter Linux muss dafür PipeWire laufen."
        | "Not available. On Linux, PipeWire has to be running for this.";
    media_output_spatial = "Räumlicher Klang" | "Spatial audio";
    media_output_spatial_hint = "Jede Stimme kommt etwas von links oder rechts, passend zu ihrem Platz auf der Bühne. Mit einem Mono-Gerät hörst du keinen Unterschied."
        | "Each voice comes slightly from the left or right, matching its place on the stage. On a mono device you hear no difference.";
    media_output_live_float = "Live auf anderen Seiten" | "Live on other pages";
    media_output_live_float_hint = "Ein Live, dem du zuschaust, bleibt in einer Ecke sichtbar, während du woanders liest und schreibst."
        | "A Live you watch stays in view in a corner while you read and write elsewhere.";
    media_output_call_sounds = "Signaltöne" | "Call sounds";
    media_output_call_sounds_hint = "Unten wählst du, welche Töne du im Anruf hörst."
        | "Choose below which sounds you hear in a call.";
    media_output_call_sound_volume = "Lautstärke der Signaltöne" | "Call sound volume";
    media_output_call_sound_volume_hint = "Nutzt die Wiedergabelautstärke. Signaltöne spielen auf dem gewählten Ausgabegerät."
        | "Uses the playback volume. Call sounds play on the chosen output device.";
    /// The link to Settings › Notifications under the call sounds (GEL-247).
    media_output_message_sound_link = "Der Ton für Nachrichten steht unter Benachrichtigungen"
        | "Message sound is under Notifications";
    media_advanced_title = "Echo und WebRTC-Filter" | "Echo and WebRTC filters";
    media_advanced_subtitle = "Für Musik oder Lautsprecher" | "For music or speakers";
    media_advanced_echo = "Echo" | "Echo";
    media_advanced_echo_hint = "Echo-Unterdrückung (AEC). Bei Lautsprechern empfohlen. Für Musik mit Kopfhörern kannst du sie ausschalten."
        | "Echo cancellation (AEC). Recommended with speakers. For music on headphones, you can turn it off.";
    media_advanced_system_echo = "Echo-Unterdrückung für den ganzen Systemton"
        | "Echo cancellation for all system sound";
    media_advanced_system_echo_hint = "Die Echo-Unterdrückung kennt dann alles, was aus dem Lautsprecher kommt, auch Spiele und Musik. Dieser Ton wird nur dafür benutzt und nicht gesendet oder gespeichert."
        | "Echo cancellation then knows everything your speaker plays, games and music too. This sound is only used for that and is not sent or saved.";
    media_advanced_system_echo_failed = "Der Systemton lässt sich gerade nicht lesen. Die Echo-Unterdrückung kennt deshalb nur den Ton von Gelabber."
        | "System sound can’t be read right now, so echo cancellation only knows Gelabber’s own sound.";
    media_advanced_raw = "System-Tonverarbeitung umgehen" | "Bypass system audio processing";
    media_advanced_raw_hint = "Das Mikrofon kommt ohne die Filter von Windows und vom Hersteller an. Auch deren Rauschunterdrückung fällt dann weg."
        | "Your microphone arrives without the filters of Windows and the manufacturer. Their noise suppression is gone too.";
    media_advanced_raw_missing = "Für dieses Mikrofon nicht verfügbar." | "Not available for this microphone.";
    media_advanced_noise = "Rauschunterdrückung" | "Noise suppression";
    media_advanced_noise_hint = "Rauschunterdrückung von WebRTC." | "WebRTC’s noise suppression.";
    media_advanced_auto_gain = "Auto-Gain" | "Auto gain";
    media_advanced_auto_gain_hint = "Auto-Gain von WebRTC. Gleicht leise und laute Mikrofone auf einen hörbaren Pegel an."
        | "WebRTC’s auto gain. Brings quiet and loud microphones to an audible level.";
    media_camera_title = "Kamera" | "Camera";
    media_camera_device = "Gerät" | "Device";
    media_camera_preview = "Vorschau" | "Preview";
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
    media_camera_background_hint = "Die anderen sehen nur das fertige Bild. Berechnet wird es auf deinem Gerät."
        | "The others only see the finished picture. Your device does the work.";
    /// The device setting that has the camera button show the own picture
    /// first.
    media_camera_ask_first = "Vorschau vor dem Einschalten"
        | "Preview before turning on";
    media_camera_ask_first_hint = "Die Kamerataste zeigt dir zuerst dein Bild. Die anderen sehen es erst, wenn du bestätigst."
        | "The camera button shows you your picture first. The others see it only once you confirm.";
    media_quality_label = "Qualität" | "Quality";
    media_quality_resolution = "Auflösung" | "Resolution";
    media_quality_resolution_auto = "Auto (bis 1080p)" | "Auto (up to 1080p)";
    media_quality_frame_rate = "Bildrate" | "Frame rate";
    media_quality_frame_rate_auto = "Auto (bis 30 FPS)" | "Auto (up to 30 FPS)";
    media_quality_auto = "Automatisch" | "Automatic";
    media_live_title = "Live" | "Live";
    media_live_quality_hint = "Höhere Werte brauchen mehr Rechenleistung und Upload. Die erreichbare Qualität hängt von Quelle, Gerät und Verbindung ab."
        | "Higher values need more processing power and upload. The quality you get depends on source, device and connection.";
    media_live_quality_waits = "Gilt ab dem nächsten Live." | "Applies from your next Live.";
    media_live_auto_watch = "Neue Lives automatisch ansehen" | "Watch new Lives automatically";
    media_live_auto_watch_hint = "Startet im Anruf jemand ein Live, siehst du es sofort, höchstens vier zugleich. Laufende Lives und der Ton bleiben, wie sie sind."
        | "When someone in the call starts a Live, you see it at once, four at most. Lives already running and the sound stay as they are.";
    media_live_keep_sharp = "Text scharf halten" | "Keep text sharp";
    media_live_keep_sharp_on = "Bei schwacher Verbindung sinkt zuerst die Bildrate, die Auflösung bleibt. Gut für Office und Terminal. Gilt sofort, auch im laufenden Live."
        | "On a weak connection the frame rate drops first and the resolution stays. Good for office work and terminals. Applies at once, also during a Live.";
    media_live_keep_sharp_off = "Bei schwacher Verbindung sinkt zuerst die Auflösung, das Bild bleibt flüssig. Gut für Spiele und Videos. Gilt sofort, auch im laufenden Live."
        | "On a weak connection the resolution drops first and motion stays smooth. Good for games and videos. Applies at once, also during a Live.";
    media_live_share_sound = "Ton mitsenden" | "Share sound";
    media_live_share_sound_hint = "Gilt auch während du live bist. Mitgesendet wird der Ton anderer Anwendungen, nie dein Mikrofon oder der Ton des Anrufs. Der Live-Ton wird als Stereo-Musik übertragen, ohne Mikrofonfilter."
        | "Applies while you are live too. It shares the sound of other applications, never your microphone or the call’s sound. Live audio is sent as stereo music, without microphone filters.";
    media_live_sound_from = "Ton von" | "Sound from";
    media_live_sound_all_apps = "Alle Anwendungen außer Gelabber" | "All applications except Gelabber";
    media_upload_title = "Upload" | "Upload";
    media_upload_no_limit_badge = "ohne Limit" | "no limit";
    media_upload_economy = "Sparmodus" | "Data saver";
    media_upload_video_limit = "Video-Limit" | "Video limit";
    media_upload_no_limit = "Ohne Limit" | "No limit";
    media_upload_custom_limit = "Eigenes Limit" | "Custom limit";
    media_upload_custom_limit_unit = "Mbit/s für alle Videos zusammen" | "Mbit/s for all videos combined";
    media_upload_custom_limit_label = "Eigenes gemeinsames Video-Limit (Mbit/s)" | "Custom combined video limit (Mbit/s)";
    media_upload_limit_hint = "Die Desktop-App passt die tatsächliche Bitrate an die Verbindung an. Das Limit ist eine Obergrenze, keine feste Datenrate."
        | "The desktop app adapts the actual bitrate to the connection. The limit is a cap, not a fixed rate.";
    media_apply_note = "Änderungen gelten beim nächsten Start und werden, soweit unterstützt, auch auf laufende Streams angewendet."
        | "Changes apply from the next start and, where supported, to running streams too.";
    media_trouble_title = "Fehlerbehebung" | "Troubleshooting";
    media_trouble_software = "Video nur in Software kodieren" | "Encode video in software only";
    media_trouble_software_hint = "Nutzt die Hardware-Encoder nicht. Das kostet mehr Rechenleistung. Gilt ab der nächsten Kamera oder dem nächsten Live."
        | "Does not use the hardware encoders. This takes more computing power. Applies from the next camera or Live.";
    media_trouble_codec = "Bevorzugter Codec" | "Preferred codec";
    media_trouble_codec_auto = "Automatisch" | "Automatic";
    media_trouble_codec_hint = "Gilt ab der nächsten Kamera oder dem nächsten Live. Können nicht alle im Anruf den Codec empfangen, wählt Gelabber automatisch."
        | "Applies from the next camera or Live. If not everyone in the call can receive the codec, Gelabber chooses automatically.";
    media_trouble_settings = "Einstellungen" | "Settings";
    media_trouble_reset = "Auf Standard zurücksetzen" | "Reset to defaults";
    media_trouble_reset_hint = "Setzt die Audio- und Videoeinstellungen dieses Geräts zurück. Deine gewählten Geräte, der Hintergrund deiner Kamera, Push-to-Talk und die Lautstärken einzelner Personen bleiben."
        | "Resets the audio and video settings of this device. Your chosen devices, camera background, push-to-talk and the volumes of individual people stay.";
    media_trouble_reset_title = "Audio und Video zurücksetzen?" | "Reset audio and video?";
    media_trouble_reset_confirm = "Zurücksetzen" | "Reset";
    media_trouble_reset_done = "Audio- und Videoeinstellungen zurückgesetzt."
        | "Audio and video settings reset.";
    media_mode_enhanced = "Standard" | "Standard";
    media_mode_enhanced_hint = "Lokale Rauschunterdrückung (RNNoise)" | "Local noise suppression (RNNoise)";
    media_mode_strong = "Stark" | "Strong";
    media_mode_strong_hint = "Entfernt mehr Tippen und Klicken (DeepFilterNet3). Braucht mehr Rechenleistung, 10 ms mehr Verzögerung; Standard als Ersatz"
        | "Removes more typing and clicks (DeepFilterNet3). Needs more processing power, 10 ms more delay; Standard as a fallback";
    media_mode_browser = "WebRTC-Filter" | "WebRTC filters";
    media_mode_browser_hint = "Rauschunterdrückung und Auto-Gain von WebRTC"
        | "WebRTC’s noise suppression and auto gain";
    media_mode_original = "Aus (Original / Musik)" | "Off (original / music)";
    media_mode_original_hint = "Stereo sofern unterstützt, ohne Rauschfilter, Auto-Gain oder Sprechpausen-Erkennung"
        | "Stereo where supported, without noise filter, auto gain or silence detection";
    media_ptt_send = "Senden" | "Send";
    media_ptt_activity = "Sprachaktivierung" | "Voice activity";
    media_ptt_activity_hint = "Das Mikrofon sendet, sobald du sprichst."
        | "Your microphone sends as soon as you speak.";
    media_ptt_ptt = "Push-to-Talk" | "Push to talk";
    media_ptt_ptt_hint = "Das Mikrofon sendet nur, solange du die Taste hältst."
        | "Your microphone sends only while you hold the key.";
    media_ptt_only = "In diesem Server gilt nur Push-to-Talk. Deine Wahl gilt wieder in Servern, die Sprachaktivierung erlauben."
        | "Only push-to-talk works in this server. Your choice applies again in servers that allow voice activity.";
    media_ptt_recording = "Taste oder Maustaste drücken … (Esc bricht ab)"
        | "Press a key or mouse button… (Esc cancels)";
    media_ptt_no_key_hint = "Ohne Taste bleibt dein Mikrofon in Anrufen stumm."
        | "Without a key, your microphone stays muted in calls.";
    media_ptt_release_delay = "Nachlaufzeit" | "Release delay";
    media_ptt_release_delay_hint = "So lange sendet das Mikrofon nach dem Loslassen weiter."
        | "How long your microphone keeps sending after you let go.";
    // Input sensitivity (GEL-27; web voiceSettings `gate.*`).
    media_gate_title = "Eingabeempfindlichkeit" | "Input sensitivity";
    media_gate_auto_hint = "Automatisch: Gelabber misst das Rauschen in deinem Raum und sendet nur, wenn du sprichst."
        | "Automatic: Gelabber measures the noise in your room and only sends while you speak.";
    media_gate_threshold = "Schwelle" | "Threshold";
    media_gate_threshold_hint = "Unter dieser Schwelle sendet dein Mikrofon Stille. Sprich und tippe: Beim Sprechen sollte der Balken über die Linie gehen, beim Tippen nicht."
        | "Below this threshold your microphone sends silence. Speak and type: the bar should cross the line when you speak, not when you type.";
    media_gate_open = "Über der Schwelle: wird gesendet" | "Above the threshold: sending";
    media_gate_closed = "Unter der Schwelle: Stille" | "Below the threshold: silence";
    media_gate_idle = "Den Pegel siehst du während eines Anrufs oder hier mit „Pegel prüfen“."
        | "You see the level in a call, or here with “Check level”.";
    media_gate_check = "Pegel prüfen" | "Check level";
    media_gate_stop_check = "Prüfen beenden" | "Stop checking";
    media_gate_check_failed = "Das Mikrofon lässt sich gerade nicht prüfen."
        | "The microphone cannot be checked right now.";
    media_gate_ptt_off = "Bei Push-to-Talk entscheidet die Taste. Die Schwelle ist dann aus."
        | "With push to talk, the key decides. The threshold is off then.";
    media_gate_original_off = "Ohne Rauschfilter („Aus“) bleibt das Mikrofon unverarbeitet. Die Schwelle ist dann aus."
        | "With the noise filter off the microphone stays unprocessed. The threshold is off then.";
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
    shortcuts_voice_input = "Sprachübertragung wechseln" | "Switch voice input";
    shortcuts_assign = "Belegen" | "Assign";
    shortcuts_clear = "Leeren" | "Clear";
    shortcuts_none = "Keine Taste" | "No key";
    shortcuts_move = "Verschieben" | "Move";
    shortcuts_intro = "Die Tasten wirken nur während eines Anrufs. Was du selbst belegst, wirkt auch, wenn ein anderes Programm vorne ist."
        | "The keys only work during a call. Keys you assign yourself also work while another program is in front.";
    shortcuts_window_only = "Nur im Fenster" | "Only in the window";
    shortcuts_everywhere = "Überall, auch in anderen Programmen"
        | "Everywhere, also in other programs";
    shortcuts_refused_altgr = "Kombinationen mit Alt Gr schreiben Zeichen und lassen sich nicht belegen."
        | "Combinations with AltGr type characters and cannot be assigned.";
    shortcuts_refused_modifier = "Nimm Strg, Alt oder Super dazu oder eine Taste, die nichts schreibt (F1 bis F24, Maustaste 4 oder 5). Sonst löst schon das Schreiben einer Nachricht sie aus."
        | "Add Ctrl, Alt or Super, or use a key that types nothing (F1 to F24, mouse button 4 or 5). Otherwise writing a message would trigger it.";
    shortcuts_fixed_overview = "Tastenkürzel-Übersicht" | "Shortcut overview";
    shortcuts_fixed_text_size = "Textgröße" | "Text size";
    shortcuts_fixed_copy = "Kopieren" | "Copy";
    shortcuts_fixed_paste = "Einfügen" | "Paste";
    shortcuts_fixed_cut = "Ausschneiden" | "Cut";
    shortcuts_fixed_undo = "Rückgängig" | "Undo";
    shortcuts_fixed_back = "Zurück oder vor" | "Back or forward";
    /// Audio's way to the push-to-talk key, which moved to Tastenkürzel.
    shortcuts_audio_link = "Die Taste für Push-to-Talk legst du unter Tastenkürzel fest"
        | "You set the push-to-talk key under Shortcuts";

    // The desktop app's "App" area.
    app_updates_title = "Updates" | "Updates";
    app_auto_check = "Beim Start und alle 6 Stunden nach Updates suchen"
        | "Check for updates at start and every 6 hours";
    app_restart_note = "Zum Installieren startet die App neu." | "The app restarts to install.";
    app_installing = "Wird installiert…" | "Installing…";
    app_check_updates = "Nach Updates suchen" | "Check for updates";
    app_checking_updates = "Suche läuft…" | "Checking…";
    app_window_title = "Fenster" | "Window";
    app_close_to_tray = "Fenster schließen minimiert in den Infobereich"
        | "Closing the window minimises it to the notification area";
    app_close_to_tray_hint = "Ein laufender Anruf geht weiter. Beenden über das Symbol im Infobereich."
        | "A running call goes on. Quit from the icon in the notification area.";
    // Start and drawing (GEL-253).
    app_start_title = "Start" | "Start";
    app_autostart = "Mit dem System starten" | "Start with the system";
    app_autostart_hint_linux = "Die Arbeitsumgebung muss Autostart-Einträge unterstützen."
        | "The desktop must support autostart entries.";
    app_autostart_switched_off = "Im Task-Manager unter Autostart-Apps ausgeschaltet. Dort lässt es sich wieder einschalten."
        | "Switched off in Task Manager under Startup apps. Switch it on again there.";
    app_autostart_refused = "Das System lässt die App nicht mit dem System starten."
        | "The system does not let the app start with it.";
    /// The Background portal's question (Flatpak).
    app_autostart_reason = "Gelabber startet mit dem System, auf Wunsch im Hintergrund."
        | "Gelabber starts with the system, in the background if you like.";
    app_start_hidden = "Im Hintergrund starten" | "Start in the background";
    app_start_hidden_hint = "Nur das Symbol im Infobereich erscheint. „Gelabber öffnen“ dort öffnet das Fenster."
        | "Only the icon in the notification area appears. “Open Gelabber” there opens the window.";
    app_wayland_tray = "Unter Wayland kann die App ihr Fenster nicht im Infobereich verstecken und wieder öffnen. Deshalb gibt es hier weder Schließen in den Infobereich noch den Start im Hintergrund; Schließen beendet die App."
        | "On Wayland the app cannot hide its window in the notification area and open it again. So there is neither closing to the notification area nor starting in the background here; closing quits the app.";
    app_software_render = "Ohne Grafikkarte zeichnen" | "Draw without the graphics card";
    app_software_render_hint = "Gilt ab dem nächsten Start. Hilft, wenn das Fenster schwarz bleibt oder flackert; große Fenster werden langsamer."
        | "Applies from the next start. Helps when the window stays black or flickers; large windows get slower.";
    app_software_render_missing = "Dafür fehlt ein Software-Treiber für Vulkan, unter Arch das Paket vulkan-swrast."
        | "This needs a software Vulkan driver, on Arch the package vulkan-swrast.";
    app_software_now_setting = "Die App zeichnet gerade ohne Grafikkarte."
        | "The app is drawing without the graphics card.";
    app_software_now_option = "Die App zeichnet gerade ohne Grafikkarte, weil sie mit --software-render gestartet wurde."
        | "The app is drawing without the graphics card because it was started with --software-render.";
    app_software_now_fallback = "Die App zeichnet gerade ohne Grafikkarte, weil die Grafikkarte beim Start nicht ging. Das Log nennt den Fehler."
        | "The app is drawing without the graphics card because the graphics card failed at start. The log names the error.";
    app_log_title = "Log" | "Log";
    app_log_open = "Log-Ordner öffnen" | "Open log folder";
    app_log_verbose = "Ausführliches Log" | "Verbose log";
    app_log_verbose_hint = "Schreibt mehr Einzelheiten ins Log, bis zum nächsten Start der App."
        | "Writes more details to the log until the app starts again.";
    app_log_from_env = "Die Umgebungsvariable RUST_LOG bestimmt, was im Log steht."
        | "The environment variable RUST_LOG decides what the log holds.";
    app_setting_failed = "Die Einstellung konnte nicht gespeichert werden."
        | "The setting could not be saved.";

    // Über (GEL-197).
    about_app_title = "Diese App" | "This app";
    about_app_version = "Version" | "Version";
    about_app_platform = "Plattform" | "Platform";
    about_app_desktop = "Desktop" | "Desktop";
    about_app_channel = "Updates" | "Updates";
    about_app_channel_setup = "In der App (Windows-Installer)" | "In the app (Windows installer)";
    about_app_channel_pacman = "pacman (Paket gelabber-desktop)" | "pacman (package gelabber-desktop)";
    about_app_channel_flatpak = "Softwareverwaltung (Flatpak)" | "Software centre (Flatpak)";
    about_app_channel_manual = "Manuell (Release-Seite)" | "Manual (release page)";
    about_app_copy = "Version kopieren" | "Copy version";
    about_app_copy_failed = "Kopieren nicht möglich." | "Could not copy.";
    about_app_release_notes = "Versionshinweise" | "Release notes";
    // What changed for members in the latest versions (GEL-286).
    about_whats_new_title = "Was ist neu" | "What’s new";
    about_instance_title = "Instanz" | "Instance";
    about_instance_address = "Adresse" | "Address";
    about_legal_none = "Diese Instanz hat kein Impressum, keine Datenschutzerklärung und keine Nutzungsbedingungen veröffentlicht."
        | "This instance has published no imprint, privacy policy or terms.";
    about_licences_title = "Lizenzen Dritter" | "Third-party licences";
    about_licences_hint = "Die Lizenzhinweise dieser Version (THIRD-PARTY-NOTICES.txt) auf GitHub."
        | "This version's notices (THIRD-PARTY-NOTICES.txt) on GitHub.";
    about_licences_open = "Öffnen" | "Open";

    // Sicherheit → Anmeldung (#518): the password and one row per provider.
    security_sign_in_title = "Anmeldung" | "Sign-in";
    security_sign_in_load_failed = "Deine Anmeldemethoden konnten nicht geladen werden."
        | "Your sign-in methods could not be loaded.";
    security_sign_in_password = "Passwort" | "Password";
    security_sign_in_password_hint = "Zum Anmelden mit deiner E-Mail-Adresse."
        | "For signing in with your email address.";
    security_sign_in_password_unset = "Noch keins gesetzt." | "None set yet.";
    security_sign_in_password_change = "Ändern" | "Change";
    security_sign_in_password_set = "Festlegen" | "Set";
    security_sign_in_password_set_title = "Passwort festlegen" | "Set a password";
    security_sign_in_password_set_submit = "Passwort festlegen" | "Set password";
    security_sign_in_password_setting = "Festlegen…" | "Setting…";
    security_sign_in_password_set_done = "Festgelegt. Andere Geräte sind abgemeldet."
        | "Set. Your other devices are signed out.";
    security_sign_in_provider_not_connected = "Nicht verbunden." | "Not connected.";
    security_sign_in_provider_connect = "Verbinden" | "Connect";
    security_sign_in_provider_disconnect = "Trennen" | "Disconnect";
    security_sign_in_provider_disconnect_needs_password =
        "Erst ein Passwort festlegen" | "Set a password first";
    security_sign_in_provider_disconnect_needs_password_or_passkey =
        "Erst ein Passwort festlegen oder einen Passkey hinzufügen"
        | "Set a password or add a passkey first";
    security_sign_in_provider_disconnecting = "Trennen…" | "Disconnecting…";
    security_sign_in_provider_disconnected = "Getrennt." | "Disconnected.";
    security_sign_in_disconnect_confirm_label = "Trennen" | "Disconnect";

    // Sicherheit → Anmeldung → Authenticator-App (`security.twoFactor.*`).
    security_two_factor = "Authenticator-App" | "Authenticator app";
    security_two_factor_off = "Beim Anmelden wird dann zusätzlich ein Code aus einer App abgefragt."
        | "Signing in then also asks for a code from an app.";
    security_two_factor_set_up = "Einrichten" | "Set up";
    security_two_factor_new_codes = "Neue Codes" | "New codes";
    security_two_factor_turn_off = "Abschalten" | "Turn off";
    security_two_factor_turned_off = "Abgeschaltet." | "Turned off.";
    security_two_factor_set_up_title = "Authenticator-App einrichten" | "Set up authenticator app";
    security_two_factor_set_up_lead = "Du brauchst eine Authenticator-App auf deinem Handy, zum Beispiel Aegis oder Google Authenticator."
        | "You need an authenticator app on your phone, such as Aegis or Google Authenticator.";
    security_two_factor_set_up_next = "Weiter" | "Continue";
    security_two_factor_set_up_loading = "Lädt…" | "Loading…";
    security_two_factor_set_up_scan = "Scanne den QR-Code mit der App oder gib dort den Schlüssel ein."
        | "Scan the QR code with the app or enter the key there.";
    security_two_factor_set_up_qr = "QR-Code für die Authenticator-App"
        | "QR code for the authenticator app";
    security_two_factor_set_up_secret = "Schlüssel" | "Key";
    security_two_factor_set_up_copy_secret = "Schlüssel kopieren" | "Copy key";
    security_two_factor_set_up_code = "Code aus der App" | "Code from the app";
    security_two_factor_set_up_submit = "Einrichten" | "Set up";
    security_two_factor_set_up_submitting = "Einrichten…" | "Setting up…";
    security_two_factor_code = "Code aus der Authenticator-App" | "Code from the authenticator app";
    security_two_factor_code_hint = "Ohne die App geht auch ein Wiederherstellungscode."
        | "Without the app, a recovery code works too.";
    // "Gerät anmelden" under the signed-in devices (GEL-266): the code a new
    // device shows, what waits with it, and the approval.
    security_device_approve = "Gerät anmelden" | "Sign in a device";
    security_device_approve_hint = "Ein neues Gerät zeigt dir einen Code. Gib ihn hier ein, um es mit deinem Konto anzumelden."
        | "A new device shows you a code. Enter it here to sign it in to your account.";
    security_device_approve_code = "Code des Geräts" | "Device code";
    security_device_approve_code_hint = "Zum Beispiel ABCD-2345." | "For example ABCD-2345.";
    security_device_approve_continue = "Weiter" | "Continue";
    security_device_approve_checking = "Prüfen…" | "Checking…";
    security_device_approve_question = "Dieses Gerät anmelden?" | "Sign in this device?";
    security_device_approve_warning = "Bestätige nur Geräte, die du gerade selbst benutzt. Bestätige nie einen Code, den dir jemand geschickt hat."
        | "Only approve devices you are using right now. Never approve a code someone else sent you.";
    security_device_approve_submit = "Anmelden" | "Sign in";
    security_device_approve_submitting = "Anmelden…" | "Signing in…";
    security_device_approve_done = "Das Gerät ist angemeldet." | "The device is signed in.";
    security_two_factor_codes_title = "Wiederherstellungscodes" | "Recovery codes";
    security_two_factor_codes_lead = "Wenn du nicht an die App kommst, meldest du dich mit einem dieser Codes an. Jeder geht einmal. Speichere sie jetzt, du siehst sie nur hier."
        | "If you cannot get to the app, sign in with one of these codes. Each works once. Save them now, you only see them here.";
    security_two_factor_codes_download = "Herunterladen" | "Download";
    security_two_factor_codes_copy = "Kopieren" | "Copy";
    security_two_factor_codes_done = "Fertig" | "Done";
    security_two_factor_codes_file_name = "gelabber-wiederherstellungscodes"
        | "gelabber-recovery-codes";
    security_two_factor_new_codes_title = "Neue Wiederherstellungscodes" | "New recovery codes";
    security_two_factor_new_codes_lead = "Du bekommst zehn neue Codes. Die alten gehen danach nicht mehr."
        | "You get ten new codes. The old ones stop working.";
    security_two_factor_new_codes_submit = "Codes erstellen" | "Create codes";
    security_two_factor_new_codes_submitting = "Codes werden erstellt…" | "Creating codes…";
    security_two_factor_turn_off_title = "Authenticator-App abschalten"
        | "Turn off authenticator app";
    security_two_factor_turn_off_lead = "Beim Anmelden wird dann kein Code mehr abgefragt. Deine Wiederherstellungscodes gehen danach nicht mehr."
        | "Signing in then no longer asks for a code. Your recovery codes stop working.";
    security_two_factor_turn_off_submitting = "Abschalten…" | "Turning off…";

    // Sicherheit → Anmeldung → Passkeys (`security.passkeys.*`, GEL-262).
    // The app adds them in the browser, which asks the authenticator.
    security_passkeys = "Passkeys" | "Passkeys";
    security_passkeys_lead = "Melde dich mit Fingerabdruck, Gesicht, Bildschirmsperre oder einem Sicherheitsschlüssel an, ohne Passwort."
        | "Sign in with your fingerprint, face, screen lock or a security key, without a password.";
    security_passkeys_add_in_browser = "Im Browser hinzufügen" | "Add in the browser";
    security_passkey_remove = "Entfernen" | "Remove";
    security_passkey_removing = "Entfernen…" | "Removing…";
    security_passkey_removed = "Entfernt." | "Removed.";
    security_passkey_remove_lead = "Mit diesem Passkey kannst du dich danach nicht mehr anmelden."
        | "You can no longer sign in with it.";

    /// Today's uploads against the daily limit (`uploadQuota.*`, GEL-227).
    upload_quota_title = "Uploads" | "Uploads";
    upload_quota_kept = "Gelöschte Dateien geben das Kontingent nicht wieder frei."
        | "Deleting files does not free up the quota.";
    upload_quota_load_failed = "Die heutigen Uploads konnten nicht geladen werden."
        | "Couldn't load today's uploads.";
}

/// The preferred codec is not one everyone in the call receives.
pub fn media_trouble_codec_not_possible(codec: &str) -> String {
    match get() {
        Locale::De => format!(
            "{codec} ist in diesem Anruf nicht möglich. Gelabber wählt den Codec automatisch."
        ),
        Locale::En => format!(
            "{codec} is not possible in this call. Gelabber chooses the codec automatically."
        ),
    }
}

/// `uploadQuota.used`: today's uploads, the daily limit and the local clock
/// time it resets at.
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

pub fn upload_quota_used(used: &str, limit: &str, time: &str) -> String {
    match get() {
        Locale::De => {
            format!("Heute hochgeladen: {used} von {limit}, wird um {time} zurückgesetzt")
        }
        Locale::En => format!("Uploaded today: {used} of {limit}, resets at {time}"),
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
        Locale::De => {
            format!("Dieses Fenster ist zu schmal für {chosen}. Bis es breiter ist, gilt {drawn}.")
        }
        Locale::En => {
            format!("This window is too narrow for {chosen}. Until it is wider, {drawn} is used.")
        }
    }
}

/// What screen readers hear after Strg+Plus, Strg+Minus or Strg+0 (GEL-259).
pub fn appearance_text_size_now(size: &str) -> String {
    match get() {
        Locale::De => format!("Textgröße: {size}"),
        Locale::En => format!("Text size: {size}"),
    }
}

/// `security.signIn.password.none`.
pub fn security_sign_in_password_none(provider: &str) -> String {
    match get() {
        Locale::De => format!("Noch keins gesetzt. Du meldest dich mit {provider} an."),
        Locale::En => format!("None set yet. You sign in with {provider}."),
    }
}

/// `security.signIn.reauth`: sign in again through the provider.
pub fn security_sign_in_reauth(provider: &str) -> String {
    match get() {
        Locale::De => format!("Mit {provider} bestätigen"),
        Locale::En => format!("Confirm with {provider}"),
    }
}

/// `security.signIn.provider.connected`, `date` as `formatDate` writes it.
pub fn security_sign_in_provider_connected(email: &str, date: &str) -> String {
    match get() {
        Locale::De => format!(
            "Verbunden mit {email} seit {date}. Trennen geht nur, solange du dich noch anders anmelden kannst."
        ),
        Locale::En => format!(
            "Connected to {email} since {date}. You can only disconnect while you can still sign in another way."
        ),
    }
}

/// `security.signIn.provider.justConnected`.
pub fn security_sign_in_provider_just_connected(provider: &str) -> String {
    match get() {
        Locale::De => format!("{provider} ist jetzt verbunden."),
        Locale::En => format!("{provider} is now connected."),
    }
}

/// `security.passkeys.added` and `.lastUsed`, the dates as `formatDate`
/// writes them.
pub fn security_passkey_hint(added: &str, last_used: Option<&str>) -> String {
    match (get(), last_used) {
        (Locale::De, Some(used)) => {
            format!("Hinzugefügt am {added}. Zuletzt verwendet am {used}.")
        }
        (Locale::De, None) => format!("Hinzugefügt am {added}. Noch nicht verwendet."),
        (Locale::En, Some(used)) => format!("Added {added}. Last used {used}."),
        (Locale::En, None) => format!("Added {added}. Not used yet."),
    }
}

/// `security.passkeys.removeConfirm`: the dialog's title.
pub fn security_passkey_remove_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Passkey „{name}“ entfernen?"),
        Locale::En => format!("Remove passkey “{name}”?"),
    }
}

/// `security.twoFactor.on`: since when, and the recovery codes left.
pub fn security_two_factor_on(date: &str, count: u64) -> String {
    match get() {
        Locale::De => format!(
            "Eingerichtet am {date}. Noch {count} {}.",
            plural(count, "Wiederherstellungscode", "Wiederherstellungscodes")
        ),
        Locale::En => format!(
            "Set up on {date}. {count} recovery {} left.",
            plural(count, "code", "codes")
        ),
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

/// `security.signIn.connect.lead`.
pub fn security_sign_in_connect_lead(provider: &str) -> String {
    match get() {
        Locale::De => {
            format!("Bestätige mit deinem Passwort. Danach geht es weiter zu {provider}.")
        }
        Locale::En => format!("Confirm with your password. Then you continue to {provider}."),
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
        Locale::De => format!(
            "Du meldest dich dann nicht mehr mit {provider} an. Verbinden kannst du es jederzeit wieder."
        ),
        Locale::En => format!(
            "You will no longer sign in with {provider}. You can connect it again at any time."
        ),
    }
}

/// A level or threshold of the input sensitivity: "{db} dB".
pub fn media_gate_db(db: i64) -> String {
    format!("{db} dB")
}

/// The automatic threshold as it stands: "automatisch {db} dB".
pub fn media_gate_auto_at(db: i64) -> String {
    match get() {
        Locale::De => format!("automatisch {db} dB"),
        Locale::En => format!("automatic {db} dB"),
    }
}

/// "{percent} %" / "{percent}%".
pub fn percent(percent: i64) -> String {
    match get() {
        Locale::De => format!("{percent} %"),
        Locale::En => format!("{percent}%"),
    }
}

/// "Gerade aktiv: {name}."
pub fn appearance_active_theme(name: &str) -> String {
    match get() {
        Locale::De => format!("Gerade aktiv: {name}."),
        Locale::En => format!("Active now: {name}."),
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
        Locale::De => format!(
            "Unter Linux bestimmt der Desktop die Taste: KDE und GNOME fragen beim ersten Mal nach, unter Hyprland gehört „{bind}“ in die hyprland.conf."
        ),
        Locale::En => format!(
            "On Linux, the desktop decides the key: KDE and GNOME ask the first time; on Hyprland, “{bind}” goes into hyprland.conf."
        ),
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
        Locale::De => format!("{keys} gehört in Gelabber schon zu „{function}“."),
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

/// The key the desktop (Linux) reports for a global shortcut.
pub fn shortcuts_desktop_key(trigger: &str) -> String {
    match get() {
        Locale::De => format!("Der Desktop meldet: {trigger}"),
        Locale::En => format!("The desktop reports: {trigger}"),
    }
}

/// No global shortcuts here (no portal, hook refused), and why.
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
            format!("Erlaubt sind {min} bis {max} Mbit/s. Bis dahin gilt weiter {limit}.")
        }
        Locale::En => format!("Enter {min} to {max} Mbit/s. Until then, {limit} still applies."),
    }
}

/// The data saver's explicit limits, with the video limit.
pub fn media_upload_economy_on(video: &str) -> String {
    match get() {
        Locale::De => format!(
            "Ausdrückliche Obergrenzen: Sprache 64 kbit/s, Live-Ton 128 kbit/s, Video gemeinsam {video}."
        ),
        Locale::En => format!(
            "Explicit limits: voice 64 kbit/s, Live audio 128 kbit/s, video {video} combined."
        ),
    }
}

/// What the data saver would do while it is off.
pub fn media_upload_economy_off(video: &str) -> String {
    match get() {
        Locale::De => format!(
            "Für wenig Upload: Sprache 64 kbit/s, Live-Ton 128 kbit/s, Video gemeinsam {video}."
        ),
        Locale::En => {
            format!(
                "For low upload: voice 64 kbit/s, Live audio 128 kbit/s, video {video} combined."
            )
        }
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
        Locale::De => format!("Der Autostart-Eintrag ließ sich nicht ändern: {detail}"),
        Locale::En => format!("The autostart entry could not be changed: {detail}"),
    }
}
