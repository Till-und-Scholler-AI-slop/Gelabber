// Notifications: the settings area (Nachrichten, Reaktionen,
// Sperrbildschirm), the browser permission, the notice of reactions to the
// account's messages, and the per-server, channel or DM dialog with its
// mute and level choices, which the row menus show too.
import { defineCatalog } from "../catalog.ts";

export const notifications = defineCatalog(
  "notifications",
  {
    "alerts.title": "Nachrichten",
    "alerts.toasts": "Popup bei neuen Nachrichten in anderen Unterhaltungen",
    "alerts.voiceChat": "Chat-Vorschau im Sprachkanal",
    "alerts.voiceChatHint":
      "Zeigt neue Nachrichten kurz auf der Seite des Sprachkanals, solange sein Chat geschlossen ist.",
    "alerts.desktop":
      "Browser-Benachrichtigung, wenn der Tab nicht im Vordergrund ist",
    "alerts.sound": "Ton bei neuen Nachrichten",
    "alerts.soundListen": "Anhören",
    "alerts.soundHint":
      "Bei Benachrichtigungen und beim Popup einer Direktnachricht oder Erwähnung. Nie, während du taubgeschaltet bist.",
    "alerts.soundHintPhone":
      "Auf dem Handy klingen Benachrichtigungen so, wie das Gerät eingestellt ist.",
    "alerts.callSoundsLink": "Lautstärke und Signaltöne stehen unter Audio",
    "alerts.systemDnd":
      "„Nicht stören“ deines Systems schaltet Gelabbers Töne im Browser nicht stumm. Dafür wählst du im Benutzermenü „Nicht stören“.",
    "alerts.openSound": "Ton für die geöffnete Unterhaltung",
    "alerts.openSoundHint":
      "Auch Nachrichten in der Unterhaltung, die du gerade liest, spielen den Ton.",
    "alerts.unreadDot": "Punkt für ungelesene Nachrichten anzeigen",
    "alerts.unreadDotHint":
      "Im Tab-Titel und auf dem Tab-Symbol. Erwähnungen und Direktnachrichten zählen weiter.",
    "alerts.soundBlocked": "Klicke irgendwo, um Töne zu erlauben",

    "offer.region": "Benachrichtigungen",
    "offer.text":
      "Soll Gelabber dir Bescheid geben, wenn der Tab im Hintergrund ist? Dein Browser fragt gleich um Erlaubnis.",
    "offer.textAllowed":
      "Soll Gelabber dir Bescheid geben, wenn der Tab im Hintergrund ist?",
    "offer.accept": "Einschalten",
    "offer.waiting": "Warte auf den Browser…",
    "offer.dismiss": "Nicht jetzt",
    "offer.on":
      "Benachrichtigungen sind an. Ändern kannst du das unter Einstellungen → Benachrichtigungen.",
    "offer.blocked":
      "Dein Browser blockiert Benachrichtigungen. Wie du sie erlaubst, steht unter Einstellungen → Benachrichtigungen.",
    "offer.failed":
      "Die Berechtigung konnte nicht abgefragt werden. Versuche es erneut.",

    "permission.pushOn":
      "Benachrichtigungen kommen auch an, wenn Gelabber geschlossen ist.",
    "permission.pushNotSetUp":
      "Benachrichtigungen bei geschlossenem Gelabber sind auf dieser Instanz nicht eingerichtet.",
    "permission.pushAfterAllow":
      "Danach kommen Benachrichtigungen auch bei geschlossener App an, sofern der Server das unterstützt.",
    "permission.whileRunning":
      "Auf diesem Gerät kommen Benachrichtigungen nur an, solange Gelabber im Hintergrund läuft.",
    "permission.allow": "Benachrichtigungen erlauben",
    "push.device": "Push auf diesem Gerät",
    "push.deviceHint": "Ausschalten behält die Erlaubnis des Browsers.",
    "push.kind.server": "Servernachrichten",
    "push.kind.dm": "Direktnachrichten",
    "push.kind.request": "Freundschafts- und Nachrichtenanfragen",
    "push.kind.voice": "Anrufe und Live",
    "push.needsPermission":
      "Geht erst, wenn der Browser Benachrichtigungen erlaubt.",
    "push.unavailable": "Dieser Browser bekommt hier keinen Push.",
    "push.failed":
      "Push konnte gerade nicht eingerichtet werden. Öffne die Einstellungen später noch einmal.",
    "permission.failed":
      "Die Berechtigung konnte nicht abgefragt werden. Versuche es erneut.",

    "privacy.title": "Sperrbildschirm",
    "privacy.hideContent": "Inhalt in Benachrichtigungen verbergen",
    "privacy.hideContentHint":
      "Benachrichtigungen zeigen nur „Neue Nachricht von …“, ohne Text und ohne Chat. Gilt für alle Geräte deines Kontos.",
    "privacy.failed":
      "Die Einstellung konnte nicht gespeichert werden. Versuche es erneut.",

    "reactions.title": "Reaktionen auf meine Nachrichten",
    "reactions.off": "Aus",
    "reactions.dms": "In Direktnachrichten",
    "reactions.all": "Überall",
    "reactions.hint":
      "Pro Nachricht höchstens alle 10 Minuten; weitere Reaktionen werden mitgezählt.",
    "reminder.sentence": "Erinnerung: Nachricht von {author}",
    "reminder.hidden": "Erinnerung an eine gespeicherte Nachricht",
    // An event the user is going to (GEL-280), as the push says it
    // (backend/api/src/i18n/push.rs).
    "event.started": "{title} beginnt",
    "event.moved": "{title} wurde verschoben",
    "event.cancelled": "{title} wurde abgesagt",
    "event.newTime": "Neue Zeit: {when}",
    "event.startedHidden": "Ein Event beginnt",
    "event.movedHidden": "Ein Event wurde verschoben",
    "event.cancelledHidden": "Ein Event wurde abgesagt",
    "reaction.sentence": "{name} hat mit {emoji} auf deine Nachricht reagiert",
    "reaction.sentenceOthers": {
      one: "{name} und {count} weitere Person haben mit {emoji} auf deine Nachricht reagiert",
      other:
        "{name} und {count} weitere haben mit {emoji} auf deine Nachricht reagiert",
    },
    "dialog.title": "Mitteilungen",
    "dialog.gone": "Nicht mehr verfügbar.",
    "dialog.notSaved": "Nicht gespeichert. Versuch es noch einmal.",
    "dialog.mute": "Stummschalten",
    "dialog.serverMuted": "Der ganze Server ist gerade stumm.",
    "dialog.categoryMuted": "Die ganze Kategorie ist gerade stumm.",
    "dialog.levelLegend": "Benachrichtigen bei",
    "voice.call": "Push, wenn ein Anruf beginnt",
    "dialog.markRead": "Als gelesen markieren",
    "live.title": "Live",
    "live.notices": "Live-Hinweise",
    "live.account.hint": "Für Server, bei denen du nichts gewählt hast.",
    "mentions.suppressEveryone": "@everyone und @here ignorieren",
    "dialog.channelsLegend": "Ausnahmen",
    "dialog.allSettings": "Alle Benachrichtigungseinstellungen",
    "servers.title": "Server",
    "servers.none":
      "Noch kein Server hat eine eigene Einstellung. Du legst sie im Menü eines Servers fest.",
    "servers.change": "Ändern",
    "servers.changeLabel": "Benachrichtigungen von {name} ändern",
    "channels.reset": "Zurücksetzen",
    "channels.resetLabel": "{name} zurücksetzen",

    "bell.label": "Benachrichtigungen für {name}",
    "bell.labelMuted": "Benachrichtigungen für {name} (stumm)",
    "bell.title": "Benachrichtigungen",
    "bell.titleMuted": "Stummgeschaltet",
    "mute.off": "Aus",
    "mute.quarterHour": "15 Min.",
    "mute.hour": "1 Std.",
    "mute.threeHours": "3 Std.",
    "mute.eightHours": "8 Std.",
    "mute.day": "1 Tag",
    "mute.threeDays": "3 Tage",
    "mute.forever": "Immer",

    "level.all": "Alle Nachrichten",
    "level.mentions": "Nur @Erwähnungen",
    "level.none": "Nichts",
    "level.standard": "{level} (Standard)",
    "level.inherit": "Wie der Server ({level})",
    "level.inheritCategory": "Wie die Kategorie ({level})",
    "level.serverDefault": "Server-Standard: {level}",

    "muted.until": "Stumm bis {until}",
    "muted.untilUnmuted": "Stumm, bis du es aufhebst",
    "until.time": "{time} Uhr",
    "until.later": "{date}, {time}",

    "row.levelNone": "Benachrichtigungen: Nichts",

    "done.muted": "{name} für {duration} stummgeschaltet",
    "done.mutedForever": "{name} stummgeschaltet, bis du es aufhebst",
    "done.unmuted": "Stummschaltung für {name} aufgehoben",
    "done.level": "Benachrichtigungen für {name}: {level}",
    "done.markedRead": "{name} als gelesen markiert",
    "done.allDmsRead": "Alle Direktnachrichten als gelesen markiert",
    "done.everythingRead": "Alles als gelesen markiert",
    undo: "Rückgängig",
  },
  {
    "alerts.title": "Messages",
    "alerts.toasts": "Pop-up for new messages in other conversations",
    "alerts.voiceChat": "Chat preview in voice channels",
    "alerts.voiceChatHint":
      "Shows new messages briefly on the voice channel’s page while its chat is closed.",
    "alerts.desktop": "Browser notification when the tab is in the background",
    "alerts.sound": "Sound for new messages",
    "alerts.soundListen": "Listen",
    "alerts.soundHint":
      "With notifications and with the pop-up of a direct message or mention. Never while you are deafened.",
    "alerts.soundHintPhone":
      "On a phone, notifications sound the way the device is set up.",
    "alerts.callSoundsLink": "Volume and call sounds are under Audio",
    "alerts.systemDnd":
      "Your system’s Do Not Disturb does not mute Gelabber’s sounds in the browser. To mute them, choose “Do not disturb” in the user menu.",
    "alerts.openSound": "Sound for the open conversation",
    "alerts.openSoundHint":
      "Messages in the conversation you are reading play the sound too.",
    "alerts.unreadDot": "Show a dot for unread messages",
    "alerts.unreadDotHint":
      "In the tab title and on the tab icon. Mentions and direct messages still count.",
    "alerts.soundBlocked": "Click anywhere to allow sounds",

    "offer.region": "Notifications",
    "offer.text":
      "Want Gelabber to tell you about messages while this tab is in the background? Your browser will ask for permission next.",
    "offer.textAllowed":
      "Want Gelabber to tell you about messages while this tab is in the background?",
    "offer.accept": "Turn on",
    "offer.waiting": "Waiting for the browser…",
    "offer.dismiss": "Not now",
    "offer.on":
      "Notifications are on. You can change this under Settings → Notifications.",
    "offer.blocked":
      "Your browser blocks notifications. Settings → Notifications explains how to allow them.",
    "offer.failed": "Could not ask for permission. Try again.",

    "permission.pushOn": "Notifications arrive even when Gelabber is closed.",
    "permission.pushNotSetUp":
      "Notifications when Gelabber is closed are not set up on this instance.",
    "permission.pushAfterAllow":
      "Then notifications arrive even when the app is closed, if the server supports it.",
    "permission.whileRunning":
      "On this device, notifications only arrive while Gelabber runs in the background.",
    "permission.allow": "Allow notifications",
    "push.device": "Push on this device",
    "push.deviceHint": "Turning it off keeps the browser permission.",
    "push.kind.server": "Server messages",
    "push.kind.dm": "Direct messages",
    "push.kind.request": "Friend and message requests",
    "push.kind.voice": "Calls and Live",
    "push.needsPermission": "Works once the browser allows notifications.",
    "push.unavailable": "This browser gets no push here.",
    "push.failed":
      "Push could not be set up right now. Open the settings again later.",
    "permission.failed": "Could not ask for permission. Try again.",

    "privacy.title": "Lock screen",
    "privacy.hideContent": "Hide content in notifications",
    "privacy.hideContentHint":
      "Notifications only show “New message from …”, without text or chat. Applies to all devices on your account.",
    "privacy.failed": "The setting could not be saved. Try again.",

    "reactions.title": "Reactions to my messages",
    "reactions.off": "Off",
    "reactions.dms": "In direct messages",
    "reactions.all": "Everywhere",
    "reactions.hint":
      "At most once every 10 minutes per message; later reactions are counted in.",
    "reminder.sentence": "Reminder: message from {author}",
    "reminder.hidden": "Reminder of a saved message",
    "event.started": "{title} is starting",
    "event.moved": "{title} was moved",
    "event.cancelled": "{title} was cancelled",
    "event.newTime": "New time: {when}",
    "event.startedHidden": "An event is starting",
    "event.movedHidden": "An event was moved",
    "event.cancelledHidden": "An event was cancelled",
    "reaction.sentence": "{name} reacted with {emoji} to your message",
    "reaction.sentenceOthers": {
      one: "{name} and {count} other reacted with {emoji} to your message",
      other: "{name} and {count} others reacted with {emoji} to your message",
    },
    "dialog.title": "Notifications",
    "dialog.gone": "No longer available.",
    "dialog.notSaved": "Not saved. Try again.",
    "dialog.mute": "Mute",
    "dialog.serverMuted": "The whole server is muted right now.",
    "dialog.categoryMuted": "The whole category is muted right now.",
    "dialog.levelLegend": "Notify me about",
    "voice.call": "Push when a call begins",
    "dialog.markRead": "Mark as read",
    "live.title": "Live",
    "live.notices": "Live notices",
    "live.account.hint": "For servers where you have not chosen.",
    "mentions.suppressEveryone": "Ignore @everyone and @here",
    "dialog.channelsLegend": "Exceptions",
    "dialog.allSettings": "All notification settings",
    "servers.title": "Servers",
    "servers.none":
      "No server has its own setting yet. Set one in a server's menu.",
    "servers.change": "Change",
    "servers.changeLabel": "Change notifications of {name}",
    "channels.reset": "Reset",
    "channels.resetLabel": "Reset {name}",

    "bell.label": "Notifications for {name}",
    "bell.labelMuted": "Notifications for {name} (muted)",
    "bell.title": "Notifications",
    "bell.titleMuted": "Muted",
    "mute.off": "Off",
    "mute.quarterHour": "15 min",
    "mute.hour": "1 h",
    "mute.threeHours": "3 h",
    "mute.eightHours": "8 h",
    "mute.day": "1 day",
    "mute.threeDays": "3 days",
    "mute.forever": "Always",

    "level.all": "All messages",
    "level.mentions": "Only @mentions",
    "level.none": "Nothing",
    "level.standard": "{level} (Default)",
    "level.inherit": "Same as the server ({level})",
    "level.inheritCategory": "Same as the category ({level})",
    "level.serverDefault": "Server default: {level}",

    "muted.until": "Muted until {until}",
    "muted.untilUnmuted": "Muted until you unmute",
    "until.time": "{time}",
    "until.later": "{date}, {time}",

    "row.levelNone": "Notifications: Nothing",

    "done.muted": "{name} muted for {duration}",
    "done.mutedForever": "{name} muted until you unmute",
    "done.unmuted": "{name} unmuted",
    "done.level": "Notifications for {name}: {level}",
    "done.markedRead": "{name} marked as read",
    "done.allDmsRead": "All direct messages marked as read",
    "done.everythingRead": "Everything marked as read",
    undo: "Undo",
  },
);
