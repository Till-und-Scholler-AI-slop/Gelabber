//! Server settings (web/src/i18n/catalogs/serverSettings.ts): name and
//! picture, roles, invites, members, bans, leaving and
//! deleting. The invite dialog the settings open and the member actions
//! keep the web's wording from its servers and members catalogs.

use crate::{Locale, get, plural};

crate::strings! {
    title = "Servereinstellungen" | "Server settings";
    load_failed = "Die Servereinstellungen konnten nicht geladen werden."
        | "The server settings couldn’t be loaded.";
    nav_label = "Abschnitte" | "Sections";

    // The section anchors; the ids stay German.
    section_general = "Allgemein" | "General";
    section_emoji = "Emoji" | "Emoji";
    section_roles = "Rollen" | "Roles";
    section_bots = "Bots" | "Bots";
    section_invites = "Einladungen" | "Invites";
    section_members = "Mitglieder" | "Members";
    section_bans = "Sperren" | "Bans";
    section_danger = "Gefahrenzone" | "Danger zone";

    general_hint = "Bild und Banner gelten sofort, Namen, Beschreibung und Willkommenstext übernimmst du mit Speichern."
        | "The picture and banner apply at once; the name, description and welcome text apply when you save.";
    general_name_label = "Servername" | "Server name";
    general_description_hint = "Wer einen Einladungslink hat, sieht die Beschreibung auch ohne Konto."
        | "Anyone with an invite link sees the description, even without an account.";
    general_saving = "Speichert…" | "Saving…";
    general_unchanged = "Keine Änderungen." | "No changes.";
    general_reset = "Zurücksetzen" | "Reset";
    /// The server's default notification level (GEL-203); its two choices
    /// are the notification dialog's level names.
    general_notify_label = "Standard-Benachrichtigungen" | "Default notifications";
    general_notify_hint = "Für Mitglieder ohne eigene Einstellung für diesen Server: Push, Zähler und Hinweise folgen dieser Stufe."
        | "For members without their own setting for this server: push, badges and pop-ups follow this level.";
    adult_label = "18+-Server" | "18+ server";
    adult_hint = "Vor dem ersten Öffnen bestätigt jeder, 18 oder älter zu sein. Der Server steht nicht im Verzeichnis."
        | "Before they open it for the first time, everyone confirms they are 18 or older. The server is not in the directory.";
    /// The accent colour the server suggests (GEL-232).
    accent_label = "Server-Akzentfarbe" | "Server accent colour";
    accent_hint = "Ersetzt auf diesem Server die Akzentfarbe im Theme der Mitglieder. Jeder kann das für sich unter Einstellungen → Themes ausschalten."
        | "Replaces the accent colour of members’ themes in this server. Everyone can turn that off for themselves under Settings → Themes.";
    accent_none = "Der Server hat keine eigene Farbe." | "The server has no colour of its own.";
    accent_remove = "Farbe entfernen" | "Remove colour";
    afk_channel_label = "AFK-Kanal" | "AFK channel";
    afk_channel_hint = "Wer in einem anderen Sprachkanal so lange nichts eingibt und nicht spricht, wird hierher verschoben. In diesem Kanal kann niemand sprechen."
        | "Anyone in another voice channel who doesn’t type, click or speak for this long is moved here. Nobody can speak in this channel.";
    afk_none = "Keiner" | "None";
    afk_hidden = "Ein Kanal, den du nicht siehst" | "A channel you can’t see";
    afk_time_label = "Zeit bis AFK" | "Time until AFK";
    /// The text on top of the overview (GEL-156).
    welcome_text_label = "Willkommenstext" | "Welcome text";
    welcome_text_hint = "Steht für alle Mitglieder oben in der Übersicht. Formatierung, Links, #Kanäle und Emoji gehen wie in Nachrichten."
        | "Shown to every member at the top of the overview. Formatting, links, #channels and emoji work as in messages.";
    /// Of the welcome text and the rules.
    server_text_preview = "Vorschau" | "Preview";
    /// "Regeln" (GEL-160): the text, whether members have to accept it, and
    /// for the owner "Alle erneut fragen".
    rules_hint = "Alle Mitglieder finden sie in der Übersicht und im Servermenü."
        | "Every member finds them on the overview and in the server menu.";
    rules_text_hint = "Formatierung, Links, #Kanäle und Emoji gehen wie in Nachrichten. Leer hat der Server keine Regeln."
        | "Formatting, links, #channels and emoji work as in messages. Left empty, the server has no rules.";
    rules_required_label = "Mitglieder müssen die Regeln akzeptieren" | "Members must accept the rules";
    rules_required_hint = "Neue Mitglieder können erst danach schreiben, reagieren und Sprachkanälen beitreten. Wer schon Mitglied ist, wird nicht gefragt."
        | "Only then can new members write, react and join voice channels. Whoever is a member already is not asked.";
    rules_ask_again = "Alle erneut fragen" | "Ask everyone again";
    rules_ask_again_title = "Alle erneut fragen?" | "Ask everyone again?";
    rules_ask_again_message = "Jedes Mitglied außer dir muss die Regeln akzeptieren, bevor es wieder schreibt, reagiert oder einem Sprachkanal beitritt. Laufende Anrufe gehen weiter."
        | "Every member but you has to accept the rules before they write, react or join a voice channel again. Running calls go on.";
    rules_asked_again = "Alle werden gefragt." | "Everyone will be asked.";
    /// The lines that say who joined (GEL-138).
    welcome_label = "Willkommensnachrichten" | "Welcome messages";
    welcome_hint = "Tritt jemand bei, steht das als Zeile im gewählten Textkanal. Benachrichtigt wird niemand."
        | "When someone joins, a line in the chosen text channel says so. Nobody is notified.";
    welcome_no_channel = "Dafür braucht der Server einen Textkanal."
        | "The server needs a text channel for this.";
    welcome_channel_label = "Kanal für Willkommensnachrichten" | "Channel for welcome messages";
    welcome_limited = "Dieser Kanal ist auf Rollen beschränkt: Neue Mitglieder sehen die Zeile nicht."
        | "This channel is limited to roles: new members can’t see the line.";
    icon_upload = "Bild hochladen" | "Upload picture";
    icon_uploading = "Lädt hoch…" | "Uploading…";
    icon_removing = "Entfernt…" | "Removing…";
    icon_pick_label = "Serverbild auswählen" | "Choose server picture";
    banner_label = "Banner" | "Banner";
    banner_upload = "Banner hochladen" | "Upload banner";
    banner_pick_label = "Banner auswählen" | "Choose banner";
    banner_hint = "Wird auf 3 : 1 zugeschnitten. Wer einen Einladungslink hat, sieht das Banner auch ohne Konto."
        | "Cropped to 3 : 1. Anyone with an invite link sees the banner, even without an account.";

    // Bots (GEL-292).
    bots_hint = "Ein Bot ist ein Konto für ein Programm. Es liest und schreibt auf diesem Server, soweit seine Rollen es erlauben."
        | "A bot is an account for a program. It reads and writes on this server as far as its roles allow.";
    bots_docs = "Anleitung für Programme" | "Guide for programs";
    bots_loading = "Bots werden geladen…" | "Loading bots…";
    bots_load_failed = "Bots nicht geladen." | "Bots not loaded.";
    bots_empty = "Dieser Server hat noch keine Bots." | "This server has no bots yet.";
    /// At ten, the most a server may have.
    bots_full = "Dieser Server hat schon 10 Bots. Lösche zuerst einen."
        | "This server already has 10 bots. Delete one first.";
    bots_create = "Bot erstellen" | "Create bot";
    bots_creating = "Wird erstellt…" | "Creating…";
    bots_name_label = "Name" | "Name";
    bots_unused = "Token noch nicht benutzt" | "Token not used yet";
    bots_edit = "Bot bearbeiten" | "Edit bot";
    bots_picture_upload = "Bild hochladen" | "Upload picture";
    bots_picture_pick = "Bild für den Bot auswählen" | "Choose a picture for the bot";
    bots_token_message = "Das bisherige Token gilt sofort nicht mehr. Das Programm verbindet sich erst wieder mit dem neuen."
        | "The current token stops working at once. The program connects again only with the new one.";
    bots_token_confirm = "Neues Token" | "New token";
    bots_token_refused = "Dieser Bot darf mehr als du oder sieht Kanäle, die du nicht siehst. Ein neues Token bekommt nur, wer mindestens so viel darf."
        | "This bot may do more than you, or sees channels you do not see. Only someone with at least its permissions gets a new token.";
    bots_secret_lead = "Kopiere das Token jetzt: Es wird nur dieses eine Mal angezeigt. Wer es hat, kann als dieser Bot lesen und schreiben."
        | "Copy the token now: it is shown only this once. Whoever has it can read and write as this bot.";
    bots_secret_field = "Token" | "Token";
    bots_secret_copy = "Token kopieren" | "Copy token";
    secret_done = "Fertig" | "Done";
    bots_delete_message = "Das Token gilt sofort nicht mehr. Die Nachrichten des Bots bleiben stehen."
        | "The token stops working at once. The bot’s messages stay.";
    // Integrationen: addresses other services post to (GEL-337).
    section_integrations = "Integrationen" | "Integrations";
    webhooks_hint = "Über einen Webhook schreibt ein anderer Dienst in einen Textkanal, zum Beispiel wenn ein Build fertig ist."
        | "Through a webhook another service posts in a text channel, for example when a build is done.";
    webhooks_channel_hint = "Über einen Webhook schreibt ein anderer Dienst in diesen Kanal. Änderungen gelten sofort."
        | "Through a webhook another service posts in this channel. Changes apply at once.";
    webhooks_docs = "Anleitung für Dienste" | "Guide for services";
    webhooks_loading = "Webhooks werden geladen…" | "Loading webhooks…";
    webhooks_load_failed = "Webhooks nicht geladen." | "Webhooks not loaded.";
    webhooks_empty = "Dieser Server hat noch keine Webhooks." | "This server has no webhooks yet.";
    webhooks_empty_channel = "Dieser Kanal hat noch keine Webhooks."
        | "This channel has no webhooks yet.";
    /// At ten, the most a channel may have, or fifty, a server's.
    webhooks_full = "Ein Kanal hat höchstens 10 Webhooks, ein Server 50. Lösche zuerst einen."
        | "A channel has 10 webhooks at most, a server 50. Delete one first.";
    webhooks_create = "Webhook erstellen" | "Create webhook";
    webhooks_channel_label = "Kanal" | "Channel";
    webhooks_edit = "Webhook bearbeiten" | "Edit webhook";
    webhooks_picture_pick = "Bild für den Webhook auswählen" | "Choose a picture for the webhook";
    webhooks_mentions = "Erwähnungen erlauben" | "Allow mentions";
    webhooks_mentions_hint = "@everyone, @here und Rollen in seinen Nachrichten benachrichtigen Mitglieder. Einzelne Personen erreicht er immer."
        | "@everyone, @here and roles in its messages notify members. It always reaches single people.";
    webhooks_mentions_refused = "Das kann nur einschalten, wer selbst alle erwähnen darf."
        | "Only someone who may mention everyone can turn this on.";
    webhooks_token_message = "Die bisherige Adresse gilt sofort nicht mehr. Trag die neue in dem Dienst ein, der sie benutzt."
        | "The current address stops working at once. Enter the new one in the service that uses it.";
    webhooks_token_confirm = "Neue Adresse" | "New address";
    webhooks_token_refused = "Dieser Webhook darf alle erwähnen. Eine neue Adresse bekommt nur, wer das selbst darf."
        | "This webhook may mention everyone. Only someone who may do that gets a new address.";
    webhooks_secret_lead = "Kopiere die Adresse jetzt: Sie wird nur dieses eine Mal angezeigt. Wer sie hat, kann in den Kanal schreiben."
        | "Copy the address now: it is shown only this once. Whoever has it can post in the channel.";
    webhooks_secret_field = "Adresse" | "Address";
    webhooks_secret_copy = "Adresse kopieren" | "Copy address";
    webhooks_delete_message = "Die Adresse gilt sofort nicht mehr. Die Nachrichten des Webhooks bleiben stehen."
        | "The address stops working at once. The webhook’s messages stay.";
    /// The server's own emoji (GEL-349).
    emoji_hint_manage = "Eigene Emojis für Nachrichten und Reaktionen auf diesem Server. PNG, JPEG, WebP oder ein nicht animiertes GIF, höchstens 256 KiB."
        | "Your own emoji for messages and reactions on this server. PNG, JPEG, WebP or a GIF that is not animated, 256 KiB at most.";
    emoji_hint = "Eigene Emojis für Nachrichten und Reaktionen auf diesem Server."
        | "Your own emoji for messages and reactions on this server.";
    emoji_empty = "Dieser Server hat noch keine eigenen Emojis."
        | "This server has no emoji of its own yet.";
    emoji_add = "Emoji hinzufügen" | "Add emoji";
    emoji_pick_label = "Bild für das Emoji auswählen" | "Choose a picture for the emoji";
    emoji_name_label = "Name" | "Name";
    emoji_name_hint = "2 bis 32 Buchstaben, Ziffern oder Unterstriche."
        | "2 to 32 letters, digits or underscores.";
    emoji_name_invalid = "Nur 2 bis 32 Buchstaben (a–z), Ziffern oder Unterstriche."
        | "Only 2 to 32 letters (a–z), digits or underscores.";
    emoji_name_taken = "Ein Emoji dieses Servers heißt schon so."
        | "An emoji of this server already has this name.";
    emoji_submit = "Hinzufügen" | "Add";
    emoji_adding = "Wird hinzugefügt…" | "Adding…";
    emoji_rename = "Emoji umbenennen" | "Rename emoji";
    emoji_too_large = "Das Bild darf höchstens 256 KiB groß sein."
        | "The picture can be 256 KiB at most.";
    emoji_animated = "Animierte Bilder gehen nicht. Nimm ein Bild ohne Animation."
        | "Animated pictures don’t work. Choose one without animation.";

    permission_administrator_label = "Administrator" | "Administrator";
    permission_administrator_hint = "Jedes Recht und jeder Kanal, auch eingeschränkte und neue. Nur der Inhaber vergibt es, der Server bleibt seiner."
        | "Every permission and every channel, including limited and new ones. Only the owner grants it, and the server stays theirs.";
    permission_view_channels_label = "Kanäle sehen" | "View channels";
    permission_view_channels_hint = "Ohne dieses Recht sieht man keinen Kanal. Mit ihm gilt der Zugriff jedes Kanals."
        | "Without it, a member sees no channel. With it, each channel's access applies.";
    permission_manage_server_label = "Server verwalten" | "Manage server";
    permission_manage_server_hint = "Server umbenennen, sein Bild, sein Banner und seine Beschreibung ändern, alle Einladungen sehen und widerrufen, Rollen anlegen, ordnen, vergeben und ihre Rechte schalten, auch die von „Alle Mitglieder“. Nur unter der eigenen höchsten Rolle und nur Rechte, die man selbst hat."
        | "Rename the server, change its picture, banner and description, see and revoke every invite, create, order and assign roles and switch their permissions, including those of “All members”. Only below your own highest role, and only permissions you hold.";
    permission_manage_channels_label = "Kanäle verwalten" | "Manage channels";
    permission_manage_channels_hint = "Kategorien und Kanäle anlegen, umbenennen, verschieben und löschen und Kanäle auf Rollen beschränken."
        | "Create, rename, move and delete categories and channels, and limit channels to roles.";
    permission_manage_messages_label = "Nachrichten löschen" | "Delete messages";
    permission_manage_messages_hint = "Nachrichten anderer löschen, ihre Linkvorschauen entfernen und Nachrichten anpinnen."
        | "Delete other people’s messages, remove their link previews and pin messages.";
    permission_pin_messages_label = "Nachrichten anpinnen" | "Pin messages";
    permission_pin_messages_hint = "Nachrichten im Kanal anpinnen und wieder abpinnen."
        | "Pin and unpin messages in a channel.";
    permission_mention_everyone_label = "@everyone und @here" | "@everyone and @here";
    permission_mention_everyone_hint = "Alle Mitglieder auf einmal erwähnen und benachrichtigen."
        | "Mention and notify every member at once.";
    permission_send_messages_label = "Nachrichten schreiben" | "Send messages";
    permission_send_messages_hint = "Nachrichten schreiben und bearbeiten, auch im Chat eines Sprachkanals."
        | "Write and edit messages, including in a voice channel’s chat.";
    permission_send_files_label = "Dateien senden" | "Send files";
    permission_send_files_hint = "Dateien und Bilder an Nachrichten anhängen."
        | "Attach files and pictures to messages.";
    permission_add_reactions_label = "Reagieren" | "Add reactions";
    permission_add_reactions_hint = "Mit Emojis auf Nachrichten reagieren, auch ohne Nachrichten schreiben zu dürfen. Die eigene Reaktion lässt sich immer zurücknehmen."
        | "React to messages with emoji, even without permission to send messages. Your own reaction can always be taken back.";
    permission_embed_links_label = "Link-Vorschauen" | "Embed links";
    permission_embed_links_hint = "Links in den eigenen Nachrichten bekommen eine Vorschau mit Titel und Bild."
        | "Links in your own messages get a preview with title and picture.";
    permission_read_history_label = "Verlauf lesen" | "Read message history";
    permission_read_history_hint = "Nachrichten von vor dem eigenen Beitritt lesen, durchsuchen und ihre Dateien sehen. Ohne das Recht beginnt der Verlauf beim Beitritt."
        | "Read and search messages from before you joined and see their files. Without it, the history starts when you joined.";
    permission_join_voice_label = "Sprachkanälen beitreten" | "Join voice channels";
    permission_join_voice_hint = "Sprachkanälen beitreten und dort zuhören."
        | "Join voice channels and listen there.";
    permission_speak_label = "Sprechen" | "Speak";
    permission_speak_hint = "Im Sprachkanal sprechen. Ohne diese Berechtigung hören Mitglieder nur zu."
        | "Speak in voice channels. Without it, members only listen.";
    permission_camera_label = "Kamera" | "Camera";
    permission_camera_hint = "Im Sprachkanal die Kamera einschalten."
        | "Turn on the camera in voice channels.";
    permission_voice_activity_label = "Sprachaktivität" | "Voice activity";
    permission_voice_activity_hint = "Das Mikrofon öffnet sich, sobald man spricht. Ohne diese Berechtigung gilt in diesem Server nur Push-to-Talk."
        | "The microphone opens as soon as you speak. Without it, only push-to-talk works in this server.";
    permission_go_live_label = "Live gehen" | "Go Live";
    permission_go_live_hint = "Im Sprachkanal einen Bildschirm oder ein Fenster für alle dort zeigen."
        | "Show a screen or window to everyone in the voice channel.";
    permission_moderate_members_label = "Mitglieder moderieren" | "Moderate members";
    permission_moderate_members_hint = "Mitglieder unter der eigenen höchsten Rolle entfernen und sperren, Sperren aufheben und Beitrittsanfragen annehmen oder ablehnen."
        | "Remove and ban members ranked below your own highest role, lift bans, and accept or decline join requests.";
    permission_create_invites_label = "Einladen" | "Create invites";
    permission_create_invites_hint = "Einladungslinks erstellen. Links, die schon da sind, gelten weiter, auch wenn das Recht wegfällt."
        | "Create invite links. Links that already exist keep working when the permission is taken away.";

    roles_hint = "Eine Rolle bündelt Rechte. Wer mehrere Rollen hat, bekommt die Rechte aller zusammen."
        | "A role bundles permissions. Whoever has several roles gets all of them together.";
    roles_new = "Neue Rolle" | "New role";
    roles_delete = "Rolle löschen" | "Delete role";
    roles_name_label = "Name" | "Name";
    roles_color_label = "Farbe" | "Colour";
    roles_hoist_label = "In der Mitgliederliste getrennt anzeigen"
        | "Show members separately in the member list";
    roles_hoist_hint = "Wer die Rolle hat und online ist, steht in der Mitgliederliste unter ihr."
        | "Online members with this role are listed under it in the member list.";
    roles_mentionable_label = "Jeder darf diese Rolle erwähnen"
        | "Anyone can mention this role";
    /// The option that lets members give themselves the role (GEL-163).
    roles_self_assignable_label = "Mitglieder können diese Rolle selbst wählen"
        | "Members can pick this role";
    roles_self_assignable_hint = "Sie steht für alle unter „Rollen wählen“ und zählt nicht für den Rang. Wer sie hat, behält sie, wenn du das ausschaltest."
        | "Everyone finds it under “Choose roles”, and it does not count for rank. Whoever has it keeps it when you switch this off.";
    roles_self_assignable_note = "Nur für Rollen ohne Rechte" | "Only for roles without permissions";
    /// Why such a role's permission switches are off.
    roles_self_assignable_lock = "Mitglieder können diese Rolle selbst wählen. Schalte das zuerst aus, um ihr Rechte zu geben."
        | "Members can pick this role. Switch that off first to give it permissions.";
    roles_self_assignable_refused = "Nur Rollen ohne Rechte können Mitglieder selbst wählen."
        | "Members can only pick roles without permissions.";
    roles_description_label = "Beschreibung" | "Description";
    roles_description_hint = "Steht unter „Rollen wählen“ bei der Rolle. Höchstens 100 Zeichen."
        | "Shown with the role under “Choose roles”. Up to 100 characters.";
    roles_permissions_label = "Rechte" | "Permissions";
    roles_owner_text = "Der Inhaber hat immer alle Rechte und sieht jeden Kanal."
        | "The owner always has every permission and sees every channel.";
    roles_delete_message = "Mitglieder verlieren die Rechte dieser Rolle. Kanäle, die nur für diese Rolle sind, sieht danach nur der Inhaber."
        | "Members lose this role’s permissions. Channels that are only for this role will then be seen by the owner alone.";
    roles_color_name_amber = "Bernstein" | "Amber";
    roles_color_name_blue = "Blau" | "Blue";
    roles_color_name_green = "Grün" | "Green";
    roles_color_name_pink = "Rosa" | "Pink";
    roles_color_name_violet = "Violett" | "Violet";
    roles_color_name_coral = "Koralle" | "Coral";
    roles_color_name_red = "Rot" | "Red";
    roles_color_name_yellow = "Gelb" | "Yellow";
    roles_color_name_lime = "Limette" | "Lime";
    roles_color_name_teal = "Türkis" | "Teal";
    roles_color_name_indigo = "Indigo" | "Indigo";
    roles_color_name_fuchsia = "Fuchsie" | "Fuchsia";
    roles_color_none = "Keine Farbe" | "No colour";
    /// A role's names in one colour or as a gradient (GEL-82).
    roles_color_single = "Einfarbig" | "Single colour";
    roles_color_gradient = "Verlauf" | "Gradient";
    roles_color2_label = "Zweite Farbe" | "Second colour";
    /// One standard emoji after its holders' names (GEL-82).
    roles_icon_label = "Rollensymbol" | "Role icon";
    roles_icon_pick = "Symbol wählen" | "Choose icon";
    roles_icon_remove = "Symbol entfernen" | "Remove icon";
    roles_duplicate = "Rolle duplizieren" | "Duplicate role";
    roles_filter = "Rollen filtern" | "Filter roles";
    roles_locked_rank = "Diese Rolle steht nicht unter deiner höchsten Rolle. Nur Inhaber und höhere Rollen können sie ändern."
        | "This role is not ranked below your highest role. Only the owner and higher roles can change it.";
    roles_not_held = "Hast du selbst nicht" | "You don't hold this";
    roles_own_manage_server = "Du würdest dir „Server verwalten“ selbst wegnehmen."
        | "You would take “Manage server” away from yourself.";
    roles_owner_only = "Nur der Inhaber" | "Owner only";
    roles_included_administrator = "in „Administrator“ enthalten" | "included in “Administrator”";
    roles_administrator_message = "Wer diese Rolle hat, bekommt jedes Recht und sieht jeden Kanal, auch eingeschränkte und neue. Den Server löschen oder übertragen kann weiter nur der Inhaber."
        | "Whoever has this role gets every permission and sees every channel, including limited and new ones. Only the owner can still delete or transfer the server.";
    roles_administrator_confirm = "Administrator geben" | "Grant Administrator";
    roles_order_hint = "Höhere Rollen stehen oben. Du kannst Rollen und Mitglieder unter deiner höchsten Rolle bearbeiten."
        | "Higher roles are on top. You can manage roles and members ranked below your highest role.";
    roles_name_hint = "Speichert mit Enter oder wenn du das Feld verlässt."
        | "Saves on Enter or when you leave the field.";
    roles_undo = "Rückgängig" | "Undo";
    roles_voice_off_confirm = "Abschalten" | "Switch off";
    roles_view_off_title = "„Kanäle sehen“ ausschalten?" | "Turn off “View channels”?";
    roles_view_off_base_message = "Mitglieder ohne eine Rolle mit „Kanäle sehen“ sehen dann keinen Kanal mehr, auch neue Mitglieder."
        | "Members without a role that has “View channels” then see no channel, new members included.";
    roles_view_off_confirm = "Ausschalten" | "Turn off";
    roles_own_manage_title = "„Server verwalten“ an deiner eigenen Rolle abschalten?"
        | "Switch off “Manage server” on your own role?";
    roles_own_manage_message = "Du hast diese Rolle selbst. „Server verwalten“ behältst du danach nur über deine anderen Rollen."
        | "You hold this role yourself. Afterwards you keep “Manage server” only through your other roles.";
    roles_own_manage_confirm = "Abschalten" | "Switch off";
    roles_tab_settings = "Einstellungen" | "Settings";
    roles_members_add = "Mitglieder hinzufügen" | "Add members";
    roles_members_search = "Mitglieder suchen" | "Search members";
    roles_members_empty = "Noch niemand hat diese Rolle." | "Nobody has this role yet.";
    roles_members_none_found = "Niemand gefunden." | "Nobody found.";
    roles_members_limit = "Höchstens 50 auf einmal." | "At most 50 at once.";
    roles_members_confirm = "Hinzufügen" | "Add";
    /// The role editor's button that previews the server as the role
    /// (GEL-110).
    roles_preview = "Als diese Rolle ansehen" | "View as this role";
    /// The channels a custom role adds to "Alle Mitglieder" (GEL-110).
    roles_reach_unlocks = "Schaltet frei" | "Unlocks";
    /// The channels "Alle Mitglieder" sees (GEL-110).
    roles_reach_sees = "Sieht" | "Sees";
    roles_reach_writes = "Darf schreiben in" | "May write in";
    roles_reach_speaks = "Darf sprechen in" | "May speak in";
    roles_reach_none = "Keine Kanäle" | "No channels";

    invites_hint = "Alle aktiven Links. Neue Links erstellt, wer das Recht „Einladen“ hat."
        | "All active links. Anyone with the “Create invites” permission can create links.";
    invites_create = "Neuen Link erstellen" | "Create new link";
    approval_label = "Neue Mitglieder brauchen eine Freigabe" | "New members need approval";
    approval_hint = "Wer einen Link öffnet, fragt den Beitritt erst an. Nur Links von dir und von Mitgliedern, die Mitglieder moderieren dürfen, lassen direkt beitreten."
        | "Anyone who opens a link requests to join first. Only links from you and from members who may moderate members let people join straight away.";
    approval_admits_directly = "Direkter Beitritt" | "Joins directly";
    invites_loading = "Lade Einladungen…" | "Loading invites…";
    invites_load_failed = "Die Einladungen konnten nicht geladen werden." | "The invites couldn’t be loaded.";
    invites_empty = "Keine aktiven Einladungen." | "No active invites.";
    invites_revoke_title = "Link widerrufen?" | "Revoke link?";
    invites_revoke_message = "Der Link funktioniert danach nicht mehr. Bestehende Mitglieder bleiben."
        | "The link stops working. Existing members stay.";
    invites_revoke = "Widerrufen" | "Revoke";
    invites_revoked = "Link widerrufen." | "Link revoked.";

    members_owner = "Inhaber" | "Owner";
    members_hint = "Hier vergibst du Rollen. Was eine Rolle darf, stellst du unter „Rollen“ ein."
        | "Assign roles here. What a role may do is set under “Roles”.";
    members_manage_roles = "Rollen verwalten" | "Manage roles";
    members_no_roles = "Noch keine Rollen." | "No roles yet.";
    members_search_roles = "Rollen suchen" | "Search roles";
    members_no_role_found = "Keine Rolle gefunden." | "No role found.";
    // Finding, sorting and filtering the members (GEL-166).
    members_search = "Mitglieder suchen" | "Search members";
    members_sort = "Sortierung" | "Sort";
    members_sort_oldest = "Älteste zuerst" | "Oldest first";
    members_sort_newest = "Neueste zuerst" | "Newest first";
    members_sort_name = "Name A–Z" | "Name A–Z";
    members_role = "Rolle" | "Role";
    /// The bar over the members selected (GEL-121).
    members_bulk_assign = "Rollen zuweisen" | "Assign roles";
    members_bulk_assign_submit = "Zuweisen" | "Assign";
    members_bulk_clear = "Auswahl aufheben" | "Clear selection";
    members_role_all = "Alle Rollen" | "All roles";
    members_role_none = "Keine Rolle" | "No role";
    members_invite = "Einladung" | "Invite";
    members_invite_all = "Alle Einladungen" | "All invites";
    members_none_match = "Keine Mitglieder gefunden" | "No members match";
    // How a member joined, for moderators (GEL-166).
    members_via_directory = "Verzeichnis" | "Directory";
    members_via_request = "Beitrittsanfrage" | "Join request";
    members_via_created = "Hat den Server erstellt" | "Created the server";
    members_via_unknown = "Unbekannt" | "Unknown";

    bans_title = "Gesperrte Konten" | "Banned accounts";
    /// What a ban does and does not stop (GEL-121).
    bans_hint = "Eine Sperre gilt für das Konto. Gelabber speichert dafür keine IP-Adressen oder Gerätedaten. Mit einem zweiten Konto kann jemand über einen noch gültigen Einladungslink wieder beitreten."
        | "A ban applies to the account. Gelabber keeps no IP addresses or device data for it. With a second account, someone can rejoin through an invite link that still works.";
    /// Under the hint, for `manage_server` while someone is banned
    /// (GEL-121).
    bans_revoke_all = "Alle aktiven Einladungslinks widerrufen" | "Revoke all active invite links";
    bans_revoke_all_title = "Alle aktiven Einladungslinks widerrufen?" | "Revoke all active invite links?";
    bans_revoke_all_message = "Wer einen dieser Links hat, kann damit nicht mehr beitreten."
        | "Anyone who has one of these links can no longer join with it.";
    bans_revoke_all_none = "Keine aktiven Einladungslinks" | "No active invite links";
    bans_loading = "Lade Sperren…" | "Loading bans…";
    bans_load_failed = "Die Sperren konnten nicht geladen werden." | "The bans couldn’t be loaded.";
    bans_empty = "Niemand ist gesperrt." | "Nobody is banned.";
    bans_unban_message = "Ein Beitritt per Einladungslink ist dann wieder möglich."
        | "They can then join again with an invite link.";
    bans_unban = "Entsperren" | "Unban";
    /// [`bans_banned_by`] for a ban whose issuer's account is gone (GEL-118).
    bans_deleted_account = "Gesperrt von einem gelöschten Konto" | "Banned by a deleted account";

    danger_owner_hint = "Löscht Kanäle, Kategorien, Nachrichten, Einladungen und Mitgliedschaften endgültig."
        | "Permanently deletes channels, categories, messages, invites and memberships.";
    danger_member_hint = "Wieder beitreten kannst du nur mit einem neuen Einladungslink."
        | "You can only rejoin with a new invite link.";
    danger_delete_message = "Kanäle, Nachrichten, Einladungen und Mitgliedschaften werden gelöscht."
        | "Channels, messages, invites and memberships will be deleted.";
    danger_delete = "Server löschen" | "Delete server";
    danger_leave_confirm = "Verlassen" | "Leave";
    danger_leave = "Server verlassen" | "Leave server";

    // Member actions (web members moderation.*).
    moderation_kick = "Vom Server entfernen" | "Remove from server";
    moderation_ban = "Sperren" | "Ban";
    moderation_kick_message = "Mit einem neuen Einladungslink ist ein erneuter Beitritt möglich."
        | "They can rejoin with a new invite link.";
    moderation_ban_message = "Sie können nicht wieder beitreten, auch nicht mit einem Einladungslink."
        | "They can’t rejoin, not even with an invite link.";

    // Failed actions (web servers error.*).
    error_invite_not_revoked = "Einladung nicht widerrufen." | "Invite not revoked.";
    error_member_not_banned = "Mitglied nicht gesperrt." | "Member not banned.";
    error_member_not_unbanned = "Mitglied nicht entsperrt." | "Member not unbanned.";

    // An invite in the list (web servers expiry.*).
    expiry_never = "läuft nie ab" | "never expires";
    expiry_expired = "abgelaufen" | "expired";

    // Handing the server on (web serverSettings transfer.*, #519).
    transfer_title = "Server übergeben" | "Transfer server";
    transfer_hint = "Ein anderes Mitglied wird Inhaber. Du bleibst Mitglied."
        | "Another member becomes the owner. You stay a member.";
    transfer_no_member = "Lade zuerst jemanden ein, dem du den Server übergeben kannst."
        | "Invite someone first who you can hand the server to.";
    transfer_open = "Übergeben…" | "Transfer…";
    transfer_member = "Neuer Inhaber" | "New owner";
    transfer_submit = "Übergeben" | "Transfer";
    transfer_pending = "Wird übergeben…" | "Transferring…";
    transfer_message = "Du bleibst Mitglied und behältst deine Rollen. Löschen und übergeben kann den Server dann nur noch der neue Inhaber. Du kannst das nicht selbst rückgängig machen."
        | "You stay a member and keep your roles. Only the new owner can then delete the server or transfer it. You can’t undo this yourself.";
    transfer_search = "Neuen Inhaber suchen" | "Search for the new owner";
    transfer_change = "Ändern" | "Change";
    /// Typed before a server is deleted or handed on (GEL-134).
    confirm_name_label = "Name des Servers zur Bestätigung" | "Server name to confirm";

    // Inaktive Mitglieder entfernen (web serverSettings prune.*, GEL-126).
    prune_open = "Inaktive Mitglieder entfernen…" | "Remove inactive members…";
    prune_title = "Inaktive Mitglieder entfernen" | "Remove inactive members";
    prune_hint = "Entfernt Mitglieder, die in dieser Zeit keine Nachricht geschrieben, nicht reagiert und keinen Sprachkanal betreten haben. Mit einer Einladung können sie wieder beitreten."
        | "Removes members who in that time sent no message, gave no reaction and joined no voice channel. They can rejoin with an invite.";
    prune_days = "Zeitraum ohne Aktivität" | "Inactive for";
    prune_roles = "Mitglieder mit Rollen einbeziehen" | "Include members with roles";
    prune_roles_hint = "Nie den Inhaber, dich oder wer so hoch steht wie du oder höher."
        | "Never the owner, you, or anyone ranked as high as you or higher.";
    prune_counting = "Wird gezählt…" | "Counting…";
    prune_count_failed = "Die Anzahl konnte nicht geladen werden." | "The count could not be loaded.";
    prune_submit = "Entfernen" | "Remove";
    prune_pending = "Wird entfernt…" | "Removing…";
    prune_confirm_message = "Sie werden nicht gesperrt." | "They are not banned.";

    // Verzeichnis (web serverSettings directory.* and joinRequests.*, #520).
    section_directory = "Verzeichnis" | "Directory";
    directory_hint = "Ob und wie dein Server unter Entdecken erscheint."
        | "Whether and how your server appears in Discover.";
    directory_off = "Das Verzeichnis ist auf dieser Instanz ausgeschaltet."
        | "The directory is switched off on this instance.";
    directory_loading = "Lade den Eintrag…" | "Loading the listing…";
    directory_load_failed = "Der Eintrag konnte nicht geladen werden."
        | "The listing couldn’t be loaded.";
    directory_delisted = "Der Betreiber hat diesen Server aus dem Verzeichnis genommen."
        | "The operator has removed this server from the directory.";
    directory_adult = "Ein 18+-Server steht nicht im Verzeichnis. Schalte zuerst unter Allgemein „18+-Server“ aus."
        | "An 18+ server is not in the directory. Turn off “18+ server” under General first.";
    directory_listed = "Im Verzeichnis zeigen" | "Show in the directory";
    directory_description = "Beschreibung" | "Description";
    directory_description_hint = "Dieselbe wie unter Allgemein." | "The same as under General.";
    directory_description_required = "Im Verzeichnis braucht der Server eine Beschreibung."
        | "A server in the directory needs a description.";
    directory_description_invalid = "Die Beschreibung enthält Zeichen, die nicht erlaubt sind."
        | "The description contains characters that aren’t allowed.";
    directory_description_too_long = "Die Beschreibung ist zu lang."
        | "The description is too long.";
    directory_language = "Sprache" | "Language";
    directory_language_pick = "Sprache wählen" | "Choose a language";
    directory_language_required = "Bitte eine Sprache wählen." | "Please choose a language.";
    directory_topic = "Thema" | "Topic";
    directory_topic_pick = "Thema wählen" | "Choose a topic";
    directory_topic_required = "Bitte ein Thema wählen." | "Please choose a topic.";
    directory_join_mode = "Beitritt" | "Joining";
    directory_join_open = "Offen" | "Open";
    directory_join_open_hint = "Jeder kann direkt beitreten." | "Anyone can join straight away.";
    directory_join_request = "Auf Anfrage" | "On request";
    directory_join_request_hint = "Du oder wer Mitglieder moderieren darf, nimmt Anfragen an."
        | "You or anyone who may moderate members accepts requests.";
    /// What a request to join has to say (GEL-150).
    directory_join_approval = "Auf Anfrage, weil neue Mitglieder eine Freigabe brauchen. Das stellst du unter Einladungen ein."
        | "On request, because new members need approval. You set that under Invites.";
    directory_prompt = "Frage an Anfragende" | "Question for requesters";
    directory_prompt_hint = "Steht in der Anfrage über dem Textfeld, höchstens 200 Zeichen."
        | "Shown above the text field of the request, up to 200 characters.";
    directory_prompt_invalid = "Die Frage enthält ungültige Zeichen."
        | "The question contains invalid characters.";
    directory_prompt_too_long = "Die Frage ist zu lang." | "The question is too long.";
    directory_message_required = "Nachricht erforderlich" | "Message required";
    directory_tag = "Server-Tag" | "Server tag";
    directory_tag_hint = "2 bis 4 Buchstaben oder Ziffern. Mitglieder können das Tag hinter ihrem Namen zeigen. Leer: kein Tag."
        | "2 to 4 letters or digits. Members can show the tag after their name. Empty: no tag.";
    directory_tag_emoji = "Emoji für das Server-Tag" | "Emoji for the server tag";
    directory_tag_required = "Ein Emoji allein reicht nicht. Bitte 2 bis 4 Buchstaben oder Ziffern eingeben."
        | "An emoji alone is not enough. Please enter 2 to 4 letters or digits.";
    directory_tag_invalid = "Bitte 2 bis 4 Buchstaben oder Ziffern verwenden, ohne Leerzeichen und Sonderzeichen."
        | "Please use 2 to 4 letters or digits, without spaces or special characters.";
    directory_preview = "Vorschau" | "Preview";
    join_requests_title = "Beitrittsanfragen" | "Join requests";
    join_requests_loading = "Lade Anfragen…" | "Loading requests…";
    join_requests_load_failed = "Die Anfragen konnten nicht geladen werden."
        | "The requests couldn’t be loaded.";
    join_requests_empty = "Keine offenen Anfragen." | "No open requests.";
    join_requests_accept = "Annehmen" | "Accept";
    join_requests_decline = "Ablehnen" | "Decline";
    join_requests_ask = "Rückfrage stellen" | "Ask a question";
    join_requests_via_invite = "über eine Einladung" | "via an invite";
    join_requests_open = "Offen" | "Open";
    join_requests_history = "Verlauf" | "History";
    join_requests_decline_all = "Alle ablehnen" | "Decline all";
    join_requests_decline_all_message = "Wer abgelehnt wird, kann erst nach 7 Tagen wieder anfragen. Anfragen, die inzwischen dazugekommen sind, bleiben offen."
        | "Anyone declined can ask again only after 7 days. Requests that came in meanwhile stay open.";
    join_requests_history_hint = "Entschiedene Anfragen bleiben 30 Tage im Verlauf."
        | "Decided requests stay in the history for 30 days.";
    join_requests_history_loading = "Lade den Verlauf…" | "Loading the history…";
    join_requests_history_failed = "Der Verlauf konnte nicht geladen werden."
        | "The history couldn’t be loaded.";
    join_requests_history_empty = "In den letzten 30 Tagen wurde keine Anfrage entschieden."
        | "No request was decided in the last 30 days.";
    join_requests_history_more_failed = "Weitere Einträge konnten nicht geladen werden."
        | "More entries couldn’t be loaded.";
    join_requests_more = "Mehr laden" | "Load more";
    join_requests_loading_more = "Lädt…" | "Loading…";
    join_requests_accepted = "Angenommen" | "Accepted";
    join_requests_declined = "Abgelehnt" | "Declined";

    // Sicherheit (web serverSettings safety.*, GEL-154).
    section_safety = "Sicherheit" | "Safety";
    // Vorlagen (GEL-142).
    // Statistik (GEL-288).
    section_stats = "Statistik" | "Statistics";
    stats_hint = "Zahlen je Woche, Montag bis Sonntag (UTC). Gelabber zählt nur, wie viele es sind, und zeigt keine Namen."
        | "Numbers per week, Monday to Sunday (UTC). Gelabber only counts how many there are and shows no names.";
    stats_loading = "Lade die Statistik…" | "Loading the statistics…";
    stats_load_failed = "Die Statistik konnte nicht geladen werden."
        | "The statistics couldn’t be loaded.";
    stats_active = "Aktive Mitglieder" | "Active members";
    stats_active_hint = "Haben in der Woche geschrieben oder waren in einem Sprachkanal."
        | "Wrote or were in a voice channel that week.";
    stats_joins = "Neue Mitglieder" | "New members";
    stats_leaves = "Austritte" | "Members who left";
    stats_leaves_hint = "Auch entfernte und gesperrte Mitglieder."
        | "Removed and banned members too.";
    stats_requests = "Beitrittsanfragen" | "Join requests";
    stats_fewer = "weniger als 3" | "fewer than 3";
    stats_text_channels = "Aktivste Textkanäle der letzten 4 Wochen"
        | "Busiest text channels of the last 4 weeks";
    stats_voice_channels = "Aktivste Sprachkanäle der letzten 4 Wochen"
        | "Busiest voice channels of the last 4 weeks";
    stats_no_messages = "Noch keine Nachrichten." | "No messages yet.";
    stats_no_voice = "Noch keine Gespräche." | "No calls yet.";
    stats_few_messages = "weniger als 3 Nachrichten" | "fewer than 3 messages";
    stats_few_minutes = "weniger als 3 Minuten" | "fewer than 3 minutes";

    section_template = "Vorlagen" | "Templates";
    template_hint = "Speichere Kanäle und Rollen dieses Servers als Link. Wer ihn öffnet, kann daraus einen eigenen Server erstellen."
        | "Save this server’s channels and roles as a link. Whoever opens it can create a server of their own from it.";
    template_load_failed = "Die Vorlage konnte nicht geladen werden."
        | "The template couldn’t be loaded.";
    template_create = "Vorlagenlink erstellen" | "Create template link";
    template_link_label = "Vorlagenlink" | "Template link";
    template_copy = "Link kopieren" | "Copy link";
    template_sync = "Abgleichen" | "Sync";
    template_sync_title = "Vorlagenlink abgleichen" | "Sync template link";
    template_contents = "Im Link stehen Kategorien, Kanäle mit ihren Themen und Rollen mit ihren Rechten. Nachrichten, Mitglieder, Einladungen, Emoji und Bilder bleiben hier."
        | "The link holds categories, channels with their topics and roles with their permissions. Messages, members, invites, emoji and pictures stay here.";
    template_limited = "Wer den Link hat, sieht auch Namen und Themen dieser eingeschränkten Kanäle und Kategorien:"
        | "Whoever has the link also sees the names and topics of these limited channels and categories:";
    template_saving = "Speichern…" | "Saving…";
    template_created = "Vorlagenlink erstellt." | "Template link created.";
    template_synced = "Vorlagenlink abgeglichen." | "Template link synced.";
    template_delete = "Löschen" | "Delete";
    template_delete_title = "Vorlagenlink löschen?" | "Delete template link?";
    template_delete_message = "Der Link funktioniert dann nicht mehr. Server, die daraus erstellt wurden, bleiben."
        | "The link stops working. Servers created from it stay.";
    template_deleted = "Vorlagenlink gelöscht." | "Template link deleted.";
    template_delete_failed = "Vorlagenlink nicht gelöscht." | "Template link not deleted.";
    template_copy_failed = "Kopieren fehlgeschlagen. Kopiere den Link manuell."
        | "Copying failed. Copy the link manually.";
    section_flags = "Gemeldete Nachrichten" | "Flagged messages";
    flags_loading = "Meldungen werden geladen…" | "Loading flags…";
    flags_load_failed = "Die Meldungen konnten nicht geladen werden."
        | "The flags could not be loaded.";
    flags_by_unnamed = "Gemeldet, ohne Namen" | "Flagged, name not shown";
    flags_empty = "Keine offenen Meldungen." | "No open flags.";
    flags_go = "Zur Nachricht" | "Go to message";
    flags_deleted = "Gelöscht" | "Deleted";
    flags_done = "Erledigt" | "Done";
    flags_delete = "Nachricht löschen" | "Delete message";
    safety_mention_label = "Erwähnungen pro Nachricht" | "Mentions per message";
    safety_mention_hint = "Leer lassen für kein Limit. 5 bis 100. Mitglieder mit „Server verwalten“ oder „Mitglieder moderieren“ sind ausgenommen."
        | "Leave empty for no limit. 5 to 100. Members with “Manage server” or “Moderate members” are exempt.";
    safety_words_label = "Gesperrte Wörter in Namen" | "Blocked words in names";
    safety_words_hint = "Ein Wort pro Zeile, höchstens 100. Groß- und Kleinschreibung zählt nicht, und ein Wort zählt auch innerhalb eines längeren Wortes. Wer einen Namen damit hat, kann nicht beitreten."
        | "One word per line, up to 100. Case does not matter, and a word also counts inside a longer word. People whose name contains one cannot join.";
    safety_mention_invalid = "Gib eine Zahl von 5 bis 100 ein oder lass das Feld leer."
        | "Enter a number from 5 to 100, or leave it empty.";
    safety_words_too_many = "Höchstens 100 Wörter." | "At most 100 words.";
    safety_words_too_long = "Ein Wort darf höchstens 32 Zeichen haben."
        | "A word can have at most 32 characters.";
    safety_words_invalid = "Ein Wort enthält Zeichen, die nicht erlaubt sind."
        | "A word contains characters that aren’t allowed.";
    safety_loading = "Lade die Einstellungen…" | "Loading the settings…";
    safety_load_failed = "Die Einstellungen konnten nicht geladen werden."
        | "The settings couldn’t be loaded.";
    /// The marker on a member whose name holds a blocked word.
    safety_flagged = "Name enthält ein gesperrtes Wort" | "Name contains a blocked word";
    /// Raid protection (GEL-157): how long new members wait, and how old
    /// an account must be, before they write, react or join voice.
    safety_wait_label = "Wartezeit für neue Mitglieder" | "Waiting period for new members";
    safety_wait_hint = "So lange können neue Mitglieder nur lesen: nicht schreiben, reagieren oder Sprachkanälen beitreten. Mitglieder mit einer Rolle warten nicht."
        | "New members can only read for this long: no writing, reacting or joining voice channels. Members with a role don’t wait.";
    safety_age_label = "Konto muss älter sein als" | "Account must be older than";
    safety_age_hint = "Bis dahin können Mitglieder mit jüngeren Konten nur lesen. Mitglieder mit einer Rolle sind ausgenommen."
        | "Until then, members with younger accounts can only read. Members with a role are exempt.";
    safety_off = "Aus" | "Off";
    safety_5_minutes = "5 Minuten" | "5 minutes";
    safety_10_minutes = "10 Minuten" | "10 minutes";
    safety_1_hour = "1 Stunde" | "1 hour";
    safety_1_day = "1 Tag" | "1 day";
    safety_7_days = "7 Tage" | "7 days";
    // Audit-Log (GEL-140): who did what in the server, newest first.
    section_audit = "Audit-Log" | "Audit log";
    audit_hint = "Wer im Server was verwaltet hat, neueste Einträge zuerst. Einträge bleiben 90 Tage."
        | "Who managed what in the server, newest entries first. Entries are kept for 90 days.";
    audit_filter_person = "Person" | "Person";
    audit_filter_kind = "Art" | "Kind";
    audit_filter_all = "Alle" | "All";
    audit_kind_member = "Mitglieder" | "Members";
    audit_kind_role = "Rollen" | "Roles";
    audit_kind_category = "Kategorien" | "Categories";
    audit_kind_channel = "Kanäle" | "Channels";
    audit_kind_invite = "Einladungen" | "Invites";
    audit_kind_server = "Server" | "Server";
    audit_kind_message = "Nachrichten" | "Messages";
    audit_loading = "Lade Audit-Log…" | "Loading the audit log…";
    audit_load_failed = "Das Audit-Log konnte nicht geladen werden."
        | "The audit log couldn’t be loaded.";
    audit_empty = "Noch keine Einträge." | "No entries yet.";
    audit_empty_filtered = "Keine Einträge für diese Filter." | "No entries match these filters.";
    audit_more = "Mehr laden" | "Load more";
    audit_more_loading = "Lädt…" | "Loading…";
    audit_deleted_account = "Gelöschtes Konto" | "Deleted account";
    audit_on = "an" | "on";
    audit_off = "aus" | "off";
    audit_none = "keine" | "none";
    /// One sentence per action; `{old}` and `{new}` are the names of a
    /// rename.
    audit_member_kick = "{actor} hat {user} vom Server entfernt"
        | "{actor} removed {user} from the server";
    audit_member_ban = "{actor} hat {user} gesperrt" | "{actor} banned {user}";
    audit_member_unban = "{actor} hat {user} entsperrt" | "{actor} unbanned {user}";
    audit_member_prune = "{actor} hat {user} wegen Inaktivität entfernt"
        | "{actor} removed {user} for inactivity";
    /// `{until}` is the timeout's end (GEL-113).
    audit_member_timeout = "{actor} hat {user} eine Auszeit bis {until} gegeben"
        | "{actor} gave {user} a timeout until {until}";
    audit_member_timeout_lift = "{actor} hat die Auszeit von {user} aufgehoben"
        | "{actor} lifted {user}’s timeout";
    /// A moderator took a member's nickname in the server away (GEL-91).
    audit_member_nickname_reset = "{actor} hat den Spitznamen von {user} zurückgesetzt"
        | "{actor} reset {user}’s nickname";
    audit_member_voice_disconnect = "{actor} hat {user} vom Sprachkanal {target} getrennt"
        | "{actor} disconnected {user} from the voice channel {target}";
    audit_member_voice_move = "{actor} hat {user} in den Sprachkanal {target} verschoben"
        | "{actor} moved {user} to the voice channel {target}";
    audit_member_voice_mute = "{actor} hat {user} für alle stummgeschaltet"
        | "{actor} muted {user} for everyone";
    audit_member_voice_unmute = "{actor} hat die Stummschaltung von {user} für alle aufgehoben"
        | "{actor} unmuted {user} for everyone";
    audit_member_voice_deafen = "{actor} hat {user} für alle taub geschaltet"
        | "{actor} deafened {user} for everyone";
    audit_member_voice_undeafen = "{actor} hat die Taubschaltung von {user} für alle aufgehoben"
        | "{actor} undeafened {user} for everyone";
    audit_role_create = "{actor} hat die Rolle „{target}“ erstellt"
        | "{actor} created the role “{target}”";
    audit_role_update = "{actor} hat die Rolle „{target}“ geändert"
        | "{actor} changed the role “{target}”";
    audit_role_rename = "{actor} hat die Rolle „{old}“ in „{new}“ umbenannt"
        | "{actor} renamed the role “{old}” to “{new}”";
    audit_role_delete = "{actor} hat die Rolle „{target}“ gelöscht"
        | "{actor} deleted the role “{target}”";
    audit_role_reorder = "{actor} hat die Rollen neu geordnet" | "{actor} reordered the roles";
    audit_role_assign = "{actor} hat {user} die Rolle „{target}“ gegeben"
        | "{actor} gave {user} the role “{target}”";
    audit_role_unassign = "{actor} hat {user} die Rolle „{target}“ genommen"
        | "{actor} took the role “{target}” from {user}";
    audit_category_create = "{actor} hat die Kategorie „{target}“ erstellt"
        | "{actor} created the category “{target}”";
    audit_category_update = "{actor} hat die Kategorie „{target}“ geändert"
        | "{actor} changed the category “{target}”";
    audit_category_rename = "{actor} hat die Kategorie „{old}“ in „{new}“ umbenannt"
        | "{actor} renamed the category “{old}” to “{new}”";
    audit_category_sync = "{actor} hat den Zugriff der Kategorie „{target}“ auf ihre Kanäle übertragen"
        | "{actor} applied the access of the category “{target}” to its channels";
    audit_category_move = "{actor} hat die Kategorie „{target}“ verschoben"
        | "{actor} moved the category “{target}”";
    audit_category_delete = "{actor} hat die Kategorie „{target}“ gelöscht"
        | "{actor} deleted the category “{target}”";
    audit_channel_create = "{actor} hat #{target} erstellt" | "{actor} created #{target}";
    audit_channel_update = "{actor} hat #{target} geändert" | "{actor} changed #{target}";
    audit_channel_rename = "{actor} hat #{old} in #{new} umbenannt"
        | "{actor} renamed #{old} to #{new}";
    audit_channel_move = "{actor} hat #{target} verschoben" | "{actor} moved #{target}";
    audit_channel_delete = "{actor} hat #{target} gelöscht" | "{actor} deleted #{target}";
    audit_channel_post_delete = "{actor} hat den Beitrag „{target}“ von {user} gelöscht"
        | "{actor} deleted the post “{target}” by {user}";
    audit_channel_post_delete_untitled = "{actor} hat einen Beitrag ohne Titel von {user} gelöscht"
        | "{actor} deleted an untitled post by {user}";
    audit_invite_create = "{actor} hat die Einladung {target} erstellt"
        | "{actor} created the invite {target}";
    audit_invite_revoke = "{actor} hat die Einladung {target} widerrufen"
        | "{actor} revoked the invite {target}";
    audit_server_update = "{actor} hat die Servereinstellungen geändert"
        | "{actor} changed the server settings";
    audit_server_rename = "{actor} hat den Server „{old}“ in „{new}“ umbenannt"
        | "{actor} renamed the server “{old}” to “{new}”";
    audit_server_icon = "{actor} hat das Serverbild geändert"
        | "{actor} changed the server picture";
    audit_server_icon_remove = "{actor} hat das Serverbild entfernt"
        | "{actor} removed the server picture";
    audit_server_banner = "{actor} hat das Banner geändert" | "{actor} changed the banner";
    audit_server_banner_remove = "{actor} hat das Banner entfernt" | "{actor} removed the banner";
    audit_server_emoji_add = "{actor} hat das Emoji {target} hinzugefügt"
        | "{actor} added the emoji {target}";
    audit_server_emoji_update = "{actor} hat das Emoji {target} umbenannt"
        | "{actor} renamed the emoji {target}";
    audit_server_emoji_rename = "{actor} hat das Emoji {old} in {new} umbenannt"
        | "{actor} renamed the emoji {old} to {new}";
    audit_server_emoji_delete = "{actor} hat das Emoji {target} gelöscht"
        | "{actor} deleted the emoji {target}";
    audit_server_bot_create = "{actor} hat den Bot {user} erstellt" | "{actor} created the bot {user}";
    audit_server_bot_update = "{actor} hat den Bot {user} bearbeitet" | "{actor} edited the bot {user}";
    audit_server_bot_rename = "{actor} hat den Bot {old} in {new} umbenannt"
        | "{actor} renamed the bot {old} to {new}";
    audit_server_bot_token = "{actor} hat dem Bot {user} ein neues Token gegeben"
        | "{actor} gave the bot {user} a new token";
    audit_server_bot_delete = "{actor} hat den Bot {user} gelöscht" | "{actor} deleted the bot {user}";
    audit_server_webhook_create = "{actor} hat den Webhook {user} erstellt"
        | "{actor} created the webhook {user}";
    audit_server_webhook_update = "{actor} hat den Webhook {user} bearbeitet"
        | "{actor} edited the webhook {user}";
    audit_server_webhook_rename = "{actor} hat den Webhook {old} in {new} umbenannt"
        | "{actor} renamed the webhook {old} to {new}";
    audit_server_webhook_token = "{actor} hat dem Webhook {user} eine neue Adresse gegeben"
        | "{actor} gave the webhook {user} a new address";
    audit_server_webhook_delete = "{actor} hat den Webhook {user} gelöscht"
        | "{actor} deleted the webhook {user}";
    audit_server_transfer = "{actor} hat den Server an {user} übergeben"
        | "{actor} transferred the server to {user}";
    audit_server_template_create = "{actor} hat einen Vorlagenlink erstellt"
        | "{actor} created a template link";
    audit_server_template_sync = "{actor} hat den Vorlagenlink abgeglichen"
        | "{actor} synced the template link";
    audit_server_template_delete = "{actor} hat den Vorlagenlink gelöscht"
        | "{actor} deleted the template link";
    audit_server_listing = "{actor} hat den Verzeichniseintrag geändert"
        | "{actor} changed the directory listing";
    audit_server_safety = "{actor} hat die Sicherheitseinstellungen geändert"
        | "{actor} changed the safety settings";
    audit_server_whiteboard_clear = "{actor} hat das Whiteboard geleert"
        | "{actor} cleared the whiteboard";
    /// A moderator took reactions off a message (GEL-149); `{target}` is
    /// the emoji.
    audit_message_reaction_remove = "{actor} hat die Reaktion {target} von {user} entfernt"
        | "{actor} removed {user}’s {target} reaction";
    audit_message_reaction_clear = "{actor} hat alle Reaktionen {target} entfernt"
        | "{actor} removed all {target} reactions";
    /// A pause of every way in (GEL-157); `{until}` is its end.
    audit_server_joins_pause = "{actor} hat Beitritte bis {until} pausiert"
        | "{actor} paused joins until {until}";
    audit_server_joins_pause_dms = "{actor} hat Beitritte und neue Direktnachrichten bis {until} pausiert"
        | "{actor} paused joins and new direct messages until {until}";
    audit_server_joins_pause_open = "{actor} hat Beitritte pausiert, bis sie fortgesetzt werden"
        | "{actor} paused joins until they are resumed";
    audit_server_joins_pause_open_dms = "{actor} hat Beitritte und neue Direktnachrichten pausiert, bis sie fortgesetzt werden"
        | "{actor} paused joins and new direct messages until they are resumed";
    /// The owner asked everyone to accept the rules again (GEL-160).
    audit_server_rules_ask_again = "{actor} hat alle Mitglieder die Regeln erneut akzeptieren lassen"
        | "{actor} asked every member to accept the rules again";
    audit_server_joins_resume = "{actor} hat Beitritte fortgesetzt" | "{actor} resumed joins";
    /// An action this app does not know yet (a newer server).
    audit_unknown = "{actor} hat etwas geändert" | "{actor} changed something";
    /// The changed fields' labels.
    audit_field_name = "Name" | "Name";
    audit_field_nickname = "Spitzname" | "Nickname";
    audit_field_picture = "Bild" | "Picture";
    audit_field_color = "Farbe" | "Colour";
    audit_field_color2 = "Zweite Farbe" | "Second colour";
    audit_field_icon = "Rollensymbol" | "Role icon";
    audit_field_permissions = "Berechtigungen" | "Permissions";
    audit_field_hoist = "Getrennt anzeigen" | "Shown separately";
    audit_field_mentionable = "Erwähnbar" | "Mentionable";
    audit_field_self_assignable = "Selbst wählbar" | "Members can pick it";
    audit_field_order = "Reihenfolge" | "Order";
    audit_field_limited = "Nur für bestimmte Rollen" | "Limited to certain roles";
    audit_field_send_limited = "Schreiben eingeschränkt" | "Writing limited";
    audit_field_roles = "Rollen" | "Roles";
    audit_field_send_roles = "Rollen, die schreiben dürfen" | "Roles that may write";
    audit_field_category = "Kategorie" | "Category";
    audit_field_user_limit = "Benutzerlimit" | "User limit";
    audit_field_audio_quality = "Audioqualität" | "Audio quality";
    audit_field_members = "Mitglieder" | "Members";
    audit_field_listed = "Im Verzeichnis" | "In the directory";
    audit_field_description = "Beschreibung" | "Description";
    audit_field_language = "Sprache" | "Language";
    audit_field_topic = "Thema" | "Topic";
    audit_field_join_mode = "Beitritt" | "Joining";
    audit_field_request_prompt = "Frage an Anfragende" | "Question for requesters";
    audit_field_message_required = "Nachricht erforderlich" | "Message required";
    audit_field_tag = "Server-Tag" | "Server tag";
    audit_field_tag_emoji = "Emoji des Server-Tags" | "Server tag emoji";
    audit_field_mention_limit = "Erwähnungen pro Nachricht" | "Mentions per message";
    audit_field_blocked_name_words = "Gesperrte Wörter in Namen" | "Blocked words in names";
    audit_field_wait_minutes = "Wartezeit für neue Mitglieder" | "Waiting period for new members";
    audit_field_min_account_age_days = "Mindestalter des Kontos" | "Minimum account age";
    audit_field_default_notify_level = "Standard-Benachrichtigungen" | "Default notifications";
}

