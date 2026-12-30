//! Server settings (web/src/i18n/catalogs/serverSettings.ts): name and
//! picture, roles, invites, members, bans, leaving and
//! deleting. The invite dialog the settings open and the member actions
//! keep the web's wording from its servers and members catalogs.

use crate::{Locale, get, plural};

crate::strings! {
    title = "Servereinstellungen" | "Server settings";
    load_failed = "Servereinstellungen nicht geladen." | "Server settings didn’t load.";

    // The pages of the server settings and what they hold.
    accent_none = "Keine" | "None";
    accent_own = "Eigene" | "Custom";
    banner_add = "Banner hinzufügen" | "Add banner";
    banner_change = "Banner ändern" | "Change banner";
    banner_remove = "Banner entfernen" | "Remove banner";
    icon_add = "Bild hinzufügen" | "Add picture";
    icon_change = "Bild ändern" | "Change picture";
    icon_remove = "Bild entfernen" | "Remove picture";
    description_add = "Beschreibung hinzufügen" | "Add a description";
    directory_edit_description = "Beschreibung bearbeiten" | "Edit description";
    group_server = "Server" | "Server";
    group_people = "Personen" | "People";
    group_safety = "Moderation" | "Moderation";
    group_more = "Mehr" | "More";
    page_open = "Offen" | "Open";
    page_profile = "Auftritt" | "Profile";
    page_greeting = "Regeln und Begrüßung" | "Rules and welcome";
    page_safety = "Schutz" | "Protection";
    page_bans = "Gesperrt" | "Banned";
    page_audit = "Verlauf" | "History";
    page_bots = "Bots und Webhooks" | "Bots and webhooks";
    page_handover = "Weitergeben oder löschen" | "Transfer or delete";
    nav_back = "Zurück zum Server" | "Back to the server";
    leave_title = "Änderungen speichern?" | "Save changes?";
    leave_stay = "Weiter bearbeiten" | "Keep editing";
    members_default_level = "Standard für neue Mitglieder" | "Default for new members";
    members_more = "Weitere Aktionen" | "More actions";
    permission_group_text = "Lesen und schreiben" | "Read and write";
    permission_group_voice = "Sprache" | "Voice";
    permission_group_moderation = "Moderation" | "Moderation";
    permission_group_server = "Verwaltung" | "Management";
    roles_adds = "Kann zusätzlich:" | "Can also:";
    roles_adds_nothing = "Kann nicht mehr als alle Mitglieder."
        | "Can do no more than every member.";
    roles_included_delete = "In „Nachrichten löschen“ enthalten" | "Included in “Delete messages”";
    roles_more = "Weitere Aktionen für die Rolle" | "More actions for the role";
    roles_tab_look = "Aussehen" | "Look";
    roles_tab_channels = "Kanäle" | "Channels";
    safety_pause = "Pausieren …" | "Pause…";
    safety_pause_title = "Beitritte pausieren" | "Pause joining";

    // The section anchors; the ids stay German.
    section_emoji = "Emoji" | "Emoji";
    section_roles = "Rollen" | "Roles";
    section_invites = "Einladungen" | "Invites";
    section_members = "Mitglieder" | "Members";

    general_name_label = "Servername" | "Server name";
    general_saving = "Wird gespeichert …" | "Saving…";
    /// Prevents: expecting it to overrule what members chose.
    general_notify_hint = "Für alle ohne eigene Einstellung."
        | "For everyone without a setting of their own.";
    adult_label = "18+-Server" | "18+ server";
    /// Prevents: taking the server out of the directory by accident.
    adult_hint = "Fragt nach dem Alter. Nicht im Verzeichnis."
        | "Asks for the age. Not in the directory.";
    /// The accent colour the server suggests (GEL-232).
    accent_label = "Akzentfarbe" | "Accent colour";
    afk_channel_label = "Kanal für Abwesende" | "AFK channel";
    afk_hidden = "Kanal für dich unsichtbar" | "Channel hidden from you";
    afk_time_label = "Abwesend nach" | "Time until AFK";
    /// The text on top of the overview (GEL-156).
    welcome_text_label = "Willkommenstext" | "Welcome text";
    /// Of the welcome text and the rules.
    server_text_preview = "Vorschau" | "Preview";
    /// "Regeln" (GEL-160): the text, whether members have to accept it, and
    /// for the owner "Alle erneut fragen".
    rules_required_label = "Regeln müssen akzeptiert werden" | "Members must accept the rules";
    /// Prevents: expecting members to be asked again.
    rules_required_hint = "Gilt nur für neue Mitglieder." | "Applies to new members only.";
    rules_ask_again = "Alle erneut fragen" | "Ask everyone again";
    rules_ask_again_title = "Alle erneut fragen?" | "Ask everyone again?";
    rules_ask_again_message = "Alle außer dir können erst danach wieder schreiben." | "Everyone but you can write again only after that.";
    rules_asked_again = "Alle werden gefragt." | "Everyone will be asked.";
    /// The lines that say who joined (GEL-138).
    welcome_label = "Willkommensnachrichten" | "Welcome messages";
    /// Prevents: expecting a direct message.
    welcome_hint = "Zeigt im Kanal, wer beitritt." | "Shows in the channel who joins.";
    welcome_no_channel = "Dafür braucht der Server einen Textkanal."
        | "The server needs a text channel for this.";
    welcome_channel_label = "Kanal für Willkommensnachrichten" | "Channel for welcome messages";
    welcome_limited = "Neue Mitglieder sehen diesen Kanal nicht."
        | "New members can’t see this channel.";
    icon_uploading = "Wird hochgeladen …" | "Uploading…";
    icon_pick_label = "Serverbild auswählen" | "Choose server picture";
    banner_pick_label = "Banner auswählen" | "Choose banner";

    // Bots (GEL-292).
    bots_title = "Bots" | "Bots";
    webhooks_title = "Webhooks" | "Webhooks";
    bots_docs = "Anleitung für Programme" | "Guide for programs";
    bots_loading = "Bots werden geladen …" | "Loading bots…";
    bots_load_failed = "Bots nicht geladen." | "Bots not loaded.";
    bots_empty = "Noch keine Bots." | "No bots yet.";
    /// At ten, the most a server may have.
    bots_full = "Höchstens 10 Bots." | "At most 10 bots.";
    bots_create = "Bot erstellen" | "Create bot";
    bots_creating = "Wird erstellt …" | "Creating…";
    bots_name_label = "Name" | "Name";
    bots_unused = "Token noch nicht benutzt" | "Token not used yet";
    bots_edit = "Bot bearbeiten" | "Edit bot";
    bots_picture_upload = "Bild hochladen" | "Upload picture";
    bots_picture_pick = "Bild für den Bot auswählen" | "Choose a picture for the bot";
    bots_token_message = "Das alte Token gilt dann nicht mehr." | "The old token stops working.";
    bots_token_confirm = "Neues Token" | "New token";
    bots_token_refused = "Dieser Bot hat mehr Rechte als du."
        | "This bot has more permissions than you.";
    /// Prevents: closing the dialog without the token.
    bots_secret_lead = "Nur jetzt sichtbar. Kopiere das Token." | "Visible only now. Copy the token.";
    bots_secret_field = "Token" | "Token";
    bots_secret_copy = "Token kopieren" | "Copy token";
    secret_done = "Fertig" | "Done";
    bots_delete_message = "Seine Nachrichten bleiben." | "Its messages stay.";
    // Integrationen: addresses other services post to (GEL-337).
    webhooks_docs = "Anleitung für Dienste" | "Guide for services";
    webhooks_loading = "Webhooks werden geladen …" | "Loading webhooks…";
    webhooks_load_failed = "Webhooks nicht geladen." | "Webhooks not loaded.";
    webhooks_empty = "Noch keine Webhooks." | "No webhooks yet.";
    /// At ten, the most a channel may have, or fifty, a server's.
    webhooks_full = "Höchstens 10 je Kanal und 50 je Server."
        | "At most 10 per channel and 50 per server.";
    webhooks_create = "Webhook erstellen" | "Create webhook";
    webhooks_channel_label = "Kanal" | "Channel";
    webhooks_edit = "Webhook bearbeiten" | "Edit webhook";
    webhooks_picture_pick = "Bild für den Webhook auswählen" | "Choose a picture for the webhook";
    webhooks_mentions = "Erwähnungen erlauben" | "Allow mentions";
    /// Prevents: letting a program notify everyone.
    webhooks_mentions_hint = "Darf @everyone, @here und Rollen erwähnen."
        | "May mention @everyone, @here and roles.";
    webhooks_mentions_refused = "Dafür musst du selbst alle erwähnen dürfen." | "You must be allowed to mention everyone yourself.";
    webhooks_token_message = "Die alte Adresse gilt dann nicht mehr."
        | "The old address stops working.";
    webhooks_token_confirm = "Neue Adresse" | "New address";
    webhooks_token_refused = "Dieser Webhook hat mehr Rechte als du."
        | "This webhook has more permissions than you.";
    /// Prevents: closing the dialog without the address.
    webhooks_secret_lead = "Nur jetzt sichtbar. Kopiere die Adresse." | "Visible only now. Copy the address.";
    webhooks_secret_field = "Adresse" | "Address";
    webhooks_secret_copy = "Adresse kopieren" | "Copy address";
    webhooks_delete_message = "Seine Nachrichten bleiben." | "Its messages stay.";
    emoji_add = "Emoji hinzufügen" | "Add emoji";
    emoji_pick_label = "Bild für das Emoji auswählen" | "Choose a picture for the emoji";
    emoji_name_label = "Name" | "Name";
    /// Prevents: a name that is refused.
    emoji_name_hint = "2 bis 32 Buchstaben, Ziffern oder Unterstriche."
        | "2 to 32 letters, digits or underscores.";
    emoji_name_invalid = "2 bis 32 Buchstaben (a–z), Ziffern oder Unterstriche." | "2 to 32 letters (a–z), digits or underscores.";
    emoji_name_taken = "Ein Emoji dieses Servers heißt schon so."
        | "An emoji of this server already has this name.";
    emoji_delete_message = "Reaktionen damit verschwinden." | "Reactions with it disappear.";
    emoji_submit = "Hinzufügen" | "Add";
    emoji_adding = "Wird hinzugefügt …" | "Adding…";
    emoji_rename = "Emoji umbenennen" | "Rename emoji";
    emoji_too_large = "Das Bild darf höchstens 256 KiB groß sein."
        | "The picture can be 256 KiB at most.";
    emoji_animated = "Animierte Bilder gehen nicht." | "Animated pictures don’t work.";

    permission_administrator_label = "Administrator" | "Administrator";
    /// Prevents: giving away more than intended.
    permission_administrator_hint = "Alle Rechte, alle Kanäle." | "All permissions, all channels.";
    permission_view_channels_label = "Kanäle sehen" | "View channels";
    /// Prevents: locking the role out of everything.
    permission_view_channels_hint = "Ohne dieses Recht ist kein Kanal sichtbar."
        | "Without it, no channel is visible.";
    permission_manage_server_label = "Server verwalten" | "Manage server";
    /// Prevents: giving away more than intended.
    permission_manage_server_hint = "Name, Bild, Beschreibung, Einladungen und Rollen ändern."
        | "Change name, picture, description, invites and roles.";
    permission_manage_channels_label = "Kanäle verwalten" | "Manage channels";
    /// Prevents: giving away more than intended.
    permission_manage_channels_hint = "Erstellen, ändern, löschen, auf Rollen beschränken."
        | "Create, change, delete, limit to roles.";
    permission_manage_messages_label = "Nachrichten löschen" | "Delete messages";
    /// Prevents: taking it for deleting alone.
    permission_manage_messages_hint = "Auch Vorschauen entfernen und anpinnen."
        | "Also remove previews and pin.";
    permission_pin_messages_label = "Nachrichten anpinnen" | "Pin messages";
    permission_mention_everyone_label = "@everyone und @here" | "@everyone and @here";
    /// Prevents: letting anyone notify the whole server.
    permission_mention_everyone_hint = "Alle auf einmal benachrichtigen."
        | "Notify everyone at once.";
    permission_send_messages_label = "Nachrichten schreiben" | "Send messages";
    permission_send_files_label = "Dateien senden" | "Send files";
    permission_add_reactions_label = "Reagieren" | "Add reactions";
    permission_embed_links_label = "Link-Vorschauen" | "Embed links";
    /// Prevents: taking it for the right to send links.
    permission_embed_links_hint = "Eigene Links zeigen Titel und Bild."
        | "Own links show title and picture.";
    permission_read_history_label = "Ältere Nachrichten lesen" | "Read older messages";
    /// Prevents: taking it for the right to read at all.
    permission_read_history_hint = "Nachrichten von vor dem Beitritt lesen."
        | "Read messages from before joining.";
    permission_join_voice_label = "Sprachkanälen beitreten" | "Join voice channels";
    permission_speak_label = "Sprechen" | "Speak";
    permission_camera_label = "Kamera" | "Camera";
    permission_voice_activity_label = "Sprachaktivierung" | "Voice activity";
    /// Prevents: muting members who have no key set.
    permission_voice_activity_hint = "Ohne dieses Recht nur Push-to-Talk."
        | "Without it, push-to-talk only.";
    permission_go_live_label = "Live gehen" | "Go Live";
    /// Prevents: taking it for the camera.
    permission_go_live_hint = "Bildschirm oder Fenster zeigen." | "Show a screen or window.";
    permission_moderate_members_label = "Mitglieder moderieren" | "Moderate members";
    /// Prevents: giving away more than intended.
    permission_moderate_members_hint = "Entfernen, sperren, Beitrittsanfragen beantworten."
        | "Remove, ban, answer join requests.";
    permission_create_invites_label = "Einladen" | "Create invites";
    /// Prevents: taking it for inviting bots.
    permission_create_invites_hint = "Einladungslinks erstellen." | "Create invite links.";

    roles_new = "Neue Rolle" | "New role";
    roles_delete = "Rolle löschen" | "Delete role";
    roles_name_label = "Name" | "Name";
    roles_color_label = "Farbe" | "Colour";
    roles_hoist_label = "Getrennt in der Mitgliederliste" | "Separate in the member list";
    roles_mentionable_label = "Jeder darf diese Rolle erwähnen"
        | "Anyone can mention this role";
    /// The option that lets members give themselves the role (GEL-163).
    roles_self_assignable_label = "Mitglieder können sie selbst wählen"
        | "Members can choose it themselves";
    /// Prevents: looking for where members choose.
    roles_self_assignable_hint = "Steht unter „Rollen wählen“ im Servermenü."
        | "Listed under “Choose roles” in the server menu.";
    /// Prevents: looking for why the switch is off.
    roles_self_assignable_note = "Nur für Rollen ohne Rechte" | "Only for roles without permissions";
    /// Why such a role's permission switches are off.
    roles_self_assignable_lock = "Selbst wählbare Rollen haben keine Rechte."
        | "Roles members can choose have no permissions.";
    roles_self_assignable_refused = "Nur Rollen ohne Rechte können Mitglieder selbst wählen."
        | "Members can only pick roles without permissions.";
    roles_description_label = "Beschreibung" | "Description";
    roles_permissions_label = "Rechte" | "Permissions";
    roles_owner_text = "Hat immer alle Rechte." | "Always has every permission.";
    roles_delete_message = "Mitglieder verlieren ihre Rechte." | "Members lose its permissions.";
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
    roles_color_gradient = "Farbverlauf" | "Gradient";
    roles_color2_label = "Zweite Farbe" | "Second colour";
    /// One standard emoji after its holders' names (GEL-82).
    roles_icon_label = "Rollensymbol" | "Role icon";
    roles_icon_pick = "Symbol wählen" | "Choose icon";
    roles_icon_remove = "Symbol entfernen" | "Remove icon";
    roles_duplicate = "Rolle duplizieren" | "Duplicate role";
    roles_filter = "Rollen filtern" | "Filter roles";
    roles_locked_rank = "Nur höhere Rollen können sie ändern." | "Only higher roles can change it.";
    roles_not_held = "Hast du selbst nicht" | "You don't hold this";
    roles_own_manage_server = "Du würdest dir „Server verwalten“ selbst wegnehmen."
        | "You would take “Manage server” away from yourself.";
    roles_owner_only = "Nur der Inhaber" | "Owner only";
    roles_administrator_message = "Bekommt alle Rechte, nur nicht Löschen und Übergeben." | "Gets every permission except deleting and transferring.";
    roles_administrator_confirm = "Administrator geben" | "Grant Administrator";
    roles_undo = "Rückgängig" | "Undo";
    roles_voice_off_confirm = "Ausschalten" | "Turn off";
    roles_view_off_title = "„Kanäle sehen“ ausschalten?" | "Turn off “View channels”?";
    roles_view_off_base_message = "Mitglieder ohne andere Rolle sehen dann keinen Kanal."
        | "Members without another role then see no channel.";
    roles_view_off_confirm = "Ausschalten" | "Turn off";
    roles_own_manage_title = "„Server verwalten“ an deiner eigenen Rolle ausschalten?" | "Turn off “Manage server” on your own role?";
    roles_own_manage_message = "Ohne andere Rolle verlierst du das Recht." | "Without another role you lose the permission.";
    roles_own_manage_confirm = "Ausschalten" | "Turn off";
    roles_members_add = "Mitglieder hinzufügen" | "Add members";
    roles_members_search = "Mitglieder suchen" | "Search members";
    roles_members_empty = "Noch niemand." | "Nobody yet.";
    roles_members_none_found = "Niemand gefunden." | "Nobody found.";
    roles_members_limit = "Höchstens 50 auf einmal." | "At most 50 at once.";
    roles_members_confirm = "Hinzufügen" | "Add";
    /// The role editor's button that previews the server as the role
    /// (GEL-110).
    roles_preview = "Als diese Rolle ansehen" | "View as this role";
    /// The channels a custom role adds to "Alle Mitglieder" (GEL-110).
    roles_reach_unlocks = "Sieht diese Kanäle" | "Sees these channels";
    /// The channels "Alle Mitglieder" sees (GEL-110).
    roles_reach_sees = "Sieht" | "Sees";
    roles_reach_writes = "Darf schreiben in" | "May write in";
    roles_reach_speaks = "Darf sprechen in" | "May speak in";
    roles_reach_none = "Keine Kanäle" | "No channels";

    invites_create = "Neuen Link erstellen" | "Create new link";
    approval_label = "Beitritt nur mit Freigabe" | "Join only with approval";
    /// Prevents: expecting every link to ask.
    approval_hint = "Links von Moderatoren lassen weiter direkt beitreten."
        | "Moderators’ links still let people join directly.";
    approval_admits_directly = "Direkter Beitritt" | "Joins directly";
    invites_loading = "Einladungen werden geladen …" | "Loading invites…";
    invites_load_failed = "Einladungen nicht geladen." | "Invites didn’t load.";
    invites_empty = "Keine aktiven Einladungen." | "No active invites.";
    invites_revoke_title = "Link widerrufen?" | "Revoke link?";
    invites_revoke_message = "Mitglieder bleiben." | "Members stay.";
    invites_revoke = "Widerrufen" | "Revoke";
    invites_revoked = "Link widerrufen." | "Link revoked.";

    members_owner = "Inhaber" | "Owner";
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
    members_none_match = "Keine Mitglieder gefunden." | "No members found.";
    // How a member joined, for moderators (GEL-166).
    members_via_directory = "Verzeichnis" | "Directory";
    members_via_request = "Beitrittsanfrage" | "Join request";
    members_via_created = "Hat den Server erstellt" | "Created the server";
    members_via_unknown = "Unbekannt" | "Unknown";

    /// What a ban does and does not stop (GEL-121).
    /// Prevents: expecting a second account to be kept out.
    bans_hint = "Gilt für das Konto, nicht für das Gerät."
        | "Applies to the account, not the device.";
    /// Under the hint, for `manage_server` while someone is banned
    /// (GEL-121).
    bans_revoke_all = "Alle aktiven Einladungslinks widerrufen" | "Revoke all active invite links";
    bans_revoke_all_title = "Alle aktiven Einladungslinks widerrufen?" | "Revoke all active invite links?";
    bans_revoke_all_message = "Mit diesen Links kann niemand mehr beitreten."
        | "Nobody can join with these links any more.";
    bans_revoke_all_none = "Keine aktiven Einladungslinks." | "No active invite links.";
    bans_loading = "Sperren werden geladen …" | "Loading bans…";
    bans_load_failed = "Sperren nicht geladen." | "Bans didn’t load.";
    bans_empty = "Niemand ist gesperrt." | "Nobody is banned.";
    bans_unban_message = "Kann mit einer Einladung wieder beitreten."
        | "Can join again with an invite.";
    bans_unban = "Entsperren" | "Unban";
    /// [`bans_banned_by`] for a ban whose issuer's account is gone (GEL-118).
    bans_deleted_account = "Gesperrt von einem gelöschten Konto" | "Banned by a deleted account";

    /// Prevents: deleting the server to leave it.
    danger_owner_hint = "Lässt sich nicht rückgängig machen." | "This can’t be undone.";
    danger_delete_message = "Löscht alle Kanäle und Nachrichten."
        | "Deletes all channels and messages.";
    danger_delete = "Server löschen" | "Delete server";
    danger_leave_confirm = "Verlassen" | "Leave";
    danger_leave = "Server verlassen" | "Leave server";

    // Member actions (web members moderation.*).
    moderation_kick = "Vom Server entfernen" | "Remove from server";
    moderation_ban = "Sperren" | "Ban";
    moderation_kick_message = "Kann mit einer Einladung wieder beitreten."
        | "Can join again with an invite.";

    // Failed actions (web servers error.*).
    error_invite_not_revoked = "Einladung nicht widerrufen." | "Invite not revoked.";
    error_member_not_banned = "Mitglied nicht gesperrt." | "Member not banned.";
    error_member_not_unbanned = "Mitglied nicht entsperrt." | "Member not unbanned.";

    // An invite in the list (web servers expiry.*).
    expiry_never = "läuft nie ab" | "never expires";
    expiry_expired = "abgelaufen" | "expired";

    // Handing the server on (web serverSettings transfer.*, #519).
    transfer_title = "Server übergeben" | "Transfer server";
    /// Prevents: fearing to lose the server altogether.
    transfer_hint = "Du bleibst Mitglied." | "You stay a member.";
    transfer_no_member = "Lade zuerst jemanden ein." | "Invite someone first.";
    transfer_open = "Übergeben …" | "Transfer…";
    transfer_member = "Neuer Inhaber" | "New owner";
    transfer_submit = "Übergeben" | "Transfer";
    transfer_pending = "Wird übergeben …" | "Transferring…";
    transfer_message = "Nur der neue Inhaber kann das rückgängig machen."
        | "Only the new owner can undo this.";
    transfer_search = "Neuen Inhaber suchen" | "Search for the new owner";
    transfer_change = "Ändern" | "Change";
    /// Typed before a server is deleted or handed on (GEL-134).
    confirm_name_label = "Name des Servers zur Bestätigung" | "Server name to confirm";

    // Inaktive Mitglieder entfernen (web serverSettings prune.*, GEL-126).
    prune_open = "Inaktive entfernen" | "Remove inactive";
    prune_title = "Inaktive Mitglieder entfernen" | "Remove inactive members";
    /// Prevents: removing members who are only quiet.
    prune_hint = "Ohne Nachricht, Reaktion oder Anruf in dieser Zeit."
        | "No message, reaction or call in this time.";
    prune_days = "Zeitraum ohne Aktivität" | "Inactive for";
    prune_roles = "Mitglieder mit Rollen einbeziehen" | "Include members with roles";
    prune_counting = "Wird gezählt …" | "Counting…";
    prune_count_failed = "Anzahl nicht geladen." | "Count didn’t load.";
    prune_submit = "Entfernen" | "Remove";
    prune_pending = "Wird entfernt …" | "Removing…";
    prune_confirm_message = "Sie werden nicht gesperrt." | "They are not banned.";

    // Verzeichnis (web serverSettings directory.* and joinRequests.*, #520).
    section_directory = "Verzeichnis" | "Directory";
    directory_off = "Der Betreiber hat das Verzeichnis ausgeschaltet." | "The operator has switched the directory off.";
    directory_loading = "Eintrag wird geladen …" | "Loading the listing…";
    directory_load_failed = "Eintrag nicht geladen." | "Listing didn’t load.";
    directory_delisted = "Vom Betreiber aus dem Verzeichnis genommen." | "Removed from the directory by the operator.";
    directory_adult = "18+-Server stehen nicht im Verzeichnis."
        | "18+ servers are not in the directory.";
    directory_listed = "Im Verzeichnis zeigen" | "Show in the directory";
    directory_description = "Beschreibung" | "Description";
    directory_description_required = "Im Verzeichnis braucht der Server eine Beschreibung."
        | "A server in the directory needs a description.";
    directory_description_invalid = "Enthält nicht erlaubte Zeichen."
        | "Contains characters that aren’t allowed.";
    directory_description_too_long = "Die Beschreibung ist zu lang."
        | "The description is too long.";
    directory_language = "Sprache" | "Language";
    directory_language_pick = "Sprache wählen" | "Choose a language";
    directory_language_required = "Wähle eine Sprache." | "Choose a language.";
    directory_topic = "Kategorie" | "Category";
    directory_topic_pick = "Kategorie wählen" | "Choose a category";
    directory_topic_required = "Wähle eine Kategorie." | "Choose a category.";
    directory_join_mode = "Beitritt" | "Joining";
    directory_join_open = "Offen" | "Open";
    directory_join_request = "Auf Anfrage" | "On request";
    /// What a request to join has to say (GEL-150).
    directory_join_approval = "Auf Anfrage, siehe Einladungen." | "On request, see Invites.";
    directory_prompt = "Frage an Anfragende" | "Question for requesters";
    directory_prompt_invalid = "Die Frage enthält ungültige Zeichen."
        | "The question contains invalid characters.";
    directory_prompt_too_long = "Die Frage ist zu lang." | "The question is too long.";
    directory_message_required = "Nachricht erforderlich" | "Message required";
    directory_tag = "Server-Tag" | "Server tag";
    /// Prevents: a tag that is refused.
    directory_tag_hint = "2 bis 4 Buchstaben oder Ziffern." | "2 to 4 letters or digits.";
    directory_tag_emoji = "Emoji für das Server-Tag" | "Emoji for the server tag";
    directory_tag_required = "2 bis 4 Buchstaben oder Ziffern." | "2 to 4 letters or digits.";
    directory_tag_invalid = "2 bis 4 Buchstaben oder Ziffern." | "2 to 4 letters or digits.";
    join_requests_title = "Beitrittsanfragen" | "Join requests";
    join_requests_loading = "Anfragen werden geladen …" | "Loading requests…";
    join_requests_load_failed = "Anfragen nicht geladen." | "Requests didn’t load.";
    join_requests_empty = "Keine offenen Anfragen." | "No open requests.";
    join_requests_accept = "Annehmen" | "Accept";
    join_requests_decline = "Ablehnen" | "Decline";
    join_requests_ask = "Rückfrage stellen" | "Ask a question";
    join_requests_via_invite = "über eine Einladung" | "via an invite";
    join_requests_open = "Offen" | "Open";
    join_requests_history = "Frühere Anfragen" | "Earlier requests";
    join_requests_decline_all = "Alle ablehnen" | "Decline all";
    join_requests_decline_all_message = "Erneut anfragen geht erst nach 7 Tagen."
        | "They can ask again only after 7 days.";
    join_requests_history_loading = "Anfragen werden geladen …" | "Loading requests…";
    join_requests_history_failed = "Frühere Anfragen nicht geladen." | "Earlier requests not loaded.";
    join_requests_history_empty = "In 30 Tagen keine Anfragen." | "No requests in 30 days.";
    join_requests_history_more_failed = "Weitere Anfragen nicht geladen." | "More requests not loaded.";
    join_requests_more = "Mehr laden" | "Load more";
    join_requests_loading_more = "Wird geladen …" | "Loading…";
    join_requests_accepted = "Angenommen" | "Accepted";
    join_requests_declined = "Abgelehnt" | "Declined";

    // Sicherheit (web serverSettings safety.*, GEL-154).
    // Vorlagen (GEL-142).
    // Statistik (GEL-288).
    section_stats = "Statistik" | "Statistics";
    stats_loading = "Statistik wird geladen …" | "Loading the statistics…";
    stats_load_failed = "Statistik nicht geladen." | "Statistics didn’t load.";
    stats_active = "Aktive Mitglieder" | "Active members";
    stats_joins = "Neue Mitglieder" | "New members";
    stats_leaves = "Austritte" | "Members who left";
    stats_requests = "Beitrittsanfragen" | "Join requests";
    stats_fewer = "weniger als 3" | "fewer than 3";
    stats_text_channels = "Aktivste Textkanäle, 4 Wochen" | "Most active text channels, 4 weeks";
    stats_voice_channels = "Aktivste Sprachkanäle, 4 Wochen"
        | "Most active voice channels, 4 weeks";
    stats_no_messages = "Noch keine Nachrichten." | "No messages yet.";
    stats_no_voice = "Noch keine Anrufe." | "No calls yet.";
    stats_few_messages = "weniger als 3 Nachrichten" | "fewer than 3 messages";
    stats_few_minutes = "weniger als 3 Minuten" | "fewer than 3 minutes";

    // Vorlagen (GEL-142).
    section_template = "Vorlagen" | "Templates";
    template_load_failed = "Vorlage nicht geladen." | "Template didn’t load.";
    template_create = "Vorlagenlink erstellen" | "Create template link";
    template_link_label = "Vorlagenlink" | "Template link";
    template_copy = "Link kopieren" | "Copy link";
    template_sync = "Abgleichen" | "Sync";
    template_sync_title = "Vorlagenlink abgleichen" | "Sync template link";
    template_contents = "Ohne Nachrichten, Mitglieder und Bilder."
        | "Without messages, members and pictures.";
    template_limited = "Der Link verrät auch diese eingeschränkten Kanäle:"
        | "The link also reveals these limited channels:";
    template_saving = "Wird gespeichert …" | "Saving…";
    template_created = "Vorlagenlink erstellt." | "Template link created.";
    template_synced = "Vorlagenlink abgeglichen." | "Template link synced.";
    template_delete = "Löschen" | "Delete";
    template_delete_title = "Vorlagenlink löschen?" | "Delete template link?";
    template_delete_message = "Server daraus bleiben." | "Servers made from it stay.";
    template_deleted = "Vorlagenlink gelöscht." | "Template link deleted.";
    template_delete_failed = "Vorlagenlink nicht gelöscht." | "Template link not deleted.";
    template_copy_failed = "Nicht kopiert. Kopiere den Link von Hand." | "Not copied. Copy the link by hand.";
    section_flags = "Gemeldete Nachrichten" | "Flagged messages";
    flags_loading = "Meldungen werden geladen …" | "Loading flags…";
    flags_load_failed = "Meldungen nicht geladen." | "Reports didn’t load.";
    flags_by_unnamed = "Gemeldet, ohne Namen" | "Flagged, name not shown";
    flags_empty = "Keine offenen Meldungen." | "No open flags.";
    flags_go = "Zur Nachricht" | "Go to message";
    flags_deleted = "Gelöscht" | "Deleted";
    flags_done = "Erledigt" | "Done";
    flags_delete = "Nachricht löschen" | "Delete message";
    safety_mention_label = "Erwähnungen pro Nachricht" | "Mentions per message";
    /// Prevents: a number that is refused, or 0 for no limit.
    safety_mention_hint = "5 bis 100, leer heißt kein Limit." | "5 to 100, empty means no limit.";
    safety_words_label = "Gesperrte Wörter in Namen" | "Blocked words in names";
    /// Prevents: separating the words with commas.
    safety_words_hint = "Ein Wort pro Zeile, auch als Namensteil." | "One word per line, also as part of a name.";
    safety_mention_invalid = "5 bis 100 oder leer." | "5 to 100 or empty.";
    safety_words_too_many = "Höchstens 100 Wörter." | "At most 100 words.";
    safety_words_too_long = "Ein Wort darf höchstens 32 Zeichen haben."
        | "A word can have at most 32 characters.";
    safety_words_invalid = "Enthält nicht erlaubte Zeichen."
        | "Contains characters that aren’t allowed.";
    safety_loading = "Einstellungen werden geladen …" | "Loading the settings…";
    safety_load_failed = "Einstellungen nicht geladen." | "Settings didn’t load.";
    /// The marker on a member whose name holds a blocked word.
    safety_flagged = "Name enthält ein gesperrtes Wort" | "Name contains a blocked word";
    /// Raid protection (GEL-157): how long new members wait, and how old
    /// an account must be, before they write, react or join voice.
    safety_wait_label = "Wartezeit für neue Mitglieder" | "Waiting period for new members";
    /// Prevents: expecting new members to be kept out.
    safety_wait_hint = "Neue Mitglieder können so lange nur lesen."
        | "New members can only read that long.";
    safety_age_label = "Konto muss älter sein als" | "Account must be older than";
    /// Prevents: expecting younger accounts to be kept out.
    safety_age_hint = "Jüngere Konten können nur lesen." | "Newer accounts can only read.";
    safety_off = "Aus" | "Off";
    safety_5_minutes = "5 Min." | "5 min";
    safety_10_minutes = "10 Min." | "10 min";
    safety_1_hour = "1 Std." | "1 h";
    safety_1_day = "1 Tag" | "1 day";
    safety_7_days = "1 Woche" | "1 week";
    // Audit-Log (GEL-140): who did what in the server, newest first.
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
    audit_loading = "Verlauf wird geladen …" | "Loading the history…";
    audit_load_failed = "Verlauf nicht geladen." | "History not loaded.";
    audit_empty = "Noch keine Einträge." | "No entries yet.";
    audit_empty_filtered = "Keine Einträge für diese Filter." | "No entries match these filters.";
    audit_more = "Mehr laden" | "Load more";
    audit_more_loading = "Wird geladen …" | "Loading…";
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
    audit_field_permissions = "Rechte" | "Permissions";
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
    audit_field_topic = "Kategorie" | "Category";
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

/// "3 von 50": a server's own emoji and how many it may have (GEL-349).
pub fn emoji_count(count: usize, max: usize) -> String {
    match get() {
        Locale::De => format!("{count} von {max}"),
        Locale::En => format!("{count} of {max}"),
    }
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
        Locale::De => format!("Höchstens {max} Emojis."),
        Locale::En => format!("At most {max} emoji."),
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

/// "{name} entsperren?"
pub fn bans_unban_title(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} entsperren?"),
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
        Locale::De => format!("Gezählt seit {date}. „<3“ heißt weniger als 3."),
        Locale::En => format!("Counted since {date}. “<3” means fewer than 3."),
    }
}

