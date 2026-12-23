// Server settings (`/s/$serverId/settings`): name and picture, roles,
// invites, spam limits, the directory listing and its join requests,
// members, bans, the audit log, leaving and deleting.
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
    "section.emoji": "Emoji",
    "section.roles": "Rollen",
    "section.invites": "Einladungen",
    "section.members": "Mitglieder",
    "section.bans": "Sperren",
    "section.danger": "Gefahrenzone",

    "general.hint":
      "Bild und Banner gelten sofort, Namen, Beschreibung und Willkommenstext übernimmst du mit Speichern.",
    "general.nameLabel": "Servername",
    "general.descriptionHint":
      "Wer einen Einladungslink hat, sieht die Beschreibung auch ohne Konto.",
    "general.saving": "Speichert…",
    "general.unchanged": "Keine Änderungen.",
    "general.reset": "Zurücksetzen",
    "welcomeText.label": "Willkommenstext",
    "welcomeText.hint":
      "Steht für alle Mitglieder oben in der Übersicht. Formatierung, Links, #Kanäle und Emoji gehen wie in Nachrichten.",
    "serverText.count": "{length} / {max} Zeichen",
    "serverText.preview": "Vorschau",
    "rules.label": "Regeln",
    "rules.hint":
      "Alle Mitglieder finden sie in der Übersicht und im Servermenü.",
    "rules.textHint":
      "Formatierung, Links, #Kanäle und Emoji gehen wie in Nachrichten. Leer hat der Server keine Regeln.",
    "rules.requiredLabel": "Mitglieder müssen die Regeln akzeptieren",
    "rules.requiredHint":
      "Neue Mitglieder können erst danach schreiben, reagieren und Sprachkanälen beitreten. Wer schon Mitglied ist, wird nicht gefragt.",
    "rules.askAgain": "Alle erneut fragen",
    "rules.askAgainTitle": "Alle erneut fragen?",
    "rules.askAgainMessage":
      "Jedes Mitglied außer dir muss die Regeln akzeptieren, bevor es wieder schreibt, reagiert oder einem Sprachkanal beitritt. Laufende Anrufe gehen weiter.",
    "rules.askedAgain": "Alle werden gefragt.",
    "general.notifyLabel": "Standard-Benachrichtigungen",
    "general.notifyHint":
      "Für Mitglieder ohne eigene Einstellung für diesen Server: Push, Zähler und Hinweise folgen dieser Stufe.",
    "adult.label": "18+-Server",
    "adult.hint":
      "Vor dem ersten Öffnen bestätigt jeder, 18 oder älter zu sein. Der Server steht nicht im Verzeichnis.",
    "accent.label": "Server-Akzentfarbe",
    "accent.hint":
      "Ersetzt auf diesem Server die Akzentfarbe im Theme der Mitglieder. Jeder kann das für sich unter Einstellungen → Themes ausschalten.",
    "accent.none": "Der Server hat keine eigene Farbe.",
    "accent.remove": "Farbe entfernen",
    "afk.channelLabel": "AFK-Kanal",
    "afk.channelHint":
      "Wer in einem anderen Sprachkanal so lange nichts eingibt und nicht spricht, wird hierher verschoben. In diesem Kanal kann niemand sprechen.",
    "afk.none": "Keiner",
    "afk.hidden": "Ein Kanal, den du nicht siehst",
    "afk.timeLabel": "Zeit bis AFK",
    "afk.minutes": "{minutes} Minuten",
    "welcome.label": "Willkommensnachrichten",
    "welcome.hint":
      "Tritt jemand bei, steht das als Zeile im gewählten Textkanal. Benachrichtigt wird niemand.",
    "welcome.noChannel": "Dafür braucht der Server einen Textkanal.",
    "welcome.channelLabel": "Kanal für Willkommensnachrichten",
    "welcome.limited":
      "Dieser Kanal ist auf Rollen beschränkt: Neue Mitglieder sehen die Zeile nicht.",
    "icon.upload": "Bild hochladen",
    "icon.uploading": "Lädt hoch…",
    "icon.removing": "Entfernt…",
    "emoji.hintManage":
      "Eigene Emojis für Nachrichten und Reaktionen auf diesem Server. PNG, JPEG, WebP oder ein nicht animiertes GIF, höchstens 256 KiB.",
    "emoji.hint":
      "Eigene Emojis für Nachrichten und Reaktionen auf diesem Server.",
    "emoji.empty": "Dieser Server hat noch keine eigenen Emojis.",
    "emoji.count": "{count} von {max}",
    "emoji.add": "Emoji hinzufügen",
    "emoji.pickLabel": "Bild für das Emoji auswählen",
    "emoji.nameLabel": "Name",
    "emoji.nameHint": "2 bis 32 Buchstaben, Ziffern oder Unterstriche.",
    "emoji.nameInvalid":
      "Nur 2 bis 32 Buchstaben (a–z), Ziffern oder Unterstriche.",
    "emoji.nameTaken": "Ein Emoji dieses Servers heißt schon so.",
    "emoji.full": "Dieser Server hat schon {max} Emojis.",
    "emoji.submit": "Hinzufügen",
    "emoji.adding": "Wird hinzugefügt…",
    "emoji.rename": "Emoji umbenennen",
    "emoji.renameLabel": "{name} umbenennen",
    "emoji.deleteLabel": "{name} löschen",
    "emoji.deleteTitle": "{name} löschen?",
    "emoji.deleteMessage":
      "Reaktionen damit verschwinden, und in Nachrichten steht nur noch {name}.",
    "emoji.tooLarge": "Das Bild darf höchstens 256 KiB groß sein.",
    "emoji.animated":
      "Animierte Bilder gehen nicht. Nimm ein Bild ohne Animation.",
    "icon.pickLabel": "Serverbild auswählen",
    "banner.label": "Banner",
    "banner.upload": "Banner hochladen",
    "banner.pickLabel": "Banner auswählen",
    "banner.hint":
      "Wird auf 3 : 1 zugeschnitten. Wer einen Einladungslink hat, sieht das Banner auch ohne Konto.",

    "permission.administrator.label": "Administrator",
    "permission.administrator.hint":
      "Jedes Recht und jeder Kanal, auch eingeschränkte und neue. Nur der Inhaber vergibt es, der Server bleibt seiner.",
    "permission.viewChannels.label": "Kanäle sehen",
    "permission.viewChannels.hint":
      "Ohne dieses Recht sieht man keinen Kanal. Mit ihm gilt der Zugriff jedes Kanals.",
    "permission.manageServer.label": "Server verwalten",
    "permission.manageServer.hint":
      "Server umbenennen, sein Bild, sein Banner und seine Beschreibung ändern, alle Einladungen sehen und widerrufen, Rollen anlegen, ordnen, vergeben und ihre Rechte schalten, auch die von „Alle Mitglieder“. Nur unter der eigenen höchsten Rolle und nur Rechte, die man selbst hat.",
    "permission.manageChannels.label": "Kanäle verwalten",
    "permission.manageChannels.hint":
      "Kategorien und Kanäle anlegen, umbenennen, verschieben und löschen und Kanäle auf Rollen beschränken.",
    "permission.manageMessages.label": "Nachrichten löschen",
    "permission.manageMessages.hint":
      "Nachrichten anderer löschen, ihre Linkvorschauen entfernen und Nachrichten anpinnen.",
    "permission.pinMessages.label": "Nachrichten anpinnen",
    "permission.pinMessages.hint":
      "Nachrichten im Kanal anpinnen und wieder abpinnen.",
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
    "roles.selfAssignableLabel": "Mitglieder können diese Rolle selbst wählen",
    "roles.selfAssignableHint":
      "Sie steht für alle unter „Rollen wählen“ und zählt nicht für den Rang. Wer sie hat, behält sie, wenn du das ausschaltest.",
    "roles.selfAssignableFlags": "Nur für Rollen ohne Rechte",
    "roles.selfAssignableLock":
      "Mitglieder können diese Rolle selbst wählen. Schalte das zuerst aus, um ihr Rechte zu geben.",
    "roles.descriptionLabel": "Beschreibung",
    "roles.descriptionHint":
      "Steht unter „Rollen wählen“ bei der Rolle. Höchstens 100 Zeichen.",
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
    "roles.colorMode": "Farbverlauf",
    "roles.colorMode.solid": "Einfarbig",
    "roles.colorMode.gradient": "Verlauf",
    "roles.color2Label": "Zweite Farbe",
    "roles.iconLabel": "Rollensymbol",
    "roles.iconPick": "Symbol wählen",
    "roles.iconRemove": "Symbol entfernen",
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
    // New members need approval (GEL-153): the setting, and the links that
    // let people in all the same.
    "approval.label": "Neue Mitglieder brauchen eine Freigabe",
    "approval.hint":
      "Wer einen Link öffnet, fragt den Beitritt erst an. Nur Links von dir und von Mitgliedern, die Mitglieder moderieren dürfen, lassen direkt beitreten.",
    "approval.admitsDirectly": "Direkter Beitritt",

    // Vorlagen: the server's structure as a link (GEL-142).
    "section.bots": "Bots",
    "bots.hint":
      "Ein Bot ist ein Konto für ein Programm. Es liest und schreibt auf diesem Server, soweit seine Rollen es erlauben.",
    "bots.docs": "Anleitung für Programme",
    "bots.loading": "Bots werden geladen…",
    "bots.loadFailed": "Bots nicht geladen.",
    "bots.empty": "Dieser Server hat noch keine Bots.",
    "bots.count": "{count} von {max}",
    "bots.create": "Bot erstellen",
    "bots.creating": "Wird erstellt…",
    "bots.nameLabel": "Name",
    "bots.createdBy": "Erstellt von {name} am {date}",
    "bots.created": "Erstellt am {date}",
    "bots.used": "Token zuletzt benutzt: {date}",
    "bots.unused": "Token noch nicht benutzt",
    "bots.edit": "Bot bearbeiten",
    "bots.editLabel": "{name} bearbeiten",
    "bots.pictureUpload": "Bild hochladen",
    "bots.picturePick": "Bild für den Bot auswählen",
    "bots.tokenLabel": "Neues Token für {name}",
    "bots.tokenTitle": "Neues Token für {name}?",
    "bots.tokenMessage":
      "Das bisherige Token gilt sofort nicht mehr. Das Programm verbindet sich erst wieder mit dem neuen.",
    "bots.tokenConfirm": "Neues Token",
    "bots.tokenRefused":
      "Dieser Bot darf mehr als du oder sieht Kanäle, die du nicht siehst. Ein neues Token bekommt nur, wer mindestens so viel darf.",
    "bots.secretTitle": "Token von {name}",
    "bots.secretLead":
      "Kopiere das Token jetzt: Es wird nur dieses eine Mal angezeigt. Wer es hat, kann als dieser Bot lesen und schreiben.",
    "bots.secretField": "Token",
    "bots.secretCopy": "Token kopieren",
    "bots.secretCopyFailed":
      "Nicht kopiert. Markiere das Token und kopiere es.",
    "bots.deleteLabel": "{name} löschen",
    "bots.deleteTitle": "{name} löschen?",
    "bots.deleteMessage":
      "Das Token gilt sofort nicht mehr. Die Nachrichten des Bots bleiben stehen.",
    "secret.done": "Fertig",

    // Integrationen: addresses other services post to (GEL-337).
    "section.integrations": "Integrationen",
    "webhooks.hint":
      "Über einen Webhook schreibt ein anderer Dienst in einen Textkanal, zum Beispiel wenn ein Build fertig ist.",
    "webhooks.channelHint":
      "Über einen Webhook schreibt ein anderer Dienst in diesen Kanal. Änderungen gelten sofort.",
    "webhooks.docs": "Anleitung für Dienste",
    "webhooks.loading": "Webhooks werden geladen…",
    "webhooks.loadFailed": "Webhooks nicht geladen.",
    "webhooks.empty": "Dieser Server hat noch keine Webhooks.",
    "webhooks.emptyChannel": "Dieser Kanal hat noch keine Webhooks.",
    "webhooks.count": "{count} von {max}",
    "webhooks.create": "Webhook erstellen",
    "webhooks.channelLabel": "Kanal",
    "webhooks.addressEnd": "Adresse endet auf {end}",
    "webhooks.edit": "Webhook bearbeiten",
    "webhooks.editLabel": "{name} bearbeiten",
    "webhooks.picturePick": "Bild für den Webhook auswählen",
    "webhooks.mentions": "Erwähnungen erlauben",
    "webhooks.mentionsHint":
      "@everyone, @here und Rollen in seinen Nachrichten benachrichtigen Mitglieder. Einzelne Personen erreicht er immer.",
    "webhooks.mentionsRefused":
      "Das kann nur einschalten, wer selbst alle erwähnen darf.",
    "webhooks.tokenLabel": "Neue Adresse für {name}",
    "webhooks.tokenTitle": "Neue Adresse für {name}?",
    "webhooks.tokenMessage":
      "Die bisherige Adresse gilt sofort nicht mehr. Trag die neue in dem Dienst ein, der sie benutzt.",
    "webhooks.tokenConfirm": "Neue Adresse",
    "webhooks.tokenRefused":
      "Dieser Webhook darf alle erwähnen. Eine neue Adresse bekommt nur, wer das selbst darf.",
    "webhooks.secretTitle": "Adresse von {name}",
    "webhooks.secretLead":
      "Kopiere die Adresse jetzt: Sie wird nur dieses eine Mal angezeigt. Wer sie hat, kann in den Kanal schreiben.",
    "webhooks.secretField": "Adresse",
    "webhooks.secretCopy": "Adresse kopieren",
    "webhooks.secretCopyFailed":
      "Nicht kopiert. Markiere die Adresse und kopiere sie.",
    "webhooks.deleteLabel": "{name} löschen",
    "webhooks.deleteTitle": "{name} löschen?",
    "webhooks.deleteMessage":
      "Die Adresse gilt sofort nicht mehr. Die Nachrichten des Webhooks bleiben stehen.",
    "section.template": "Vorlagen",
    "template.hint":
      "Speichere Kanäle und Rollen dieses Servers als Link. Wer ihn öffnet, kann daraus einen eigenen Server erstellen.",
    "template.loading": "Lade die Vorlage…",
    "template.loadFailed": "Die Vorlage konnte nicht geladen werden.",
    "template.create": "Vorlagenlink erstellen",
    "template.linkLabel": "Vorlagenlink",
    "template.copy": "Link kopieren",
    "template.updated":
      "Stand vom {date}. Spätere Änderungen am Server kommen erst mit „Abgleichen“ in den Link.",
    "template.sync": "Abgleichen",
    "template.syncTitle": "Vorlagenlink abgleichen",
    "template.contents":
      "Im Link stehen Kategorien, Kanäle mit ihren Themen und Rollen mit ihren Rechten. Nachrichten, Mitglieder, Einladungen, Emoji und Bilder bleiben hier.",
    "template.limited":
      "Wer den Link hat, sieht auch Namen und Themen dieser eingeschränkten Kanäle und Kategorien:",
    "template.saving": "Speichern…",
    "template.created": "Vorlagenlink erstellt.",
    "template.synced": "Vorlagenlink abgeglichen.",
    "template.delete": "Löschen",
    "template.deleteTitle": "Vorlagenlink löschen?",
    "template.deleteMessage":
      "Der Link funktioniert dann nicht mehr. Server, die daraus erstellt wurden, bleiben.",
    "template.deleted": "Vorlagenlink gelöscht.",
    "template.deleteFailed": "Vorlagenlink nicht gelöscht.",
    "template.copyFailed": "Kopieren fehlgeschlagen. Kopiere den Link manuell.",

    // Statistik: numbers per week (GEL-288).
    "section.stats": "Statistik",
    "stats.hint":
      "Zahlen je Woche, Montag bis Sonntag (UTC). Gelabber zählt nur, wie viele es sind, und zeigt keine Namen.",
    "stats.loading": "Lade die Statistik…",
    "stats.loadFailed": "Die Statistik konnte nicht geladen werden.",
    "stats.since":
      "Gezählt wird seit dem {date}. Die letzte Woche läuft noch. „<3“ heißt weniger als 3: So kleine Zahlen könnten auf einzelne Personen hinweisen.",
    "stats.active": "Aktive Mitglieder",
    "stats.activeHint":
      "Haben in der Woche geschrieben oder waren in einem Sprachkanal.",
    "stats.joins": "Neue Mitglieder",
    "stats.leaves": "Austritte",
    "stats.leavesHint": "Auch entfernte und gesperrte Mitglieder.",
    "stats.requests": "Beitrittsanfragen",
    "stats.table": "Wochenzahlen als Tabelle",
    "stats.week": "Woche ab",
    "stats.fewer": "weniger als 3",
    "stats.textChannels": "Aktivste Textkanäle der letzten 4 Wochen",
    "stats.voiceChannels": "Aktivste Sprachkanäle der letzten 4 Wochen",
    "stats.noMessages": "Noch keine Nachrichten.",
    "stats.noVoice": "Noch keine Gespräche.",
    "stats.messages": {
      one: "{count} Nachricht",
      other: "{count} Nachrichten",
    },
    "stats.fewMessages": "weniger als 3 Nachrichten",
    "stats.minutes": { one: "{count} Minute", other: "{count} Minuten" },
    "stats.fewMinutes": "weniger als 3 Minuten",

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
    // Raid protection (GEL-157): who just joined, or whose account is new,
    // only reads for a while.
    "safety.waitMinutes": "Wartezeit für neue Mitglieder",
    "safety.waitMinutesHint":
      "So lange können neue Mitglieder nur lesen: nicht schreiben, reagieren oder Sprachkanälen beitreten. Mitglieder mit einer Rolle warten nicht.",
    "safety.accountAge": "Konto muss älter sein als",
    "safety.accountAgeHint":
      "Bis dahin können Mitglieder mit jüngeren Konten nur lesen. Mitglieder mit einer Rolle sind ausgenommen.",
    "safety.off": "Aus",
    "safety.wait5": "5 Minuten",
    "safety.wait10": "10 Minuten",
    "safety.wait60": "1 Stunde",
    "safety.wait1440": "1 Tag",
    "safety.age1": "1 Tag",
    "safety.age7": "7 Tage",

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
    // Several members at once (GEL-121); desktop says the same.
    "members.select": "{name} auswählen",
    "members.selected": "{count} ausgewählt",
    "members.selectionLabel": "Ausgewählte Mitglieder",
    "members.bulkBan": "Sperren",
    "members.bulkKick": "Entfernen",
    "members.bulkRoles": "Rollen zuweisen",
    "members.clearSelection": "Auswahl aufheben",
    "members.bulkBanTitle": {
      one: "{count} Mitglied sperren",
      other: "{count} Mitglieder sperren",
    },
    "members.bulkKickTitle": {
      one: "{count} Mitglied entfernen",
      other: "{count} Mitglieder entfernen",
    },
    "members.bulkRole": "Rolle",
    "members.assign": "Zuweisen",
    "members.refused": "Nicht möglich bei: {names}",

    "bans.title": "Gesperrte Konten",
    // What a ban stops and what not (GEL-121).
    "bans.hint":
      "Eine Sperre gilt für das Konto. Gelabber speichert dafür keine IP-Adressen oder Gerätedaten. Mit einem zweiten Konto kann jemand über einen noch gültigen Einladungslink wieder beitreten.",
    "bans.revokeInvites": "Alle aktiven Einladungslinks widerrufen",
    "bans.revokeInvitesTitle": "Alle aktiven Einladungslinks widerrufen?",
    "bans.revokeInvitesMessage":
      "Wer einen dieser Links hat, kann damit nicht mehr beitreten.",
    "bans.revokeInvitesConfirm": "Widerrufen",
    "bans.invitesRevoked": {
      one: "{count} Einladungslink widerrufen",
      other: "{count} Einladungslinks widerrufen",
    },
    "bans.noInvites": "Keine aktiven Einladungslinks",
    "bans.loading": "Lade Sperren…",
    "bans.loadFailed": "Die Sperren konnten nicht geladen werden.",
    "bans.empty": "Niemand ist gesperrt.",
    "bans.unbanTitle": "{name} wieder zulassen?",
    "bans.unbanMessage":
      "Ein Beitritt per Einladungslink ist dann wieder möglich.",
    "bans.unban": "Entsperren",
    // Under each banned account: when, by whom and why (GEL-118).
    "bans.bannedBy": "Gesperrt von {name}",
    "bans.bannedByDeleted": "Gesperrt von einem gelöschten Konto",
    "bans.reason": "Grund: {reason}",

    // Audit-Log (GEL-140): who changed what. Each action's sentence names
    // {actor}, and {user} or {target} where the action has one.
    "section.audit": "Audit-Log",
    "audit.hint": "Wer was am Server geändert hat. Einträge bleiben 90 Tage.",
    "audit.person": "Person",
    "audit.kind": "Art",
    "audit.all": "Alle",
    "audit.kind.member": "Mitglieder",
    "audit.kind.role": "Rollen",
    "audit.kind.category": "Kategorien",
    "audit.kind.channel": "Kanäle",
    "audit.kind.invite": "Einladungen",
    "audit.kind.server": "Server",
    "audit.kind.message": "Nachrichten",
    "audit.loading": "Lade das Audit-Log…",
    "audit.loadFailed": "Das Audit-Log konnte nicht geladen werden.",
    "audit.moreFailed": "Weitere Einträge konnten nicht geladen werden.",
    "audit.empty": "Noch keine Einträge.",
    "audit.emptyFiltered": "Keine Einträge für diese Auswahl.",
    "audit.more": "Mehr laden",
    "audit.loadingMore": "Lädt…",
    "audit.deleted": "Gelöschtes Konto",
    "audit.reason": "Grund: {reason}",
    "audit.change": "{label}: {old} → {new}",
    "audit.diff": "{label}: {items}",
    "audit.added": "+{name}",
    "audit.removed": "−{name}",
    "audit.on": "an",
    "audit.off": "aus",
    "audit.none": "keine",
    "audit.changed": "{label} geändert",
    "audit.unknown": "{actor} hat etwas geändert",
    "audit.action.member.kick": "{actor} hat {user} vom Server entfernt",
    "audit.action.member.ban": "{actor} hat {user} gesperrt",
    "audit.action.member.unban": "{actor} hat die Sperre von {user} aufgehoben",
    "audit.action.member.timeout":
      "{actor} hat {user} eine Auszeit bis {until} gegeben",
    "audit.action.member.timeoutLift":
      "{actor} hat die Auszeit von {user} aufgehoben",
    // A member's name in the server, cleared by a moderator (GEL-91).
    "audit.action.member.nicknameReset":
      "{actor} hat den Spitznamen von {user} zurückgesetzt",
    "audit.action.member.prune":
      "{actor} hat {user} wegen Inaktivität entfernt",
    "audit.action.member.voiceDisconnect":
      "{actor} hat {user} vom Sprachkanal {target} getrennt",
    "audit.action.member.voiceMove":
      "{actor} hat {user} in den Sprachkanal {target} verschoben",
    "audit.action.member.voiceMute":
      "{actor} hat {user} für alle stummgeschaltet",
    "audit.action.member.voiceUnmute":
      "{actor} hat die Stummschaltung von {user} für alle aufgehoben",
    "audit.action.member.voiceDeafen":
      "{actor} hat {user} für alle taub geschaltet",
    "audit.action.member.voiceUndeafen":
      "{actor} hat die Taubschaltung von {user} für alle aufgehoben",
    "audit.action.role.create": "{actor} hat die Rolle {target} angelegt",
    "audit.action.role.update": "{actor} hat die Rolle {target} geändert",
    "audit.action.role.delete": "{actor} hat die Rolle {target} gelöscht",
    "audit.action.role.reorder": "{actor} hat die Rollen neu geordnet",
    "audit.action.role.assign": "{actor} hat {user} die Rolle {target} gegeben",
    "audit.action.role.unassign":
      "{actor} hat {user} die Rolle {target} genommen",
    "audit.action.category.create":
      "{actor} hat die Kategorie {target} angelegt",
    "audit.action.category.update":
      "{actor} hat die Kategorie {target} geändert",
    "audit.action.category.move":
      "{actor} hat die Kategorie {target} verschoben",
    "audit.action.category.sync":
      "{actor} hat den Zugriff der Kategorie {target} auf ihre Kanäle übertragen",
    "audit.action.category.delete":
      "{actor} hat die Kategorie {target} gelöscht",
    "audit.action.channel.create": "{actor} hat den Kanal #{target} angelegt",
    "audit.action.channel.update": "{actor} hat den Kanal #{target} geändert",
    "audit.action.channel.move": "{actor} hat den Kanal #{target} verschoben",
    "audit.action.channel.delete": "{actor} hat den Kanal #{target} gelöscht",
    "audit.action.channel.postDelete":
      "{actor} hat den Beitrag „{target}“ von {user} gelöscht",
    "audit.action.channel.postDeleteUntitled":
      "{actor} hat einen Beitrag ohne Titel von {user} gelöscht",
    "audit.action.invite.create": "{actor} hat die Einladung {target} erstellt",
    "audit.action.invite.revoke":
      "{actor} hat die Einladung {target} widerrufen",
    "audit.action.server.update": "{actor} hat den Server geändert",
    "audit.action.server.icon": "{actor} hat das Serverbild geändert",
    "audit.action.server.iconRemove": "{actor} hat das Serverbild entfernt",
    "audit.action.server.banner": "{actor} hat das Banner geändert",
    "audit.action.server.bannerRemove": "{actor} hat das Banner entfernt",
    "audit.action.server.emojiAdd":
      "{actor} hat das Emoji {target} hinzugefügt",
    "audit.action.server.emojiRename":
      "{actor} hat das Emoji {target} umbenannt",
    "audit.action.server.emojiDelete":
      "{actor} hat das Emoji {target} gelöscht",
    "audit.action.server.transfer":
      "{actor} hat den Server an {user} übergeben",
    "audit.action.server.listing":
      "{actor} hat den Verzeichniseintrag geändert",
    "audit.action.server.safety":
      "{actor} hat die Sicherheitseinstellungen geändert",
    "audit.action.server.whiteboardClear": "{actor} hat das Whiteboard geleert",
    "audit.action.message.reactionRemove":
      "{actor} hat die Reaktion {target} von {user} entfernt",
    "audit.action.message.reactionClear":
      "{actor} hat alle Reaktionen {target} entfernt",
    "audit.action.server.joinsPause":
      "{actor} hat Beitritte bis {until} pausiert",
    "audit.action.server.joinsPauseDms":
      "{actor} hat Beitritte und neue Direktnachrichten bis {until} pausiert",
    "audit.action.server.joinsPauseOpen":
      "{actor} hat Beitritte pausiert, bis sie fortgesetzt werden",
    "audit.action.server.joinsPauseOpenDms":
      "{actor} hat Beitritte und neue Direktnachrichten pausiert, bis sie fortgesetzt werden",
    "audit.action.server.joinsResume": "{actor} hat Beitritte fortgesetzt",
    "audit.action.server.rulesAskAgain":
      "{actor} hat alle Mitglieder die Regeln erneut akzeptieren lassen",
    "audit.action.server.botCreate": "{actor} hat den Bot {user} erstellt",
    "audit.action.server.botUpdate": "{actor} hat den Bot {user} bearbeitet",
    "audit.action.server.botToken":
      "{actor} hat dem Bot {user} ein neues Token gegeben",
    "audit.action.server.botDelete": "{actor} hat den Bot {user} gelöscht",
    "audit.renamed.bot": "{actor} hat den Bot {old} in {new} umbenannt",
    "audit.action.server.webhookCreate":
      "{actor} hat den Webhook {user} erstellt",
    "audit.action.server.webhookUpdate":
      "{actor} hat den Webhook {user} bearbeitet",
    "audit.action.server.webhookToken":
      "{actor} hat dem Webhook {user} eine neue Adresse gegeben",
    "audit.action.server.webhookDelete":
      "{actor} hat den Webhook {user} gelöscht",
    "audit.renamed.webhook": "{actor} hat den Webhook {old} in {new} umbenannt",
    "audit.field.picture": "Bild",
    "audit.field.allowMentions": "Erwähnungen erlauben",
    "audit.action.server.templateCreate":
      "{actor} hat einen Vorlagenlink erstellt",
    "audit.action.server.templateSync":
      "{actor} hat den Vorlagenlink abgeglichen",
    "audit.action.server.templateDelete":
      "{actor} hat den Vorlagenlink gelöscht",
    "audit.renamed.emoji": "{actor} hat das Emoji {old} in {new} umbenannt",
    "audit.renamed.role": "{actor} hat die Rolle {old} in {new} umbenannt",
    "audit.renamed.category":
      "{actor} hat die Kategorie {old} in {new} umbenannt",
    "audit.renamed.channel": "{actor} hat #{old} in #{new} umbenannt",
    "audit.renamed.server": "{actor} hat den Server {old} in {new} umbenannt",
    "audit.field.name": "Name",
    "audit.field.nickname": "Spitzname",
    "audit.field.color": "Farbe",
    "audit.field.color2": "Zweite Farbe",
    "audit.field.icon": "Rollensymbol",
    "audit.field.permissions": "Berechtigungen",
    "audit.field.basePermissions": "Berechtigungen von „Alle Mitglieder“",
    "audit.field.hoist": "Getrennt angezeigt",
    "audit.field.mentionable": "Erwähnbar",
    "audit.field.selfAssignable": "Selbst wählbar",
    "audit.field.limited": "Zugriff eingeschränkt",
    "audit.field.sendLimited": "Schreiben eingeschränkt",
    "audit.field.roles": "Rollen mit Zugriff",
    "audit.field.inviteRoles": "Rollen",
    "audit.field.sendRoles": "Rollen, die schreiben dürfen",
    "audit.field.members": "Einzelne Mitglieder",
    "audit.field.tags": "Tags",
    "audit.field.requireTag": "Neue Beiträge brauchen einen Tag",
    "audit.field.category": "Kategorie",
    "audit.field.userLimit": "Benutzerlimit",
    "audit.field.audioQuality": "Audioqualität",
    "audit.field.contentWarning": "Inhaltswarnung",
    "audit.field.order": "Reihenfolge",
    "audit.field.listed": "Im Verzeichnis",
    "audit.field.description": "Beschreibung",
    "audit.field.language": "Sprache",
    "audit.field.topic": "Thema",
    "audit.field.joinApproval": "Neue Mitglieder brauchen eine Freigabe",
    "audit.field.joinMode": "Beitritt",
    "audit.field.requestPrompt": "Frage an Anfragende",
    "audit.field.messageRequired": "Nachricht erforderlich",
    "audit.field.tag": "Server-Tag",
    "audit.field.tagEmoji": "Emoji des Server-Tags",
    "audit.field.mentionLimit": "Erwähnungen pro Nachricht",
    "audit.field.blockedNameWords": "Gesperrte Wörter in Namen",
    "audit.field.waitMinutes": "Wartezeit für neue Mitglieder",
    "audit.field.minAccountAgeDays": "Mindestalter des Kontos",
    "audit.field.defaultNotifyLevel": "Standard-Benachrichtigungen",

    "danger.ownerHint":
      "Löscht Kanäle, Kategorien, Nachrichten, Einladungen und Mitgliedschaften endgültig.",
    "danger.memberHint":
      "Wieder beitreten kannst du nur mit einem neuen Einladungslink.",
    "danger.deleteTitle": "Server „{name}“ endgültig löschen?",
    "danger.deleteMessage":
      "Kanäle, Nachrichten, Einladungen und Mitgliedschaften werden gelöscht.",
    "danger.delete": "Server löschen",
    "confirmName.label": "Name des Servers zur Bestätigung",
    "confirmName.hint": "Gib „{name}“ ein, um zu bestätigen.",
    "danger.leaveTitle": "Server „{name}“ verlassen?",
    "danger.leaveConfirm": "Verlassen",
    "danger.leave": "Server verlassen",

    // Verzeichnis (discovery): the owner's listing and the join requests.
    "section.directory": "Verzeichnis",
    "section.flags": "Gemeldete Nachrichten",
    "directory.hint": "Ob und wie dein Server unter Entdecken erscheint.",
    "directory.off": "Das Verzeichnis ist auf dieser Instanz ausgeschaltet.",
    "directory.loading": "Lade den Eintrag…",
    "directory.loadFailed": "Der Eintrag konnte nicht geladen werden.",
    "directory.delisted":
      "Der Betreiber hat diesen Server aus dem Verzeichnis genommen.",
    "directory.adult":
      "Ein 18+-Server steht nicht im Verzeichnis. Schalte zuerst unter Allgemein „18+-Server“ aus.",
    "directory.listed": "Im Verzeichnis zeigen",
    "directory.description": "Beschreibung",
    "directory.descriptionHint": "Dieselbe wie unter Allgemein.",
    "directory.descriptionCount": "{length} / {max} Zeichen",
    "directory.descriptionRequired":
      "Im Verzeichnis braucht der Server eine Beschreibung.",
    "directory.descriptionInvalid":
      "Die Beschreibung enthält Zeichen, die nicht erlaubt sind.",
    "directory.descriptionTooLong": "Die Beschreibung ist zu lang.",
    "directory.language": "Sprache",
    "directory.languagePick": "Sprache wählen",
    "directory.languageRequired": "Bitte eine Sprache wählen.",
    "directory.topic": "Thema",
    "directory.topicPick": "Thema wählen",
    "directory.topicRequired": "Bitte ein Thema wählen.",
    "directory.joinMode": "Beitritt",
    "directory.joinOpen": "Offen",
    "directory.joinOpenHint": "Jeder kann direkt beitreten.",
    "directory.joinRequest": "Auf Anfrage",
    "directory.joinRequestHint":
      "Du oder wer Mitglieder moderieren darf, nimmt Anfragen an.",
    "directory.joinApproval":
      "Auf Anfrage, weil neue Mitglieder eine Freigabe brauchen. Das stellst du unter Einladungen ein.",
    "directory.prompt": "Frage an Anfragende",
    "directory.promptHint":
      "Steht in der Anfrage über dem Textfeld, höchstens 200 Zeichen.",
    "directory.promptInvalid": "Die Frage enthält ungültige Zeichen.",
    "directory.promptTooLong": "Die Frage ist zu lang.",
    "directory.messageRequired": "Nachricht erforderlich",
    // The server tag (GEL-98), offered while the server is listed.
    "directory.tag": "Server-Tag",
    "directory.tagHint":
      "2 bis 4 Buchstaben oder Ziffern. Mitglieder können das Tag hinter ihrem Namen zeigen. Leer: kein Tag.",
    "directory.tagEmoji": "Emoji für das Server-Tag",
    "directory.tagRequired":
      "Ein Emoji allein reicht nicht. Bitte 2 bis 4 Buchstaben oder Ziffern eingeben.",
    "directory.tagInvalid":
      "Bitte 2 bis 4 Buchstaben oder Ziffern verwenden, ohne Leerzeichen und Sonderzeichen.",
    "directory.preview": "Vorschau",
    "joinRequests.title": "Beitrittsanfragen",
    "joinRequests.loading": "Lade Anfragen…",
    "joinRequests.loadFailed": "Die Anfragen konnten nicht geladen werden.",
    "joinRequests.empty": "Keine offenen Anfragen.",
    "joinRequests.viaInviteFrom": "über Einladung von {name}",
    "joinRequests.viaInvite": "über eine Einladung",
    "joinRequests.accept": "Annehmen",
    "joinRequests.decline": "Ablehnen",
    "joinRequests.ban": "Sperren",
    "joinRequests.ask": "Rückfrage stellen",
    "joinRequests.view": "Anzeigen",
    "joinRequests.open": "Offen",
    "joinRequests.history": "Verlauf",
    "joinRequests.declineAll": "Alle ablehnen",
    "joinRequests.declineAllTitle": {
      one: "{count} Anfrage ablehnen?",
      other: "{count} Anfragen ablehnen?",
    },
    "joinRequests.declineAllMessage":
      "Wer abgelehnt wird, kann erst nach 7 Tagen wieder anfragen. Anfragen, die inzwischen dazugekommen sind, bleiben offen.",
    "joinRequests.historyHint":
      "Entschiedene Anfragen bleiben 30 Tage im Verlauf.",
    "joinRequests.historyLoading": "Lade den Verlauf…",
    "joinRequests.historyFailed": "Der Verlauf konnte nicht geladen werden.",
    "joinRequests.historyEmpty":
      "In den letzten 30 Tagen wurde keine Anfrage entschieden.",
    "joinRequests.historyMoreFailed":
      "Weitere Einträge konnten nicht geladen werden.",
    "joinRequests.more": "Mehr laden",
    "joinRequests.loadingMore": "Lädt…",
    "joinRequests.accepted": "Angenommen",
    "joinRequests.acceptedBy": "Angenommen von {name}",
    "joinRequests.declined": "Abgelehnt",
    "joinRequests.declinedBy": "Abgelehnt von {name}",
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
    "transfer.message":
      "Du bleibst Mitglied und behältst deine Rollen. Löschen und übergeben kann den Server dann nur noch der neue Inhaber. Du kannst das nicht selbst rückgängig machen.",
    "transfer.search": "Neuen Inhaber suchen",
    "transfer.change": "Ändern",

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
    "section.emoji": "Emoji",
    "section.roles": "Roles",
    "section.invites": "Invites",
    "section.members": "Members",
    "section.bans": "Bans",
    "section.danger": "Danger zone",

    "general.hint":
      "The picture and banner apply at once; the name, description and welcome text apply when you save.",
    "general.nameLabel": "Server name",
    "general.descriptionHint":
      "Anyone with an invite link sees the description, even without an account.",
    "general.saving": "Saving…",
    "general.unchanged": "No changes.",
    "general.reset": "Reset",
    "welcomeText.label": "Welcome text",
    "welcomeText.hint":
      "Shown to every member at the top of the overview. Formatting, links, #channels and emoji work as in messages.",
    "serverText.count": "{length} / {max} characters",
    "serverText.preview": "Preview",
    "rules.label": "Rules",
    "rules.hint":
      "Every member finds them on the overview and in the server menu.",
    "rules.textHint":
      "Formatting, links, #channels and emoji work as in messages. Left empty, the server has no rules.",
    "rules.requiredLabel": "Members must accept the rules",
    "rules.requiredHint":
      "Only then can new members write, react and join voice channels. Whoever is a member already is not asked.",
    "rules.askAgain": "Ask everyone again",
    "rules.askAgainTitle": "Ask everyone again?",
    "rules.askAgainMessage":
      "Every member but you has to accept the rules before they write, react or join a voice channel again. Running calls go on.",
    "rules.askedAgain": "Everyone will be asked.",
    "general.notifyLabel": "Default notifications",
    "general.notifyHint":
      "For members without their own setting for this server: push, badges and pop-ups follow this level.",
    "adult.label": "18+ server",
    "adult.hint":
      "Before they open it for the first time, everyone confirms they are 18 or older. The server is not in the directory.",
    "accent.label": "Server accent colour",
    "accent.hint":
      "Replaces the accent colour of members' themes in this server. Everyone can turn that off for themselves under Settings → Themes.",
    "accent.none": "The server has no colour of its own.",
    "accent.remove": "Remove colour",
    "afk.channelLabel": "AFK channel",
    "afk.channelHint":
      "Anyone in another voice channel who doesn’t type, click or speak for this long is moved here. Nobody can speak in this channel.",
    "afk.none": "None",
    "afk.hidden": "A channel you can’t see",
    "afk.timeLabel": "Time until AFK",
    "afk.minutes": "{minutes} minutes",
    "welcome.label": "Welcome messages",
    "welcome.hint":
      "When someone joins, a line in the chosen text channel says so. Nobody is notified.",
    "welcome.noChannel": "The server needs a text channel for this.",
    "welcome.channelLabel": "Channel for welcome messages",
    "welcome.limited":
      "This channel is limited to roles: new members can’t see the line.",
    "icon.upload": "Upload picture",
    "icon.uploading": "Uploading…",
    "icon.removing": "Removing…",
    "emoji.hintManage":
      "Your own emoji for messages and reactions on this server. PNG, JPEG, WebP or a GIF that is not animated, 256 KiB at most.",
    "emoji.hint": "Your own emoji for messages and reactions on this server.",
    "emoji.empty": "This server has no emoji of its own yet.",
    "emoji.count": "{count} of {max}",
    "emoji.add": "Add emoji",
    "emoji.pickLabel": "Choose a picture for the emoji",
    "emoji.nameLabel": "Name",
    "emoji.nameHint": "2 to 32 letters, digits or underscores.",
    "emoji.nameInvalid": "Only 2 to 32 letters (a–z), digits or underscores.",
    "emoji.nameTaken": "An emoji of this server already has this name.",
    "emoji.full": "This server already has {max} emoji.",
    "emoji.submit": "Add",
    "emoji.adding": "Adding…",
    "emoji.rename": "Rename emoji",
    "emoji.renameLabel": "Rename {name}",
    "emoji.deleteLabel": "Delete {name}",
    "emoji.deleteTitle": "Delete {name}?",
    "emoji.deleteMessage":
      "Its reactions disappear, and messages show only {name}.",
    "emoji.tooLarge": "The picture can be 256 KiB at most.",
    "emoji.animated":
      "Animated pictures don’t work. Choose one without animation.",
    "icon.pickLabel": "Choose server picture",
    "banner.label": "Banner",
    "banner.upload": "Upload banner",
    "banner.pickLabel": "Choose banner",
    "banner.hint":
      "Cropped to 3 : 1. Anyone with an invite link sees the banner, even without an account.",

    "permission.administrator.label": "Administrator",
    "permission.administrator.hint":
      "Every permission and every channel, including limited and new ones. Only the owner grants it, and the server stays theirs.",
    "permission.viewChannels.label": "View channels",
    "permission.viewChannels.hint":
      "Without it, a member sees no channel. With it, each channel's access applies.",
    "permission.manageServer.label": "Manage server",
    "permission.manageServer.hint":
      "Rename the server, change its picture, banner and description, see and revoke every invite, create, order and assign roles and switch their permissions, including those of “All members”. Only below your own highest role, and only permissions you hold.",
    "permission.manageChannels.label": "Manage channels",
    "permission.manageChannels.hint":
      "Create, rename, move and delete categories and channels, and limit channels to roles.",
    "permission.manageMessages.label": "Delete messages",
    "permission.manageMessages.hint":
      "Delete other people’s messages, remove their link previews and pin messages.",
    "permission.pinMessages.label": "Pin messages",
    "permission.pinMessages.hint": "Pin and unpin messages in a channel.",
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
    "roles.selfAssignableLabel": "Members can pick this role",
    "roles.selfAssignableHint":
      "Everyone finds it under “Choose roles”, and it does not count for rank. Whoever has it keeps it when you switch this off.",
    "roles.selfAssignableFlags": "Only for roles without permissions",
    "roles.selfAssignableLock":
      "Members can pick this role. Switch that off first to give it permissions.",
    "roles.descriptionLabel": "Description",
    "roles.descriptionHint":
      "Shown with the role under “Choose roles”. Up to 100 characters.",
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
    "roles.colorMode": "Colour gradient",
    "roles.colorMode.solid": "Single colour",
    "roles.colorMode.gradient": "Gradient",
    "roles.color2Label": "Second colour",
    "roles.iconLabel": "Role icon",
    "roles.iconPick": "Choose icon",
    "roles.iconRemove": "Remove icon",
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
    "approval.label": "New members need approval",
    "approval.hint":
      "Anyone who opens a link requests to join first. Only links from you and from members who may moderate members let people join straight away.",
    "approval.admitsDirectly": "Joins directly",

    "section.bots": "Bots",
    "bots.hint":
      "A bot is an account for a program. It reads and writes on this server as far as its roles allow.",
    "bots.docs": "Guide for programs",
    "bots.loading": "Loading bots…",
    "bots.loadFailed": "Bots not loaded.",
    "bots.empty": "This server has no bots yet.",
    "bots.count": "{count} of {max}",
    "bots.create": "Create bot",
    "bots.creating": "Creating…",
    "bots.nameLabel": "Name",
    "bots.createdBy": "Created by {name} on {date}",
    "bots.created": "Created on {date}",
    "bots.used": "Token last used: {date}",
    "bots.unused": "Token not used yet",
    "bots.edit": "Edit bot",
    "bots.editLabel": "Edit {name}",
    "bots.pictureUpload": "Upload picture",
    "bots.picturePick": "Choose a picture for the bot",
    "bots.tokenLabel": "New token for {name}",
    "bots.tokenTitle": "New token for {name}?",
    "bots.tokenMessage":
      "The current token stops working at once. The program connects again only with the new one.",
    "bots.tokenConfirm": "New token",
    "bots.tokenRefused":
      "This bot may do more than you, or sees channels you do not see. Only someone with at least its permissions gets a new token.",
    "bots.secretTitle": "Token of {name}",
    "bots.secretLead":
      "Copy the token now: it is shown only this once. Whoever has it can read and write as this bot.",
    "bots.secretField": "Token",
    "bots.secretCopy": "Copy token",
    "bots.secretCopyFailed": "Not copied. Select the token and copy it.",
    "bots.deleteLabel": "Delete {name}",
    "bots.deleteTitle": "Delete {name}?",
    "bots.deleteMessage":
      "The token stops working at once. The bot's messages stay.",
    "secret.done": "Done",

    "section.integrations": "Integrations",
    "webhooks.hint":
      "Through a webhook another service posts in a text channel, for example when a build is done.",
    "webhooks.channelHint":
      "Through a webhook another service posts in this channel. Changes apply at once.",
    "webhooks.docs": "Guide for services",
    "webhooks.loading": "Loading webhooks…",
    "webhooks.loadFailed": "Webhooks not loaded.",
    "webhooks.empty": "This server has no webhooks yet.",
    "webhooks.emptyChannel": "This channel has no webhooks yet.",
    "webhooks.count": "{count} of {max}",
    "webhooks.create": "Create webhook",
    "webhooks.channelLabel": "Channel",
    "webhooks.addressEnd": "Address ends in {end}",
    "webhooks.edit": "Edit webhook",
    "webhooks.editLabel": "Edit {name}",
    "webhooks.picturePick": "Choose a picture for the webhook",
    "webhooks.mentions": "Allow mentions",
    "webhooks.mentionsHint":
      "@everyone, @here and roles in its messages notify members. It always reaches single people.",
    "webhooks.mentionsRefused":
      "Only someone who may mention everyone can turn this on.",
    "webhooks.tokenLabel": "New address for {name}",
    "webhooks.tokenTitle": "New address for {name}?",
    "webhooks.tokenMessage":
      "The current address stops working at once. Enter the new one in the service that uses it.",
    "webhooks.tokenConfirm": "New address",
    "webhooks.tokenRefused":
      "This webhook may mention everyone. Only someone who may do that gets a new address.",
    "webhooks.secretTitle": "Address of {name}",
    "webhooks.secretLead":
      "Copy the address now: it is shown only this once. Whoever has it can post in the channel.",
    "webhooks.secretField": "Address",
    "webhooks.secretCopy": "Copy address",
    "webhooks.secretCopyFailed": "Not copied. Select the address and copy it.",
    "webhooks.deleteLabel": "Delete {name}",
    "webhooks.deleteTitle": "Delete {name}?",
    "webhooks.deleteMessage":
      "The address stops working at once. The webhook's messages stay.",
    "section.template": "Templates",
    "template.hint":
      "Save this server’s channels and roles as a link. Whoever opens it can create a server of their own from it.",
    "template.loading": "Loading the template…",
    "template.loadFailed": "The template couldn’t be loaded.",
    "template.create": "Create template link",
    "template.linkLabel": "Template link",
    "template.copy": "Copy link",
    "template.updated":
      "As of {date}. Later changes to the server reach the link only with “Sync”.",
    "template.sync": "Sync",
    "template.syncTitle": "Sync template link",
    "template.contents":
      "The link holds categories, channels with their topics and roles with their permissions. Messages, members, invites, emoji and pictures stay here.",
    "template.limited":
      "Whoever has the link also sees the names and topics of these limited channels and categories:",
    "template.saving": "Saving…",
    "template.created": "Template link created.",
    "template.synced": "Template link synced.",
    "template.delete": "Delete",
    "template.deleteTitle": "Delete template link?",
    "template.deleteMessage":
      "The link stops working. Servers created from it stay.",
    "template.deleted": "Template link deleted.",
    "template.deleteFailed": "Template link not deleted.",
    "template.copyFailed": "Copying failed. Copy the link manually.",

    "section.stats": "Statistics",
    "stats.hint":
      "Numbers per week, Monday to Sunday (UTC). Gelabber only counts how many there are and shows no names.",
    "stats.loading": "Loading the statistics…",
    "stats.loadFailed": "The statistics couldn’t be loaded.",
    "stats.since":
      "Counted since {date}. The last week is still running. “<3” means fewer than 3: numbers that small could point to individual people.",
    "stats.active": "Active members",
    "stats.activeHint": "Wrote or were in a voice channel that week.",
    "stats.joins": "New members",
    "stats.leaves": "Members who left",
    "stats.leavesHint": "Removed and banned members too.",
    "stats.requests": "Join requests",
    "stats.table": "Weekly numbers as a table",
    "stats.week": "Week from",
    "stats.fewer": "fewer than 3",
    "stats.textChannels": "Busiest text channels of the last 4 weeks",
    "stats.voiceChannels": "Busiest voice channels of the last 4 weeks",
    "stats.noMessages": "No messages yet.",
    "stats.noVoice": "No calls yet.",
    "stats.messages": { one: "{count} message", other: "{count} messages" },
    "stats.fewMessages": "fewer than 3 messages",
    "stats.minutes": { one: "{count} minute", other: "{count} minutes" },
    "stats.fewMinutes": "fewer than 3 minutes",

    "section.safety": "Safety",
    "safety.loading": "Loading the safety settings…",
    "safety.loadFailed": "The safety settings couldn’t be loaded.",
    "safety.mentionLimit": "Mentions per message",
    "safety.mentionLimitHint":
      "Leave empty for no limit. 5 to 100. Members with “Manage server” or “Moderate members” are exempt.",
    "safety.blockedWords": "Blocked words in names",
    "safety.blockedWordsHint":
      "One word per line, up to 100. Case does not matter, and a word also counts inside a longer word. People whose name contains one cannot join.",
    "safety.waitMinutes": "Waiting period for new members",
    "safety.waitMinutesHint":
      "New members can only read for this long: no writing, reacting or joining voice channels. Members with a role don’t wait.",
    "safety.accountAge": "Account must be older than",
    "safety.accountAgeHint":
      "Until then, members with younger accounts can only read. Members with a role are exempt.",
    "safety.off": "Off",
    "safety.wait5": "5 minutes",
    "safety.wait10": "10 minutes",
    "safety.wait60": "1 hour",
    "safety.wait1440": "1 day",
    "safety.age1": "1 day",
    "safety.age7": "7 days",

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
    "members.select": "Select {name}",
    "members.selected": "{count} selected",
    "members.selectionLabel": "Selected members",
    "members.bulkBan": "Ban",
    "members.bulkKick": "Remove",
    "members.bulkRoles": "Assign role",
    "members.clearSelection": "Clear selection",
    "members.bulkBanTitle": {
      one: "Ban {count} member",
      other: "Ban {count} members",
    },
    "members.bulkKickTitle": {
      one: "Remove {count} member",
      other: "Remove {count} members",
    },
    "members.bulkRole": "Role",
    "members.assign": "Assign",
    "members.refused": "Not possible for: {names}",

    "bans.title": "Banned accounts",
    "bans.hint":
      "A ban applies to the account. Gelabber stores no IP addresses or device data for it. With a second account someone can rejoin through an invite link that still works.",
    "bans.revokeInvites": "Revoke all active invite links",
    "bans.revokeInvitesTitle": "Revoke all active invite links?",
    "bans.revokeInvitesMessage":
      "Whoever has one of these links can no longer join with it.",
    "bans.revokeInvitesConfirm": "Revoke",
    "bans.invitesRevoked": {
      one: "{count} invite link revoked",
      other: "{count} invite links revoked",
    },
    "bans.noInvites": "No active invite links",
    "bans.loading": "Loading bans…",
    "bans.loadFailed": "The bans couldn’t be loaded.",
    "bans.empty": "Nobody is banned.",
    "bans.unbanTitle": "Let {name} back in?",
    "bans.unbanMessage": "They can then join again with an invite link.",
    "bans.unban": "Unban",
    "bans.bannedBy": "Banned by {name}",
    "bans.bannedByDeleted": "Banned by a deleted account",
    "bans.reason": "Reason: {reason}",

    "section.audit": "Audit log",
    "audit.hint":
      "Who changed what on the server. Entries are kept for 90 days.",
    "audit.person": "Person",
    "audit.kind": "Kind",
    "audit.all": "All",
    "audit.kind.member": "Members",
    "audit.kind.role": "Roles",
    "audit.kind.category": "Categories",
    "audit.kind.channel": "Channels",
    "audit.kind.invite": "Invites",
    "audit.kind.server": "Server",
    "audit.kind.message": "Messages",
    "audit.loading": "Loading the audit log…",
    "audit.loadFailed": "The audit log couldn’t be loaded.",
    "audit.moreFailed": "More entries couldn’t be loaded.",
    "audit.empty": "No entries yet.",
    "audit.emptyFiltered": "No entries for this choice.",
    "audit.more": "Load more",
    "audit.loadingMore": "Loading…",
    "audit.deleted": "Deleted account",
    "audit.reason": "Reason: {reason}",
    "audit.change": "{label}: {old} → {new}",
    "audit.diff": "{label}: {items}",
    "audit.added": "+{name}",
    "audit.removed": "−{name}",
    "audit.on": "on",
    "audit.off": "off",
    "audit.none": "none",
    "audit.changed": "{label} changed",
    "audit.unknown": "{actor} changed something",
    "audit.action.member.kick": "{actor} removed {user} from the server",
    "audit.action.member.ban": "{actor} banned {user}",
    "audit.action.member.unban": "{actor} unbanned {user}",
    "audit.action.member.timeout":
      "{actor} gave {user} a timeout until {until}",
    "audit.action.member.timeoutLift": "{actor} lifted {user}’s timeout",
    "audit.action.member.nicknameReset": "{actor} reset {user}’s nickname",
    "audit.action.member.prune": "{actor} removed {user} for inactivity",
    "audit.action.member.voiceDisconnect":
      "{actor} disconnected {user} from the voice channel {target}",
    "audit.action.member.voiceMove":
      "{actor} moved {user} to the voice channel {target}",
    "audit.action.member.voiceMute": "{actor} muted {user} for everyone",
    "audit.action.member.voiceUnmute": "{actor} unmuted {user} for everyone",
    "audit.action.member.voiceDeafen": "{actor} deafened {user} for everyone",
    "audit.action.member.voiceUndeafen":
      "{actor} undeafened {user} for everyone",
    "audit.action.role.create": "{actor} created the role {target}",
    "audit.action.role.update": "{actor} changed the role {target}",
    "audit.action.role.delete": "{actor} deleted the role {target}",
    "audit.action.role.reorder": "{actor} reordered the roles",
    "audit.action.role.assign": "{actor} gave {user} the role {target}",
    "audit.action.role.unassign": "{actor} took the role {target} from {user}",
    "audit.action.category.create": "{actor} created the category {target}",
    "audit.action.category.update": "{actor} changed the category {target}",
    "audit.action.category.sync":
      "{actor} copied the access of the category {target} to its channels",
    "audit.action.category.move": "{actor} moved the category {target}",
    "audit.action.category.delete": "{actor} deleted the category {target}",
    "audit.action.channel.create": "{actor} created the channel #{target}",
    "audit.action.channel.update": "{actor} changed the channel #{target}",
    "audit.action.channel.move": "{actor} moved the channel #{target}",
    "audit.action.channel.delete": "{actor} deleted the channel #{target}",
    "audit.action.channel.postDelete":
      "{actor} deleted the post “{target}” by {user}",
    "audit.action.channel.postDeleteUntitled":
      "{actor} deleted an untitled post by {user}",
    "audit.action.invite.create": "{actor} created the invite {target}",
    "audit.action.invite.revoke": "{actor} revoked the invite {target}",
    "audit.action.server.update": "{actor} changed the server",
    "audit.action.server.icon": "{actor} changed the server picture",
    "audit.action.server.iconRemove": "{actor} removed the server picture",
    "audit.action.server.banner": "{actor} changed the banner",
    "audit.action.server.bannerRemove": "{actor} removed the banner",
    "audit.action.server.emojiAdd": "{actor} added the emoji {target}",
    "audit.action.server.emojiRename": "{actor} renamed the emoji {target}",
    "audit.action.server.emojiDelete": "{actor} deleted the emoji {target}",
    "audit.action.server.transfer": "{actor} transferred the server to {user}",
    "audit.action.server.listing": "{actor} changed the directory listing",
    "audit.action.server.safety": "{actor} changed the safety settings",
    "audit.action.server.whiteboardClear": "{actor} cleared the whiteboard",
    "audit.action.message.reactionRemove":
      "{actor} removed {user}’s {target} reaction",
    "audit.action.message.reactionClear":
      "{actor} removed all {target} reactions",
    "audit.action.server.joinsPause": "{actor} paused joins until {until}",
    "audit.action.server.joinsPauseDms":
      "{actor} paused joins and new direct messages until {until}",
    "audit.action.server.joinsPauseOpen":
      "{actor} paused joins until they are resumed",
    "audit.action.server.joinsPauseOpenDms":
      "{actor} paused joins and new direct messages until they are resumed",
    "audit.action.server.joinsResume": "{actor} resumed joins",
    "audit.action.server.rulesAskAgain":
      "{actor} asked every member to accept the rules again",
    "audit.action.server.botCreate": "{actor} created the bot {user}",
    "audit.action.server.botUpdate": "{actor} edited the bot {user}",
    "audit.action.server.botToken": "{actor} gave the bot {user} a new token",
    "audit.action.server.botDelete": "{actor} deleted the bot {user}",
    "audit.renamed.bot": "{actor} renamed the bot {old} to {new}",
    "audit.action.server.webhookCreate": "{actor} created the webhook {user}",
    "audit.action.server.webhookUpdate": "{actor} edited the webhook {user}",
    "audit.action.server.webhookToken":
      "{actor} gave the webhook {user} a new address",
    "audit.action.server.webhookDelete": "{actor} deleted the webhook {user}",
    "audit.renamed.webhook": "{actor} renamed the webhook {old} to {new}",
    "audit.field.picture": "Picture",
    "audit.field.allowMentions": "Allow mentions",
    "audit.action.server.templateCreate": "{actor} created a template link",
    "audit.action.server.templateSync": "{actor} synced the template link",
    "audit.action.server.templateDelete": "{actor} deleted the template link",
    "audit.renamed.emoji": "{actor} renamed the emoji {old} to {new}",
    "audit.renamed.role": "{actor} renamed the role {old} to {new}",
    "audit.renamed.category": "{actor} renamed the category {old} to {new}",
    "audit.renamed.channel": "{actor} renamed #{old} to #{new}",
    "audit.renamed.server": "{actor} renamed the server {old} to {new}",
    "audit.field.name": "Name",
    "audit.field.nickname": "Nickname",
    "audit.field.color": "Colour",
    "audit.field.color2": "Second colour",
    "audit.field.icon": "Role icon",
    "audit.field.permissions": "Permissions",
    "audit.field.basePermissions": "Permissions of “All members”",
    "audit.field.hoist": "Shown separately",
    "audit.field.mentionable": "Mentionable",
    "audit.field.selfAssignable": "Members can pick it",
    "audit.field.limited": "Access limited",
    "audit.field.sendLimited": "Writing limited",
    "audit.field.roles": "Roles with access",
    "audit.field.inviteRoles": "Roles",
    "audit.field.sendRoles": "Roles that may write",
    "audit.field.members": "Individual members",
    "audit.field.tags": "Tags",
    "audit.field.requireTag": "New posts need a tag",
    "audit.field.category": "Category",
    "audit.field.userLimit": "User limit",
    "audit.field.audioQuality": "Audio quality",
    "audit.field.contentWarning": "Content warning",
    "audit.field.order": "Order",
    "audit.field.listed": "In the directory",
    "audit.field.description": "Description",
    "audit.field.language": "Language",
    "audit.field.topic": "Topic",
    "audit.field.joinApproval": "New members need approval",
    "audit.field.joinMode": "Joining",
    "audit.field.requestPrompt": "Question for requesters",
    "audit.field.messageRequired": "Message required",
    "audit.field.tag": "Server tag",
    "audit.field.tagEmoji": "Server tag emoji",
    "audit.field.mentionLimit": "Mentions per message",
    "audit.field.blockedNameWords": "Blocked words in names",
    "audit.field.waitMinutes": "Waiting period for new members",
    "audit.field.minAccountAgeDays": "Minimum account age",
    "audit.field.defaultNotifyLevel": "Default notifications",

    "danger.ownerHint":
      "Permanently deletes channels, categories, messages, invites and memberships.",
    "danger.memberHint": "You can only rejoin with a new invite link.",
    "danger.deleteTitle": "Delete server “{name}” for good?",
    "danger.deleteMessage":
      "Channels, messages, invites and memberships will be deleted.",
    "danger.delete": "Delete server",
    "confirmName.label": "Server name to confirm",
    "confirmName.hint": "Type “{name}” to confirm.",
    "danger.leaveTitle": "Leave server “{name}”?",
    "danger.leaveConfirm": "Leave",
    "danger.leave": "Leave server",

    "section.directory": "Directory",
    "section.flags": "Flagged messages",
    "directory.hint": "Whether and how your server appears in Discover.",
    "directory.off": "The directory is switched off on this instance.",
    "directory.loading": "Loading the listing…",
    "directory.loadFailed": "The listing couldn’t be loaded.",
    "directory.delisted":
      "The operator has removed this server from the directory.",
    "directory.adult":
      "An 18+ server is not in the directory. Turn off “18+ server” under General first.",
    "directory.listed": "Show in the directory",
    "directory.description": "Description",
    "directory.descriptionHint": "The same as under General.",
    "directory.descriptionCount": "{length} / {max} characters",
    "directory.descriptionRequired":
      "A server in the directory needs a description.",
    "directory.descriptionInvalid":
      "The description contains characters that aren’t allowed.",
    "directory.descriptionTooLong": "The description is too long.",
    "directory.language": "Language",
    "directory.languagePick": "Choose a language",
    "directory.languageRequired": "Please choose a language.",
    "directory.topic": "Topic",
    "directory.topicPick": "Choose a topic",
    "directory.topicRequired": "Please choose a topic.",
    "directory.joinMode": "Joining",
    "directory.joinOpen": "Open",
    "directory.joinOpenHint": "Anyone can join straight away.",
    "directory.joinRequest": "On request",
    "directory.joinRequestHint":
      "You or anyone who may moderate members accepts requests.",
    "directory.joinApproval":
      "On request, because new members need approval. You set that under Invites.",
    "directory.prompt": "Question for requesters",
    "directory.promptHint":
      "Shown above the text field of the request, up to 200 characters.",
    "directory.promptInvalid": "The question contains invalid characters.",
    "directory.promptTooLong": "The question is too long.",
    "directory.messageRequired": "Message required",
    "directory.tag": "Server tag",
    "directory.tagHint":
      "2 to 4 letters or digits. Members can show the tag after their name. Empty: no tag.",
    "directory.tagEmoji": "Emoji for the server tag",
    "directory.tagRequired":
      "An emoji alone is not enough. Please enter 2 to 4 letters or digits.",
    "directory.tagInvalid":
      "Please use 2 to 4 letters or digits, without spaces or special characters.",
    "directory.preview": "Preview",
    "joinRequests.title": "Join requests",
    "joinRequests.loading": "Loading requests…",
    "joinRequests.loadFailed": "The requests couldn’t be loaded.",
    "joinRequests.empty": "No open requests.",
    "joinRequests.viaInviteFrom": "via invite from {name}",
    "joinRequests.viaInvite": "via an invite",
    "joinRequests.accept": "Accept",
    "joinRequests.decline": "Decline",
    "joinRequests.ban": "Ban",
    "joinRequests.ask": "Ask a question",
    "joinRequests.view": "Show",
    "joinRequests.open": "Open",
    "joinRequests.history": "History",
    "joinRequests.declineAll": "Decline all",
    "joinRequests.declineAllTitle": {
      one: "Decline {count} request?",
      other: "Decline {count} requests?",
    },
    "joinRequests.declineAllMessage":
      "Anyone declined can ask again only after 7 days. Requests that came in meanwhile stay open.",
    "joinRequests.historyHint":
      "Decided requests stay in the history for 30 days.",
    "joinRequests.historyLoading": "Loading the history…",
    "joinRequests.historyFailed": "The history couldn’t be loaded.",
    "joinRequests.historyEmpty": "No request was decided in the last 30 days.",
    "joinRequests.historyMoreFailed": "More entries couldn’t be loaded.",
    "joinRequests.more": "Load more",
    "joinRequests.loadingMore": "Loading…",
    "joinRequests.accepted": "Accepted",
    "joinRequests.acceptedBy": "Accepted by {name}",
    "joinRequests.declined": "Declined",
    "joinRequests.declinedBy": "Declined by {name}",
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
    "transfer.message":
      "You stay a member and keep your roles. Only the new owner can then delete the server or transfer it. You can’t undo this yourself.",
    "transfer.search": "Search for the new owner",
    "transfer.change": "Change",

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