/// "Grund: {reason}": a kick's or ban's reason in the audit log.
pub fn audit_reason(reason: &str) -> String {
    match get() {
        Locale::De => format!("Grund: {reason}"),
        Locale::En => format!("Reason: {reason}"),
    }
}

/// The hint under "Jeder darf diese Rolle erwähnen" (GEL-107): who reaches
/// the role `role` otherwise, named by the permission's own label.
pub fn roles_mentionable_hint(role: &str) -> String {
    let permission = permission_mention_everyone_label();
    match get() {
        Locale::De => format!("Sonst erreicht @{role} nur, wer „{permission}“ verwenden darf."),
        Locale::En => format!("Otherwise only members who may use “{permission}” reach @{role}."),
    }
}

/// "3 von 50": a server's own emoji and how many it may have (GEL-349).
pub fn emoji_count(count: usize, max: usize) -> String {
    match get() {
        Locale::De => format!("{count} von {max}"),
        Locale::En => format!("{count} of {max}"),
    }
}

/// "3 von 10": a server's bots and how many it may have (GEL-292).
pub fn bots_count(count: usize, max: usize) -> String {
    emoji_count(count, max)
}

/// Who created the bot, when, and when its token was last used.
pub fn bots_created(by: Option<&str>, date: &str) -> String {
    match (get(), by) {
        (Locale::De, Some(name)) => format!("Erstellt von {name} am {date}"),
        (Locale::En, Some(name)) => format!("Created by {name} on {date}"),
        (Locale::De, None) => format!("Erstellt am {date}"),
        (Locale::En, None) => format!("Created on {date}"),
    }
}

