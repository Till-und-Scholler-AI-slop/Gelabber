// Personal settings: the settings frame and its areas (Profil,
// Sicherheit, Darstellung, and when one counts as away). Themes,
// notifications and installing the app have namespaces of their own.
import { defineCatalog } from "../catalog.ts";

export const settings = defineCatalog(
  "settings",
  {
    title: "Einstellungen",
    "nav.label": "Einstellungsbereiche",
    "sidebar.label": "Navigation",
    backLabel: "Alle Einstellungen",
    closeLabel: "Einstellungen schließen",
    "areaPart.failed": "Dieser Bereich konnte nicht geladen werden.",

    "group.account": "Konto",
    "group.app": "App",
    "area.profile.label": "Profil",
    "area.profile.description":
      "Name, Bild und Profilkarte: so sehen dich andere.",
    "area.security.label": "Sicherheit",
    "area.security.description": "Anmeldung, Geräte, Uploads und Kontodaten.",
    "area.blocked.label": "Blockiert",
    "area.blocked.description": "Wen du blockierst.",
    "area.feedback.label": "Feedback",
    "area.feedback.description":
      "Was du geschickt hast und die Antworten darauf.",
    "area.feedback.unread": "neue Antwort",
    "area.appearance.label": "Darstellung",
    "area.appearance.description":
      "Sprache, Farbschema, Textgröße und Bewegung.",
    "area.chat.label": "Chat",
    "area.chat.description": "Nachrichten schreiben und lesen.",
    "area.themes.label": "Themes",
    "area.themes.description": "Farbpaletten und eigene Themes.",
    "area.audio.label": "Audio",
    "area.audio.description": "Mikrofon, Lautsprecher und Lautstärke.",
    "area.video.label": "Video",
    "area.video.description": "Kamera, Live gehen und Bildqualität.",
    "area.shortcuts.label": "Tastenkürzel",
    "area.shortcuts.description":
      "Tasten für Stummschalten, Push-to-Talk und mehr im Anruf.",
    "area.notifications.label": "Benachrichtigungen",
    "area.notifications.description":
      "Hinweise auf neue Nachrichten und wann du als abwesend giltst.",
    "area.privacy.label": "Datenschutz",
    "area.privacy.description":
      "Wer dir Anfragen schicken darf, wer dein ganzes Profil sieht und welchen Domains du vertraust.",
    "area.advanced.label": "Erweitert",
    "area.advanced.description": "Konto-ID für Support-Anfragen.",
    "area.app.label": "App",
    "area.app.description": "Desktop-App und Web-App installieren.",
    "area.about.label": "Über",
    "area.about.description": "Version, Instanz und rechtliche Seiten.",

    "appearance.colorScheme": "Farbschema",
    "appearance.mode.light": "Hell",
    "appearance.mode.dark": "Dunkel",
    "appearance.mode.system": "System",
    "appearance.mode.systemHint": "Folgt dem Gerät",
    "appearance.retryApply": "Erneut anwenden",
    "appearance.activeTheme": "Gerade aktiv: {name}.",
    "appearance.moreThemes": "Weitere Themes",
    "appearance.view": "Ansicht",
    "appearance.textSize": "Textgröße",
    "appearance.textSizeHint": "Gilt für die ganze Oberfläche.",
    "appearance.scale.size75": "75 %",
    "appearance.scale.size90": "90 %",
    "appearance.scale.compact": "Normal (100 %)",
    "appearance.scale.standard": "112,5 %",
    "appearance.scale.large": "125 %",
    "appearance.scale.size150": "150 %",
    "appearance.scale.size175": "175 %",
    "appearance.scale.size200": "200 %",
    "appearance.scaleNarrow":
      "Dieses Fenster ist zu schmal für {chosen}. Bis es breiter ist, gilt {drawn}.",
    "appearance.messageDisplay": "Nachrichtenanzeige",
    "appearance.messageDisplay.cozy": "Gemütlich",
    "appearance.messageDisplay.compact": "Kompakt",
    "appearance.messageDisplay.cozyHint":
      "Mit Avatar, Name und Zeit über dem Text.",
    "appearance.messageDisplay.compactHint":
      "Zeit, Name und Text in einer Zeile, ohne Avatare.",
    "appearance.messageScale": "Textgröße der Nachrichten",
    "appearance.messageScaleHint":
      "Gilt nur für den Text der Nachrichten, zusätzlich zur Textgröße der Oberfläche.",
    "appearance.scale.size87": "87,5 %",
    "appearance.density": "Dichte",
    "appearance.densityHint":
      "Zeilenhöhe und Abstände der Server-, Kanal- und Mitgliederliste. „Kompakt“ macht auch Sprachkanäle enger.",
    "appearance.density.compact": "Kompakt",
    "appearance.density.comfortable": "Komfortabel",
    "appearance.density.spacious": "Geräumig",
    "appearance.participantNames": "Teilnehmernamen immer anzeigen",
    "appearance.participantNamesHint":
      "Sonst zeigt die Kanalliste ab 9 Personen in einem Sprachkanal nur ihre Avatare.",
    "appearance.dmPreview": "Nachrichtenvorschau in der DM-Liste",
    "appearance.dmPreviewHint":
      "Zeigt unter jedem Namen den Anfang der letzten Nachricht, sonst den Status.",
    "appearance.saturation": "Farbsättigung",
    "appearance.saturationHint":
      "Macht die Farben jedes Themes blasser, auch die für Online, Warnungen, Fehler, Live und Rollen.",
    "appearance.saturation.s100": "100 %",
    "appearance.saturation.s75": "75 %",
    "appearance.saturation.s50": "50 %",
    "appearance.saturation.s0": "0 % (Graustufen)",
    "appearance.hdrLimit": "HDR-Helligkeit begrenzen",
    "appearance.hdrLimitHint":
      "Zeigt HDR-Bilder und HDR-Videos nicht heller als die Oberfläche.",
    "appearance.reducedMotion": "Bewegung reduzieren",
    "appearance.motion.system": "Dem System folgen",
    "appearance.motion.reduce": "Reduzieren",
    "appearance.motion.full": "Nicht reduzieren",
    "appearance.motion.systemHint":
      "Animationen richten sich nach der Einstellung deines Geräts.",
    "appearance.motion.reduceHint":
      "Animationen stehen still, auch wenn dein Gerät sie erlaubt.",
    "appearance.motion.fullHint":
      "Animationen laufen, auch wenn dein Gerät sie reduziert.",
    "appearance.uploadSaver": "Datensparen beim Hochladen",
    "appearance.uploadSaverHint":
      "Auf Touchscreens werden Bilder aus „Fotos & Videos“ und „Kamera“ auf höchstens 2048 Pixel verkleinert. „Datei“ lässt sie unverändert.",
    "appearance.appIcon": "App-Symbol",
    "appearance.appIcon.amber": "Bernstein",
    "appearance.appIcon.light": "Hell",
    "appearance.appIcon.dark": "Dunkel",
    "appearance.appIconHint":
      "Gilt für das Logo beim Start und beim Anmelden. Das Symbol der installierten Web-App bleibt gleich.",
    "appearance.accessibility": "Tastatur und Barrierefreiheit",
    "appearance.messages": "Nachrichten",
    "appearance.autoplayGifs": "GIFs automatisch abspielen",
    "appearance.autoplayGifsHint":
      "Wenn aus, spielen GIFs und animierte Bilder erst, wenn du auf sie zeigst oder sie startest.",
    "appearance.linkPreviews": "Link-Vorschauen anzeigen",
    "appearance.linkPreviewsHint": "Wenn aus, siehst du nur den Link.",
    "appearance.showReactions": "Reaktionen anzeigen",
    "appearance.showReactionsHint":
      "Wenn aus, siehst du unter Nachrichten keine Reaktionen, auch deine eigenen nicht. Reagieren kannst du weiterhin.",

    "chat.writing": "Beim Schreiben",
    "chat.emoticons": "Emoticons wie :) in Emojis umwandeln",
    "chat.emoticonsHint": "Beim Senden, für :) :D ;) :( und <3.",
    "chat.reactions": "Reaktionen",
    "chat.defaultReaction": "Standardreaktion",
    "chat.defaultReactionHint":
      "Auf Touchscreens reagiert ein Doppeltipp auf eine Nachricht damit.",
    "chat.defaultReactionLabel": "Standardreaktion ändern: {emoji}",
    "chat.typingStyle": "Meine Tippanzeige",
    "chat.typingStyle.dots": "Punkte",
    "chat.typingStyle.pulse": "Pulsieren",
    "chat.typingStyle.still": "Stehende Punkte",
    "chat.typingStyleHint": "So sehen andere, dass du schreibst.",
    "chat.spoilers": "Spoiler anzeigen",
    "chat.spoilers.click": "Beim Anklicken",
    "chat.spoilers.moderated": "Auf Servern, die ich moderiere",
    "chat.spoilers.always": "Immer",
    "chat.spoilersHint":
      "Du moderierst einen Server, wenn du dort Nachrichten anderer löschen darfst.",

    "profile.upload": "Bild hochladen",
    "profile.uploading": "Lädt hoch…",
    "profile.removing": "Entfernt…",
    "profile.pickLabel": "Avatar-Bild auswählen",
    "profile.dropHint": "oder Bild hierher ziehen",
    "profile.name": "Name",
    "profile.avatarUrl": "Avatar-URL",
    "profile.avatarUrl.uploaded": "Hochgeladenes Bild",
    "profile.avatarUrl.replacesUpload":
      "Eine URL hier ersetzt das hochgeladene Bild.",
    "profile.avatarUrl.hint":
      "Wird bei jedem Aufruf von der fremden Seite geladen.",
    "profile.saving": "Speichern…",
    "profile.formLabel": "Profil bearbeiten",
    "profile.usernameHint":
      "Andere finden dich damit. Du kannst ihn zweimal in 7 Tagen ändern. Der alte bleibt 30 Tage für dich reserviert.",
    "profile.picture": "Profilbild",
    "profile.picture.saved": "Profilbild gespeichert.",
    "profile.recent": "Frühere Profilbilder",
    "profile.recent.use": "Dieses Bild verwenden",
    "profile.recent.remove": "Dieses Bild entfernen",
    "profile.recent.private": "Nur du siehst diese Bilder.",
    // components/AnimatedAvatarDialog.tsx (GEL-330)
    "profile.animated.title": "Animiertes Profilbild",
    "profile.animated.uncropped":
      "Animierte Bilder werden nicht zugeschnitten, sondern so verwendet, wie sie sind. Deshalb müssen sie quadratisch sein.",
    "profile.animated.outside":
      "Animierte Profilbilder müssen quadratisch sein und dürfen höchstens {side} × {side} Pixel, {megabytes} MB und {frames} Einzelbilder haben. Dieses Bild hält das nicht ein.",
    "profile.animated.offer":
      "Du kannst stattdessen sein erstes Bild zuschneiden und verwenden.",
    "profile.animated.firstFrame": "Erstes Bild verwenden",
    // pages/ServerTagSetting.tsx (GEL-98)
    "profile.tag.title": "Server-Tag",
    "profile.tag.label": "Tag hinter deinem Namen",
    "profile.tag.hint":
      "Es steht in Nachrichten, in der Mitgliederliste und in deinem Profil. Alle, die deinen Namen dort sehen, sehen damit auch, dass du zu diesem Server gehörst.",
    "profile.tag.none": "Kein Tag",
    "profile.tag.option": "{tag} · {server}",
    "profile.tag.hidden": "Zurzeit nicht sichtbar",
    "profile.tag.hiddenHint":
      "Der Server deines Tags steht gerade nicht im Verzeichnis oder hat kein Tag mehr. Das Tag erscheint wieder, sobald sich das ändert.",
    "profile.tag.failed": "Die Auswahl konnte nicht gespeichert werden.",

    "security.signedInAs": "Angemeldet als <b>{email}</b>",
    // The address stays masked until "Anzeigen" (GEL-273).
    "security.email.show": "Anzeigen",
    "security.email.hide": "Verbergen",
    "security.email.change": "E-Mail ändern",
    "security.email.title": "E-Mail-Adresse ändern",
    "security.email.new": "Neue E-Mail-Adresse",
    "security.email.leadMail":
      "An die neue Adresse geht ein Link. Erst wenn du ihn öffnest, ändert sich deine Adresse.",
    "security.email.sendLink": "Link senden",
    "security.email.checkLead":
      "Dieser Server verschickt keine E-Mails, die neue Adresse wird also nicht bestätigt. Stimmt sie?",
    "security.email.submit": "Adresse ändern",
    "security.email.sent":
      "Wir haben einen Link an <b>{email}</b> geschickt. Er gilt 24 Stunden. Bis du ihn öffnest, bleibt deine bisherige Adresse.",
    "security.email.changed": "Deine E-Mail-Adresse ist jetzt <b>{email}</b>.",
    "security.email.reauthLead":
      "Bestätige zuerst mit {provider}, dass du es bist. Danach geht dieser Dialog wieder auf.",
    "security.currentPassword": "Aktuelles Passwort",
    "security.newPassword": "Neues Passwort",
    "security.newPasswordHint": "Andere Geräte werden dabei abgemeldet.",
    "security.change": "Passwort ändern",
    "security.changing": "Ändern…",
    "security.changed": "Geändert. Andere Geräte sind abgemeldet.",
    "security.signIn.title": "Anmeldung",
    "security.signIn.loadFailed":
      "Deine Anmeldemethoden konnten nicht geladen werden.",
    "security.signIn.password": "Passwort",
    "security.signIn.password.hint": "Zum Anmelden mit deiner E-Mail-Adresse.",
    "security.signIn.password.none":
      "Noch keins gesetzt. Du meldest dich mit {provider} an.",
    "security.signIn.password.unset": "Noch keins gesetzt.",
    "security.signIn.password.change": "Ändern",
    "security.signIn.password.set": "Festlegen",
    "security.signIn.password.setTitle": "Passwort festlegen",
    "security.signIn.password.setSubmit": "Passwort festlegen",
    "security.signIn.password.setting": "Festlegen…",
    "security.signIn.password.setDone":
      "Festgelegt. Andere Geräte sind abgemeldet.",
    "security.signIn.reauth": "Mit {provider} bestätigen",
    "security.signIn.password.reauthLead":
      "Bestätige zuerst mit {provider}, dass du es bist. Danach geht dieser Dialog wieder auf und du legst das Passwort fest.",
    "security.signIn.provider.connected":
      "Verbunden mit {email} seit {date}. Trennen geht nur, solange du dich noch anders anmelden kannst.",
    "security.signIn.provider.disconnectNeedsPassword":
      "Erst ein Passwort festlegen",
    "security.signIn.provider.notConnected": "Nicht verbunden.",
    "security.signIn.provider.connect": "Verbinden",
    "security.signIn.provider.disconnect": "Trennen",
    "security.signIn.provider.disconnecting": "Trennen…",
    "security.signIn.provider.justConnected": "{provider} ist jetzt verbunden.",
    "security.signIn.provider.disconnected": "Getrennt.",
    "security.signIn.provider.disconnectNeedsPasswordOrPasskey":
      "Erst ein Passwort festlegen oder einen Passkey hinzufügen",
    "security.passkeys": "Passkeys",
    "security.passkeys.lead":
      "Melde dich mit Fingerabdruck, Gesicht, Bildschirmsperre oder einem Sicherheitsschlüssel an, ohne Passwort.",
    "security.passkeys.add": "Passkey hinzufügen",
    "security.passkeys.adding": "Warte auf den Passkey…",
    "security.passkeys.addLead":
      "Danach fragt dein Browser nach Fingerabdruck, Gesicht, Bildschirmsperre oder Sicherheitsschlüssel.",
    "security.passkeys.nameHint": "Zum Beispiel „MacBook“ oder „YubiKey“.",
    "security.passkeys.reauthLead":
      "Bestätige zuerst mit {provider}, dass du es bist. Danach geht dieser Dialog wieder auf.",
    "security.passkeys.cancelled": "Das Hinzufügen wurde abgebrochen.",
    "security.passkeys.known": "Dieser Passkey ist schon hinzugefügt.",
    "security.passkeys.addedDone": "Hinzugefügt.",
    "security.passkeys.used":
      "Hinzugefügt am {added}. Zuletzt verwendet am {used}.",
    "security.passkeys.unused": "Hinzugefügt am {added}. Noch nicht verwendet.",
    "security.passkeys.remove": "Entfernen",
    "security.passkeys.removing": "Entfernen…",
    "security.passkeys.removeTitle": "Passkey „{name}“ entfernen?",
    "security.passkeys.removeLead":
      "Mit diesem Passkey kannst du dich danach nicht mehr anmelden.",
    "security.passkeys.removed": "Entfernt.",
    "security.twoFactor": "Authenticator-App",
    "security.twoFactor.off":
      "Beim Anmelden wird dann zusätzlich ein Code aus einer App abgefragt.",
    "security.twoFactor.on": {
      one: "Eingerichtet am {date}. Noch {count} Wiederherstellungscode.",
      other: "Eingerichtet am {date}. Noch {count} Wiederherstellungscodes.",
    },
    "security.twoFactor.setUp": "Einrichten",
    "security.twoFactor.newCodes": "Neue Codes",
    "security.twoFactor.turnOff": "Abschalten",
    "security.twoFactor.turnedOff": "Abgeschaltet.",
    "security.twoFactor.setUp.title": "Authenticator-App einrichten",
    "security.twoFactor.setUp.lead":
      "Du brauchst eine Authenticator-App auf deinem Handy, zum Beispiel Aegis oder Google Authenticator.",
    "security.twoFactor.setUp.reauthLead":
      "Bestätige zuerst mit {provider}, dass du es bist. Danach geht dieser Dialog wieder auf.",
    "security.twoFactor.setUp.next": "Weiter",
    "security.twoFactor.setUp.loading": "Lädt…",
    "security.twoFactor.setUp.scan":
      "Scanne den QR-Code mit der App oder gib dort den Schlüssel ein.",
    "security.twoFactor.setUp.qr": "QR-Code für die Authenticator-App",
    "security.twoFactor.setUp.secret": "Schlüssel",
    "security.twoFactor.setUp.copySecret": "Schlüssel kopieren",
    "security.twoFactor.setUp.code": "Code aus der App",
    "security.twoFactor.setUp.submit": "Einrichten",
    "security.twoFactor.setUp.submitting": "Einrichten…",
    "security.twoFactor.code": "Code aus der Authenticator-App",
    "security.twoFactor.codeHint":
      "Ohne die App geht auch ein Wiederherstellungscode.",
    "security.twoFactor.codes.title": "Wiederherstellungscodes",
    "security.twoFactor.codes.lead":
      "Wenn du nicht an die App kommst, meldest du dich mit einem dieser Codes an. Jeder geht einmal. Speichere sie jetzt, du siehst sie nur hier.",
    "security.twoFactor.codes.download": "Herunterladen",
    "security.twoFactor.codes.copy": "Kopieren",
    "security.twoFactor.codes.done": "Fertig",
    "security.twoFactor.codes.fileName": "gelabber-wiederherstellungscodes",
    "security.twoFactor.codes.fileTitle":
      "Gelabber: Wiederherstellungscodes für {email}",
    "security.twoFactor.newCodes.title": "Neue Wiederherstellungscodes",
    "security.twoFactor.newCodes.lead":
      "Du bekommst zehn neue Codes. Die alten gehen danach nicht mehr.",
    "security.twoFactor.newCodes.submit": "Codes erstellen",
    "security.twoFactor.newCodes.submitting": "Codes werden erstellt…",
    "security.twoFactor.turnOff.title": "Authenticator-App abschalten",
    "security.twoFactor.turnOff.lead":
      "Beim Anmelden wird dann kein Code mehr abgefragt. Deine Wiederherstellungscodes gehen danach nicht mehr.",
    "security.twoFactor.turnOff.submitting": "Abschalten…",
    "security.signIn.connect.title": "{provider} verbinden",
    "security.signIn.connect.lead":
      "Bestätige mit deinem Passwort. Danach geht es weiter zu {provider}.",
    "security.signIn.connect.submit": "Weiter zu {provider}",
    "security.signIn.disconnect.confirmTitle": "{provider} trennen?",
    "security.signIn.disconnect.confirmMessage":
      "Du meldest dich dann nicht mehr mit {provider} an. Verbinden kannst du es jederzeit wieder.",
    "security.signIn.disconnect.confirmLabel": "Trennen",

    "card.discardTitle": "Ungespeicherte Änderungen verwerfen?",
    "card.discardMessage": "Deine Änderungen am Profil gehen verloren.",
    "card.discard": "Verwerfen",
    "card.previewLabel": "Vorschau deiner Profilkarte",
    "card.wholeCard": "Ganze Karte",
    "card.banner": "Banner",
    "card.banner.upload": "Bannerbild hochladen",
    "card.banner.remove": "Bannerbild entfernen",
    "card.banner.saved": "Banner gespeichert.",
    "card.banner.pickLabel": "Bannerbild auswählen",
    "card.banner.hint": "Wird auf 3 : 1 zugeschnitten und sofort gespeichert.",
    "card.bannerColor": "Bannerfarbe",
    "card.bannerColor.resetLabel": "Bannerfarbe zurücksetzen",
    "card.accentColor": "Akzentfarbe",
    "card.accentColor.resetLabel": "Akzentfarbe zurücksetzen",
    "card.color.unset": "Standard",
    "card.decoration": "Avatar-Rahmen",
    "card.decoration.none": "Keiner",
    "card.effect": "Effekt",
    "card.effect.none": "Keiner",
    "card.effect.shimmer": "Schimmer",
    "card.effect.stars": "Sterne",
    "card.effect.confetti": "Konfetti",
    "card.effect.hint": "Läuft einmal, wenn jemand dein Profil öffnet.",
    "card.frame": "Kartenrahmen",
    "card.frame.none": "Keiner",
    "card.frame.line": "Linie",
    "card.frame.double": "Doppellinie",
    "card.frame.gradient": "Verlauf",
    "card.tint": "Karte einfärben",
    "card.tint.hint": "Mischt deine Akzentfarbe in Hintergrund und Rand.",
    "card.tint.noAccent":
      "Wirkt erst, wenn du oben eine Akzentfarbe gewählt hast.",
    "card.nameFont": "Schrift des Namens",
    "card.nameFont.standard": "Standard",
    "card.nameFont.italic": "Kursiv",
    "card.nameFont.bold": "Kräftig",
    "card.nameFont.light": "Leicht",
    "card.nameColor": "Farbe des Namens",
    "card.nameColor.none": "Keine",
    "card.nameColor.hint": "Auf Servern gilt die Farbe deiner höchsten Rolle.",
    "card.pronouns": "Pronomen",
    "card.pronouns.placeholder": "z. B. sie/ihr",
    "card.status": "Statustext",
    "card.status.hint": "Steht in der Mitgliederliste unter deinem Namen.",
    "card.bio": "Über mich",
    "card.bio.count": "{length} / {max} Zeichen",
    "card.unsaved": "Ungespeicherte Änderungen",

    "uploadQuota.title": "Uploads",
    "uploadQuota.used":
      "Heute hochgeladen: {used} von {limit}, wird um {time} zurückgesetzt",
    "uploadQuota.unlimited": "Heute hochgeladen: {used}. Kein Tageslimit.",
    "uploadQuota.kept":
      "Gelöschte Dateien geben das Kontingent nicht wieder frei.",
    "uploadQuota.loadFailed":
      "Die heutigen Uploads konnten nicht geladen werden.",

    "presence.title": "Abwesend",
    "presence.system": "Eingaben am ganzen Computer zählen",
    "presence.systemHint":
      "Dann giltst du nach 5 Minuten ohne Eingabe am Computer als abwesend, wie in der Desktop-App. Der Browser fragt dafür einmal um Erlaubnis.",
    "presence.withoutSystem":
      "Sonst sieht der Browser nur Eingaben in Gelabber, nicht in anderen Programmen. Du giltst dann erst nach 15 Minuten ohne Eingabe in einem Gelabber-Tab als abwesend.",
    "presence.browserOnly":
      "Browser sehen keine Eingaben in anderen Programmen. Du giltst deshalb erst nach 15 Minuten ohne Eingabe in einem Gelabber-Tab als abwesend. In einem Sprachkanal bleibst du online.",
    "presence.denied":
      "Der Browser hat die Erlaubnis nicht gegeben. Erlaube sie in den Website-Einstellungen des Browsers und schalte es dann erneut ein.",

    "about.app.title": "Diese App",
    "about.app.version": "Version",
    "about.app.platform": "Plattform",
    "about.app.web": "Web",
    "about.app.copy": "Version kopieren",
    "about.app.copyFailed": "Kopieren nicht möglich.",
    "advanced.accountId": "Konto-ID",
    "advanced.accountId.hint":
      "Gib sie an, wenn du dich an den Support wendest.",
    "advanced.accountId.copy": "Konto-ID kopieren",
    "about.app.releaseNotes": "Versionshinweise",
    "about.whatsNew.title": "Was ist neu",
    "about.whatsNew.version": "Version {version}",
    "about.instance.title": "Instanz",
    "about.instance.address": "Adresse",
    "about.legal.label": "Rechtliches",
    "about.legal.imprint": "Impressum",
    "about.legal.privacy": "Datenschutz",
    "about.legal.terms": "Nutzungsbedingungen",
    "about.legal.none":
      "Diese Instanz hat kein Impressum, keine Datenschutzerklärung und keine Nutzungsbedingungen veröffentlicht.",
    "about.licences.title": "Lizenzen Dritter",
    "about.licences.hint":
      "Lizenztexte der mitgelieferten Schriften, Emoji-Daten und Audiofilter.",

    "privacy.requests.title": "Anfragen und Profil",
    "privacy.requests.messages":
      "Nachrichtenanfragen von Mitgliedern gemeinsamer Server",
    "privacy.requests.messagesHint":
      "Aus: Nur Freunde können dir eine neue Direktnachricht schreiben. Bestehende Unterhaltungen und Anfragen bleiben.",
    "privacy.requests.friends": "Freundschaftsanfragen von",
    "privacy.requests.friendsHint":
      "Wer dich bereits angefragt hat, kannst du immer zurück anfragen.",
    "privacy.requests.friends.everyone": "Allen",
    "privacy.requests.friends.servers": "Mitgliedern gemeinsamer Server",
    "privacy.requests.friends.code": "Nur mit meinem Freundescode",
    "privacy.requests.friends.none": "Niemandem",
    "privacy.card.friendsOnly": "Vollständige Profilkarte nur Freunden zeigen",
    "privacy.card.friendsOnlyHint":
      "Alle anderen sehen weiter deinen Namen, dein Bild, ob du online bist, deine Rollen und seit wann es dein Konto gibt. Status, Pronomen, „Über mich“, Banner, Akzentfarbe und gemeinsame Server und Freunde sehen sie nicht.",
    "privacy.requests.failed":
      "Die Einstellung konnte nicht gespeichert werden. Versuche es erneut.",

    "privacy.saved.title": "Gespeicherte Unterhaltungen",
    "privacy.saved.switch": "Letzte Unterhaltungen auf diesem Gerät speichern",
    "privacy.saved.hint":
      "Die letzten 50 Nachrichten der 20 zuletzt geöffneten Unterhaltungen erscheinen beim Start sofort und bleiben ohne Verbindung lesbar, Bilder und Dateien nicht. Beim Abmelden oder Ausschalten wird alles gelöscht.",

    "privacy.trusted.title": "Vertrauenswürdige Domains",
    "privacy.trusted.hint":
      "Links zu diesen Domains öffnen sich ohne Rückfrage.",
    "privacy.trusted.empty":
      "Noch keine. Im Dialog vor einem Link kannst du einer Domain vertrauen.",
  },
  {
    title: "Settings",
    "nav.label": "Settings areas",
    "sidebar.label": "Navigation",
    backLabel: "All settings",
    closeLabel: "Close settings",
    "areaPart.failed": "This area could not be loaded.",

    "group.account": "Account",
    "group.app": "App",
    "area.profile.label": "Profile",
    "area.profile.description":
      "Name, picture and profile card: how others see you.",
    "area.security.label": "Security",
    "area.security.description": "Sign-in, devices, uploads and account data.",
    "area.blocked.label": "Blocked",
    "area.blocked.description": "People you block.",
    "area.feedback.label": "Feedback",
    "area.feedback.description": "What you sent and the replies to it.",
    "area.feedback.unread": "new reply",
    "area.appearance.label": "Appearance",
    "area.appearance.description":
      "Language, colour scheme, text size and motion.",
    "area.chat.label": "Chat",
    "area.chat.description": "Writing and reading messages.",
    "area.themes.label": "Themes",
    "area.themes.description": "Colour palettes and custom themes.",
    "area.audio.label": "Audio",
    "area.audio.description": "Microphone, speakers and volume.",
    "area.video.label": "Video",
    "area.video.description": "Camera, Go Live and picture quality.",
    "area.shortcuts.label": "Shortcuts",
    "area.shortcuts.description":
      "Keys for mute, push to talk and more in a call.",
    "area.notifications.label": "Notifications",
    "area.notifications.description":
      "Alerts for new messages and when you count as away.",
    "area.privacy.label": "Privacy",
    "area.privacy.description":
      "Who may send you requests, who sees your full profile and which domains you trust.",
    "area.advanced.label": "Advanced",
    "area.advanced.description": "Account ID for support requests.",
    "area.app.label": "App",
    "area.app.description": "Install the desktop app and the web app.",
    "area.about.label": "About",
    "area.about.description": "Version, instance and legal pages.",

    "appearance.colorScheme": "Colour scheme",
    "appearance.mode.light": "Light",
    "appearance.mode.dark": "Dark",
    "appearance.mode.system": "System",
    "appearance.mode.systemHint": "Follows your device",
    "appearance.retryApply": "Apply again",
    "appearance.activeTheme": "Active now: {name}.",
    "appearance.moreThemes": "More themes",
    "appearance.view": "View",
    "appearance.textSize": "Text size",
    "appearance.textSizeHint": "Applies to the whole interface.",
    "appearance.scale.size75": "75%",
    "appearance.scale.size90": "90%",
    "appearance.scale.compact": "Normal (100%)",
    "appearance.scale.standard": "112.5%",
    "appearance.scale.large": "125%",
    "appearance.scale.size150": "150%",
    "appearance.scale.size175": "175%",
    "appearance.scale.size200": "200%",
    "appearance.scaleNarrow":
      "This window is too narrow for {chosen}. Until it is wider, {drawn} is used.",
    "appearance.messageDisplay": "Message display",
    "appearance.messageDisplay.cozy": "Cozy",
    "appearance.messageDisplay.compact": "Compact",
    "appearance.messageDisplay.cozyHint":
      "With the avatar, and the name and time above the text.",
    "appearance.messageDisplay.compactHint":
      "Time, name and text on one line, without avatars.",
    "appearance.messageScale": "Message text size",
    "appearance.messageScaleHint":
      "Applies only to the text of messages, on top of the interface’s text size.",
    "appearance.scale.size87": "87.5%",
    "appearance.density": "Density",
    "appearance.densityHint":
      "Row height and spacing of the server, channel and member lists. “Compact” also tightens voice channels.",
    "appearance.density.compact": "Compact",
    "appearance.density.comfortable": "Comfortable",
    "appearance.density.spacious": "Spacious",
    "appearance.participantNames": "Always show participant names",
    "appearance.participantNamesHint":
      "Otherwise the channel list shows only avatars once a voice channel has 9 people.",
    "appearance.dmPreview": "Message preview in the DM list",
    "appearance.dmPreviewHint":
      "Shows the start of the last message below each name, otherwise the status.",
    "appearance.saturation": "Colour saturation",
    "appearance.saturationHint":
      "Makes the colours of every theme paler, including those for online, warnings, errors, Live and roles.",
    "appearance.saturation.s100": "100%",
    "appearance.saturation.s75": "75%",
    "appearance.saturation.s50": "50%",
    "appearance.saturation.s0": "0% (greyscale)",
    "appearance.hdrLimit": "Limit HDR brightness",
    "appearance.hdrLimitHint":
      "Shows HDR images and HDR videos no brighter than the interface.",
    "appearance.reducedMotion": "Reduce motion",
    "appearance.motion.system": "Follow system",
    "appearance.motion.reduce": "Reduce",
    "appearance.motion.full": "Don’t reduce",
    "appearance.motion.systemHint": "Animations follow your device’s setting.",
    "appearance.motion.reduceHint":
      "Animations stay still, even if your device allows them.",
    "appearance.motion.fullHint":
      "Animations play, even if your device reduces them.",
    "appearance.uploadSaver": "Data saver for uploads",
    "appearance.uploadSaverHint":
      "On touch screens, images from “Photos & videos” and “Camera” are reduced to at most 2048 pixels. “File” leaves them unchanged.",
    "appearance.appIcon": "App icon",
    "appearance.appIcon.amber": "Amber",
    "appearance.appIcon.light": "Light",
    "appearance.appIcon.dark": "Dark",
    "appearance.appIconHint":
      "Applies to the logo at the start and on the sign-in pages. The installed web app’s icon stays the same.",
    "appearance.accessibility": "Keyboard and accessibility",
    "appearance.messages": "Messages",
    "appearance.autoplayGifs": "Play GIFs automatically",
    "appearance.autoplayGifsHint":
      "When off, GIFs and animated images play only when you point at them or start them.",
    "appearance.linkPreviews": "Show link previews",
    "appearance.linkPreviewsHint": "When off, you see only the link.",
    "appearance.showReactions": "Show reactions",
    "appearance.showReactionsHint":
      "When off, you see no reactions under messages, not even your own. You can still react.",

    "chat.writing": "While writing",
    "chat.emoticons": "Convert emoticons like :) to emoji",
    "chat.emoticonsHint": "When sending, for :) :D ;) :( and <3.",
    "chat.reactions": "Reactions",
    "chat.defaultReaction": "Default reaction",
    "chat.defaultReactionHint":
      "On touch screens, a double tap on a message reacts with it.",
    "chat.defaultReactionLabel": "Change default reaction: {emoji}",
    "chat.typingStyle": "My typing indicator",
    "chat.typingStyle.dots": "Dots",
    "chat.typingStyle.pulse": "Pulse",
    "chat.typingStyle.still": "Still dots",
    "chat.typingStyleHint": "How others see that you are typing.",
    "chat.spoilers": "Show spoilers",
    "chat.spoilers.click": "On click",
    "chat.spoilers.moderated": "On servers I moderate",
    "chat.spoilers.always": "Always",
    "chat.spoilersHint":
      "You moderate a server if you can delete other people’s messages there.",

    "profile.upload": "Upload picture",
    "profile.uploading": "Uploading…",
    "profile.removing": "Removing…",
    "profile.pickLabel": "Choose avatar picture",
    "profile.dropHint": "or drop an image here",
    "profile.name": "Name",
    "profile.avatarUrl": "Avatar URL",
    "profile.avatarUrl.uploaded": "Uploaded picture",
    "profile.avatarUrl.replacesUpload":
      "A URL here replaces the uploaded picture.",
    "profile.avatarUrl.hint":
      "Loaded from the other site every time it is shown.",
    "profile.saving": "Saving…",
    "profile.formLabel": "Edit profile",
    "profile.usernameHint":
      "Others find you by it. You can change it twice in 7 days. The old one stays reserved for you for 30 days.",
    "profile.picture": "Profile picture",
    "profile.picture.saved": "Profile picture saved.",
    "profile.recent": "Earlier profile pictures",
    "profile.recent.use": "Use this picture",
    "profile.recent.remove": "Remove this picture",
    "profile.recent.private": "Only you can see these pictures.",
    "profile.animated.title": "Animated profile picture",
    "profile.animated.uncropped":
      "Animated pictures aren’t cropped, they are used as they are. So they must be square.",
    "profile.animated.outside":
      "Animated profile pictures must be square and at most {side} × {side} pixels, {megabytes} MB and {frames} frames. This one isn’t.",
    "profile.animated.offer": "You can crop and use its first frame instead.",
    "profile.animated.firstFrame": "Use first frame",
    "profile.tag.title": "Server tag",
    "profile.tag.label": "Tag after your name",
    "profile.tag.hint":
      "It shows in messages, in the member list and on your profile. Everyone who sees your name there also sees that you belong to this server.",
    "profile.tag.none": "No tag",
    "profile.tag.option": "{tag} · {server}",
    "profile.tag.hidden": "Not visible at the moment",
    "profile.tag.hiddenHint":
      "The server of your tag is not in the directory at the moment or no longer has a tag. Your tag shows again once that changes.",
    "profile.tag.failed": "The choice couldn’t be saved.",

    "security.signedInAs": "Signed in as <b>{email}</b>",
    "security.email.show": "Show",
    "security.email.hide": "Hide",
    "security.email.change": "Change email",
    "security.email.title": "Change email address",
    "security.email.new": "New email address",
    "security.email.leadMail":
      "We send a link to the new address. Your address changes only once you open it.",
    "security.email.sendLink": "Send link",
    "security.email.checkLead":
      "This server sends no email, so the new address is not confirmed. Is it right?",
    "security.email.submit": "Change address",
    "security.email.sent":
      "We sent a link to <b>{email}</b>. It is valid for 24 hours. Until you open it, your current address stays.",
    "security.email.changed": "Your email address is now <b>{email}</b>.",
    "security.email.reauthLead":
      "First confirm with {provider} that it’s you. This dialog then opens again.",
    "security.currentPassword": "Current password",
    "security.newPassword": "New password",
    "security.newPasswordHint": "This signs out your other devices.",
    "security.change": "Change password",
    "security.changing": "Changing…",
    "security.changed": "Changed. Your other devices are signed out.",
    "security.signIn.title": "Sign-in",
    "security.signIn.loadFailed": "Your sign-in methods could not be loaded.",
    "security.signIn.password": "Password",
    "security.signIn.password.hint": "For signing in with your email address.",
    "security.signIn.password.none":
      "None set yet. You sign in with {provider}.",
    "security.signIn.password.unset": "None set yet.",
    "security.signIn.password.change": "Change",
    "security.signIn.password.set": "Set",
    "security.signIn.password.setTitle": "Set a password",
    "security.signIn.password.setSubmit": "Set password",
    "security.signIn.password.setting": "Setting…",
    "security.signIn.password.setDone":
      "Set. Your other devices are signed out.",
    "security.signIn.reauth": "Confirm with {provider}",
    "security.signIn.password.reauthLead":
      "First confirm with {provider} that it’s you. This dialog then opens again and you set the password.",
    "security.signIn.provider.connected":
      "Connected to {email} since {date}. You can only disconnect while you can still sign in another way.",
    "security.signIn.provider.disconnectNeedsPassword": "Set a password first",
    "security.signIn.provider.notConnected": "Not connected.",
    "security.signIn.provider.connect": "Connect",
    "security.signIn.provider.disconnect": "Disconnect",
    "security.signIn.provider.disconnecting": "Disconnecting…",
    "security.signIn.provider.justConnected": "{provider} is now connected.",
    "security.signIn.provider.disconnected": "Disconnected.",
    "security.signIn.provider.disconnectNeedsPasswordOrPasskey":
      "Set a password or add a passkey first",
    "security.passkeys": "Passkeys",
    "security.passkeys.lead":
      "Sign in with your fingerprint, face, screen lock or a security key, without a password.",
    "security.passkeys.add": "Add passkey",
    "security.passkeys.adding": "Waiting for the passkey…",
    "security.passkeys.addLead":
      "Your browser then asks for your fingerprint, face, screen lock or security key.",
    "security.passkeys.nameHint": 'For example "MacBook" or "YubiKey".',
    "security.passkeys.reauthLead":
      "First confirm with {provider} that it is you. This dialog opens again afterwards.",
    "security.passkeys.cancelled": "Adding the passkey was cancelled.",
    "security.passkeys.known": "This passkey has already been added.",
    "security.passkeys.addedDone": "Added.",
    "security.passkeys.used": "Added {added}. Last used {used}.",
    "security.passkeys.unused": "Added {added}. Not used yet.",
    "security.passkeys.remove": "Remove",
    "security.passkeys.removing": "Removing…",
    "security.passkeys.removeTitle": 'Remove passkey "{name}"?',
    "security.passkeys.removeLead": "You can no longer sign in with it.",
    "security.passkeys.removed": "Removed.",
    "security.twoFactor": "Authenticator app",
    "security.twoFactor.off":
      "Signing in then also asks for a code from an app.",
    "security.twoFactor.on": {
      one: "Set up on {date}. {count} recovery code left.",
      other: "Set up on {date}. {count} recovery codes left.",
    },
    "security.twoFactor.setUp": "Set up",
    "security.twoFactor.newCodes": "New codes",
    "security.twoFactor.turnOff": "Turn off",
    "security.twoFactor.turnedOff": "Turned off.",
    "security.twoFactor.setUp.title": "Set up authenticator app",
    "security.twoFactor.setUp.lead":
      "You need an authenticator app on your phone, such as Aegis or Google Authenticator.",
    "security.twoFactor.setUp.reauthLead":
      "First confirm with {provider} that it is you. This dialog opens again afterwards.",
    "security.twoFactor.setUp.next": "Continue",
    "security.twoFactor.setUp.loading": "Loading…",
    "security.twoFactor.setUp.scan":
      "Scan the QR code with the app or enter the key there.",
    "security.twoFactor.setUp.qr": "QR code for the authenticator app",
    "security.twoFactor.setUp.secret": "Key",
    "security.twoFactor.setUp.copySecret": "Copy key",
    "security.twoFactor.setUp.code": "Code from the app",
    "security.twoFactor.setUp.submit": "Set up",
    "security.twoFactor.setUp.submitting": "Setting up…",
    "security.twoFactor.code": "Code from the authenticator app",
    "security.twoFactor.codeHint":
      "Without the app, a recovery code works too.",
    "security.twoFactor.codes.title": "Recovery codes",
    "security.twoFactor.codes.lead":
      "If you cannot get to the app, sign in with one of these codes. Each works once. Save them now, you only see them here.",
    "security.twoFactor.codes.download": "Download",
    "security.twoFactor.codes.copy": "Copy",
    "security.twoFactor.codes.done": "Done",
    "security.twoFactor.codes.fileName": "gelabber-recovery-codes",
    "security.twoFactor.codes.fileTitle":
      "Gelabber: recovery codes for {email}",
    "security.twoFactor.newCodes.title": "New recovery codes",
    "security.twoFactor.newCodes.lead":
      "You get ten new codes. The old ones stop working.",
    "security.twoFactor.newCodes.submit": "Create codes",
    "security.twoFactor.newCodes.submitting": "Creating codes…",
    "security.twoFactor.turnOff.title": "Turn off authenticator app",
    "security.twoFactor.turnOff.lead":
      "Signing in then no longer asks for a code. Your recovery codes stop working.",
    "security.twoFactor.turnOff.submitting": "Turning off…",
    "security.signIn.connect.title": "Connect {provider}",
    "security.signIn.connect.lead":
      "Confirm with your password. Then you continue to {provider}.",
    "security.signIn.connect.submit": "Continue to {provider}",
    "security.signIn.disconnect.confirmTitle": "Disconnect {provider}?",
    "security.signIn.disconnect.confirmMessage":
      "You will no longer sign in with {provider}. You can connect it again at any time.",
    "security.signIn.disconnect.confirmLabel": "Disconnect",

    "card.discardTitle": "Discard unsaved changes?",
    "card.discardMessage": "Your changes to the profile will be lost.",
    "card.discard": "Discard",
    "card.previewLabel": "Preview of your profile card",
    "card.wholeCard": "Whole card",
    "card.banner": "Banner",
    "card.banner.upload": "Upload banner image",
    "card.banner.remove": "Remove banner image",
    "card.banner.saved": "Banner saved.",
    "card.banner.pickLabel": "Choose banner image",
    "card.banner.hint": "Cropped to 3 : 1 and saved straight away.",
    "card.bannerColor": "Banner colour",
    "card.bannerColor.resetLabel": "Reset banner colour",
    "card.accentColor": "Accent colour",
    "card.accentColor.resetLabel": "Reset accent colour",
    "card.color.unset": "Default",
    "card.decoration": "Avatar frame",
    "card.decoration.none": "None",
    "card.effect": "Effect",
    "card.effect.none": "None",
    "card.effect.shimmer": "Shimmer",
    "card.effect.stars": "Stars",
    "card.effect.confetti": "Confetti",
    "card.effect.hint": "Plays once when someone opens your profile.",
    "card.frame": "Card frame",
    "card.frame.none": "None",
    "card.frame.line": "Line",
    "card.frame.double": "Double line",
    "card.frame.gradient": "Gradient",
    "card.tint": "Colour my card",
    "card.tint.hint": "Mixes your accent colour into background and border.",
    "card.tint.noAccent":
      "Has no effect until you choose an accent colour above.",
    "card.nameFont": "Name font",
    "card.nameFont.standard": "Standard",
    "card.nameFont.italic": "Italic",
    "card.nameFont.bold": "Bold",
    "card.nameFont.light": "Light",
    "card.nameColor": "Name colour",
    "card.nameColor.none": "None",
    "card.nameColor.hint":
      "On servers, the colour of your highest role applies.",
    "card.pronouns": "Pronouns",
    "card.pronouns.placeholder": "e.g. she/her",
    "card.status": "Status text",
    "card.status.hint": "Shown under your name in the member list.",
    "card.bio": "About me",
    "card.bio.count": "{length} / {max} characters",
    "card.unsaved": "Unsaved changes",

    "uploadQuota.title": "Uploads",
    "uploadQuota.used": "Uploaded today: {used} of {limit}, resets at {time}",
    "uploadQuota.unlimited": "Uploaded today: {used}. No daily limit.",
    "uploadQuota.kept": "Deleting files does not free up the quota.",
    "uploadQuota.loadFailed": "Couldn't load today's uploads.",

    "presence.title": "Away",
    "presence.system": "Count input anywhere on the computer",
    "presence.systemHint":
      "You then count as away after 5 minutes without input anywhere on the computer, as in the desktop app. The browser asks for permission once.",
    "presence.withoutSystem":
      "Otherwise the browser only sees input in Gelabber, not in other programs. You then count as away only after 15 minutes without input in any Gelabber tab.",
    "presence.browserOnly":
      "Browsers cannot see input in other programs. So you count as away only after 15 minutes without input in any Gelabber tab. In a voice channel you stay online.",
    "presence.denied":
      "The browser did not give permission. Allow it in the browser’s site settings, then turn this on again.",

    "about.app.title": "This app",
    "about.app.version": "Version",
    "about.app.platform": "Platform",
    "about.app.web": "Web",
    "about.app.copy": "Copy version",
    "about.app.copyFailed": "Could not copy.",
    "advanced.accountId": "Account ID",
    "advanced.accountId.hint": "Include it when you contact support.",
    "advanced.accountId.copy": "Copy account ID",
    "about.app.releaseNotes": "Release notes",
    "about.whatsNew.title": "What's new",
    "about.whatsNew.version": "Version {version}",
    "about.instance.title": "Instance",
    "about.instance.address": "Address",
    "about.legal.label": "Legal",
    "about.legal.imprint": "Imprint",
    "about.legal.privacy": "Privacy",
    "about.legal.terms": "Terms",
    "about.legal.none":
      "This instance has published no imprint, privacy policy or terms.",
    "about.licences.title": "Third-party licences",
    "about.licences.hint":
      "Licence texts of the bundled fonts, emoji data and audio filters.",

    "privacy.requests.title": "Requests and profile",
    "privacy.requests.messages":
      "Message requests from members of shared servers",
    "privacy.requests.messagesHint":
      "Off: only friends can start a new direct message with you. Existing conversations and requests stay.",
    "privacy.requests.friends": "Friend requests from",
    "privacy.requests.friendsHint":
      "You can always ask back someone who has already asked you.",
    "privacy.requests.friends.everyone": "Everyone",
    "privacy.requests.friends.servers": "Members of shared servers",
    "privacy.requests.friends.code": "Only with my friend code",
    "privacy.requests.friends.none": "Nobody",
    "privacy.card.friendsOnly": "Show my full profile card only to friends",
    "privacy.card.friendsOnlyHint":
      "Everyone else still sees your name, your picture, whether you are online, your roles and when your account was created. They do not see your status, pronouns, “About me”, banner, accent colour or the servers and friends you share.",
    "privacy.requests.failed": "The setting could not be saved. Try again.",

    "privacy.saved.title": "Saved conversations",
    "privacy.saved.switch": "Save recent conversations on this device",
    "privacy.saved.hint":
      "The last 50 messages of the 20 conversations you opened last appear at once when you start the app and stay readable without a connection, pictures and files do not. Signing out or turning this off deletes everything.",

    "privacy.trusted.title": "Trusted domains",
    "privacy.trusted.hint": "Links to these domains open without asking.",
    "privacy.trusted.empty":
      "None yet. You can trust a domain in the dialog before a link opens.",
  },
);