/// How many "aktiv" were: a number, "Weniger als 3" or "Niemand".
fn active(count: Option<u64>) -> String {
    match (get(), count) {
        (Locale::De, None) => "Weniger als 3 waren".into(),
        (Locale::De, Some(0)) => "Niemand war".into(),
        (Locale::De, Some(n)) => format!("{} waren", crate::intl::count(n)),
        (Locale::En, None) => "Fewer than 3 were".into(),
        (Locale::En, Some(0)) => "Nobody was".into(),
        (Locale::En, Some(n)) => format!("{} were", crate::intl::count(n)),
    }
}

/// "5 waren diese Woche aktiv", in the first week.
pub fn stats_active_now(count: Option<u64>) -> String {
    let active = active(count);
    match get() {
        Locale::De => format!("{active} diese Woche aktiv"),
        Locale::En => format!("{active} active this week"),
    }
}

/// "43 waren letzte Woche aktiv, 2 mehr als in der Vorwoche".
pub fn stats_active_last(count: Option<u64>, before: Option<Option<u64>>) -> String {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let active = active(count);
    let mut said = match get() {
        Locale::De => format!("{active} letzte Woche aktiv"),
        Locale::En => format!("{active} active last week"),
    };
    // What is not told is not compared either.
    if let (Some(now), Some(Some(before))) = (count, before) {
        let n = crate::intl::count(now.abs_diff(before));
        said += &match (get(), now.cmp(&before)) {
            (Locale::De, Greater) => format!(", {n} mehr als in der Vorwoche"),
            (Locale::De, Less) => format!(", {n} weniger als in der Vorwoche"),
            (Locale::De, Equal) => ", wie in der Vorwoche".into(),
            (Locale::En, Greater) => format!(", {n} more than the week before"),
            (Locale::En, Less) => format!(", {n} fewer than the week before"),
            (Locale::En, Equal) => ", as many as the week before".into(),
        };
    }
    said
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
        Locale::De => format!("Stand vom {date}"),
        Locale::En => format!("As of {date}"),
    }
}