pub fn bots_used(date: &str) -> String {
    match get() {
        Locale::De => format!("Token zuletzt benutzt: {date}"),
        Locale::En => format!("Token last used: {date}"),
    }
}

/// A bot's row buttons.
pub fn bots_edit_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} bearbeiten"),
        Locale::En => format!("Edit {name}"),
    }
}

pub fn bots_token_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Neues Token für {name}"),
        Locale::En => format!("New token for {name}"),
    }
}

pub fn bots_delete_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} löschen"),
        Locale::En => format!("Delete {name}"),
    }
}

/// Where a webhook's address ends (GEL-337); all of it shows only once.
pub fn webhooks_address_end(end: &str) -> String {
    match get() {
        Locale::De => format!("Adresse endet auf {end}"),
        Locale::En => format!("Address ends in {end}"),
    }
}

pub fn webhooks_token_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Neue Adresse für {name}"),
        Locale::En => format!("New address for {name}"),
    }
}

/// Over the address just made.
pub fn webhooks_secret_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Adresse von {name}"),
        Locale::En => format!("Address of {name}"),
    }
}

/// Over the token just made.
pub fn bots_secret_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Token von {name}"),
        Locale::En => format!("Token of {name}"),
    }
}

/// The server has as many emoji as it may have.
pub fn emoji_full(max: usize) -> String {
    match get() {
        Locale::De => format!("Dieser Server hat schon {max} Emojis."),
        Locale::En => format!("This server already has {max} emoji."),
    }
}

