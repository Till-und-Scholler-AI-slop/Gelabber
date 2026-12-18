import { defineCatalog } from "../catalog.ts";

// Einstellungen → Sicherheit, from the account package (v0.10, #519): the
// signed-in devices, the data export and deleting the account. The section
// Anmeldung keeps its `settings` keys.
export const account = defineCatalog(
  "account",
  {
    "devices.title": "Angemeldete Geräte",
    "devices.loadFailed": "Deine Geräte konnten nicht geladen werden.",
    "devices.current": "Dieses Gerät",
    "devices.new": "Neu",
    "devices.desktop": "{app} für {os}",
    "devices.browserOn": "{browser} unter {os}",
    "devices.browser": "Browser",
    "devices.unknown": "Unbekanntes Gerät",
    "devices.signedIn": "Angemeldet am {date}",
    "devices.lastActive": "Zuletzt aktiv: {when}",
    "devices.lastActive.now": "gerade eben",
    "devices.lastActive.today": "heute",
    "devices.lastActive.yesterday": "gestern",
    "devices.lastActive.daysAgo": {
      one: "vor {count} Tag",
      other: "vor {count} Tagen",
    },
    "devices.signOut": "Abmelden",
    "devices.signingOut": "Abmelden…",
    "devices.unknownHint":
      "Du erkennst ein Gerät nicht? Melde es ab und ändere dein Passwort.",
    "devices.others": "Alle anderen Geräte abmelden",
    "devices.others.hint": "Dieses Gerät bleibt angemeldet.",
    "devices.others.failed":
      "Die anderen Geräte sind noch angemeldet. Versuche es erneut.",
    "devices.one.title": "{device} abmelden?",
    "devices.one.failed": "Das Gerät ist noch angemeldet. Versuche es erneut.",
    "devices.confirm.password": "Bestätige mit deinem Passwort.",

    // Signing in a new device with the code it shows (GEL-266).
    "approve.title": "Gerät anmelden",
    "approve.hint": "Mit dem Code, den das neue Gerät zeigt.",
    "approve.lead": "Gib den Code ein, den das neue Gerät zeigt.",
    "approve.code": "Code",
    "approve.scan": "Mit der Kamera scannen",
    "approve.scanStop": "Scannen beenden",
    "approve.scanning": "Halte den QR-Code vor die Kamera.",
    "approve.camera": "Bild der Kamera",
    "approve.cameraFailed":
      "Die Kamera lässt sich nicht verwenden. Gib den Code ein.",
    "approve.lookup": "Weiter",
    "approve.lookingUp": "Wird gesucht…",
    "approve.device": "{device}, {when}",
    "approve.question": "Dieses Gerät anmelden?",
    "approve.warning":
      "Melde nur Geräte an, die du gerade selbst benutzt. Gib nie einen Code ein, den dir jemand geschickt hat.",
    "approve.submit": "Anmelden",
    "approve.submitting": "Anmelden…",
    "approve.passkey": "Passkey verwenden",
    "approve.passkeyWaiting": "Warte auf den Passkey…",
    "approve.passkeyCancelled":
      "Die Bestätigung mit dem Passkey wurde abgebrochen.",
    "approve.done": "Das Gerät ist angemeldet.",

    "data.title": "Kontodaten",
    "export.title": "Daten exportieren",
    "export.loadFailed":
      "Der Stand deines Exports konnte nicht geladen werden.",
    "export.hint.none": "Deine Nachrichten, Dateien und Kontodaten als Archiv.",
    "export.hint.mail": "Du bekommst eine E-Mail, sobald es bereitsteht.",
    "export.hint.noMail":
      "Du kannst es hier herunterladen, sobald es bereitsteht.",
    "export.hint.building": "Wird erstellt. Das kann eine Weile dauern.",
    "export.hint.ready": "Bereit bis {date}, {size}.",
    "export.hint.next":
      "Einen neuen Export kannst du ab {date}, {time} Uhr anfordern.",
    "export.hint.failed": "Etwas ist schiefgelaufen. Versuche es erneut.",
    "export.hint.tooLarge":
      "Das Archiv wäre größer als {size}. Lass deine Dateien weg und versuche es erneut.",
    "export.hint.tooLargeWithoutFiles":
      "Das Archiv wäre größer als {size}. Wähle weniger aus und versuche es erneut.",
    "export.request": "Export anfordern",
    "export.building": "Wird erstellt…",
    "export.download": "Herunterladen",
    "export.retry": "Erneut anfordern",
    "export.new": "Neuer Export",
    "export.tooSoon": "Einen neuen Export kannst du {when} anfordern.",
    "export.dialog.lead": "Wähle, was das Archiv enthält.",
    "export.dialog.replaces": "Das bisherige Archiv wird dabei gelöscht.",
    "export.part.account": "Konto und Profil",
    "export.part.messages": "Nachrichten",
    "export.part.files": "Gesendete Dateien",
    "export.part.servers": "Eigene Server",

    // Deactivating confirms with the texts of deleting (GEL-287).
    "deactivate.title": "Konto deaktivieren",
    "deactivate.hint":
      "Verbirgt dein Konto, bis du dich wieder anmeldest. Nachrichten und Mitgliedschaften bleiben.",
    "deactivate.owned.lead":
      "Dir gehören noch diese Server. Übergib sie an ein anderes Mitglied oder lösche sie, bevor du dein Konto deaktivierst.",
    "deactivate.confirm.title": "Konto deaktivieren?",
    "deactivate.confirm.lead":
      "Du wirst überall abgemeldet. Niemand kann dir schreiben oder dir eine Freundschaftsanfrage senden. Deine Nachrichten, Dateien und Mitgliedschaften bleiben. Melde dich wieder an, um dein Konto wiederherzustellen.",
    "deactivate.submit": "Deaktivieren",
    "deactivate.deactivating": "Deaktivieren…",

    "delete.title": "Konto löschen",
    "delete.hint":
      "Endgültig. Server, die dir gehören, übergibst oder löschst du vorher.",
    "delete.owned.lead":
      "Dir gehören noch diese Server. Übergib sie an ein anderes Mitglied oder lösche sie, bevor du dein Konto löschst.",
    "delete.owned.members": {
      one: "{count} Mitglied",
      other: "{count} Mitglieder",
    },
    "delete.owned.typeName": "Name des Servers zur Bestätigung",
    "delete.owned.nameWrong":
      "Der Name stimmt nicht mit dem des Servers überein.",
    "delete.confirm.title": "Konto endgültig löschen?",
    "delete.confirm.lead":
      "Wenn dein Konto gelöscht ist, verlässt du alle Server, und deine Freundschaften, Dateien und Reaktionen werden entfernt. Deine Nachrichten bleiben ohne deinen Namen oder werden gelöscht, je nachdem, was du unten wählst. Wer mit dir Direktnachrichten geschrieben hat, behält seine eigenen Nachrichten.",
    // GEL-291: the operator's grace period, or none.
    "delete.confirm.grace": {
      one: "Einen Tag lang, bis zum {date}, ist dein Konto nur deaktiviert und alles bleibt erhalten. Meldest du dich vorher an, stellst du es wieder her.",
      other:
        "{count} Tage lang, bis zum {date}, ist dein Konto nur deaktiviert und alles bleibt erhalten. Meldest du dich vorher an, stellst du es wieder her.",
    },
    "delete.confirm.now":
      "Dein Konto wird sofort gelöscht. Das lässt sich nicht rückgängig machen.",
    "delete.messages.legend": "Deine Nachrichten",
    "delete.messages.keep":
      "Meine Nachrichten für andere behalten, ohne meinen Namen",
    "delete.messages.delete": "Meine Nachrichten auch löschen",
    "delete.confirm.exportHint":
      "Exportiere deine Daten vorher, wenn du sie behalten willst.",
    "delete.password": "Passwort",
    "delete.email": "E-Mail-Adresse",
    "delete.emailHint":
      "Dein Konto hat kein Passwort. Gib zur Bestätigung seine E-Mail-Adresse ein.",
    "delete.emailWrong": "Das ist nicht die Adresse deines Kontos.",
    "delete.reauthLead":
      "Bestätige zuerst mit {provider}, dass du es bist. Danach geht dieser Dialog wieder auf.",
    "delete.deleting": "Löschen…",
  },
  {
    "devices.title": "Signed-in devices",
    "devices.loadFailed": "Your devices could not be loaded.",
    "devices.current": "This device",
    "devices.new": "New",
    "devices.desktop": "{app} for {os}",
    "devices.browserOn": "{browser} on {os}",
    "devices.browser": "Browser",
    "devices.unknown": "Unknown device",
    "devices.signedIn": "Signed in {date}",
    "devices.lastActive": "Last active: {when}",
    "devices.lastActive.now": "just now",
    "devices.lastActive.today": "today",
    "devices.lastActive.yesterday": "yesterday",
    "devices.lastActive.daysAgo": {
      one: "{count} day ago",
      other: "{count} days ago",
    },
    "devices.signOut": "Sign out",
    "devices.signingOut": "Signing out…",
    "devices.unknownHint":
      "Don't recognise a device? Sign it out and change your password.",
    "devices.others": "Sign out all other devices",
    "devices.others.hint": "This device stays signed in.",
    "devices.others.failed":
      "The other devices are still signed in. Try again.",
    "devices.one.title": "Sign out {device}?",
    "devices.one.failed": "The device is still signed in. Try again.",
    "devices.confirm.password": "Confirm with your password.",

    "approve.title": "Sign in a device",
    "approve.hint": "With the code the new device shows.",
    "approve.lead": "Enter the code the new device shows.",
    "approve.code": "Code",
    "approve.scan": "Scan with the camera",
    "approve.scanStop": "Stop scanning",
    "approve.scanning": "Hold the QR code in front of the camera.",
    "approve.camera": "Camera picture",
    "approve.cameraFailed":
      "The camera cannot be used. Enter the code instead.",
    "approve.lookup": "Continue",
    "approve.lookingUp": "Looking it up…",
    "approve.device": "{device}, {when}",
    "approve.question": "Sign in this device?",
    "approve.warning":
      "Only approve devices you are using right now. Never approve a code someone else sent you.",
    "approve.submit": "Sign in",
    "approve.submitting": "Signing in…",
    "approve.passkey": "Use a passkey",
    "approve.passkeyWaiting": "Waiting for the passkey…",
    "approve.passkeyCancelled": "Confirming with the passkey was cancelled.",
    "approve.done": "The device is signed in.",

    "data.title": "Account data",
    "export.title": "Export data",
    "export.loadFailed": "The state of your export could not be loaded.",
    "export.hint.none": "Your messages, files and account data as an archive.",
    "export.hint.mail": "You will get an email as soon as it is ready.",
    "export.hint.noMail": "You can download it here as soon as it is ready.",
    "export.hint.building": "Being prepared. This can take a while.",
    "export.hint.ready": "Ready until {date}, {size}.",
    "export.hint.next": "You can request a new export from {date}, {time}.",
    "export.hint.failed": "Something went wrong. Try again.",
    "export.hint.tooLarge":
      "The archive would be larger than {size}. Leave out your files and try again.",
    "export.hint.tooLargeWithoutFiles":
      "The archive would be larger than {size}. Choose less and try again.",
    "export.request": "Request export",
    "export.building": "Being prepared…",
    "export.download": "Download",
    "export.retry": "Request again",
    "export.new": "New export",
    "export.tooSoon": "You can request a new export {when}.",
    "export.dialog.lead": "Choose what the archive contains.",
    "export.dialog.replaces": "This deletes the current archive.",
    "export.part.account": "Account and profile",
    "export.part.messages": "Messages",
    "export.part.files": "Files I sent",
    "export.part.servers": "Servers I own",

    "deactivate.title": "Deactivate account",
    "deactivate.hint":
      "Hides your account until you sign in again. Messages and memberships stay.",
    "deactivate.owned.lead":
      "You still own these servers. Hand them over to another member or delete them before you deactivate your account.",
    "deactivate.confirm.title": "Deactivate your account?",
    "deactivate.confirm.lead":
      "You will be signed out everywhere. Nobody can message you or send you a friend request. Your messages, files and memberships stay. Sign in again to restore your account.",
    "deactivate.submit": "Deactivate",
    "deactivate.deactivating": "Deactivating…",

    "delete.title": "Delete account",
    "delete.hint":
      "Final. Hand over or delete the servers you own before you do this.",
    "delete.owned.lead":
      "You still own these servers. Hand them over to another member or delete them before you delete your account.",
    "delete.owned.members": {
      one: "{count} member",
      other: "{count} members",
    },
    "delete.owned.typeName": "Server name to confirm",
    "delete.owned.nameWrong": "That is not the server’s name.",
    "delete.confirm.title": "Delete your account for good?",
    "delete.confirm.lead":
      "Once your account is deleted, you leave every server, and your friends, files and reactions are removed. Your messages stay without your name or are deleted, as you choose below. People you wrote direct messages with keep their own messages.",
    "delete.confirm.grace": {
      one: "For one day, until {date}, your account is only deactivated and everything stays. Sign in before then to restore it.",
      other:
        "For {count} days, until {date}, your account is only deactivated and everything stays. Sign in before then to restore it.",
    },
    "delete.confirm.now":
      "Your account is deleted right away. This cannot be undone.",
    "delete.messages.legend": "Your messages",
    "delete.messages.keep": "Keep my messages for others, without my name",
    "delete.messages.delete": "Delete my messages too",
    "delete.confirm.exportHint":
      "Export your data first if you want to keep it.",
    "delete.password": "Password",
    "delete.email": "Email address",
    "delete.emailHint":
      "Your account has no password. Enter its email address to confirm.",
    "delete.emailWrong": "That is not your account’s address.",
    "delete.reauthLead":
      "First confirm with {provider} that it’s you. This dialog then opens again.",
    "delete.deleting": "Deleting…",
  },
);
