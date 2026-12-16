// Server settings (`/s/$serverId/settings`): name and picture, roles,
// invites, spam limits, the directory listing and its join requests,
// members, bans, leaving and deleting.
import { defineCatalog } from "../catalog.ts";

export const serverSettings = defineCatalog(
  "serverSettings",
  {
    title: "Servereinstellungen",
    /** The page's title without `manage_server`, as the server menu names it. */
    membersTitle: "Mitglieder",
    loadFailed: "Die Servereinstellungen konnten nicht geladen werden.",
    navLabel: "Abschnitte",

    // The section anchors; the URL fragments stay German.
    "section.general": "Allgemein",
    "section.roles": "Rollen",
    "section.invites": "Einladungen",
    "section.members": "Mitglieder",
    "section.bans": "Sperren",
    "section.danger": "Gefahrenzone",

    "general.hint":
      "Ein neues Bild gilt sofort, den Namen übernimmst du mit Speichern.",
    "general.nameLabel": "Servername",
    "general.saving": "Speichert…",
    "general.unchanged": "Keine Änderungen.",
    "icon.upload": "Bild hochladen",
    "icon.uploading": "Lädt hoch…",
    "icon.removing": "Entfernt…",
    "icon.pickLabel": "Serverbild auswählen",

    "permission.administrator.label": "Administrator",
    "permission.administrator.hint":
      "Jedes Recht und jeder Kanal, auch eingeschränkte und neue. Nur der Inhaber vergibt es, der Server bleibt seiner.",
    "permission.viewChannels.label": "Kanäle sehen",
    "permission.viewChannels.hint":
      "Ohne dieses Recht sieht man keinen Kanal. Mit ihm gilt der Zugriff jedes Kanals.",
    "permission.manageServer.label": "Server verwalten",
    "permission.manageServer.hint":
      "Server umbenennen und sein Bild ändern, alle Einladungen sehen und widerrufen, Rollen anlegen, ordnen, vergeben und ihre Rechte schalten, auch die von „Alle Mitglieder“. Nur unter der eigenen höchsten Rolle und nur Rechte, die man selbst hat.",
    "permission.manageChannels.label": "Kanäle verwalten",
    "permission.manageChannels.hint":
      "Kategorien und Kanäle anlegen, umbenennen, verschieben und löschen und Kanäle auf Rollen beschränken.",
    "permission.manageMessages.label": "Nachrichten löschen",
    "permission.manageMessages.hint":
      "Nachrichten anderer löschen und ihre Linkvorschauen entfernen.",
    "permission.mentionEveryone.label": "@everyone und @here",
    "permission.mentionEveryone.hint":
      "Alle Mitglieder auf einmal erwähnen und benachrichtigen.",
    "permission.sendMessages.label": "Nachrichten schreiben",
    "permission.sendMessages.hint":
      "Nachrichten schreiben und bearbeiten, auch im Chat eines Sprachkanals.",
    "permission.sendFiles.label": "Dateien senden",
    "permission.sendFiles.hint": "Dateien und Bilder an Nachrichten anhängen.",
    "permission.addReactions.label": "Reagieren",
    "permission.addReactions.hint":
      "Mit Emojis auf Nachrichten reagieren, auch ohne Nachrichten schreiben zu dürfen. Die eigene Reaktion lässt sich immer zurücknehmen.",
    "permission.embedLinks.label": "Link-Vorschauen",
    "permission.embedLinks.hint":
      "Links in den eigenen Nachrichten bekommen eine Vorschau mit Titel und Bild.",
    "permission.readHistory.label": "Verlauf lesen",
    "permission.readHistory.hint":
      "Nachrichten von vor dem eigenen Beitritt lesen, durchsuchen und ihre Dateien sehen. Ohne das Recht beginnt der Verlauf beim Beitritt.",
    "permission.joinVoice.label": "Sprachkanälen beitreten",
    "permission.joinVoice.hint": "Sprachkanälen beitreten und dort zuhören.",
    "permission.speak.label": "Sprechen",
    "permission.speak.hint":
      "Im Sprachkanal sprechen. Ohne diese Berechtigung hören Mitglieder nur zu.",
    "permission.camera.label": "Kamera",
    "permission.camera.hint": "Im Sprachkanal die Kamera einschalten.",
    "permission.voiceActivity.label": "Sprachaktivität",
    "permission.voiceActivity.hint":
      "Das Mikrofon öffnet sich, sobald man spricht. Ohne diese Berechtigung gilt in diesem Server nur Push-to-Talk.",
    "permission.goLive.label": "Live gehen",
    "permission.goLive.hint":
      "Im Sprachkanal einen Bildschirm oder ein Fenster für alle dort zeigen.",
    "permission.moderateMembers.label": "Mitglieder moderieren",
    "permission.moderateMembers.hint":
      "Mitglieder unter der eigenen höchsten Rolle entfernen und sperren, Sperren aufheben und Beitrittsanfragen annehmen oder ablehnen.",
    "permission.createInvites.label": "Einladen",
    "permission.createInvites.hint":
      "Einladungslinks erstellen. Links, die schon da sind, gelten weiter, auch wenn das Recht wegfällt.",

    "roles.hint":
      "Eine Rolle bündelt Rechte. Wer mehrere Rollen hat, bekommt die Rechte aller zusammen.",
    "roles.new": "Neue Rolle",
    "roles.delete": "Rolle löschen",
    "roles.nameLabel": "Name",
    "roles.nameHint": "Speichert mit Enter oder wenn du das Feld verlässt.",
    "roles.undo": "Rückgängig",
    "roles.voiceOffTitle": "„{permission}“ für „{role}“ abschalten?",
    "roles.voiceOffMessage": {
      one: "1 Person im Sprachkanal verliert das Recht und wird sofort getrennt.",
      other:
        "{count} Personen im Sprachkanal verlieren das Recht und werden sofort getrennt.",
    },
    "roles.voiceOffConfirm": "Abschalten",
    "roles.channelsOffTitle": "„Kanäle sehen“ ausschalten?",
    "roles.channelsOffBase":
      "Mitglieder ohne eine Rolle mit „Kanäle sehen“ sehen dann keinen Kanal mehr, auch neue Mitglieder.",
    "roles.channelsOffMessage": {
      one: "1 Mitglied sieht dann keinen Kanal mehr.",
      other: "{count} Mitglieder sehen dann keinen Kanal mehr.",
    },
    "roles.channelsOffConfirm": "Ausschalten",
    "roles.ownManageTitle":
      "„Server verwalten“ an deiner eigenen Rolle abschalten?",
    "roles.ownManageMessage":
      "Du hast diese Rolle selbst. „Server verwalten“ behältst du danach nur über deine anderen Rollen.",
    "roles.ownManageConfirm": "Abschalten",
    "roles.colorLabel": "Farbe",
    "roles.hoistLabel": "In der Mitgliederliste getrennt anzeigen",
    "roles.hoistHint":
      "Wer die Rolle hat und online ist, steht in der Mitgliederliste unter ihr.",
    "roles.mentionableLabel": "Jeder darf diese Rolle erwähnen",
    "roles.mentionableHint":
      "Sonst erreicht @{role} nur, wer „@everyone und @here“ verwenden darf.",
    "roles.permissionsLabel": "Rechte",
    "roles.inherited": "über „{role}“",
    "roles.ownerText":
      "Der Inhaber hat immer alle Rechte und sieht jeden Kanal.",
    "roles.deleteTitle": "Rolle „{name}“ löschen?",
    "roles.deleteMessage":
      "Mitglieder verlieren die Rechte dieser Rolle. Kanäle, die nur für diese Rolle sind, sieht danach nur der Inhaber.",
    "roles.colorName.amber": "Bernstein",
    "roles.colorName.blue": "Blau",
    "roles.colorName.green": "Grün",
    "roles.colorName.pink": "Rosa",
    "roles.colorName.violet": "Violett",
    "roles.colorName.coral": "Koralle",
    "roles.colorName.red": "Rot",
    "roles.colorName.yellow": "Gelb",
    "roles.colorName.lime": "Limette",
    "roles.colorName.teal": "Türkis",
    "roles.colorName.indigo": "Indigo",
    "roles.colorName.fuchsia": "Fuchsie",
    "roles.colorName.none": "Keine Farbe",
    "roles.lockedRank":
      "Diese Rolle steht nicht unter deiner höchsten Rolle. Nur Inhaber und höhere Rollen können sie ändern.",
    "roles.notHeld": "Hast du selbst nicht",
    "roles.ownerOnly": "Nur der Inhaber",
    "roles.includedInAdmin": "in „Administrator“ enthalten",
    "roles.adminTitle": "„{name}“ zum Administrator machen?",
    "roles.adminMessage":
      "Wer diese Rolle hat, bekommt jedes Recht und sieht jeden Kanal, auch eingeschränkte und neue. Den Server löschen oder übertragen kann weiter nur der Inhaber.",
    "roles.adminConfirm": "Administrator geben",
    "roles.ownManageServer":
      "Du würdest dir „Server verwalten“ selbst wegnehmen.",
    "roles.moveUp": "„{name}“ nach oben",
    "roles.moveDown": "„{name}“ nach unten",
    "roles.orderHint":
      "Höhere Rollen stehen oben. Du kannst Rollen und Mitglieder unter deiner höchsten Rolle bearbeiten.",
    "roles.tabsLabel": "Rolle „{name}“",
    "roles.tabSettings": "Einstellungen",
    "roles.tabMembers": "Mitglieder ({count})",
    "roles.noHolders": "Noch niemand hat diese Rolle.",
    "roles.removeMember": "{name} entfernen",
    "roles.addMembers": "Mitglieder hinzufügen",
    "roles.searchMembers": "Mitglieder suchen",
    "roles.noCandidates": "Niemand gefunden.",
    "roles.addMax": "Höchstens {max} auf einmal.",
    "roles.add": "Hinzufügen",
    "roles.addCount": "{count} hinzufügen",
    "roles.duplicate": "Rolle duplizieren",
    "roles.duplicateName": "{name} (Kopie)",
    "roles.duplicateNotHeld":
      "Duplizieren geht nicht: Die Rolle hat ein Recht, das du selbst nicht hast.",
    "roles.duplicateOwnerOnly":
      "Nur der Inhaber kann eine Administrator-Rolle duplizieren.",
    "roles.full": "Ein Server hat höchstens {max} Rollen.",
    "roles.filter": "Rollen filtern",
    "roles.noMatch": "Keine Rolle passt zu „{query}“",
    "roles.viewAs": "Als diese Rolle ansehen",
    "roles.reachLabel": "Kanäle von „{name}“",
    "roles.reachSees": "Sieht",
    "roles.reachUnlocks": "Schaltet frei",
    "roles.reachWrites": "Darf schreiben in",
    "roles.reachSpeaks": "Darf sprechen in",
    "roles.reachNone": "Keine Kanäle",

    "invites.hint":
      "Alle aktiven Links. Neue Links erstellt, wer das Recht „Einladen“ hat.",
    "invites.create": "Neuen Link erstellen",
    "invites.copyFailed": "Kopieren ging nicht. Der Code ist {code}.",
    "invites.loading": "Lade Einladungen…",
    "invites.loadFailed": "Die Einladungen konnten nicht geladen werden.",
    "invites.empty": "Keine aktiven Einladungen.",
    "invites.revokeTitle": "Link widerrufen?",
    "invites.revokeMessage":
      "Der Link funktioniert danach nicht mehr. Bestehende Mitglieder bleiben.",
    "invites.revoke": "Widerrufen",
    "invites.revoked": "Link widerrufen.",
    "invites.createdBy": "{name} · erstellt am {date}",

    // Sicherheit: the spam limits (GEL-154).
    "section.safety": "Sicherheit",
    "safety.loading": "Lade die Sicherheitseinstellungen…",
    "safety.loadFailed":
      "Die Sicherheitseinstellungen konnten nicht geladen werden.",
    "safety.mentionLimit": "Erwähnungen pro Nachricht",
    "safety.mentionLimitHint":
      "Leer lassen für kein Limit. 5 bis 100. Mitglieder mit „Server verwalten“ oder „Mitglieder moderieren“ sind ausgenommen.",
    "safety.blockedWords": "Gesperrte Wörter in Namen",
    "safety.blockedWordsHint":
      "Ein Wort pro Zeile, höchstens 100. Groß- und Kleinschreibung zählt nicht, und ein Wort zählt auch innerhalb eines längeren Wortes. Wer einen Namen damit hat, kann nicht beitreten.",

    "members.title": "Mitglieder ({count})",
    "members.owner": "Inhaber",
    "members.hint":
      "Hier vergibst du Rollen. Was eine Rolle darf, stellst du unter „Rollen“ ein.",
    "members.rolesFor": "Rollen für {name}",
    "members.manageRoles": "Rollen verwalten",
    "members.noRoles": "Noch keine Rollen.",
    "members.editRoles": "Rollen bearbeiten",
    "members.searchRoles": "Rollen suchen",
    "members.noRoleFound": "Keine Rolle gefunden.",
    "members.search": "Mitglieder suchen",
    "members.sort": "Sortierung",
    "members.sortOldest": "Älteste zuerst",
    "members.sortNewest": "Neueste zuerst",
    "members.sortName": "Name A–Z",
    "members.filterRole": "Rolle",
    "members.filterAllRoles": "Alle Rollen",
    "members.filterNoRole": "Keine Rolle",
    "members.filterInvite": "Einladung",
    "members.filterAllInvites": "Alle Einladungen",
    "members.noMatch": "Keine Mitglieder gefunden",
    "members.joined": "Beigetreten am {date}",
    "members.viaInviteBy": "Einladung {code} von {name}",
    "members.viaInvite": "Einladung {code}",
    "members.viaDirectory": "Verzeichnis",
    "members.viaRequest": "Beitrittsanfrage",
    "members.viaCreated": "Hat den Server erstellt",
    "members.viaUnknown": "Unbekannt",
    "members.flagged": "Name enthält ein gesperrtes Wort",

    "bans.title": "Gesperrte Konten",
    "bans.hint":
      "Gesperrte Konten können auch mit einem Einladungslink nicht wieder beitreten.",
    "bans.loading": "Lade Sperren…",
    "bans.loadFailed": "Die Sperren konnten nicht geladen werden.",
    "bans.empty": "Niemand ist gesperrt.",
    "bans.unbanTitle": "{name} wieder zulassen?",
    "bans.unbanMessage":
      "Ein Beitritt per Einladungslink ist dann wieder möglich.",
    "bans.unban": "Entsperren",

    "danger.ownerHint":
      "Löscht Kanäle, Kategorien, Nachrichten, Einladungen und Mitgliedschaften endgültig.",
    "danger.memberHint":
      "Wieder beitreten kannst du nur mit einem neuen Einladungslink.",
    "danger.deleteTitle": "Server „{name}“ endgültig löschen?",
    "danger.deleteMessage":
      "Kanäle, Nachrichten, Einladungen und Mitgliedschaften werden gelöscht.",
    "danger.delete": "Server löschen",
    "danger.leaveTitle": "Server „{name}“ verlassen?",
    "danger.leaveConfirm": "Verlassen",
    "danger.leave": "Server verlassen",

    // Verzeichnis (discovery): the owner's listing and the join requests.
    "section.directory": "Verzeichnis",
    "directory.hint": "Ob und wie dein Server unter Entdecken erscheint.",
    "directory.off": "Das Verzeichnis ist auf dieser Instanz ausgeschaltet.",
    "directory.loading": "Lade den Eintrag…",
    "directory.loadFailed": "Der Eintrag konnte nicht geladen werden.",
    "directory.delisted":
      "Der Betreiber hat diesen Server aus dem Verzeichnis genommen.",
    "directory.listed": "Im Verzeichnis zeigen",
    "directory.description": "Beschreibung",
    "directory.descriptionCount": "{length} / {max} Zeichen",
    "directory.descriptionRequired":
      "Im Verzeichnis braucht der Server eine Beschreibung.",
    "directory.descriptionInvalid":
      "Die Beschreibung enthält Zeichen, die nicht erlaubt sind.",
    "directory.descriptionTooLong": "Die Beschreibung ist zu lang.",
    "directory.language": "Sprache",
    "directory.languagePick": "Sprache wählen",
    "directory.languageRequired": "Bitte eine Sprache wählen.",
    "directory.joinMode": "Beitritt",
    "directory.joinOpen": "Offen",
    "directory.joinOpenHint": "Jeder kann direkt beitreten.",
    "directory.joinRequest": "Auf Anfrage",
    "directory.joinRequestHint":
      "Du oder wer Mitglieder moderieren darf, nimmt Anfragen an.",
    "directory.preview": "Vorschau",
    "directory.saving": "Speichert…",
    "directory.unchanged": "Keine Änderungen.",
    "joinRequests.title": "Beitrittsanfragen",
    "joinRequests.loading": "Lade Anfragen…",
    "joinRequests.loadFailed": "Die Anfragen konnten nicht geladen werden.",
    "joinRequests.empty": "Keine offenen Anfragen.",
    "joinRequests.accept": "Annehmen",
    "joinRequests.decline": "Ablehnen",
    "joinRequests.count": {
      one: "{count} offene Anfrage",
      other: "{count} offene Anfragen",
    },

    "transfer.title": "Server übergeben",
    "transfer.hint": "Ein anderes Mitglied wird Inhaber. Du bleibst Mitglied.",
    "transfer.noMember":
      "Lade zuerst jemanden ein, dem du den Server übergeben kannst.",
    "transfer.open": "Übergeben…",
    "transfer.member": "Neuer Inhaber",
    "transfer.submit": "Übergeben",
    "transfer.pending": "Wird übergeben…",
    "transfer.confirmTitle": "„{server}“ an {name} übergeben?",
    "transfer.confirmMessage": "Du kannst das nicht selbst rückgängig machen.",

    "prune.open": "Inaktive Mitglieder entfernen…",
    "prune.title": "Inaktive Mitglieder entfernen",
    "prune.hint":
      "Entfernt Mitglieder, die in dieser Zeit keine Nachricht geschrieben, nicht reagiert und keinen Sprachkanal betreten haben. Mit einer Einladung können sie wieder beitreten.",
    "prune.days": "Zeitraum ohne Aktivität",
    "prune.dayOption": "{days} Tage",
    "prune.roles": "Mitglieder mit Rollen einbeziehen",
    "prune.rolesHint":
      "Nie den Inhaber, dich oder wer so hoch steht wie du oder höher.",
    "prune.counting": "Wird gezählt…",
    "prune.countFailed": "Die Anzahl konnte nicht geladen werden.",
    "prune.count": {
      one: "Das entfernt 1 Mitglied.",
      other: "Das entfernt {count} Mitglieder.",
    },
    "prune.submit": "Entfernen",
    "prune.pending": "Wird entfernt…",
    "prune.confirmTitle": {
      one: "1 Mitglied entfernen?",
      other: "{count} Mitglieder entfernen?",
    },
    "prune.confirmMessage": "Sie werden nicht gesperrt.",
  },
  {
    title: "Server settings",
    membersTitle: "Members",
    loadFailed: "The server settings couldn’t be loaded.",
    navLabel: "Sections",

    "section.general": "General",
    "section.roles": "Roles",
    "section.invites": "Invites",
    "section.members": "Members",
    "section.bans": "Bans",
    "section.danger": "Danger zone",

    "general.hint":
      "A new picture applies at once; the name applies when you save.",
    "general.nameLabel": "Server name",
    "general.saving": "Saving…",
    "general.unchanged": "No changes.",
    "icon.upload": "Upload picture",
    "icon.uploading": "Uploading…",
    "icon.removing": "Removing…",
    "icon.pickLabel": "Choose server picture",

    "permission.administrator.label": "Administrator",
    "permission.administrator.hint":
      "Every permission and every channel, including limited and new ones. Only the owner grants it, and the server stays theirs.",
    "permission.viewChannels.label": "View channels",
    "permission.viewChannels.hint":
      "Without it, a member sees no channel. With it, each channel's access applies.",
    "permission.manageServer.label": "Manage server",
    "permission.manageServer.hint":
      "Rename the server and change its picture, see and revoke every invite, create, order and assign roles and switch their permissions, including those of “All members”. Only below your own highest role, and only permissions you hold.",
    "permission.manageChannels.label": "Manage channels",
    "permission.manageChannels.hint":
      "Create, rename, move and delete categories and channels, and limit channels to roles.",
    "permission.manageMessages.label": "Delete messages",
    "permission.manageMessages.hint":
      "Delete other people’s messages and remove their link previews.",
    "permission.mentionEveryone.label": "@everyone and @here",
    "permission.mentionEveryone.hint":
      "Mention and notify every member at once.",
    "permission.sendMessages.label": "Send messages",
    "permission.sendMessages.hint":
      "Write and edit messages, including in a voice channel’s chat.",
    "permission.sendFiles.label": "Send files",
    "permission.sendFiles.hint": "Attach files and pictures to messages.",
    "permission.addReactions.label": "Add reactions",
    "permission.addReactions.hint":
      "React to messages with emoji, even without permission to send messages. You can always take your own reaction back.",
    "permission.embedLinks.label": "Link previews",
    "permission.embedLinks.hint":
      "Links in your own messages get a preview with title and picture.",
    "permission.readHistory.label": "Read history",
    "permission.readHistory.hint":
      "Read, search and see the files of messages from before you joined. Without it, the history starts when you joined.",
    "permission.joinVoice.label": "Join voice channels",
    "permission.joinVoice.hint": "Join voice channels and listen there.",
    "permission.speak.label": "Speak",
    "permission.speak.hint":
      "Speak in voice channels. Without it, members only listen.",
    "permission.camera.label": "Camera",
    "permission.camera.hint": "Turn on the camera in voice channels.",
    "permission.voiceActivity.label": "Voice activity",
    "permission.voiceActivity.hint":
      "The microphone opens as soon as you speak. Without it, only push-to-talk works in this server.",
    "permission.goLive.label": "Go Live",
    "permission.goLive.hint":
      "Show a screen or window to everyone in the voice channel.",
    "permission.moderateMembers.label": "Moderate members",
    "permission.moderateMembers.hint":
      "Remove and ban members ranked below your own highest role, lift bans, and accept or decline join requests.",
    "permission.createInvites.label": "Create invites",
    "permission.createInvites.hint":
      "Create invite links. Links that already exist keep working when the permission is taken away.",

    "roles.hint":
      "A role bundles permissions. Whoever has several roles gets all of them together.",
    "roles.new": "New role",
    "roles.delete": "Delete role",
    "roles.nameLabel": "Name",
    "roles.nameHint": "Saves on Enter or when you leave the field.",
    "roles.undo": "Undo",
    "roles.voiceOffTitle": "Switch off “{permission}” for “{role}”?",
    "roles.voiceOffMessage": {
      one: "1 person in a voice channel loses the permission and is disconnected at once.",
      other:
        "{count} people in a voice channel lose the permission and are disconnected at once.",
    },
    "roles.voiceOffConfirm": "Switch off",
    "roles.channelsOffTitle": "Turn off “View channels”?",
    "roles.channelsOffBase":
      "Members without a role that has “View channels” then see no channel, new members included.",
    "roles.channelsOffMessage": {
      one: "1 member then sees no channel.",
      other: "{count} members then see no channel.",
    },
    "roles.channelsOffConfirm": "Turn off",
    "roles.ownManageTitle": "Switch off “Manage server” on your own role?",
    "roles.ownManageMessage":
      "You hold this role yourself. Afterwards you keep “Manage server” only through your other roles.",
    "roles.ownManageConfirm": "Switch off",
    "roles.colorLabel": "Colour",
    "roles.hoistLabel": "Show members separately in the member list",
    "roles.hoistHint":
      "Online members with this role are listed under it in the member list.",
    "roles.mentionableLabel": "Anyone can mention this role",
    "roles.mentionableHint":
      "Otherwise only members who may use “@everyone and @here” reach @{role}.",
    "roles.permissionsLabel": "Permissions",
    "roles.inherited": "via “{role}”",
    "roles.ownerText":
      "The owner always has every permission and sees every channel.",
    "roles.deleteTitle": "Delete role “{name}”?",
    "roles.deleteMessage":
      "Members lose this role’s permissions. Channels that are only for this role will then be seen by the owner alone.",
    "roles.colorName.amber": "Amber",
    "roles.colorName.blue": "Blue",
    "roles.colorName.green": "Green",
    "roles.colorName.pink": "Pink",
    "roles.colorName.violet": "Violet",
    "roles.colorName.coral": "Coral",
    "roles.colorName.red": "Red",
    "roles.colorName.yellow": "Yellow",
    "roles.colorName.lime": "Lime",
    "roles.colorName.teal": "Teal",
    "roles.colorName.indigo": "Indigo",
    "roles.colorName.fuchsia": "Fuchsia",
    "roles.colorName.none": "No colour",
    "roles.lockedRank":
      "This role is not ranked below your highest role. Only the owner and higher roles can change it.",
    "roles.notHeld": "You don't hold this",
    "roles.ownerOnly": "Owner only",
    "roles.includedInAdmin": "included in “Administrator”",
    "roles.adminTitle": "Make “{name}” an administrator?",
    "roles.adminMessage":
      "Whoever has this role gets every permission and sees every channel, including limited and new ones. Only the owner can still delete or transfer the server.",
    "roles.adminConfirm": "Grant Administrator",
    "roles.ownManageServer":
      "You would take “Manage server” away from yourself.",
    "roles.moveUp": "Move “{name}” up",
    "roles.moveDown": "Move “{name}” down",
    "roles.orderHint":
      "Higher roles are on top. You can manage roles and members ranked below your highest role.",
    "roles.tabsLabel": "Role “{name}”",
    "roles.tabSettings": "Settings",
    "roles.tabMembers": "Members ({count})",
    "roles.noHolders": "Nobody has this role yet.",
    "roles.removeMember": "Remove {name}",
    "roles.addMembers": "Add members",
    "roles.searchMembers": "Search members",
    "roles.noCandidates": "Nobody found.",
    "roles.addMax": "At most {max} at once.",
    "roles.add": "Add",
    "roles.addCount": "Add {count}",
    "roles.duplicate": "Duplicate role",
    "roles.duplicateName": "{name} (copy)",
    "roles.duplicateNotHeld":
      "You can't duplicate this role: it has a permission you don't hold yourself.",
    "roles.duplicateOwnerOnly":
      "Only the owner can duplicate an administrator role.",
    "roles.full": "A server has at most {max} roles.",
    "roles.filter": "Filter roles",
    "roles.noMatch": "No role matches “{query}”",
    "roles.viewAs": "View as this role",
    "roles.reachLabel": "Channels of “{name}”",
    "roles.reachSees": "Sees",
    "roles.reachUnlocks": "Unlocks",
    "roles.reachWrites": "May write in",
    "roles.reachSpeaks": "May speak in",
    "roles.reachNone": "No channels",

    "invites.hint":
      "All active links. Anyone with the “Create invites” permission can create links.",
    "invites.create": "Create new link",
    "invites.copyFailed": "Couldn’t copy. The code is {code}.",
    "invites.loading": "Loading invites…",
    "invites.loadFailed": "The invites couldn’t be loaded.",
    "invites.empty": "No active invites.",
    "invites.revokeTitle": "Revoke link?",
    "invites.revokeMessage": "The link stops working. Existing members stay.",
    "invites.revoke": "Revoke",
    "invites.revoked": "Link revoked.",
    "invites.createdBy": "{name} · created on {date}",

    "section.safety": "Safety",
    "safety.loading": "Loading the safety settings…",
    "safety.loadFailed": "The safety settings couldn’t be loaded.",
    "safety.mentionLimit": "Mentions per message",
    "safety.mentionLimitHint":
      "Leave empty for no limit. 5 to 100. Members with “Manage server” or “Moderate members” are exempt.",
    "safety.blockedWords": "Blocked words in names",
    "safety.blockedWordsHint":
      "One word per line, up to 100. Case does not matter, and a word also counts inside a longer word. People whose name contains one cannot join.",

    "members.title": "Members ({count})",
    "members.owner": "Owner",
    "members.hint":
      "Assign roles here. What a role may do is set under “Roles”.",
    "members.rolesFor": "Roles for {name}",
    "members.manageRoles": "Manage roles",
    "members.noRoles": "No roles yet.",
    "members.editRoles": "Edit roles",
    "members.searchRoles": "Search roles",
    "members.noRoleFound": "No role found.",
    "members.search": "Search members",
    "members.sort": "Sort",
    "members.sortOldest": "Oldest first",
    "members.sortNewest": "Newest first",
    "members.sortName": "Name A–Z",
    "members.filterRole": "Role",
    "members.filterAllRoles": "All roles",
    "members.filterNoRole": "No role",
    "members.filterInvite": "Invite",
    "members.filterAllInvites": "All invites",
    "members.noMatch": "No members match",
    "members.joined": "Joined {date}",
    "members.viaInviteBy": "Invite {code} by {name}",
    "members.viaInvite": "Invite {code}",
    "members.viaDirectory": "Directory",
    "members.viaRequest": "Join request",
    "members.viaCreated": "Created the server",
    "members.viaUnknown": "Unknown",
    "members.flagged": "Name contains a blocked word",

    "bans.title": "Banned accounts",
    "bans.hint": "Banned accounts can’t rejoin, not even with an invite link.",
    "bans.loading": "Loading bans…",
    "bans.loadFailed": "The bans couldn’t be loaded.",
    "bans.empty": "Nobody is banned.",
    "bans.unbanTitle": "Let {name} back in?",
    "bans.unbanMessage": "They can then join again with an invite link.",
    "bans.unban": "Unban",

    "danger.ownerHint":
      "Permanently deletes channels, categories, messages, invites and memberships.",
    "danger.memberHint": "You can only rejoin with a new invite link.",
    "danger.deleteTitle": "Delete server “{name}” for good?",
    "danger.deleteMessage":
      "Channels, messages, invites and memberships will be deleted.",
    "danger.delete": "Delete server",
    "danger.leaveTitle": "Leave server “{name}”?",
    "danger.leaveConfirm": "Leave",
    "danger.leave": "Leave server",

    "section.directory": "Directory",
    "directory.hint": "Whether and how your server appears in Discover.",
    "directory.off": "The directory is switched off on this instance.",
    "directory.loading": "Loading the listing…",
    "directory.loadFailed": "The listing couldn’t be loaded.",
    "directory.delisted":
      "The operator has removed this server from the directory.",
    "directory.listed": "Show in the directory",
    "directory.description": "Description",
    "directory.descriptionCount": "{length} / {max} characters",
    "directory.descriptionRequired":
      "A server in the directory needs a description.",
    "directory.descriptionInvalid":
      "The description contains characters that aren’t allowed.",
    "directory.descriptionTooLong": "The description is too long.",
    "directory.language": "Language",
    "directory.languagePick": "Choose a language",
    "directory.languageRequired": "Please choose a language.",
    "directory.joinMode": "Joining",
    "directory.joinOpen": "Open",
    "directory.joinOpenHint": "Anyone can join straight away.",
    "directory.joinRequest": "On request",
    "directory.joinRequestHint":
      "You or anyone who may moderate members accepts requests.",
    "directory.preview": "Preview",
    "directory.saving": "Saving…",
    "directory.unchanged": "No changes.",
    "joinRequests.title": "Join requests",
    "joinRequests.loading": "Loading requests…",
    "joinRequests.loadFailed": "The requests couldn’t be loaded.",
    "joinRequests.empty": "No open requests.",
    "joinRequests.accept": "Accept",
    "joinRequests.decline": "Decline",
    "joinRequests.count": {
      one: "{count} open request",
      other: "{count} open requests",
    },

    "transfer.title": "Transfer server",
    "transfer.hint": "Another member becomes the owner. You stay a member.",
    "transfer.noMember": "Invite someone first who you can hand the server to.",
    "transfer.open": "Transfer…",
    "transfer.member": "New owner",
    "transfer.submit": "Transfer",
    "transfer.pending": "Transferring…",
    "transfer.confirmTitle": "Transfer “{server}” to {name}?",
    "transfer.confirmMessage": "You can’t undo this yourself.",

    "prune.open": "Remove inactive members…",
    "prune.title": "Remove inactive members",
    "prune.hint":
      "Removes members who in that time sent no message, gave no reaction and joined no voice channel. They can rejoin with an invite.",
    "prune.days": "Inactive for",
    "prune.dayOption": "{days} days",
    "prune.roles": "Include members with roles",
    "prune.rolesHint":
      "Never the owner, you, or anyone ranked as high as you or higher.",
    "prune.counting": "Counting…",
    "prune.countFailed": "The count could not be loaded.",
    "prune.count": {
      one: "This removes 1 member.",
      other: "This removes {count} members.",
    },
    "prune.submit": "Remove",
    "prune.pending": "Removing…",
    "prune.confirmTitle": {
      one: "Remove 1 member?",
      other: "Remove {count} members?",
    },
    "prune.confirmMessage": "They are not banned.",
  },
);