/// An emoji's row buttons; `name` with its colons, here and below.
pub fn emoji_rename_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} umbenennen"),
        Locale::En => format!("Rename {name}"),
    }
}

pub fn emoji_delete_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} löschen"),
        Locale::En => format!("Delete {name}"),
    }
}

/// The question before an emoji goes, and what goes with it.
pub fn emoji_delete_title(name: &str) -> String {
    format!("{}?", emoji_delete_label(name))
}

pub fn emoji_delete_message(name: &str) -> String {
    match get() {
        Locale::De => {
            format!("Reaktionen damit verschwinden, und in Nachrichten steht nur noch {name}.")
        }
        Locale::En => format!("Its reactions disappear, and messages show only {name}."),
    }
}

/// "Mitglieder ({count})".
pub fn members_title(count: usize) -> String {
    let n = crate::intl::count(count as u64);
    match get() {
        Locale::De => format!("Mitglieder ({n})"),
        Locale::En => format!("Members ({n})"),
    }
}

/// "Beigetreten am {date}" (GEL-166).
pub fn members_joined(date: &str) -> String {
    match get() {
        Locale::De => format!("Beigetreten am {date}"),
        Locale::En => format!("Joined {date}"),
    }
}

/// "Einladung {code} von {name}", or "Einladung {code}" once the inviter's
/// account is gone (GEL-166).
pub fn members_via_invite(code: &str, inviter: Option<&str>) -> String {
    match (get(), inviter) {
        (Locale::De, Some(name)) => format!("Einladung {code} von {name}"),
        (Locale::En, Some(name)) => format!("Invite {code} by {name}"),
        (Locale::De, None) => format!("Einladung {code}"),
        (Locale::En, None) => format!("Invite {code}"),
    }
}

