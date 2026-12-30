// Signing in and the pages around it (src/auth, the auth pages, the invite
// page, "not found" and the error page), plus the copy for API error and
// field codes that every form shows: `error.<code>` and `field*.<…>`.
import { defineCatalog } from "../catalog.ts";

export const auth = defineCatalog(
  "auth",
  {
    // Form-level API error codes (auth/rules.ts `errorMessage`).
    "error.invalidCredentials": "E-Mail oder Passwort ist falsch.",
    "error.themeConflict": "Auf einem anderen Gerät geändert.",
    "error.emailTaken": "Mit dieser E-Mail-Adresse gibt es schon ein Konto.",
    "error.emailUnverified":
      "Bestätige zuerst deine E-Mail-Adresse. Neuer Link gesendet.",
    "error.tokenInvalid":
      "Dieser Link ist abgelaufen oder wurde schon benutzt.",
    "error.unauthenticated": "Melde dich noch einmal an.",
    "error.csrfInvalid": "Versuche es noch einmal.",
    "error.insecureTransport": "Öffne Gelabber mit https://.",
    "error.forbidden": "Dafür fehlt dir das Recht.",
    "error.notFound": "Das gibt es nicht mehr.",
    "error.inviteInvalid": "Diese Einladung ist abgelaufen oder aufgebraucht.",
    "error.templateInvalid": "Dieser Vorlagenlink funktioniert nicht.",
    "error.banned": "Du bist auf diesem Server gesperrt.",
    "error.rateLimited": "Zu viele Anfragen. Warte kurz.",
    "error.quotaExceeded": "Tageslimit für Dateien erreicht.",
    "error.upstreamUnavailable": "GIFs gehen gerade nicht. Versuche es später.",
    "error.upstreamQuota": "GIFs gehen gerade nicht. Versuche es später.",
    "error.validationFailed": "Prüfe die markierten Felder.",
    "error.timeout": "Gelabber antwortet nicht.",
    "error.network": "Keine Verbindung zu Gelabber.",
    "error.internal": "Etwas ist schiefgelaufen.",
    "error.server": "Etwas ist schiefgelaufen. Referenz: {reference}",
    "error.copyReference": "Referenz kopieren",
    "error.malformedAnswer":
      "Die Antwort war unvollständig. Es kann trotzdem geklappt haben.",
    "error.invitationRequired": "Ohne Einladung kannst du kein Konto anlegen.",
    "error.invitationInvalid":
      "Diese Einladung ist unbekannt, abgelaufen oder schon benutzt.",
    "error.accountDisabled": "Dieses Konto ist gesperrt.",
    "error.accountDeactivated": "Dieses Konto ist deaktiviert.",
    "error.userDeactivated": "Dieses Konto ist deaktiviert.",
    "error.peerDeleted": "Dieses Konto wurde gelöscht.",
    "error.serverBlocked": "Dieser Server wurde vom Betreiber gesperrt.",
    "error.oidcUnavailable":
      "Der Anbieter antwortet nicht. Versuche es später.",
    "error.oidcEmailUnverified":
      "Dein Anbieter hat deine E-Mail-Adresse nicht bestätigt.",
    "error.oidcAccountUnverified": "Melde dich zuerst mit deinem Passwort an.",
    "error.identityTaken": "Gehört schon zu einem anderen Gelabber-Konto.",
    "error.passwordRequired": "Lege zuerst ein Passwort fest.",
    "error.twoFactorOn": "Die Authenticator-App ist schon eingerichtet.",
    "error.passkeyRejected": "Dieser Passkey gehört zu keinem Konto.",
    "error.lastSignInMethod": "Lege zuerst ein Passwort fest.",
    "error.passkeyLimit": "Du hast schon 20 Passkeys. Entferne zuerst einen.",
    "error.reauthRequired": "Melde dich zur Bestätigung noch einmal an.",
    "error.oidcWrongOrigin": "Öffne Gelabber unter seiner richtigen Adresse.",
    "error.sessionChanged": "Hier ist jetzt ein anderes Konto angemeldet.",
    "error.joinRequestRequired":
      "Diesem Server trittst du nur auf Anfrage bei.",
    "error.joinRequestDeclined":
      "Nicht angenommen. Frag in ein paar Tagen wieder.",
    "error.joinRequestsFull": "Zu viele offene Anfragen. Versuche es später.",
    "error.alreadyMember": "Du bist schon Mitglied dieses Servers.",
    "error.joinRequestDeclinedUntil":
      "Nicht angenommen. Du kannst ab dem {date} wieder anfragen.",
    "error.ownsServers": "Übergib oder lösche zuerst deine Server.",
    "error.exportPending": "Dein Export wird schon erstellt.",
    "error.dmNotAllowed": "Schick zuerst eine Freundschaftsanfrage.",
    "error.messageRequestPending":
      "Nimm die Nachrichtenanfrage an, um zu antworten.",
    "error.messageRequestLimit": "Warte, bis die Anfrage angenommen ist.",
    "error.alreadyFriends": "Ihr seid schon befreundet.",
    "error.friendRequestDeclined":
      "Eine neue Freundschaftsanfrage geht erst später wieder.",
    "error.friendRequestDeclinedIn":
      "Eine neue Freundschaftsanfrage geht {when} wieder.",
    "error.friendRequestDeclinedFrom":
      "Eine neue Freundschaftsanfrage geht ab {time} wieder.",
    "error.usernameChangeLimit": "Nur zweimal in 7 Tagen änderbar.",
    "error.usernameChangeLimitUntil":
      "Nur zweimal in 7 Tagen änderbar. Wieder möglich {when}.",
    "error.friendRequestsFull": "Zu viele offene Freundschaftsanfragen.",
    "error.blocked": "Du hast diese Person blockiert.",
    "error.dmClosed":
      "Du kannst in dieser Unterhaltung keine Nachrichten senden.",
    "error.blocksFull": "Du blockierst schon so viele Leute wie möglich.",
    "error.gifFavouritesFull":
      "Du hast schon 100 GIF-Favoriten. Entferne zuerst einen.",
    "error.accountsFull": "Hier sind schon 5 Konten angemeldet.",
    "error.roleHierarchy": "Geht nur unter deiner höchsten Rolle.",
    "error.permissionNotHeld": "Du kannst nur deine eigenen Rechte vergeben.",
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
    "error.dmsPaused": "Neue Direktnachrichten sind gerade pausiert.",
    "error.groupFull": "Eine Gruppe hat höchstens zehn Mitglieder.",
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
    "fieldLabel.avatarUrl": "Adresse des Profilbilds",
    "fieldLabel.bio": "Über mich",
    "fieldLabel.pronouns": "Pronomen",
    "fieldLabel.statusText": "Statustext",
    "fieldLabel.statusEmoji": "Status-Emoji",
    "fieldLabel.statusUntil": "Ende des Status",
    "fieldLabel.accentColor": "Akzentfarbe",
    "fieldLabel.bannerColor": "Bannerfarbe",
    "fieldLabel.bannerUrl": "Banner",
    "fieldLabel.avatarDecoration": "Bildrahmen",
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
    "fieldError.fileTooLargeForServer": "Die Datei ist größer als erlaubt.",
    "fieldError.tooManyFiles": "Höchstens 10 Dateien pro Nachricht.",
    "fieldError.tooManyPixels": "Bild zu groß, höchstens 64 Megapixel.",
    "fieldError.tooLong": "{label}: zu lang.",
    "fieldError.tooLarge": "Alle Dateien zusammen sind zu groß (max. {max}).",
    "fieldError.tooLargeForServer":
      "Alle Dateien zusammen sind größer als erlaubt.",
    "fieldError.mismatch": "Dateiinhalt und Dateityp passen nicht zusammen.",
    "fieldError.taken": "Mit dieser E-Mail-Adresse gibt es schon ein Konto.",
    "fieldError.wrong": "Das Passwort stimmt nicht.",
    // A two-factor code (GEL-258).
    "fieldError.codeWrong": "Der Code stimmt nicht.",
    "fieldError.deviceCodeInvalid":
      "Ein Code hat 8 Zeichen, zum Beispiel ABCD-2345.",
    "fieldError.deviceCodeWrong": "Dieser Code ist falsch oder abgelaufen.",
    "fieldError.codeUsed": "Code schon benutzt. Warte auf den nächsten.",
    "fieldError.rulesOutdated":
      "Die Regeln sind neu. Akzeptiere sie noch einmal.",
    "fieldError.stale": "Bild woanders geändert. Öffne die Seite neu.",
    "fieldError.exclusive": "Ein GIF wird ohne Dateien gesendet.",
    "fieldError.unavailable": "GIFs sind hier nicht eingerichtet.",
    "fieldError.notEditable": "Ein GIF lässt sich nicht bearbeiten.",
    "fieldError.self": "Das bist du selbst.",
    "fieldError.notMember":
      "Nur ein Mitglied, das sich anmelden kann, kann den Server übernehmen.",
    "fieldError.requestLink":
      "Noch keine Links, bis die Anfrage angenommen ist.",
    "fieldError.requestMention":
      "In einer Nachrichtenanfrage gehen keine Erwähnungen.",
    "fieldError.requestTextOnly": "In einer Nachrichtenanfrage geht nur Text.",
    "fieldError.friendCodeInvalid":
      "Ein Freundescode hat acht Zeichen, etwa K7QX-M2PD.",
    "fieldError.credentialInvalid":
      "Passkey nicht angenommen. Versuche es noch einmal.",
    "fieldError.friendCodeUnknown": "Diesen Freundescode gibt es nicht.",
    "fieldError.emailInvalid": "Das sieht nicht wie eine E-Mail-Adresse aus.",
    "fieldError.emailUnchanged": "Das ist schon deine E-Mail-Adresse.",
    "fieldError.avatarUrlInvalid":
      "Gib eine vollständige Adresse mit https:// ein.",
    "fieldError.colorInvalid": "Zum Beispiel #e3a13c.",
    "fieldError.bioInvalid": "Nur Text und Zeilenumbrüche.",
    "fieldError.lineInvalid": "Nur eine Zeile Text.",
    "fieldError.contentTypeInvalid": "Dieser Dateityp ist nicht erlaubt.",
    "fieldError.invalid": "{label}: ungültige Angabe.",
    // Fields no form shows: what failed, not the field (GEL-216).
    "fieldError.list": "Liste nicht geladen.",
    "fieldError.person": "Diese Person wurde nicht gefunden.",
    "fieldError.request": "Die Anfrage war ungültig.",
    "fieldError.roleNameTaken": "Diesen Namen hat schon eine Rolle.",
    "fieldError.usernameRequired": "Gib einen Benutzernamen ein.",
    "fieldError.usernameTooShort": "Mindestens 2 Zeichen.",
    "fieldError.usernameTooLong": "Höchstens 32 Zeichen.",
    "fieldError.usernameInvalid": "Nur a–z, 0–9, _ und einzelne Punkte.",
    "fieldError.usernameTaken": "Dieser Benutzername ist vergeben.",
    "fieldError.usernameUnknown":
      "Niemand hat diesen Benutzernamen oder Freundescode.",
    "fieldError.tooManyRoles": "Ein Server hat höchstens 50 Rollen.",
    "fieldError.templateTooMany": "Zu viele Kanäle, höchstens 500.",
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
      "Eine Rolle wurde gelöscht. Prüfe die Auswahl.",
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
      "Auf „(Operator)“ enden nur Namen der Betreiber.",

    // A rate limit with a known wait (auth/useFormErrors.ts).
    "form.rateLimitedMinutes": {
      one: "Zu viele Versuche. Warte {count} Minute.",
      other: "Zu viele Versuche. Warte {count} Minuten.",
    },
    "form.rateLimited": {
      one: "Zu viele Versuche. Warte {count} Sekunde.",
      other: "Zu viele Versuche. Warte {count} Sekunden.",
    },

    // auth/avatarImage.ts
    "avatarImage.tooLarge": "Das Bild ist zu groß (höchstens 20 MB).",
    "avatarImage.unreadable":
      "Dieses Bild kann der Browser nicht lesen. PNG, JPEG, WebP oder GIF gehen.",

    // auth/session.ts: problems the session notice shows.
    "session.checkFailed": "Anmeldung nicht geprüft. Prüfe deine Verbindung.",
    "session.logoutUnconfirmed":
      "Abmelden nicht bestätigt. Versuche es noch einmal.",

    // The auth frame.
    "layout.inviteBanner": "Melde dich an, um beizutreten.",

    // The legal pages' links under the card (public/pages.ts).
    "legal.label": "Rechtliches",
    "legal.imprint": "Impressum",
    "legal.privacy": "Datenschutz",
    "legal.terms": "Nutzungsbedingungen",

    // Shared by the auth pages.
    "page.passwordHint": "Mindestens {min} Zeichen.",
    "page.sending": "Wird gesendet …",
    "page.newLinkSent": "Neuer Link gesendet.",
    "page.resendIn": "Erneut senden ({seconds} s)",
    "page.resendLink": "Link erneut senden",
    "page.checkInbox": "Postfach prüfen",
    "page.noMail": "Keine E-Mail? Schau im Spam-Ordner nach.",
    "page.otherAddress": "Andere Adresse verwenden",
    "page.toSignIn": "Zur Anmeldung",
    "page.backToSignIn": "Zurück zur Anmeldung",
    "page.forgotPassword": "Passwort vergessen?",
    "page.linkExpired": "Link abgelaufen",
    "page.linkUsed": "Dieser Link ist abgelaufen oder wurde schon benutzt.",

    // /login
    "login.sessionExpired": "Sitzung abgelaufen. Melde dich noch einmal an.",
    "login.signedOut": "Du wurdest abgemeldet. Melde dich noch einmal an.",
    "login.passwordChanged": "Passwort geändert. Melde dich noch einmal an.",
    "login.accountDisabled": "Dein Konto wurde vom Betreiber gesperrt.",
    // Also another tab's or device's deletion, which may still wait (GEL-291).
    "login.accountDeleted":
      "Dein Konto wird gelöscht. Anmelden stellt es wieder her.",
    "notice.deactivated": "Konto deaktiviert. Anmelden stellt es wieder her.",
    "notice.deletionScheduled":
      "Dein Konto wird am {date} gelöscht. Anmelden stellt es wieder her.",
    // The dialog after a sign-in of a deactivated account (GEL-287), or of
    // one whose deletion waits (GEL-291).
    "restore.title": "Dein Konto ist deaktiviert",
    "restore.lead": "Danach ist alles wie vorher.",
    "restore.deletionTitle": "Dein Konto wird gelöscht",
    "restore.deletionLead": "Am {date} wird es endgültig gelöscht.",
    "restore.submit": "Konto wiederherstellen",
    "restore.cancel": "Abbrechen",
    "login.title": "Anmelden",
    "login.noAccount": "Noch kein Konto?",
    "login.register": "Konto anlegen",
    "login.submit": "Anmelden",
    "login.submitting": "Anmelden …",
    // Passkeys (GEL-262), on /login and the code step.
    "passkey.signIn": "Mit Passkey anmelden",
    "passkey.waiting": "Warte auf den Passkey …",
    "passkey.cancelled": "Anmeldung abgebrochen.",
    // Signing in by approving this device on another one (GEL-266).
    "deviceSignIn.open": "Mit anderem Gerät anmelden",
    "deviceSignIn.lead":
      "Auf einem angemeldeten Gerät: Einstellungen › Anmeldung & Sicherheit › Geräte",
    "deviceSignIn.qr": "QR-Code zum Anmelden dieses Geräts",
    "deviceSignIn.renews": "Läuft der Code ab, erscheint von selbst ein neuer.",
    "deviceSignIn.loading": "Code wird geholt …",
    "deviceSignIn.stopped": "Der Code ist abgelaufen.",
    "deviceSignIn.again": "Neuen Code anzeigen",
    "login.approveDevice": "Melde dich hier zuerst an.",
    // An address that was never confirmed (GEL-40), with account mail on.
    "login.oidcAccountUnverified":
      "Bestätige zuerst die E-Mail-Adresse deines Kontos.",
    "confirmHelp.providerLead": "Wir schicken dir einen Bestätigungslink.",
    "confirmHelp.send": "Bestätigungslink senden",
    "confirmHelp.sent": "Falls das Konto existiert, ist ein Link unterwegs.",

    // /register and the mail it sends
    "register.title": "Konto anlegen",
    "register.haveAccount": "Schon ein Konto?",
    "register.signIn": "Anmelden",
    "register.submit": "Konto anlegen",
    "register.nameTitle": "Wie heißt du?",
    "register.submitting": "Konto wird angelegt …",
    "register.mailSent":
      "Bestätigungslink an <b>{email}</b> gesendet. Er gilt 24 Stunden.",
    "register.thenInvite": "Danach geht es weiter zur Einladung.",
    "register.confirmed": "Ich habe bestätigt",
    "register.notConfirmed": "Nicht bestätigt. Öffne den Link in der E-Mail.",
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
    "forgot.submit": "Link schicken",
    "forgot.contact": "Kontakt zum Betreiber",
    "forgot.noMail": "Bitte deinen Betreiber, das Passwort zurückzusetzen.",
    "forgot.mailSent":
      "Falls es das Konto gibt, ist ein Link unterwegs. Er gilt eine Stunde.",

    // /reset-password
    "reset.title": "Neues Passwort",
    "reset.lead": "Alle anderen Geräte werden abgemeldet.",
    "reset.passwordLabel": "Neues Passwort",
    "reset.submit": "Passwort speichern",
    "reset.submitting": "Wird gespeichert …",
    "reset.done": "Passwort geändert. Andere Geräte sind abgemeldet.",
    "reset.providersRemoved":
      "Verbinde deinen Anbieter unter Anmeldung & Sicherheit neu.",
    "reset.toSecurity": "Anmeldung & Sicherheit öffnen",
    "reset.requestNew": "Neuen Link anfordern",

    // /verify-email
    "verify.title": "E-Mail-Adresse bestätigen",
    "verify.lead": "Gib zur Bestätigung dein Passwort ein.",
    "verify.submit": "Bestätigen",
    "verify.submitting": "Wird bestätigt …",
    "verify.done": "E-Mail-Adresse bestätigt.",
    "verify.signInForNew": "Melde dich an, um einen neuen zu erhalten.",

    // /confirm-email (GEL-273)
    "confirmEmail.title": "Neue E-Mail-Adresse bestätigen",
    "confirmEmail.confirming": "Wird bestätigt …",
    "confirmEmail.doneTitle": "E-Mail-Adresse geändert",
    "confirmEmail.done": "Deine E-Mail-Adresse ist jetzt <b>{email}</b>.",
    "confirmEmail.doneHint": "Deine Geräte bleiben angemeldet.",
    "confirmEmail.takenTitle": "Adresse schon vergeben",
    "confirmEmail.taken":
      "Diese Adresse gehört zu einem anderen Konto. Deine bisherige bleibt.",
    "confirmEmail.askAgain":
      "Ändere sie noch einmal unter Einstellungen › Anmeldung & Sicherheit.",
    "confirmEmail.failedTitle": "Nicht bestätigt",

    // /invite/$code
    "invite.loadFailed": "Einladung nicht geladen",
    // The server pauses joins (GEL-157); "Erneut versuchen" stays.
    "invite.joinsPausedTitle": "Beitritt gerade pausiert",
    // Signed out (GEL-123): the two ways to join, and the one line for
    // every link that does not work.
    "invite.createAccount": "Konto anlegen und beitreten",
    // The link leads to a request to join (GEL-153), signed out and in.
    "invite.createAccountToRequest": "Konto anlegen und Beitritt anfragen",
    "invite.needsApproval": "Der Beitritt braucht eine Freigabe.",
    "invite.requested": "Deine Anfrage wartet auf eine Antwort.",
    "invite.signIn": "Anmelden",
    "invite.deadSignedOut": "Dieser Link gilt nicht mehr.",
    "invite.toServers": "Zu deinen Servern",
    "invite.toServer": "Zum Server",
    "invite.join": "Beitreten",
    "invite.joining": "Beitreten …",
    "invite.openInDesktopApp": "In der Desktop-App öffnen",
    "invite.members": { one: "{count} Mitglied", other: "{count} Mitglieder" },
    "invite.invitedTo": "Einladung zu",
    "invite.bannedTitle": "Kein Zutritt",
    // Under "Kein Zutritt": why, if given, and who can lift it (GEL-118).
    "invite.bannedReason": "Grund: {reason}",
    "invite.bannedLift": "Nur Moderatoren können dich entsperren.",
    // An operator measure as the person it hits reads it (GEL-176).
    "measure.reason": "Grund: {reason}",
    "measure.until": "Bis {date}",
    "measure.contact": "Wende dich an den Betreiber: <link>{contact}</link>",
    "measure.contactImprint":
      "Wende dich an den Betreiber: <link>Impressum</link>",
    "measure.review": "Einspruch: Antworte auf die E-Mail dazu.",
    "invite.deadTitle": "Einladung nicht nutzbar",
    "invite.notFound": "Dieser Link gilt nicht mehr.",
    "invite.askForNew": "Frag nach einem neuen Link.",

    // Unknown paths and pages that throw
    "notFound.title": "Seite nicht gefunden",
    "notFound.home": "Zur Startseite",
    "routeError.title": "Etwas ist schiefgelaufen",
    "routeError.body": "Seite nicht geladen.",
    "routeError.bodyInCall":
      "Seite nicht geladen. Neu laden beendet deinen Anruf.",
    "routeError.reload": "Seite neu laden",

    // Sign-in through a provider (components/ProviderButton.tsx) and the
    // `?oidc_error=` it can come back with (auth/rules.ts).
    "oidc.signInWith": "Mit {provider} anmelden",
    // Google's own German wording for its "Sign in with Google" button.
    "oidc.signInWithGoogle": "Über Google anmelden",
    "oidc.signUpWith": "Konto mit {provider} anlegen",
    "oidc.signUpWithGoogle": "Über Google registrieren",
    "oidc.redirecting": "Weiter zu {provider} …",
    "oidc.or": "oder",
    "oidc.error.cancelled": "Anmeldung abgebrochen.",
    "oidc.error.expired": "Anmeldung abgelaufen. Versuche es noch einmal.",
    "oidc.error.failed": "Nicht angemeldet. Versuche es noch einmal.",

    // /sign-in/code: an account with two-factor sign-in (GEL-258)
    "signInCode.title": "Code eingeben",
    "signInCode.lead": "Code aus deiner Authenticator-App",
    "signInCode.hint": "Ohne die App geht auch ein Wiederherstellungscode.",
    "signInCode.passkey": "Stattdessen Passkey verwenden",
    "signInCode.expired": "Zeit abgelaufen. Melde dich noch einmal an.",

    // /passkey-sign-in: the desktop app's passkey sign-in (GEL-262)
    "passkeyDesktop.title": "Bei der Gelabber-App anmelden",
    "passkeyDesktop.lead": "Danach geht es in der App weiter.",
    "passkeyDesktop.leaving": "Weiter zur App …",
    "passkeyDesktop.unsupported":
      "Dieser Browser kann keine Passkeys. Öffne den Link in einem anderen.",
    "passkeyDesktop.badLink":
      "Link unvollständig. Melde dich in der App noch einmal an.",

    // /sign-in/name: a first sign-in through a provider picks its name
    "signInName.title": "Name wählen",
    "signInName.lead": "So sehen dich andere.",
    "signInName.signedInAs": "Angemeldet mit {provider} als <b>{email}</b>",
    "signInName.submit": "Konto anlegen",
    "signInName.submitting": "Konto wird angelegt …",
    "signInName.expiredTitle": "Anmeldung abgelaufen",
    "signInName.expired": "Melde dich noch einmal an.",

    // Asked once when an account's username was generated (GEL-269)
    "usernamePrompt.title": "Wähle deinen Benutzernamen",
    "usernamePrompt.text": "So finden dich andere.",
    "usernamePrompt.keep": "@{username} behalten",
    "usernamePrompt.saving": "Speichern …",
  },
  {
    "error.invalidCredentials": "Wrong email or password.",
    "error.themeConflict": "Changed on another device.",
    "error.emailTaken": "An account with this email address already exists.",
    "error.emailUnverified": "Confirm your email address first. New link sent.",
    "error.tokenInvalid": "This link has expired or has already been used.",
    "error.unauthenticated": "Sign in again.",
    "error.csrfInvalid": "Try again.",
    "error.insecureTransport": "Open Gelabber with https://.",
    "error.forbidden": "You don’t have the permission for this.",
    "error.notFound": "This no longer exists.",
    "error.inviteInvalid": "This invite has expired or been used up.",
    "error.templateInvalid": "This template link does not work.",
    "error.banned": "You are banned from this server.",
    "error.rateLimited": "Too many requests. Wait a moment.",
    "error.quotaExceeded": "Daily limit for files reached.",
    "error.upstreamUnavailable":
      "GIFs aren’t working right now. Try again later.",
    "error.upstreamQuota": "GIFs aren’t working right now. Try again later.",
    "error.validationFailed": "Check the marked fields.",
    "error.timeout": "Gelabber isn’t responding.",
    "error.network": "No connection to Gelabber.",
    "error.internal": "Something went wrong.",
    "error.server": "Something went wrong. Reference: {reference}",
    "error.copyReference": "Copy reference",
    "error.malformedAnswer":
      "The answer was incomplete. It may have worked anyway.",
    "error.invitationRequired":
      "You can’t create an account without an invitation.",
    "error.invitationInvalid":
      "This invitation is unknown, expired or already used.",
    "error.accountDisabled": "This account has been disabled.",
    "error.accountDeactivated": "This account is deactivated.",
    "error.userDeactivated": "This account is deactivated.",
    "error.peerDeleted": "This account was deleted.",
    "error.serverBlocked": "This server has been blocked by the operator.",
    "error.oidcUnavailable": "The provider isn’t responding. Try again later.",
    "error.oidcEmailUnverified":
      "Your provider has not confirmed your email address.",
    "error.oidcAccountUnverified": "Sign in with your password first.",
    "error.identityTaken": "Already belongs to another Gelabber account.",
    "error.passwordRequired": "Set a password first.",
    "error.twoFactorOn": "The authenticator app is already set up.",
    "error.passkeyRejected": "This passkey belongs to no account.",
    "error.lastSignInMethod": "Set a password first.",
    "error.passkeyLimit": "You already have 20 passkeys. Remove one first.",
    "error.reauthRequired": "Sign in again to confirm.",
    "error.oidcWrongOrigin": "Open Gelabber at its proper address.",
    "error.sessionChanged": "Another account is signed in here now.",
    "error.joinRequestRequired": "This server can only be joined by request.",
    "error.joinRequestDeclined": "Not accepted. Ask again in a few days.",
    "error.joinRequestsFull": "Too many open requests. Try again later.",
    "error.alreadyMember": "You are already a member of this server.",
    "error.joinRequestDeclinedUntil":
      "Not accepted. You can ask again from {date}.",
    "error.ownsServers": "Transfer or delete your servers first.",
    "error.exportPending": "Your export is already being prepared.",
    "error.dmNotAllowed": "Send a friend request first.",
    "error.messageRequestPending": "Accept the message request to reply.",
    "error.messageRequestLimit": "Wait until the request is accepted.",
    "error.alreadyFriends": "You are already friends.",
    "error.friendRequestDeclined": "You can send a new friend request later.",
    "error.friendRequestDeclinedIn":
      "You can send a new friend request {when}.",
    "error.friendRequestDeclinedFrom":
      "You can send a new friend request from {time}.",
    "error.usernameChangeLimit": "Can change only twice in 7 days.",
    "error.usernameChangeLimitUntil":
      "Can change only twice in 7 days. Possible again {when}.",
    "error.friendRequestsFull": "Too many open friend requests.",
    "error.blocked": "You have blocked this person.",
    "error.dmClosed": "You can’t send messages in this conversation.",
    "error.blocksFull": "You already block as many people as you can.",
    "error.gifFavouritesFull":
      "You already have 100 favourite GIFs. Remove one first.",
    "error.accountsFull": "Five accounts are already signed in here.",
    "error.roleHierarchy": "Only works below your highest role.",
    "error.permissionNotHeld": "You can only grant permissions you have.",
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
    "error.timedOut": "You are timed out on this server.",
    "error.waitingPeriod": "You can write in this server soon.",
    "error.channelFull": "This channel is full.",
    "error.joinsPaused": "This server is not accepting new members right now.",
    "error.dmsPaused": "New direct messages are paused right now.",
    "error.groupFull": "A group has ten members at most.",
    "error.groupMemberRefused": "This person can’t be added.",
    "error.callUnavailable": "The call isn’t possible right now.",
    "error.callOver": "The call is already over.",

    "fieldLabel.email": "Email address",
    "fieldLabel.password": "Password",
    "fieldLabel.code": "Code",
    "fieldLabel.currentPassword": "Current password",
    "fieldLabel.name": "Name",
    "fieldLabel.username": "Username",
    "fieldLabel.avatarUrl": "Profile picture address",
    "fieldLabel.bio": "About me",
    "fieldLabel.pronouns": "Pronouns",
    "fieldLabel.statusText": "Status text",
    "fieldLabel.statusEmoji": "Status emoji",
    "fieldLabel.statusUntil": "Status end",
    "fieldLabel.accentColor": "Accent colour",
    "fieldLabel.bannerColor": "Banner colour",
    "fieldLabel.bannerUrl": "Banner",
    "fieldLabel.avatarDecoration": "Picture frame",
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
    "fieldError.tooManyPixels": "Image too large, 64 megapixels at most.",
    "fieldError.tooLong": "{label}: too long.",
    "fieldError.tooLarge": "All files together are too large (max. {max}).",
    "fieldError.tooLargeForServer":
      "All files together are larger than this server allows.",
    "fieldError.mismatch": "The file’s content and type don’t match.",
    "fieldError.taken": "An account with this email address already exists.",
    "fieldError.wrong": "The password is wrong.",
    "fieldError.codeWrong": "The code is wrong.",
    "fieldError.deviceCodeInvalid":
      "A code has 8 characters, for example ABCD-2345.",
    "fieldError.deviceCodeWrong": "This code is wrong or has expired.",
    "fieldError.codeUsed": "Code already used. Wait for the next one.",
    "fieldError.rulesOutdated": "The rules have changed. Accept them again.",
    "fieldError.stale": "Image changed elsewhere. Open the page again.",
    "fieldError.exclusive": "A GIF is sent without files.",
    "fieldError.unavailable": "GIFs aren’t set up on this server.",
    "fieldError.notEditable": "A GIF can’t be edited.",
    "fieldError.self": "That is you.",
    "fieldError.notMember":
      "Only a member who can sign in can take the server over.",
    "fieldError.requestLink": "No links until the request is accepted.",
    "fieldError.requestMention": "Mentions can’t go in a message request.",
    "fieldError.requestTextOnly": "A message request takes text only.",
    "fieldError.friendCodeInvalid":
      "A friend code has eight characters, like K7QX-M2PD.",
    "fieldError.credentialInvalid": "Passkey not accepted. Try again.",
    "fieldError.friendCodeUnknown": "This friend code doesn’t exist.",
    "fieldError.emailInvalid": "That doesn’t look like an email address.",
    "fieldError.emailUnchanged": "That is already your email address.",
    "fieldError.avatarUrlInvalid": "Enter a full address with https://.",
    "fieldError.colorInvalid": "For example #e3a13c.",
    "fieldError.bioInvalid": "Only text and line breaks.",
    "fieldError.lineInvalid": "Only one line of text.",
    "fieldError.contentTypeInvalid": "This file type isn’t allowed.",
    "fieldError.invalid": "{label}: not valid.",
    "fieldError.list": "List not loaded.",
    "fieldError.person": "Person not found.",
    "fieldError.request": "The request was not valid.",
    "fieldError.roleNameTaken": "A role already has this name.",
    "fieldError.usernameRequired": "Enter a username.",
    "fieldError.usernameTooShort": "At least 2 characters.",
    "fieldError.usernameTooLong": "At most 32 characters.",
    "fieldError.usernameInvalid": "Only a–z, 0–9, _ and single dots.",
    "fieldError.usernameTaken": "This username is taken.",
    "fieldError.usernameUnknown": "Nobody has this username or friend code.",
    "fieldError.tooManyRoles": "A server has at most 50 roles.",
    "fieldError.templateTooMany": "Too many channels, 500 at most.",
    "fieldError.templateInvalid": "This server can’t be saved as a template.",
    "fieldError.roleSelfAssignable":
      "Members can pick this role. Switch that off first to give it permissions.",
    "fieldError.roleHasPermissions":
      "Members can only pick roles without permissions.",
    "fieldError.pollAnswers": "A poll needs 2 to 10 answers.",
    "fieldError.pollEnded": "This poll has ended.",
    "fieldError.reactionLimit":
      "A message can have at most 20 different reactions.",
    "fieldError.roleIdsInvalid": "A role was deleted. Check the selection.",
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
    "fieldError.nameReserved": "Only operators’ names end in “(Operator)”.",
    "form.rateLimitedMinutes": {
      one: "Too many attempts. Wait {count} minute.",
      other: "Too many attempts. Wait {count} minutes.",
    },
    "form.rateLimited": {
      one: "Too many attempts. Wait {count} second.",
      other: "Too many attempts. Wait {count} seconds.",
    },

    "avatarImage.tooLarge": "The image is too large (at most 20 MB).",
    "avatarImage.unreadable":
      "The browser can’t read this image. PNG, JPEG, WebP or GIF work.",
    "session.checkFailed": "Sign-in not checked. Check your connection.",
    "session.logoutUnconfirmed": "Sign-out not confirmed. Try again.",

    "layout.inviteBanner": "Sign in to join.",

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
    "page.noMail": "No email? Check your spam folder.",
    "page.otherAddress": "Use a different address",
    "page.toSignIn": "Go to sign-in",
    "page.backToSignIn": "Back to sign-in",
    "page.forgotPassword": "Forgot your password?",
    "page.linkExpired": "Link expired",
    "page.linkUsed": "This link has expired or has already been used.",

    "login.sessionExpired": "Session expired. Sign in again.",
    "login.signedOut": "You were signed out. Sign in again.",
    "login.passwordChanged": "Password changed. Sign in again.",
    "login.accountDisabled": "The operator has disabled your account.",
    "login.accountDeleted":
      "Your account is being deleted. Signing in restores it.",
    "notice.deactivated": "Account deactivated. Signing in restores it.",
    "notice.deletionScheduled":
      "Your account will be deleted on {date}. Signing in restores it.",
    "restore.title": "Your account is deactivated",
    "restore.lead": "Everything will be as before.",
    "restore.deletionTitle": "Your account is scheduled for deletion",
    "restore.deletionLead": "It will be deleted for good on {date}.",
    "restore.submit": "Restore account",
    "restore.cancel": "Cancel",
    "login.title": "Sign in",
    "login.noAccount": "No account yet?",
    "login.register": "Create account",
    "login.submit": "Sign in",
    "login.submitting": "Signing in…",
    "passkey.signIn": "Sign in with a passkey",
    "passkey.waiting": "Waiting for the passkey…",
    "passkey.cancelled": "Sign-in cancelled.",
    "deviceSignIn.open": "Sign in with another device",
    "deviceSignIn.lead":
      "On a signed-in device: Settings › Sign-in & security › Devices",
    "deviceSignIn.qr": "QR code to sign in this device",
    "deviceSignIn.renews":
      "A new code appears automatically when this one expires.",
    "deviceSignIn.loading": "Getting a code…",
    "deviceSignIn.stopped": "The code has expired.",
    "deviceSignIn.again": "Show a new code",
    "login.approveDevice": "Sign in here first.",
    "login.oidcAccountUnverified":
      "Confirm your account’s email address first.",
    "confirmHelp.providerLead": "We’ll send you a confirmation link.",
    "confirmHelp.send": "Send confirmation link",
    "confirmHelp.sent": "If the account exists, a link is on its way.",

    "register.title": "Create account",
    "register.haveAccount": "Already have an account?",
    "register.signIn": "Sign in",
    "register.submit": "Create account",
    "register.nameTitle": "What’s your name?",
    "register.submitting": "Creating account…",
    "register.mailSent":
      "Confirmation link sent to <b>{email}</b>. It is valid for 24 hours.",
    "register.thenInvite": "After that, you’ll continue to the invite.",
    "register.confirmed": "I’ve confirmed it",
    "register.notConfirmed": "Not confirmed. Open the link in the email.",
    "consent.termsAndPrivacy":
      "By creating an account you accept the <terms>Terms</terms> and the <privacy>Privacy policy</privacy>",
    "consent.terms":
      "By creating an account you accept the <terms>Terms</terms>",
    "consent.privacy":
      "By creating an account you accept the <privacy>Privacy policy</privacy>",
    "consent.age": "I am at least {age} years old",
    "register.invitationOnly": "Gelabber is open by invitation only for now.",

    "forgot.title": "Forgot password",
    "forgot.submit": "Send link",
    "forgot.contact": "Contact the operator",
    "forgot.noMail": "Ask your operator to reset the password.",
    "forgot.mailSent":
      "If the account exists, a link is on its way. It is valid for one hour.",

    "reset.title": "New password",
    "reset.lead": "All other devices are signed out.",
    "reset.passwordLabel": "New password",
    "reset.submit": "Save password",
    "reset.submitting": "Saving…",
    "reset.done": "Password changed. Other devices are signed out.",
    "reset.providersRemoved":
      "Connect your provider again under Sign-in & security.",
    "reset.toSecurity": "Open Sign-in & security",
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
    "confirmEmail.doneHint": "Your devices stay signed in.",
    "confirmEmail.takenTitle": "Address already taken",
    "confirmEmail.taken":
      "This address belongs to another account. Your current one stays.",
    "confirmEmail.askAgain":
      "Change it again under Settings › Sign-in & security.",
    "confirmEmail.failedTitle": "Not confirmed",

    "invite.loadFailed": "Invite not loaded",
    "invite.joinsPausedTitle": "Joining is paused",
    "invite.createAccount": "Create account to join",
    "invite.createAccountToRequest": "Create account to request to join",
    "invite.needsApproval": "Joining needs approval.",
    "invite.requested": "Your request is waiting for an answer.",
    "invite.signIn": "Sign in",
    "invite.deadSignedOut": "This link is no longer valid.",
    "invite.toServers": "Go to your servers",
    "invite.toServer": "Go to server",
    "invite.join": "Join",
    "invite.joining": "Joining…",
    "invite.openInDesktopApp": "Open in the desktop app",
    "invite.members": { one: "{count} member", other: "{count} members" },
    "invite.invitedTo": "Invitation to",
    "invite.bannedTitle": "No entry",
    "invite.bannedReason": "Reason: {reason}",
    "invite.bannedLift": "Only moderators can lift the ban.",
    "measure.reason": "Reason: {reason}",
    "measure.until": "Until {date}",
    "measure.contact": "Contact the operator: <link>{contact}</link>",
    "measure.contactImprint": "Contact the operator: <link>Imprint</link>",
    "measure.review": "To appeal, reply to the email about it.",
    "invite.deadTitle": "Invite can’t be used",
    "invite.notFound": "This link is no longer valid.",
    "invite.askForNew": "Ask for a new link.",

    "notFound.title": "Page not found",
    "notFound.home": "Go to the start page",
    "routeError.title": "Something went wrong",
    "routeError.body": "Page not loaded.",
    "routeError.bodyInCall": "Page not loaded. Reloading ends your call.",
    "routeError.reload": "Reload page",

    "oidc.signInWith": "Sign in with {provider}",
    "oidc.signInWithGoogle": "Sign in with Google",
    "oidc.signUpWith": "Create account with {provider}",
    "oidc.signUpWithGoogle": "Sign up with Google",
    "oidc.redirecting": "Continuing to {provider}…",
    "oidc.or": "or",
    "oidc.error.cancelled": "Sign-in cancelled.",
    "oidc.error.expired": "Sign-in expired. Try again.",
    "oidc.error.failed": "Not signed in. Try again.",

    "signInCode.title": "Enter code",
    "signInCode.lead": "Code from your authenticator app",
    "signInCode.hint": "Without the app, a recovery code works too.",
    "signInCode.passkey": "Use a passkey instead",
    "signInCode.expired": "Time is up. Sign in again.",

    "passkeyDesktop.title": "Sign in to the Gelabber app",
    "passkeyDesktop.lead": "Then carry on in the app.",
    "passkeyDesktop.leaving": "Continuing to the app…",
    "passkeyDesktop.unsupported":
      "This browser can’t use passkeys. Open the link in another one.",
    "passkeyDesktop.badLink": "Link incomplete. Sign in from the app again.",

    "signInName.title": "Choose your name",
    "signInName.lead": "This is how others see you.",
    "signInName.signedInAs": "Signed in with {provider} as <b>{email}</b>",
    "signInName.submit": "Create account",
    "signInName.submitting": "Creating account…",
    "signInName.expiredTitle": "Sign-in expired",
    "signInName.expired": "Sign in again.",

    "usernamePrompt.title": "Pick your username",
    "usernamePrompt.text": "This is how others find you.",
    "usernamePrompt.keep": "Keep @{username}",
    "usernamePrompt.saving": "Saving…",
  },
);
