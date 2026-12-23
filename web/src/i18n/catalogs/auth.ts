// Signing in and the pages around it (src/auth, the auth pages, the invite
// page, "not found" and the error page), plus the copy for API error and
// field codes that every form shows: `error.<code>` and `field*.<…>`.
import { defineCatalog } from "../catalog.ts";

export const auth = defineCatalog(
  "auth",
  {
    // Form-level API error codes (auth/rules.ts `errorMessage`).
    "error.invalidCredentials": "E-Mail oder Passwort ist falsch.",
    "error.themeConflict":
      "Auf einem anderen Gerät geändert. Bitte erneut versuchen.",
    "error.emailTaken": "Diese E-Mail-Adresse ist schon registriert.",
    "error.emailUnverified":
      "Bitte bestätige zuerst deine E-Mail-Adresse. Wir haben dir gerade einen neuen Link geschickt.",
    "error.tokenInvalid":
      "Dieser Link ist abgelaufen oder wurde schon benutzt.",
    "error.unauthenticated": "Bitte melde dich erneut an.",
    "error.csrfInvalid":
      "Sicherheits-Token abgelaufen. Bitte noch einmal versuchen.",
    "error.insecureTransport":
      "Anmelden geht nur über eine verschlüsselte Verbindung. Öffne Gelabber mit https:// (oder auf diesem Rechner über http://localhost).",
    "error.forbidden": "Dafür fehlt dir die Berechtigung.",
    "error.notFound": "Das gibt es nicht (mehr).",
    "error.inviteInvalid": "Diese Einladung ist abgelaufen oder aufgebraucht.",
    "error.templateInvalid": "Dieser Vorlagenlink funktioniert nicht.",
    "error.banned": "Du bist auf diesem Server gesperrt.",
    "error.rateLimited":
      "Zu viele Anfragen. Bitte kurz warten und noch einmal versuchen.",
    "error.quotaExceeded": "Tageslimit für Uploads erreicht.",
    "error.upstreamUnavailable":
      "Der GIF-Dienst antwortet gerade nicht. Bitte gleich noch einmal versuchen.",
    "error.upstreamQuota":
      "Dieser Server hat sein GIF-Kontingent gerade aufgebraucht. Bitte später noch einmal versuchen.",
    "error.validationFailed": "Bitte die markierten Felder prüfen.",
    "error.timeout": "Der Server antwortet nicht. Bitte noch einmal versuchen.",
    "error.network": "Keine Verbindung zum Server.",
    "error.internal":
      "Da ist etwas schiefgelaufen. Bitte noch einmal versuchen.",
    "error.server":
      "Auf dem Server ist etwas schiefgelaufen. Referenz: {reference}",
    "error.copyReference": "Referenz kopieren",
    "error.malformedAnswer":
      "Die Antwort des Servers war unvollständig. Es kann trotzdem geklappt haben.",
    "error.invitationRequired": "Zum Registrieren brauchst du eine Einladung.",
    "error.invitationInvalid":
      "Diese Einladung ist unbekannt, abgelaufen oder schon benutzt.",
    "error.accountDisabled": "Dieses Konto ist gesperrt.",
    "error.accountDeactivated": "Dieses Konto ist deaktiviert.",
    "error.userDeactivated": "Dieses Konto ist deaktiviert.",
    "error.peerDeleted": "Dieses Konto wurde gelöscht.",
    "error.serverBlocked": "Dieser Server wurde vom Betreiber gesperrt.",
    "error.oidcUnavailable":
      "Die Anmeldung beim Anbieter ist gerade nicht erreichbar. Bitte später noch einmal versuchen.",
    "error.oidcEmailUnverified":
      "Dein Konto beim Anbieter hat keine bestätigte E-Mail-Adresse, damit kann Gelabber dich nicht anmelden.",
    "error.oidcAccountUnverified":
      "Zu dieser E-Mail-Adresse gibt es schon ein Konto, dessen Adresse nie bestätigt wurde. Melde dich mit deinem Passwort an und verbinde den Anbieter dann unter Einstellungen → Sicherheit.",
    "error.identityTaken":
      "Dieses Konto beim Anbieter ist schon mit einem anderen Gelabber-Konto verbunden.",
    "error.passwordRequired":
      "Lege zuerst ein Passwort fest, sonst kannst du dich nicht mehr anmelden.",
    "error.twoFactorOn": "Die Authenticator-App ist schon eingerichtet.",
    "error.passkeyRejected":
      "Dieser Passkey gehört zu keinem Konto hier oder wurde entfernt.",
    "error.lastSignInMethod":
      "Das ist deine letzte Möglichkeit, dich anzumelden. Lege zuerst ein Passwort fest oder füge einen weiteren Passkey hinzu.",
    "error.passkeyLimit": "Du hast schon 20 Passkeys. Entferne zuerst einen.",
    "error.reauthRequired":
      "Bitte bestätige zuerst, dass du es bist, und melde dich noch einmal an.",
    "error.oidcWrongOrigin":
      "Die Anmeldung über einen Anbieter geht nur unter der eingerichteten Adresse dieses Gelabber-Servers. Öffne Gelabber dort und versuche es noch einmal.",
    "error.sessionChanged":
      "Inzwischen ist hier ein anderes Konto angemeldet. Bitte noch einmal versuchen.",
    "error.joinRequestRequired":
      "Diesem Server trittst du nur auf Anfrage bei.",
    "error.joinRequestDeclined":
      "Deine Anfrage wurde nicht angenommen. Du kannst in ein paar Tagen wieder anfragen.",
    "error.joinRequestsFull":
      "Gerade sind zu viele Anfragen offen. Bitte später noch einmal versuchen.",
    "error.alreadyMember": "Du bist schon Mitglied dieses Servers.",
    "error.joinRequestDeclinedUntil":
      "Deine Anfrage wurde nicht angenommen. Du kannst ab dem {date} wieder anfragen.",
    "error.ownsServers":
      "Dir gehören noch Server. Übergib sie an ein anderes Mitglied oder lösche sie zuerst.",
    "error.exportPending": "Dein Export wird schon erstellt.",
    "error.dmNotAllowed":
      "Schreiben kannst du Freunden und Leuten, mit denen du einen Server teilst. Schick sonst eine Freundschaftsanfrage.",
    "error.messageRequestPending":
      "Nimm die Nachrichtenanfrage an, um zu antworten.",
    "error.messageRequestLimit":
      "Mehr Nachrichten gehen erst, wenn die Anfrage angenommen ist.",
    "error.alreadyFriends": "Ihr seid schon befreundet.",
    "error.friendRequestDeclined":
      "Eine neue Freundschaftsanfrage geht erst später wieder.",
    "error.friendRequestDeclinedIn":
      "Eine neue Freundschaftsanfrage geht {when} wieder.",
    "error.friendRequestDeclinedFrom":
      "Eine neue Freundschaftsanfrage geht ab {time} wieder.",
    "error.usernameChangeLimit":
      "Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert.",
    "error.usernameChangeLimitUntil":
      "Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert. Wieder möglich {when}.",
    "error.friendRequestsFull":
      "Du hast zu viele offene Freundschaftsanfragen. Warte erst auf Antworten.",
    "error.blocked":
      "Du hast diese Person blockiert. Heb die Blockierung auf, um zu schreiben.",
    "error.dmClosed":
      "Du kannst in dieser Unterhaltung keine Nachrichten senden.",
    "error.blocksFull": "Du blockierst schon so viele Leute wie möglich.",
    "error.gifFavouritesFull":
      "Du hast schon 100 GIF-Favoriten. Entferne zuerst einen.",
    "error.accountsFull": "Hier sind schon 5 Konten angemeldet.",
    "error.roleHierarchy":
      "Das geht nur bei Rollen und Mitgliedern unter deiner höchsten Rolle.",
    "error.permissionNotHeld":
      "Du kannst nur Rechte vergeben, die du selbst hast.",
    "error.botsFull":
      "Dieser Server hat schon {max} Bots. Lösche zuerst einen.",
    "error.webhooksFull":
      "Ein Kanal hat höchstens {channel} Webhooks, ein Server {server}. Lösche zuerst einen.",
    "error.ownManageServer":
      "Du kannst dir „Server verwalten“ nicht selbst wegnehmen.",
    "error.administratorOwnerOnly":
      "Nur der Inhaber kann „Administrator“ vergeben oder wegnehmen.",
    "error.tooManyMentions":
      "Dieser Server erlaubt höchstens {limit} Erwähnungen pro Nachricht.",
    // Only if the refusal came without its `limit`.
    "error.mentionLimit":
      "Diese Nachricht hat mehr Erwähnungen, als dieser Server erlaubt.",
    "error.nameBlocked": "Dein Name ist auf diesem Server nicht erlaubt.",
    // Only if the refusal came without its `until` (GEL-113).
    "error.timedOut": "Du hast auf diesem Server eine Auszeit.",
    // Only if the refusal came without its `until` (GEL-157).
    "error.waitingPeriod": "Du kannst auf diesem Server bald schreiben.",
    "error.channelFull": "Dieser Kanal ist voll.",
    "error.joinsPaused":
      "Dieser Server nimmt gerade keine neuen Mitglieder auf.",
    "error.dmsPaused":
      "Neue Direktnachrichten sind auf einem Server, den ihr teilt, gerade pausiert.",
    "error.groupFull": "Die Gruppe ist voll: höchstens 10 Mitglieder.",
    "error.groupMemberRefused": "Diese Person kann nicht hinzugefügt werden.",
    "error.callUnavailable": "Der Anruf ist gerade nicht möglich.",
    "error.callOver": "Der Anruf ist schon vorbei.",

    // Field names inside field messages (auth/rules.ts `FIELD_LABEL`).
    "fieldLabel.email": "E-Mail-Adresse",
    "fieldLabel.password": "Passwort",
    "fieldLabel.code": "Code",
    "fieldLabel.currentPassword": "Aktuelles Passwort",
    "fieldLabel.name": "Name",
    "fieldLabel.username": "Benutzername",
    "fieldLabel.avatarUrl": "Avatar-URL",
    "fieldLabel.bio": "Über mich",
    "fieldLabel.pronouns": "Pronomen",
    "fieldLabel.statusText": "Statustext",
    "fieldLabel.statusEmoji": "Status-Emoji",
    "fieldLabel.statusUntil": "Ende des Status",
    "fieldLabel.accentColor": "Akzentfarbe",
    "fieldLabel.bannerColor": "Bannerfarbe",
    "fieldLabel.bannerUrl": "Banner",
    "fieldLabel.avatarDecoration": "Avatar-Rahmen",
    "fieldLabel.profileEffect": "Effekt",
    "fieldLabel.cardFrame": "Kartenrahmen",
    "fieldLabel.cardTinted": "Karte einfärben",
    "fieldLabel.nameFont": "Schrift des Namens",
    "fieldLabel.nameColor": "Farbe des Namens",
    "fieldLabel.tag": "Server-Tag",
    "fieldLabel.tagEmoji": "Emoji des Server-Tags",
    "fieldLabel.kind": "Kanaltyp",
    "fieldLabel.categoryId": "Kategorie",
    "fieldLabel.memberPermissions": "Rechte",
    "fieldLabel.maxUses": "Wie oft nutzbar",
    "fieldLabel.expiresInHours": "Läuft ab nach",
    "fieldLabel.content": "Nachricht",
    "fieldLabel.filename": "Dateiname",
    "fieldLabel.contentType": "Dateityp",
    "fieldLabel.size": "Datei",
    "fieldLabel.attachmentIds": "Anhang",
    "fieldLabel.gif": "GIF",
    "fieldLabel.question": "Frage",
    "fieldLabel.title": "Titel",
    "fieldLabel.startsAt": "Beginn",
    "fieldLabel.endsAt": "Ende",
    "fieldLabel.channelId": "Kanal",
    "fieldLabel.answers": "Antwort",
    "fieldLabel.durationHours": "Dauer",
    "fieldLabel.q": "Suche",
    "fieldLabel.token": "Link",
    "fieldLabel.color": "Farbe",
    "fieldLabel.color2": "Zweite Farbe",
    "fieldLabel.icon": "Rollensymbol",
    "fieldLabel.roles": "Rollen",
    "fieldLabel.roleIds": "Zugriff",
    "fieldLabel.invitation": "Einladungscode",
    "fieldLabel.blockedNameWords": "Gesperrte Wörter in Namen",
    "fieldLabel.details": "Details",
    "fieldLabel.reason": "Grund",
    "fieldLabel.description": "Beschreibung",
    "fieldLabel.topic": "Thema",
    "fieldLabel.tagIds": "Tags",
    "fieldLabel.welcomeText": "Willkommenstext",
    "fieldLabel.rulesText": "Regeln",
    "fieldLabel.language": "Sprache",
    "fieldLabel.note": "Notiz",
    "fieldLabel.expiresInDays": "Gültig",

    // Field codes (auth/rules.ts `fieldMessage`).
    "fieldError.required": "{label}: Angabe fehlt.",
    "fieldError.passwordTooShort": "Mindestens {min} Zeichen.",
    "fieldError.passwordTooCommon":
      "Dieses Passwort ist zu verbreitet. Wähle ein anderes.",
    "fieldError.ageUnconfirmed":
      "Bestätige dein Alter, um ein Konto anzulegen.",
    "fieldError.tooShort": "{label}: zu kurz.",
    "fieldError.fileEmpty": "Die Datei ist leer.",
    "fieldError.fileTooLarge": "Die Datei ist zu groß (max. {max}).",
    "fieldError.fileTooLargeForServer":
      "Die Datei ist größer, als dieser Server erlaubt.",
    "fieldError.tooManyFiles": "Höchstens 10 Dateien pro Nachricht.",
    "fieldError.tooManyPixels":
      "Das Bild hat zu viele Pixel (max. 16384 px pro Seite, 64 Megapixel).",
    "fieldError.tooLong": "{label}: zu lang.",
    "fieldError.tooLarge": "Alle Dateien zusammen sind zu groß (max. {max}).",
    "fieldError.tooLargeForServer":
      "Alle Dateien zusammen sind größer, als dieser Server erlaubt.",
    "fieldError.mismatch": "Der Inhalt der Datei passt nicht zu ihrem Typ.",
    "fieldError.taken": "Diese E-Mail-Adresse ist schon registriert.",
    "fieldError.wrong": "Das Passwort stimmt nicht.",
    // A two-factor code (GEL-258).
    "fieldError.codeWrong": "Der Code stimmt nicht.",
    "fieldError.deviceCodeInvalid":
      "Gib die 8 Zeichen ein, die das andere Gerät zeigt.",
    "fieldError.deviceCodeWrong":
      "Diesen Code gibt es nicht oder er ist abgelaufen. Sieh auf dem anderen Gerät nach.",
    "fieldError.codeUsed":
      "Diesen Code hast du schon benutzt. Warte auf den nächsten.",
    "fieldError.rulesOutdated":
      "Die Regeln gelten neu. Lies und akzeptiere sie noch einmal.",
    "fieldError.stale":
      "Dein Bild wurde inzwischen woanders geändert. Lade die Seite neu.",
    "fieldError.exclusive": "Ein GIF wird ohne Dateien gesendet.",
    "fieldError.unavailable": "GIFs sind auf diesem Server nicht eingerichtet.",
    "fieldError.notEditable": "Ein GIF lässt sich nicht bearbeiten.",
    "fieldError.self": "Das bist du selbst.",
    "fieldError.notMember":
      "Nur ein Mitglied, das sich anmelden kann, kann den Server übernehmen.",
    "fieldError.requestLink":
      "In einer Nachrichtenanfrage gehen keine Links. Erst wenn sie angenommen ist.",
    "fieldError.requestMention":
      "In einer Nachrichtenanfrage gehen keine Erwähnungen.",
    "fieldError.requestTextOnly":
      "In einer Nachrichtenanfrage geht nur Text, keine Dateien oder GIFs.",
    "fieldError.friendCodeInvalid":
      "Ein Freundescode hat acht Zeichen, etwa K7QX-M2PD.",
    "fieldError.credentialInvalid":
      "Der Passkey ließ sich nicht prüfen. Bitte noch einmal versuchen.",
    "fieldError.friendCodeUnknown":
      "Zu diesem Code gibt es kein Konto. Prüf, ob er stimmt.",
    "fieldError.emailInvalid": "Das sieht nicht wie eine E-Mail-Adresse aus.",
    "fieldError.emailUnchanged": "Das ist schon deine E-Mail-Adresse.",
    "fieldError.avatarUrlInvalid": "Bitte eine vollständige https-URL angeben.",
    "fieldError.colorInvalid": "Bitte eine Farbe im Format #rrggbb wählen.",
    "fieldError.bioInvalid":
      "Nur Text und Zeilenumbrüche, keine Steuerzeichen.",
    "fieldError.lineInvalid": "Nur eine Zeile Text, keine Steuerzeichen.",
    "fieldError.contentTypeInvalid": "Dieser Dateityp ist nicht erlaubt.",
    "fieldError.invalid": "{label}: ungültige Angabe.",
    // Fields no form shows: what failed, not the field (GEL-216).
    "fieldError.list": "Diese Liste konnte nicht geladen werden.",
    "fieldError.person": "Diese Person wurde nicht gefunden.",
    "fieldError.request": "Die Anfrage war ungültig.",
    "fieldError.roleNameTaken": "Diesen Namen hat schon eine Rolle.",
    "fieldError.usernameRequired": "Gib einen Benutzernamen ein.",
    "fieldError.usernameTooShort": "Mindestens 2 Zeichen.",
    "fieldError.usernameTooLong": "Höchstens 32 Zeichen.",
    "fieldError.usernameInvalid":
      "Erlaubt sind a–z, 0–9, _ und . (keine zwei Punkte hintereinander).",
    "fieldError.usernameTaken": "Dieser Benutzername ist vergeben.",
    "fieldError.usernameUnknown":
      "Niemand hat diesen Benutzernamen oder Freundescode.",
    "fieldError.tooManyRoles": "Ein Server hat höchstens 50 Rollen.",
    "fieldError.templateTooMany":
      "Der Server hat zu viele Kanäle und Kategorien für eine Vorlage, höchstens 500 gehen.",
    "fieldError.templateInvalid":
      "Dieser Server lässt sich nicht als Vorlage speichern.",
    "fieldError.roleSelfAssignable":
      "Mitglieder können diese Rolle selbst wählen. Schalte das zuerst aus, um ihr Rechte zu geben.",
    "fieldError.roleHasPermissions":
      "Nur Rollen ohne Rechte können Mitglieder selbst wählen.",
    "fieldError.pollAnswers": "Eine Umfrage braucht 2 bis 10 Antworten.",
    "fieldError.pollEnded": "Diese Umfrage ist beendet.",
    "fieldError.reactionLimit":
      "Eine Nachricht kann höchstens 20 verschiedene Reaktionen haben.",
    "fieldError.roleIdsInvalid":
      "Eine Rolle wurde inzwischen gelöscht. Prüfe die Auswahl und speichere noch einmal.",
    "fieldError.mentionLimitInvalid":
      "Gib eine Zahl von 5 bis 100 ein oder lass das Feld leer.",
    "fieldError.tooManyWords": "Höchstens 100 Wörter.",
    "fieldError.wordTooLong": "Ein Wort darf höchstens 32 Zeichen haben.",
    "fieldError.wordInvalid":
      "Ein Wort enthält Zeichen, die nicht erlaubt sind.",
    // The end of an operator measure (GEL-176).
    "fieldError.untilInvalid": "Kein gültiger Zeitpunkt.",
    "fieldError.statusEmojiInvalid": "Wähle ein Emoji aus der Liste.",
    "fieldError.statusUntilInvalid":
      "Der Status muss in den nächsten 7 Tagen enden.",
    "fieldError.untilPast": "Das Ende muss in der Zukunft liegen.",
    "fieldError.nameReserved":
      "Namen, die auf „(Operator)“ enden, sind den Betreibern vorbehalten.",

    // A rate limit with a known wait (auth/useFormErrors.ts).
    "form.rateLimitedMinutes": {
      one: "Zu viele Versuche. Bitte {count} Minute warten.",
      other: "Zu viele Versuche. Bitte {count} Minuten warten.",
    },
    "form.rateLimited": {
      one: "Zu viele Versuche. Bitte {count} Sekunden warten.",
      other: "Zu viele Versuche. Bitte {count} Sekunden warten.",
    },

    // auth/avatarImage.ts
    "avatarImage.tooLarge": "Das Bild ist zu groß (höchstens 20 MB).",
    "avatarImage.unreadable":
      "Dieses Bild kann der Browser nicht lesen. PNG, JPEG, WebP oder GIF gehen.",

    // auth/session.ts: problems the session notice shows.
    "session.checkFailed":
      "Deine Sitzung konnte nicht geprüft werden. Prüfe deine Verbindung und versuche es erneut.",
    "session.logoutUnconfirmed":
      "Die Abmeldung auf dem Server konnte nicht bestätigt werden. Bitte versuche es erneut.",

    // The auth frame.
    "layout.inviteBanner":
      "Einladung erhalten. Melde dich an oder registriere dich, um beizutreten.",

    // The legal pages' links under the card (public/pages.ts).
    "legal.label": "Rechtliches",
    "legal.imprint": "Impressum",
    "legal.privacy": "Datenschutz",
    "legal.terms": "Nutzungsbedingungen",

    // Shared by the auth pages.
    "page.passwordHint": "Mindestens {min} Zeichen.",
    "page.sending": "Wird gesendet…",
    "page.newLinkSent": "Neuer Link gesendet.",
    "page.resendIn": "Erneut senden ({seconds} s)",
    "page.resendLink": "Link erneut senden",
    "page.checkInbox": "Postfach prüfen",
    "page.noMail":
      "Keine Mail erhalten? Prüfe den Spam-Ordner oder sende den Link erneut.",
    "page.otherAddress": "Andere Adresse verwenden",
    "page.toSignIn": "Zur Anmeldung",
    "page.backToSignIn": "Zurück zur Anmeldung",
    "page.forgotPassword": "Passwort vergessen?",
    "page.linkExpired": "Link abgelaufen",
    "page.linkUsed": "Dieser Link ist abgelaufen oder wurde schon benutzt.",

    // /login
    "login.sessionExpired": "Sitzung abgelaufen. Melde dich erneut an.",
    "login.signedOut":
      "Du wurdest auf einem anderen Gerät abgemeldet. Melde dich erneut an.",
    "login.passwordChanged":
      "Dein Passwort wurde geändert. Melde dich mit dem neuen Passwort an.",
    "login.accountDisabled": "Dein Konto wurde vom Betreiber gesperrt.",
    // Also another tab's or device's deletion, which may still wait (GEL-291).
    "login.accountDeleted":
      "Dein Konto wird gelöscht. Solange die Frist läuft, stellst du es wieder her, indem du dich anmeldest.",
    "notice.deactivated":
      "Dein Konto ist deaktiviert. Melde dich an, um es wiederherzustellen.",
    "notice.deletionScheduled":
      "Dein Konto wird am {date} gelöscht. Melde dich vorher an, um es wiederherzustellen.",
    // The dialog after a sign-in of a deactivated account (GEL-287), or of
    // one whose deletion waits (GEL-291).
    "restore.title": "Dein Konto ist deaktiviert",
    "restore.lead":
      "Stelle es wieder her, um Gelabber weiter zu nutzen. Danach ist alles wie vorher.",
    "restore.deletionTitle": "Dein Konto wird gelöscht",
    "restore.deletionLead":
      "Am {date} wird es endgültig gelöscht. Stellst du es jetzt wieder her, ist alles wie vorher.",
    "restore.submit": "Konto wiederherstellen",
    "restore.cancel": "Abbrechen",
    "login.title": "Anmelden",
    "login.newHere": "Neu bei Gelabber?",
    "login.createAccount": "Konto anlegen",
    "login.noAccount": "Noch kein Konto?",
    "login.register": "Registrieren",
    "login.submit": "Anmelden",
    "login.submitting": "Anmelden…",
    // Passkeys (GEL-262), on /login and the code step.
    "passkey.signIn": "Mit Passkey anmelden",
    "passkey.waiting": "Warte auf den Passkey…",
    "passkey.cancelled": "Die Anmeldung mit dem Passkey wurde abgebrochen.",
    // Signing in by approving this device on another one (GEL-266).
    "deviceSignIn.open": "Mit anderem Gerät anmelden",
    "deviceSignIn.lead":
      "Öffne auf einem Gerät, auf dem du angemeldet bist, Einstellungen › Sicherheit › Gerät anmelden und gib diesen Code ein.",
    "deviceSignIn.qr": "QR-Code mit dem Code",
    "deviceSignIn.renews": "Läuft der Code ab, erscheint von selbst ein neuer.",
    "deviceSignIn.loading": "Code wird geholt…",
    "deviceSignIn.stopped": "Der Code ist abgelaufen.",
    "deviceSignIn.again": "Neuen Code anzeigen",
    "login.approveDevice":
      "Melde dich hier an. Danach kannst du das andere Gerät anmelden.",
    "login.forgotPasswordNoMail":
      "Passwort vergessen? Frag die Person, die diesen Gelabber-Server betreibt.",
    // An address that was never confirmed (GEL-40), with account mail on.
    "login.oidcAccountUnverified":
      "Zu dieser E-Mail-Adresse gibt es schon ein Konto, dessen Adresse nie bestätigt wurde. Bestätige sie, dann klappt auch die Anmeldung über den Anbieter.",
    "confirmHelp.providerLead":
      "Wir schicken dir einen Bestätigungslink an die Adresse oben. Weißt du dein Passwort nicht mehr, setz ein neues: Das bestätigt die Adresse auch.",
    "confirmHelp.send": "Bestätigungsmail senden",
    "confirmHelp.sent":
      "Falls zu dieser Adresse ein unbestätigtes Konto gehört, ist ein Link unterwegs. Er gilt 24 Stunden.",

    // /register and the mail it sends
    "register.title": "Konto anlegen",
    "register.haveAccount": "Schon registriert?",
    "register.signIn": "Anmelden",
    "register.nameHint": "Für andere sichtbar.",
    "register.usernameHint":
      "Andere finden dich damit, zum Beispiel als @lena.",
    "register.submit": "Registrieren",
    "register.submitting": "Konto wird angelegt…",
    "register.mailSent":
      "Bestätigungslink an <b>{email}</b> gesendet. Er gilt 24 Stunden.",
    "register.thenInvite": "Danach geht es weiter zur Einladung.",
    "register.confirmed": "Ich habe bestätigt",
    "register.notConfirmed":
      "Noch nicht bestätigt. Öffne den Link aus der Mail.",
    // /register and /sign-in/name (GEL-251): what a new account accepts,
    // one line per pair of published pages, and the minimum age.
    "consent.termsAndPrivacy":
      "Wenn du ein Konto anlegst, akzeptierst du die <terms>Nutzungsbedingungen</terms> und die <privacy>Datenschutzerklärung</privacy>",
    "consent.terms":
      "Wenn du ein Konto anlegst, akzeptierst du die <terms>Nutzungsbedingungen</terms>",
    "consent.privacy":
      "Wenn du ein Konto anlegst, akzeptierst du die <privacy>Datenschutzerklärung</privacy>",
    "consent.age": "Ich bin mindestens {age} Jahre alt",
    "register.invitationOnly": "Gelabber ist gerade nur mit Einladung offen.",

    // /forgot-password
    "forgot.title": "Passwort vergessen",
    "forgot.lead": "Du erhältst einen Link, um ein neues Passwort festzulegen.",
    "forgot.submit": "Link schicken",
    "forgot.noMail":
      "Diese Instanz verschickt keine E-Mails. Bitte die Person, die sie betreibt, dein Passwort zurückzusetzen.",
    "forgot.mailSent":
      "Falls zu <b>{email}</b> ein Konto existiert, wurde ein Link gesendet. Er gilt eine Stunde.",

    // /reset-password
    "reset.title": "Neues Passwort",
    "reset.lead":
      "Danach bist du auf allen anderen Geräten abgemeldet. Eine Anmeldung über einen Anbieter wie Google bleibt nur, wenn sie zu deiner bestätigten E-Mail-Adresse gehört.",
    "reset.passwordLabel": "Neues Passwort",
    "reset.submit": "Passwort speichern",
    "reset.submitting": "Wird gespeichert…",
    "reset.done": "Passwort geändert. Andere Geräte sind abgemeldet.",
    "reset.providersRemoved":
      "Die Anmeldung über einen Anbieter wurde entfernt. Du kannst sie unter Einstellungen › Sicherheit neu verbinden.",
    "reset.toSecurity": "Sicherheit öffnen",
    "reset.requestNew": "Neuen Link anfordern",

    // /verify-email
    "verify.title": "E-Mail-Adresse bestätigen",
    "verify.lead": "Gib zur Bestätigung dein Passwort ein.",
    "verify.submit": "Bestätigen",
    "verify.submitting": "Wird bestätigt…",
    "verify.done": "E-Mail-Adresse bestätigt.",
    "verify.signInForNew": "Melde dich an, um einen neuen zu erhalten.",

    // /confirm-email (GEL-273)
    "confirmEmail.title": "Neue E-Mail-Adresse bestätigen",
    "confirmEmail.confirming": "Wird bestätigt…",
    "confirmEmail.doneTitle": "E-Mail-Adresse geändert",
    "confirmEmail.done": "Deine E-Mail-Adresse ist jetzt <b>{email}</b>.",
    "confirmEmail.doneHint":
      "Neue Links zum Zurücksetzen des Passworts gehen an diese Adresse. Deine Geräte bleiben angemeldet.",
    "confirmEmail.takenTitle": "Adresse schon vergeben",
    "confirmEmail.taken":
      "Diese Adresse gehört inzwischen zu einem anderen Konto. Deine bisherige Adresse bleibt.",
    "confirmEmail.askAgain":
      "Unter Einstellungen › Sicherheit kannst du die Änderung neu anfordern.",
    "confirmEmail.failedTitle": "Nicht bestätigt",

    // /invite/$code
    "invite.loadFailed": "Einladung konnte nicht geladen werden",
    // The server pauses joins (GEL-157); "Erneut versuchen" stays.
    "invite.joinsPausedTitle": "Beitritt gerade pausiert",
    // Signed out (GEL-123): the two ways to join, and the one line for
    // every link that does not work.
    "invite.createAccount": "Konto anlegen und beitreten",
    // The link leads to a request to join (GEL-153), signed out and in.
    "invite.createAccountToRequest": "Konto anlegen und Beitritt anfragen",
    "invite.needsApproval":
      "Neue Mitglieder brauchen eine Freigabe. Frag deshalb an, ob du beitreten darfst.",
    "invite.requested": "Deine Anfrage wartet auf eine Antwort.",
    "invite.signIn": "Anmelden",
    "invite.deadSignedOut":
      "Dieser Einladungslink ist falsch, abgelaufen oder aufgebraucht.",
    "invite.toServers": "Zu deinen Servern",
    "invite.toServer": "Zum Server",
    "invite.join": "Beitreten",
    "invite.joining": "Beitreten…",
    "invite.openInDesktopApp": "In der Desktop-App öffnen",
    "invite.members": { one: "{count} Mitglied", other: "{count} Mitglieder" },
    "invite.alreadyMember": "Du bist bereits Mitglied von",
    "invite.invitedTo": "Einladung zu",
    "invite.bannedTitle": "Kein Zutritt",
    // Under "Kein Zutritt": why, if given, and who can lift it (GEL-118).
    "invite.bannedReason": "Grund: {reason}",
    "invite.bannedLift":
      "Nur die Moderatoren dieses Servers können die Sperre aufheben.",
    // An operator measure as the person it hits reads it (GEL-176).
    "measure.reason": "Grund: {reason}",
    "measure.until": "Bis {date}",
    "measure.contact": "Wende dich an den Betreiber: <link>{contact}</link>",
    "measure.contactImprint":
      "Wende dich an den Betreiber: <link>Impressum</link>",
    "measure.review":
      "Um eine Überprüfung zu bitten, antworte auf die E-Mail, die du dazu bekommen hast.",
    "invite.deadTitle": "Einladung nicht nutzbar",
    "invite.notFound":
      "Dieser Einladungslink existiert nicht oder wurde widerrufen.",
    "invite.askForNew": "Frag nach einem neuen Link.",

    // Unknown paths and pages that throw
    "notFound.title": "Seite nicht gefunden",
    "notFound.body":
      "Diese Adresse gibt es in Gelabber nicht. Vielleicht ist der Link alt oder vertippt.",
    "notFound.back": "Zurück",
    "notFound.home": "Zur Startseite",
    "routeError.title": "Etwas ist schiefgelaufen",
    "routeError.body": "Diese Seite konnte nicht angezeigt werden.",
    "routeError.bodyInCall":
      "Diese Seite konnte nicht angezeigt werden. Dein Anruf läuft weiter. Neu laden beendet ihn.",
    "routeError.reload": "Seite neu laden",

    // Sign-in through a provider (components/ProviderButton.tsx) and the
    // `?oidc_error=` it can come back with (auth/rules.ts).
    "oidc.signInWith": "Mit {provider} anmelden",
    // Google's own German wording for its "Sign in with Google" button.
    "oidc.signInWithGoogle": "Über Google anmelden",
    "oidc.signUpWith": "Mit {provider} registrieren",
    "oidc.signUpWithGoogle": "Über Google registrieren",
    "oidc.redirecting": "Weiter zu {provider}…",
    "oidc.or": "oder",
    "oidc.error.cancelled": "Anmeldung abgebrochen.",
    "oidc.error.expired":
      "Die Anmeldung ist abgelaufen oder wurde in einem anderen Browser gestartet. Bitte noch einmal versuchen.",
    "oidc.error.failed":
      "Die Anmeldung beim Anbieter hat nicht geklappt. Bitte noch einmal versuchen.",

    // /sign-in/code: an account with two-factor sign-in (GEL-258)
    "signInCode.title": "Code eingeben",
    "signInCode.lead":
      "Öffne deine Authenticator-App und gib den Code für Gelabber ein.",
    "signInCode.hint": "Ohne die App geht auch ein Wiederherstellungscode.",
    "signInCode.passkey": "Stattdessen Passkey verwenden",
    "signInCode.expired":
      "Seit deiner Anmeldung ist zu viel Zeit vergangen. Melde dich noch einmal an.",

    // /passkey-sign-in: the desktop app's passkey sign-in (GEL-262)
    "passkeyDesktop.title": "Bei der Gelabber-App anmelden",
    "passkeyDesktop.lead":
      "Melde dich mit deinem Passkey an. Danach geht es in der App weiter.",
    "passkeyDesktop.leaving": "Weiter zur App…",
    "passkeyDesktop.unsupported":
      "Dieser Browser kann keine Passkeys verwenden. Öffne den Link in einem anderen Browser.",
    "passkeyDesktop.badLink":
      "Dieser Link ist unvollständig. Starte die Anmeldung in der App noch einmal.",

    // /sign-in/name: a first sign-in through a provider picks its name
    "signInName.title": "Name wählen",
    "signInName.lead":
      "Dein Konto ist gleich fertig. Wähle den Namen, den andere sehen.",
    "signInName.signedInAs": "Angemeldet mit {provider} als <b>{email}</b>",
    "signInName.submit": "Konto anlegen",
    "signInName.submitting": "Konto wird angelegt…",
    "signInName.expiredTitle": "Anmeldung abgelaufen",
    "signInName.expired": "Melde dich noch einmal an, um dein Konto anzulegen.",

    // Asked once when an account's username was generated (GEL-269)
    "usernamePrompt.title": "Wähle deinen Benutzernamen",
    "usernamePrompt.text":
      "Jedes Konto hat jetzt einen eindeutigen Benutzernamen. Andere sehen ihn in deinem Profil und können dich damit als Freund hinzufügen.",
    "usernamePrompt.keep": "@{username} behalten",
    "usernamePrompt.saving": "Speichern…",
  },
  {
    "error.invalidCredentials": "Wrong email or password.",
    "error.themeConflict": "Changed on another device. Please try again.",
    "error.emailTaken": "This email address is already registered.",
    "error.emailUnverified":
      "Please confirm your email address first. We’ve just sent you a new link.",
    "error.tokenInvalid": "This link has expired or has already been used.",
    "error.unauthenticated": "Please sign in again.",
    "error.csrfInvalid": "Security token expired. Please try again.",
    "error.insecureTransport":
      "Signing in only works over an encrypted connection. Open Gelabber with https:// (or on this computer via http://localhost).",
    "error.forbidden": "You don’t have permission for that.",
    "error.notFound": "That doesn’t exist (any more).",
    "error.inviteInvalid": "This invite has expired or been used up.",
    "error.templateInvalid": "This template link does not work.",
    "error.banned": "You are banned from this server.",
    "error.rateLimited":
      "Too many requests. Please wait a moment and try again.",
    "error.quotaExceeded": "Daily upload limit reached.",
    "error.upstreamUnavailable":
      "The GIF service isn’t responding right now. Please try again in a moment.",
    "error.upstreamQuota":
      "This server has used up its GIF quota for now. Please try again later.",
    "error.validationFailed": "Please check the highlighted fields.",
    "error.timeout": "The server isn’t responding. Please try again.",
    "error.network": "No connection to the server.",
    "error.internal": "Something went wrong. Please try again.",
    "error.server":
      "Something went wrong on the server. Reference: {reference}",
    "error.copyReference": "Copy reference",
    "error.malformedAnswer":
      "The server's answer was incomplete. It may have worked anyway.",
    "error.invitationRequired": "You need an invitation to register.",
    "error.invitationInvalid":
      "This invitation is unknown, expired or already used.",
    "error.accountDisabled": "This account has been disabled.",
    "error.accountDeactivated": "This account is deactivated.",
    "error.userDeactivated": "This account is deactivated.",
    "error.peerDeleted": "This account was deleted.",
    "error.serverBlocked": "This server has been blocked by the operator.",
    "error.oidcUnavailable":
      "Sign-in through the provider isn’t reachable right now. Please try again later.",
    "error.oidcEmailUnverified":
      "Your account with the provider has no confirmed email address, so Gelabber can’t sign you in.",
    "error.oidcAccountUnverified":
      "An account with this email address exists, but its address was never confirmed. Sign in with your password, then connect the provider under Settings → Security.",
    "error.identityTaken":
      "This provider account is already connected to another Gelabber account.",
    "error.passwordRequired":
      "Set a password first, or you won’t be able to sign in any more.",
    "error.twoFactorOn": "The authenticator app is already set up.",
    "error.passkeyRejected":
      "This passkey belongs to no account here or was removed.",
    "error.lastSignInMethod":
      "This is your last way to sign in. Set a password or add another passkey first.",
    "error.passkeyLimit": "You already have 20 passkeys. Remove one first.",
    "error.reauthRequired":
      "Please confirm it’s you first by signing in again.",
    "error.oidcWrongOrigin":
      "Signing in through a provider only works at this Gelabber server’s configured address. Open Gelabber there and try again.",
    "error.sessionChanged":
      "Another account has signed in here in the meantime. Please try again.",
    "error.joinRequestRequired": "This server can only be joined by request.",
    "error.joinRequestDeclined":
      "Your request was not accepted. You can ask again in a few days.",
    "error.joinRequestsFull":
      "Too many requests are open right now. Please try again later.",
    "error.alreadyMember": "You are already a member of this server.",
    "error.joinRequestDeclinedUntil":
      "Your request was not accepted. You can ask again from {date}.",
    "error.ownsServers":
      "You still own servers. Hand them over to another member or delete them first.",
    "error.exportPending": "Your export is already being prepared.",
    "error.dmNotAllowed":
      "You can message friends and people you share a server with. Send a friend request instead.",
    "error.messageRequestPending": "Accept the message request to reply.",
    "error.messageRequestLimit":
      "You can send more once the request is accepted.",
    "error.alreadyFriends": "You are already friends.",
    "error.friendRequestDeclined": "You can send a new friend request later.",
    "error.friendRequestDeclinedIn":
      "You can send a new friend request {when}.",
    "error.friendRequestDeclinedFrom":
      "You can send a new friend request from {time}.",
    "error.usernameChangeLimit": "You changed your username twice in 7 days.",
    "error.usernameChangeLimitUntil":
      "You changed your username twice in 7 days. Possible again {when}.",
    "error.friendRequestsFull":
      "You have too many open friend requests. Wait for some answers first.",
    "error.blocked": "You blocked this person. Unblock them to write.",
    "error.dmClosed": "You can’t send messages in this conversation.",
    "error.blocksFull": "You already block as many people as you can.",
    "error.gifFavouritesFull":
      "You already have 100 favourite GIFs. Remove one first.",
    "error.accountsFull": "Five accounts are already signed in here.",
    "error.roleHierarchy":
      "You can only do this for roles and members ranked below your highest role.",
    "error.permissionNotHeld":
      "You can only grant permissions you hold yourself.",
    "error.botsFull": "This server already has {max} bots. Delete one first.",
    "error.webhooksFull":
      "A channel has {channel} webhooks at most, a server {server}. Delete one first.",
    "error.ownManageServer":
      "You cannot take “Manage server” away from yourself.",
    "error.administratorOwnerOnly":
      "Only the owner can grant or take away “Administrator”.",
    "error.tooManyMentions":
      "This server allows at most {limit} mentions per message.",
    "error.mentionLimit":
      "This message has more mentions than this server allows.",
    "error.nameBlocked": "Your name is not allowed on this server.",
    "error.timedOut": "You have a timeout on this server.",
    "error.waitingPeriod": "You can write in this server soon.",
    "error.channelFull": "This channel is full.",
    "error.joinsPaused": "This server is not accepting new members right now.",
    "error.dmsPaused":
      "New direct messages are paused right now in a server you share.",
    "error.groupFull": "The group is full: at most 10 members.",
    "error.groupMemberRefused": "This person can’t be added.",
    "error.callUnavailable": "The call isn’t possible right now.",
    "error.callOver": "The call is already over.",

    "fieldLabel.email": "Email address",
    "fieldLabel.password": "Password",
    "fieldLabel.code": "Code",
    "fieldLabel.currentPassword": "Current password",
    "fieldLabel.name": "Name",
    "fieldLabel.username": "Username",
    "fieldLabel.avatarUrl": "Avatar URL",
    "fieldLabel.bio": "About me",
    "fieldLabel.pronouns": "Pronouns",
    "fieldLabel.statusText": "Status text",
    "fieldLabel.statusEmoji": "Status emoji",
    "fieldLabel.statusUntil": "Status end",
    "fieldLabel.accentColor": "Accent colour",
    "fieldLabel.bannerColor": "Banner colour",
    "fieldLabel.bannerUrl": "Banner",
    "fieldLabel.avatarDecoration": "Avatar frame",
    "fieldLabel.profileEffect": "Effect",
    "fieldLabel.cardFrame": "Card frame",
    "fieldLabel.cardTinted": "Colour my card",
    "fieldLabel.nameFont": "Name font",
    "fieldLabel.nameColor": "Name colour",
    "fieldLabel.tag": "Server tag",
    "fieldLabel.tagEmoji": "Server tag emoji",
    "fieldLabel.kind": "Channel type",
    "fieldLabel.categoryId": "Category",
    "fieldLabel.memberPermissions": "Permissions",
    "fieldLabel.maxUses": "How many uses",
    "fieldLabel.expiresInHours": "Expires after",
    "fieldLabel.content": "Message",
    "fieldLabel.filename": "File name",
    "fieldLabel.contentType": "File type",
    "fieldLabel.size": "File",
    "fieldLabel.attachmentIds": "Attachment",
    "fieldLabel.gif": "GIF",
    "fieldLabel.question": "Question",
    "fieldLabel.title": "Title",
    "fieldLabel.startsAt": "Start",
    "fieldLabel.endsAt": "End",
    "fieldLabel.channelId": "Channel",
    "fieldLabel.answers": "Answer",
    "fieldLabel.durationHours": "Duration",
    "fieldLabel.q": "Search",
    "fieldLabel.token": "Link",
    "fieldLabel.color": "Colour",
    "fieldLabel.color2": "Second colour",
    "fieldLabel.icon": "Role icon",
    "fieldLabel.roles": "Roles",
    "fieldLabel.roleIds": "Access",
    "fieldLabel.invitation": "Invitation code",
    "fieldLabel.blockedNameWords": "Blocked words in names",
    "fieldLabel.details": "Details",
    "fieldLabel.reason": "Reason",
    "fieldLabel.description": "Description",
    "fieldLabel.topic": "Topic",
    "fieldLabel.tagIds": "Tags",
    "fieldLabel.welcomeText": "Welcome text",
    "fieldLabel.rulesText": "Rules",
    "fieldLabel.language": "Language",
    "fieldLabel.note": "Note",
    "fieldLabel.expiresInDays": "Valid for",

    "fieldError.required": "{label}: required.",
    "fieldError.passwordTooShort": "At least {min} characters.",
    "fieldError.passwordTooCommon":
      "This password is too common. Choose another one.",
    "fieldError.ageUnconfirmed": "Confirm your age to create an account.",
    "fieldError.tooShort": "{label}: too short.",
    "fieldError.fileEmpty": "The file is empty.",
    "fieldError.fileTooLarge": "The file is too large (max. {max}).",
    "fieldError.fileTooLargeForServer":
      "The file is larger than this server allows.",
    "fieldError.tooManyFiles": "At most 10 files per message.",
    "fieldError.tooManyPixels":
      "The image has too many pixels (max. 16384 px per side, 64 megapixels).",
    "fieldError.tooLong": "{label}: too long.",
    "fieldError.tooLarge": "All files together are too large (max. {max}).",
    "fieldError.tooLargeForServer":
      "All files together are larger than this server allows.",
    "fieldError.mismatch": "The file’s content doesn’t match its type.",
    "fieldError.taken": "This email address is already registered.",
    "fieldError.wrong": "The password is wrong.",
    "fieldError.codeWrong": "The code is wrong.",
    "fieldError.deviceCodeInvalid":
      "Enter the 8 characters the other device shows.",
    "fieldError.deviceCodeWrong":
      "This code does not exist or has expired. Check the other device.",
    "fieldError.codeUsed":
      "You have already used this code. Wait for the next one.",
    "fieldError.rulesOutdated":
      "The rules apply anew. Read and accept them once more.",
    "fieldError.stale":
      "Your image was changed somewhere else in the meantime. Reload the page.",
    "fieldError.exclusive": "A GIF is sent without files.",
    "fieldError.unavailable": "GIFs aren’t set up on this server.",
    "fieldError.notEditable": "A GIF can’t be edited.",
    "fieldError.self": "That is you.",
    "fieldError.notMember":
      "Only a member who can sign in can take the server over.",
    "fieldError.requestLink":
      "Links can’t go in a message request, only once it is accepted.",
    "fieldError.requestMention": "Mentions can’t go in a message request.",
    "fieldError.requestTextOnly":
      "A message request is text only, no files or GIFs.",
    "fieldError.friendCodeInvalid":
      "A friend code has eight characters, like K7QX-M2PD.",
    "fieldError.credentialInvalid":
      "The passkey could not be checked. Please try again.",
    "fieldError.friendCodeUnknown":
      "No account has this code. Check that it is right.",
    "fieldError.emailInvalid": "That doesn’t look like an email address.",
    "fieldError.emailUnchanged": "That is already your email address.",
    "fieldError.avatarUrlInvalid": "Please enter a full https URL.",
    "fieldError.colorInvalid": "Please pick a colour in the format #rrggbb.",
    "fieldError.bioInvalid":
      "Only text and line breaks, no control characters.",
    "fieldError.lineInvalid": "Only one line of text, no control characters.",
    "fieldError.contentTypeInvalid": "This file type isn’t allowed.",
    "fieldError.invalid": "{label}: not valid.",
    "fieldError.list": "This list could not be loaded.",
    "fieldError.person": "This person could not be found.",
    "fieldError.request": "The request was not valid.",
    "fieldError.roleNameTaken": "A role already has this name.",
    "fieldError.usernameRequired": "Enter a username.",
    "fieldError.usernameTooShort": "At least 2 characters.",
    "fieldError.usernameTooLong": "At most 32 characters.",
    "fieldError.usernameInvalid":
      "Use a–z, 0–9, _ and . (no two dots in a row).",
    "fieldError.usernameTaken": "This username is taken.",
    "fieldError.usernameUnknown": "Nobody has this username or friend code.",
    "fieldError.tooManyRoles": "A server has at most 50 roles.",
    "fieldError.templateTooMany":
      "The server has too many channels and categories for a template, 500 is the most.",
    "fieldError.templateInvalid": "This server can’t be saved as a template.",
    "fieldError.roleSelfAssignable":
      "Members can pick this role. Switch that off first to give it permissions.",
    "fieldError.roleHasPermissions":
      "Members can only pick roles without permissions.",
    "fieldError.pollAnswers": "A poll needs 2 to 10 answers.",
    "fieldError.pollEnded": "This poll has ended.",
    "fieldError.reactionLimit":
      "A message can have at most 20 different reactions.",
    "fieldError.roleIdsInvalid":
      "A role was deleted in the meantime. Check the selection and save again.",
    "fieldError.mentionLimitInvalid":
      "Enter a number from 5 to 100, or leave it empty.",
    "fieldError.tooManyWords": "At most 100 words.",
    "fieldError.wordTooLong": "A word can have at most 32 characters.",
    "fieldError.wordInvalid": "A word contains characters that aren’t allowed.",
    "fieldError.untilInvalid": "Not a valid time.",
    "fieldError.statusEmojiInvalid": "Choose an emoji from the list.",
    "fieldError.statusUntilInvalid":
      "The status must end within the next 7 days.",
    "fieldError.untilPast": "The end has to be in the future.",
    "fieldError.nameReserved":
      "Names ending in “(Operator)” are reserved for the operators.",

    "form.rateLimitedMinutes": {
      one: "Too many attempts. Please wait {count} minute.",
      other: "Too many attempts. Please wait {count} minutes.",
    },
    "form.rateLimited": {
      one: "Too many attempts. Please wait {count} second.",
      other: "Too many attempts. Please wait {count} seconds.",
    },

    "avatarImage.tooLarge": "The image is too large (at most 20 MB).",
    "avatarImage.unreadable":
      "The browser can’t read this image. PNG, JPEG, WebP or GIF work.",

    "session.checkFailed":
      "Your session couldn’t be checked. Check your connection and try again.",
    "session.logoutUnconfirmed":
      "The server couldn’t confirm the sign-out. Please try again.",

    "layout.inviteBanner": "You’ve been invited. Sign in or register to join.",

    "legal.label": "Legal",
    "legal.imprint": "Imprint",
    "legal.privacy": "Privacy",
    "legal.terms": "Terms",

    "page.passwordHint": "At least {min} characters.",
    "page.sending": "Sending…",
    "page.newLinkSent": "New link sent.",
    "page.resendIn": "Send again ({seconds} s)",
    "page.resendLink": "Send link again",
    "page.checkInbox": "Check your inbox",
    "page.noMail": "No email? Check your spam folder or send the link again.",
    "page.otherAddress": "Use a different address",
    "page.toSignIn": "Go to sign-in",
    "page.backToSignIn": "Back to sign-in",
    "page.forgotPassword": "Forgot your password?",
    "page.linkExpired": "Link expired",
    "page.linkUsed": "This link has expired or has already been used.",

    "login.sessionExpired": "Session expired. Please sign in again.",
    "login.signedOut":
      "You were signed out from another device. Please sign in again.",
    "login.passwordChanged":
      "Your password was changed. Sign in with the new password.",
    "login.accountDisabled": "The operator has disabled your account.",
    "login.accountDeleted":
      "Your account is being deleted. While the grace period runs, signing in restores it.",
    "notice.deactivated": "Your account is deactivated. Sign in to restore it.",
    "notice.deletionScheduled":
      "Your account will be deleted on {date}. Sign in before then to restore it.",
    "restore.title": "Your account is deactivated",
    "restore.lead":
      "Restore it to use Gelabber again. Everything will be as before.",
    "restore.deletionTitle": "Your account is scheduled for deletion",
    "restore.deletionLead":
      "It will be deleted for good on {date}. Restore it now and everything will be as before.",
    "restore.submit": "Restore account",
    "restore.cancel": "Cancel",
    "login.title": "Sign in",
    "login.newHere": "New to Gelabber?",
    "login.createAccount": "Create account",
    "login.noAccount": "No account yet?",
    "login.register": "Register",
    "login.submit": "Sign in",
    "login.submitting": "Signing in…",
    "passkey.signIn": "Sign in with a passkey",
    "passkey.waiting": "Waiting for the passkey…",
    "passkey.cancelled": "Signing in with the passkey was cancelled.",
    "deviceSignIn.open": "Sign in with another device",
    "deviceSignIn.lead":
      "On a device where you are signed in, open Settings › Security › Sign in a device and enter this code.",
    "deviceSignIn.qr": "QR code with the code",
    "deviceSignIn.renews":
      "A new code appears automatically when this one expires.",
    "deviceSignIn.loading": "Getting a code…",
    "deviceSignIn.stopped": "The code has expired.",
    "deviceSignIn.again": "Show a new code",
    "login.approveDevice":
      "Sign in here. Then you can sign in the other device.",
    "login.forgotPasswordNoMail":
      "Forgot your password? Ask the person who runs this Gelabber server.",
    "login.oidcAccountUnverified":
      "There’s already an account with this email address, but the address was never confirmed. Confirm it, and signing in through the provider works too.",
    "confirmHelp.providerLead":
      "We’ll send a confirmation link to the address above. If you no longer know your password, set a new one: that confirms the address too.",
    "confirmHelp.send": "Send confirmation email",
    "confirmHelp.sent":
      "If this address belongs to an unconfirmed account, a link is on its way. It’s valid for 24 hours.",

    "register.title": "Create account",
    "register.haveAccount": "Already registered?",
    "register.signIn": "Sign in",
    "register.nameHint": "Visible to others.",
    "register.usernameHint": "Others find you by it, for example as @lena.",
    "register.submit": "Register",
    "register.submitting": "Creating account…",
    "register.mailSent":
      "Confirmation link sent to <b>{email}</b>. It is valid for 24 hours.",
    "register.thenInvite": "After that, you’ll continue to the invite.",
    "register.confirmed": "I’ve confirmed it",
    "register.notConfirmed": "Not confirmed yet. Open the link in the email.",
    "consent.termsAndPrivacy":
      "By creating an account you accept the <terms>Terms</terms> and the <privacy>Privacy policy</privacy>",
    "consent.terms":
      "By creating an account you accept the <terms>Terms</terms>",
    "consent.privacy":
      "By creating an account you accept the <privacy>Privacy policy</privacy>",
    "consent.age": "I am at least {age} years old",
    "register.invitationOnly": "Gelabber is open by invitation only for now.",

    "forgot.title": "Forgot password",
    "forgot.lead": "You’ll get a link to set a new password.",
    "forgot.submit": "Send link",
    "forgot.noMail":
      "This instance sends no email. Ask the person who runs it to reset your password.",
    "forgot.mailSent":
      "If an account exists for <b>{email}</b>, a link has been sent. It is valid for one hour.",

    "reset.title": "New password",
    "reset.lead":
      "Afterwards you are signed out on all other devices. A sign-in through a provider such as Google stays only if it belongs to your confirmed email address.",
    "reset.passwordLabel": "New password",
    "reset.submit": "Save password",
    "reset.submitting": "Saving…",
    "reset.done": "Password changed. Other devices are signed out.",
    "reset.providersRemoved":
      "Sign-in through a provider was removed. You can connect it again in Settings › Security.",
    "reset.toSecurity": "Open Security",
    "reset.requestNew": "Request a new link",

    "verify.title": "Confirm email address",
    "verify.lead": "Enter your password to confirm.",
    "verify.submit": "Confirm",
    "verify.submitting": "Confirming…",
    "verify.done": "Email address confirmed.",
    "verify.signInForNew": "Sign in to get a new one.",

    // /confirm-email (GEL-273)
    "confirmEmail.title": "Confirm new email address",
    "confirmEmail.confirming": "Confirming…",
    "confirmEmail.doneTitle": "Email address changed",
    "confirmEmail.done": "Your email address is now <b>{email}</b>.",
    "confirmEmail.doneHint":
      "New password reset links go to this address. Your devices stay signed in.",
    "confirmEmail.takenTitle": "Address already taken",
    "confirmEmail.taken":
      "This address now belongs to another account. Your current address stays.",
    "confirmEmail.askAgain":
      "You can ask for the change again under Settings › Security.",
    "confirmEmail.failedTitle": "Not confirmed",

    "invite.loadFailed": "The invite couldn’t be loaded",
    "invite.joinsPausedTitle": "Joining is paused",
    "invite.createAccount": "Create account to join",
    "invite.createAccountToRequest": "Create account to request to join",
    "invite.needsApproval":
      "New members need approval, so ask whether you may join.",
    "invite.requested": "Your request is waiting for an answer.",
    "invite.signIn": "Sign in",
    "invite.deadSignedOut": "This invite link is wrong, expired or used up.",
    "invite.toServers": "Go to your servers",
    "invite.toServer": "Go to server",
    "invite.join": "Join",
    "invite.joining": "Joining…",
    "invite.openInDesktopApp": "Open in the desktop app",
    "invite.members": { one: "{count} member", other: "{count} members" },
    "invite.alreadyMember": "You’re already a member of",
    "invite.invitedTo": "Invitation to",
    "invite.bannedTitle": "No entry",
    "invite.bannedReason": "Reason: {reason}",
    "invite.bannedLift": "Only this server’s moderators can lift the ban.",
    "measure.reason": "Reason: {reason}",
    "measure.until": "Until {date}",
    "measure.contact": "Contact the operator: <link>{contact}</link>",
    "measure.contactImprint": "Contact the operator: <link>Imprint</link>",
    "measure.review":
      "To ask for a review, reply to the email you received about this.",
    "invite.deadTitle": "Invite can’t be used",
    "invite.notFound": "This invite link doesn’t exist or has been revoked.",
    "invite.askForNew": "Ask for a new link.",

    "notFound.title": "Page not found",
    "notFound.body":
      "This address doesn’t exist in Gelabber. The link may be old or mistyped.",
    "notFound.back": "Go back",
    "notFound.home": "Go to the start page",
    "routeError.title": "Something went wrong",
    "routeError.body": "This page couldn’t be shown.",
    "routeError.bodyInCall":
      "This page couldn’t be shown. Your call is still running. Reloading ends it.",
    "routeError.reload": "Reload page",

    "oidc.signInWith": "Sign in with {provider}",
    "oidc.signInWithGoogle": "Sign in with Google",
    "oidc.signUpWith": "Sign up with {provider}",
    "oidc.signUpWithGoogle": "Sign up with Google",
    "oidc.redirecting": "Continuing to {provider}…",
    "oidc.or": "or",
    "oidc.error.cancelled": "Sign-in cancelled.",
    "oidc.error.expired":
      "The sign-in expired or was started in another browser. Please try again.",
    "oidc.error.failed":
      "Signing in with the provider didn’t work. Please try again.",

    "signInCode.title": "Enter code",
    "signInCode.lead":
      "Open your authenticator app and enter the code for Gelabber.",
    "signInCode.hint": "Without the app, a recovery code works too.",
    "signInCode.passkey": "Use a passkey instead",
    "signInCode.expired":
      "Too much time has passed since you signed in. Sign in again.",

    "passkeyDesktop.title": "Sign in to the Gelabber app",
    "passkeyDesktop.lead":
      "Sign in with your passkey. The app then takes over.",
    "passkeyDesktop.leaving": "Continuing to the app…",
    "passkeyDesktop.unsupported":
      "This browser cannot use passkeys. Open the link in another browser.",
    "passkeyDesktop.badLink":
      "This link is incomplete. Start signing in from the app again.",

    "signInName.title": "Choose your name",
    "signInName.lead":
      "Your account is almost ready. Choose the name others will see.",
    "signInName.signedInAs": "Signed in with {provider} as <b>{email}</b>",
    "signInName.submit": "Create account",
    "signInName.submitting": "Creating account…",
    "signInName.expiredTitle": "Sign-in expired",
    "signInName.expired": "Sign in again to create your account.",

    "usernamePrompt.title": "Pick your username",
    "usernamePrompt.text":
      "Every account now has a unique username. Others see it on your profile and can add you as a friend with it.",
    "usernamePrompt.keep": "Keep @{username}",
    "usernamePrompt.saving": "Saving…",
  },
);