/// "{n} ausgewählt": the members selected (GEL-121).
pub fn members_selected(count: usize) -> String {
    let n = crate::intl::count(count as u64);
    match get() {
        Locale::De => format!("{n} ausgewählt"),
        Locale::En => format!("{n} selected"),
    }
}

/// A member row's checkbox (GEL-121).
pub fn members_select(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} auswählen"),
        Locale::En => format!("Select {name}"),
    }
}

/// "{n} Mitglieder sperren": the bulk ban's question (GEL-121).
pub fn members_bulk_ban_title(count: usize) -> String {
    let n = crate::intl::count(count as u64);
    match get() {
        Locale::De => plural(
            count as u64,
            "1 Mitglied sperren".to_owned(),
            format!("{n} Mitglieder sperren"),
        ),
        Locale::En => plural(
            count as u64,
            "Ban 1 member".to_owned(),
            format!("Ban {n} members"),
        ),
    }
}

/// "{n} Mitglieder entfernen": the bulk kick's question (GEL-121).
pub fn members_bulk_kick_title(count: usize) -> String {
    let n = crate::intl::count(count as u64);
    match get() {
        Locale::De => plural(
            count as u64,
            "1 Mitglied entfernen".to_owned(),
            format!("{n} Mitglieder entfernen"),
        ),
        Locale::En => plural(
            count as u64,
            "Remove 1 member".to_owned(),
            format!("Remove {n} members"),
        ),
    }
}