/// "Nicht kopiert. Der Code ist {code}."
pub fn invites_copy_failed(code: &str) -> String {
    match get() {
        Locale::De => format!("Nicht kopiert. Der Code ist {code}."),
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

/// "„{permission}“ für „{role}“ ausschalten?": switching off a voice
/// right that disconnects people.
pub fn roles_voice_off_title(permission: &str, role: &str) -> String {
    match get() {
        Locale::De => format!("„{permission}“ für „{role}“ ausschalten?"),
        Locale::En => format!("Turn off “{permission}” for “{role}”?"),
    }
}

/// "3 Personen im Sprachkanal verlieren das Recht und werden sofort
/// getrennt."
pub fn roles_voice_off_message(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => plural(
            count,
            "1 Person im Sprachkanal wird sofort getrennt.".to_owned(),
            format!("{n} Personen im Sprachkanal werden sofort getrennt."),
        ),
        Locale::En => plural(
            count,
            "1 person in a voice channel is disconnected at once.".to_owned(),
            format!("{n} people in a voice channel are disconnected at once."),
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
/// Prevents: deleting the wrong server.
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
        Locale::De => format!("{minutes} Min."),
        Locale::En => format!("{minutes} min"),
    }
}

/// "Auf „Regeln und Begrüßung“ und „Schutz“ ist etwas nicht gespeichert.":
/// the question on the way out.
pub fn leave_message(pages: &[&str]) -> String {
    let quote = |page: &&str| match get() {
        Locale::De => format!("„{page}“"),
        Locale::En => format!("“{page}”"),
    };
    let named: Vec<String> = pages.iter().map(quote).collect();
    let list = crate::intl::and_list(&named);
    match get() {
        Locale::De => format!("Nicht gespeichert: {list}."),
        Locale::En => format!("Not saved: {list}."),
    }
}

/// "Link von Mira", an invite in the list.
pub fn invites_link_of(name: &str) -> String {
    match get() {
        Locale::De => format!("Link von {name}"),
        Locale::En => format!("Link by {name}"),
    }
}

/// Under it: the code and when it was made.
pub fn invites_created(code: &str, date: &str) -> String {
    match get() {
        Locale::De => format!("{code}, erstellt am {date}"),
        Locale::En => format!("{code}, created {date}"),
    }
}

pub fn invites_copy(code: &str) -> String {
    match get() {
        Locale::De => format!("Link {code} kopieren"),
        Locale::En => format!("Copy link {code}"),
    }
}

pub fn more_actions_for(code: &str) -> String {
    match get() {
        Locale::De => format!("Weitere Aktionen für {code}"),
        Locale::En => format!("More actions for {code}"),
    }
}

/// "4-mal benutzt".
pub fn invites_uses(uses: i32) -> String {
    let n = crate::intl::count(uses.max(0) as u64);
    match (get(), uses) {
        (Locale::De, 0) => "Noch nicht benutzt".to_owned(),
        (Locale::De, _) => format!("{n}-mal benutzt"),
        (Locale::En, 0) => "Not used yet".to_owned(),
        (Locale::En, 1) => "Used once".to_owned(),
        (Locale::En, _) => format!("Used {n} times"),
    }
}

/// "4 von 10 benutzt", for a link with a limit.
pub fn invites_uses_of(uses: i32, max: i32) -> String {
    let (n, max) = (uses.max(0), max.max(0));
    match get() {
        Locale::De => format!("{n} von {max} benutzt"),
        Locale::En => format!("{n} of {max} used"),
    }
}

/// "Filter", with how many are chosen.
pub fn members_filter(chosen: usize) -> String {
    match chosen {
        0 => "Filter".to_owned(), // i18n-ok
        n => format!("Filter ({n})"),
    }
}

/// "Pausiert bis 14:30 Uhr", under "Beitritte pausieren".
pub fn safety_pause_until(when: &str) -> String {
    match get() {
        Locale::De => format!("Pausiert bis {when}"),
        Locale::En => format!("Paused until {when}"),
    }
}

/// What a role's group leaves out, because every member has it.
pub fn roles_inherited_list(role: &str, permissions: &str) -> String {
    match get() {
        Locale::De => format!("Von „{role}“: {permissions}"),
        Locale::En => format!("From “{role}”: {permissions}"),
    }
}