/// "Nicht möglich bei: {names}": whom a bulk call refused (GEL-121).
pub fn members_bulk_refused(names: &str) -> String {
    match get() {
        Locale::De => format!("Nicht möglich bei: {names}"),
        Locale::En => format!("Not possible for: {names}"),
    }
}

/// "{n} Einladungslinks widerrufen" (GEL-121).
pub fn bans_revoked_all(count: usize) -> String {
    let n = crate::intl::count(count as u64);
    match get() {
        Locale::De => plural(
            count as u64,
            "1 Einladungslink widerrufen".to_owned(),
            format!("{n} Einladungslinks widerrufen"),
        ),
        Locale::En => plural(
            count as u64,
            "1 invite link revoked".to_owned(),
            format!("{n} invite links revoked"),
        ),
    }
}

/// "Gesperrt von {name}": who banned, in the ban list (GEL-118).
pub fn bans_banned_by(name: &str) -> String {
    match get() {
        Locale::De => format!("Gesperrt von {name}"),
        Locale::En => format!("Banned by {name}"),
    }
}

/// "Grund: {reason}": why, in the ban list (GEL-118).
pub fn bans_reason(reason: &str) -> String {
    match get() {
        Locale::De => format!("Grund: {reason}"),
        Locale::En => format!("Reason: {reason}"),
    }
}

/// "{name} wieder zulassen?"
pub fn bans_unban_title(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} wieder zulassen?"),
        Locale::En => format!("Let {name} back in?"),
    }
}

/// "Server „{name}“ endgültig löschen?"
pub fn danger_delete_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Server „{name}“ endgültig löschen?"),
        Locale::En => format!("Delete server “{name}” for good?"),
    }
}

/// "Server „{name}“ verlassen?"
pub fn danger_leave_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Server „{name}“ verlassen?"),
        Locale::En => format!("Leave server “{name}”?"),
    }
}

/// Since when the statistics count, and how to read them (GEL-288).
pub fn stats_since(date: &str) -> String {
    match get() {
        Locale::De => format!(
            "Gezählt wird seit dem {date}. Die letzte Woche läuft noch. „<3“ heißt weniger als 3: So kleine Zahlen könnten auf einzelne Personen hinweisen."
        ),
        Locale::En => format!(
            "Counted since {date}. The last week is still running. “<3” means fewer than 3: numbers that small could point to individual people."
        ),
    }
}

/// One bar of the statistics for screen readers.
pub fn stats_week(measure: &str, week: &str, count: &str) -> String {
    match get() {
        Locale::De => format!("{measure}, Woche ab {week}: {count}"),
        Locale::En => format!("{measure}, week from {week}: {count}"),
    }
}

/// "{count} Nachrichten" of a busy text channel.
pub fn stats_messages(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} {}", plural(count, "Nachricht", "Nachrichten")),
        Locale::En => format!("{n} {}", plural(count, "message", "messages")),
    }
}

/// "{count} Minuten" of a busy voice channel.
pub fn stats_minutes(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} {}", plural(count, "Minute", "Minuten")),
        Locale::En => format!("{n} {}", plural(count, "minute", "minutes")),
    }
}

/// When the template link was last saved, and what brings it up to date.
pub fn template_updated(date: &str) -> String {
    match get() {
        Locale::De => format!(
            "Stand vom {date}. Spätere Änderungen am Server kommen erst mit „Abgleichen“ in den Link."
        ),
        Locale::En => {
            format!("As of {date}. Later changes to the server reach the link only with “Sync”.")
        }
    }
}

/// "Kopieren ging nicht. Der Code ist {code}."
pub fn invites_copy_failed(code: &str) -> String {
    match get() {
        Locale::De => format!("Kopieren ging nicht. Der Code ist {code}."),
        Locale::En => format!("Couldn’t copy. The code is {code}."),
    }
}

/// "Aktionen für {name}".
pub fn moderation_menu_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Aktionen für {name}"),
        Locale::En => format!("Actions for {name}"),
    }
}

/// "{name} vom Server entfernen?"
pub fn moderation_kick_title(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} vom Server entfernen?"),
        Locale::En => format!("Remove {name} from the server?"),
    }
}

/// "{name} sperren?"
pub fn moderation_ban_title(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} sperren?"),
        Locale::En => format!("Ban {name}?"),
    }
}

/// `joinRequests.viaInviteFrom`: who made the link of a request (GEL-153).
pub fn join_requests_via_invite_from(name: &str) -> String {
    match get() {
        Locale::De => format!("über Einladung von {name}"),
        Locale::En => format!("via invite from {name}"),
    }
}

/// Who made an invite and when: "{name} · erstellt am {date}".
pub fn invites_created_by(name: &str, date: &str) -> String {
    match get() {
        Locale::De => format!("{name} · erstellt am {date}"),
        Locale::En => format!("{name} · created on {date}"),
    }
}

/// An invite's uses and expiry: "{uses}/{max} benutzt · {expiry}".
pub fn expiry_uses(uses: &str, max: &str, expiry: &str) -> String {
    match get() {
        Locale::De => format!("{uses}/{max} benutzt · {expiry}"),
        Locale::En => format!("{uses}/{max} used · {expiry}"),
    }
}

/// "läuft in 5 Minuten ab".
pub fn expiry_in_minutes(count: i64) -> String {
    let n = count.unsigned_abs();
    match get() {
        Locale::De => format!("läuft in {count} {} ab", plural(n, "Minute", "Minuten")),
        Locale::En => format!("expires in {count} {}", plural(n, "minute", "minutes")),
    }
}

/// "läuft in 3 Stunden ab".
pub fn expiry_in_hours(count: i64) -> String {
    let n = count.unsigned_abs();
    match get() {
        Locale::De => format!("läuft in {count} {} ab", plural(n, "Stunde", "Stunden")),
        Locale::En => format!("expires in {count} {}", plural(n, "hour", "hours")),
    }
}

/// "läuft in 6 Tagen ab".
pub fn expiry_in_days(count: i64) -> String {
    let n = count.unsigned_abs();
    match get() {
        Locale::De => format!("läuft in {count} {} ab", plural(n, "Tag", "Tagen")),
        Locale::En => format!("expires in {count} {}", plural(n, "day", "days")),
    }
}

/// "über „{role}“": a flag a custom role shows on through another role.
pub fn roles_inherited(role: &str) -> String {
    match get() {
        Locale::De => format!("über „{role}“"),
        Locale::En => format!("via “{role}”"),
    }
}

/// "Mitglieder ({count})": the custom role panel's second tab.
pub fn roles_tab_members(count: usize) -> String {
    let n = crate::intl::count(count as u64);
    match get() {
        Locale::De => format!("Mitglieder ({n})"),
        Locale::En => format!("Members ({n})"),
    }
}

/// "3 hinzufügen": the confirm of "Mitglieder hinzufügen" with the
/// members chosen.
pub fn roles_members_confirm_count(count: usize) -> String {
    let n = crate::intl::count(count as u64);
    match get() {
        Locale::De => format!("{n} hinzufügen"),
        Locale::En => format!("Add {n}"),
    }
}

/// "{name} entfernen": a holder's remove button in the role's Mitglieder.
pub fn roles_members_remove(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} entfernen"),
        Locale::En => format!("Remove {name}"),
    }
}

/// "{name} (Kopie)": the name "Rolle duplizieren" gives the copy.
pub fn roles_duplicate_name(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} (Kopie)"),
        Locale::En => format!("{name} (copy)"),
    }
}

/// "Keine Rolle passt zu „{query}“": the role list's filter found none.
pub fn roles_filter_none(query: &str) -> String {
    match get() {
        Locale::De => format!("Keine Rolle passt zu „{query}“"),
        Locale::En => format!("No role matches “{query}”"),
    }
}

/// "„{name}“ zum Administrator machen?"
pub fn roles_administrator_title(name: &str) -> String {
    match get() {
        Locale::De => format!("„{name}“ zum Administrator machen?"),
        Locale::En => format!("Make “{name}” an administrator?"),
    }
}

/// "„{name}“ nach oben": a role row's button that lifts it one place.
pub fn roles_move_up(name: &str) -> String {
    match get() {
        Locale::De => format!("„{name}“ nach oben"),
        Locale::En => format!("Move “{name}” up"),
    }
}

/// "„{name}“ nach unten".
pub fn roles_move_down(name: &str) -> String {
    match get() {
        Locale::De => format!("„{name}“ nach unten"),
        Locale::En => format!("Move “{name}” down"),
    }
}

/// "„{permission}“ für „{role}“ abschalten?": switching off a voice
/// right that disconnects people.
pub fn roles_voice_off_title(permission: &str, role: &str) -> String {
    match get() {
        Locale::De => format!("„{permission}“ für „{role}“ abschalten?"),
        Locale::En => format!("Switch off “{permission}” for “{role}”?"),
    }
}

/// "3 Personen im Sprachkanal verlieren das Recht und werden sofort
/// getrennt."
pub fn roles_voice_off_message(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            "1 Person im Sprachkanal verliert das Recht und wird sofort getrennt.".to_owned(),
            format!("{n} Personen im Sprachkanal verlieren das Recht und werden sofort getrennt."),
        ),
        Locale::En => plural(
            count,
            "1 person in a voice channel loses the permission and is disconnected at once."
                .to_owned(),
            format!(
                "{n} people in a voice channel lose the permission and are disconnected at once."
            ),
        ),
    }
}

/// "3 Mitglieder sehen dann keinen Kanal mehr.": switching off
/// `view_channels` on a custom role (GEL-103).
pub fn roles_view_off_message(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            "1 Mitglied sieht dann keinen Kanal mehr.".to_owned(),
            format!("{n} Mitglieder sehen dann keinen Kanal mehr."),
        ),
        Locale::En => plural(
            count,
            "1 member then sees no channel.".to_owned(),
            format!("{n} members then see no channel."),
        ),
    }
}

/// "Rolle „{name}“ löschen?"
pub fn roles_delete_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Rolle „{name}“ löschen?"),
        Locale::En => format!("Delete role “{name}”?"),
    }
}

/// "Rollen für {name}": a member's role picker.
pub fn members_roles_for(name: &str) -> String {
    match get() {
        Locale::De => format!("Rollen für {name}"),
        Locale::En => format!("Roles for {name}"),
    }
}

/// "30 Tage": a choice of [`prune_days`].
pub fn prune_day_option(days: u32) -> String {
    match get() {
        Locale::De => format!("{days} Tage"),
        Locale::En => format!("{days} days"),
    }
}

/// "Das entfernt 3 Mitglieder.": the prune dialog's count.
pub fn prune_count(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            "Das entfernt 1 Mitglied.".to_owned(),
            format!("Das entfernt {n} Mitglieder."),
        ),
        Locale::En => plural(
            count,
            "This removes 1 member.".to_owned(),
            format!("This removes {n} members."),
        ),
    }
}

/// "3 Mitglieder entfernen?": the prune's confirmation.
pub fn prune_confirm_title(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            "1 Mitglied entfernen?".to_owned(),
            format!("{n} Mitglieder entfernen?"),
        ),
        Locale::En => plural(
            count,
            "Remove 1 member?".to_owned(),
            format!("Remove {n} members?"),
        ),
    }
}

/// The hint under `confirm_name_label`: the name as it has to be typed.
pub fn confirm_name_hint(name: &str) -> String {
    match get() {
        Locale::De => format!("Gib „{name}“ ein, um zu bestätigen."),
        Locale::En => format!("Type “{name}” to confirm."),
    }
}

/// "Willkommenstext geändert": a change the audit log keeps no values of.
pub fn audit_changed(label: &str) -> String {
    match get() {
        Locale::De => format!("{label} geändert"),
        Locale::En => format!("{label} changed"),
    }
}

/// The length of the welcome text (GEL-156) or the rules (GEL-160),
/// unformatted, as on the profile.
pub fn server_text_count(length: usize, max: usize) -> String {
    directory_description_count(length, max)
}

/// `directory.descriptionCount`: "31 / 300 Zeichen"; counts stay
/// unformatted, as on the profile.
pub fn directory_description_count(length: usize, max: usize) -> String {
    match get() {
        Locale::De => format!("{length} / {max} Zeichen"),
        Locale::En => format!("{length} / {max} characters"),
    }
}

/// Who flagged the message: "Gemeldet von {name}" (GEL-136).
pub fn flags_by(name: &str) -> String {
    match get() {
        Locale::De => format!("Gemeldet von {name}"),
        Locale::En => format!("Flagged by {name}"),
    }
}

/// The open flags' badge for screen readers: "1 offene Meldung"
/// (GEL-136).
pub fn flags_count(count: u64) -> String {
    match get() {
        Locale::De => format!(
            "{count} {}",
            plural(count, "offene Meldung", "offene Meldungen")
        ),
        Locale::En => format!("{count} {}", plural(count, "open flag", "open flags")),
    }
}

/// `joinRequests.declineAllTitle`.
pub fn join_requests_decline_all_title(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Anfrage ablehnen?"),
            format!("{count} Anfragen ablehnen?"),
        ),
        Locale::En => plural(
            count,
            format!("Decline {count} request?"),
            format!("Decline {count} requests?"),
        ),
    }
}

/// `joinRequests.acceptedBy`: who answered a request (GEL-146).
pub fn join_requests_accepted_by(name: &str) -> String {
    match get() {
        Locale::De => format!("Angenommen von {name}"),
        Locale::En => format!("Accepted by {name}"),
    }
}

/// `joinRequests.declinedBy`.
pub fn join_requests_declined_by(name: &str) -> String {
    match get() {
        Locale::De => format!("Abgelehnt von {name}"),
        Locale::En => format!("Declined by {name}"),
    }
}

/// `joinRequests.count`: "1 offene Anfrage", the anchor's count for screen
/// readers.
pub fn join_requests_count(count: u64) -> String {
    match get() {
        Locale::De => format!(
            "{count} {}",
            plural(count, "offene Anfrage", "offene Anfragen")
        ),
        Locale::En => format!("{count} {}", plural(count, "open request", "open requests")),
    }
}

/// A choice of "Zeit bis AFK" (GEL-198), always of several minutes.
pub fn afk_minutes(minutes: u32) -> String {
    match get() {
        Locale::De => format!("{minutes} Minuten"),
        Locale::En => format!("{minutes} minutes"),
    }
}
