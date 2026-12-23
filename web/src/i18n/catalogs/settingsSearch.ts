// What finds the settings in the quick switcher (GEL-200) besides their
// names: per area or section its keywords, separated by commas. Both
// languages always count, so each lists only its own words.
import { defineCatalog } from "../catalog.ts";

export const settingsSearch = defineCatalog(
  "settingsSearch",
  {
    /** Where a section is. */
    detail: "Einstellungen › {area}",
    profile:
      "Profilbild, Avatar, Anzeigename, Banner, Über mich, Status, Server-Tag, Profilkarte",
    security: "Konto, Anmeldung, E-Mail, Uploads, Speicherplatz, Datenexport",
    "security.password": "Kennwort, Passwort ändern",
    "security.passkeys": "Fingerabdruck, Sicherheitsschlüssel",
    "security.twoFactor":
      "Zwei-Faktor, 2FA, Zweistufige Anmeldung, Wiederherstellungscodes",
    "security.devices": "Sitzungen, Abmelden",
    "security.deleteAccount": "Löschen",
    feedback: "Rückmeldung, Fehler melden, Idee",
    blocked: "Blockieren, Blockliste",
    appearance: "Aussehen, Design",
    "appearance.language":
      "Deutsch, Englisch, Zeitformat, Uhrzeit, 12 Stunden, 24 Stunden, AM, PM",
    "appearance.colorScheme":
      "Theme, Design, Hell, Dunkel, Heller Modus, Dunkler Modus",
    "appearance.view":
      "Textgröße, Schriftgröße, Zoom, Kompakt, Animationen, Weniger Bewegung, App-Symbol, Logo, Datensparen, Bilder verkleinern, HDR, Helligkeit, Barrierefreiheit",
    "appearance.messages":
      "GIFs, Automatisch abspielen, Link-Vorschau, Reaktionen ausblenden",
    chat: "Nachrichten schreiben, Smileys, Emoticons, Tippanzeige, Spoiler",
    themes: "Farben, Farbpaletten, Design",
    audio: "Ton, Lautstärke, Headset, Kopfhörer",
    "audio.input":
      "Eingabe, Mikro, Headset, Verstärkung, Empfindlichkeit, Rauschfilter, Rauschunterdrückung",
    "audio.pushToTalk": "PTT, Sprechtaste, Sprachaktivierung",
    "audio.output":
      "Lautsprecher, Kopfhörer, Headset, Lautstärke, Signaltöne, Live-Ton",
    "audio.voiceProcessing":
      "Echounterdrückung, Rauschunterdrückung, Automatische Verstärkung",
    "audio.diagnostics": "Fehlersuche, Verbindung",
    video: "Bildqualität, Webcam, Bitrate, Upload",
    "video.camera": "Webcam, Hintergrund, Unschärfe",
    "video.live": "Bildschirm teilen, Übertragung, Stream, Bildqualität",
    shortcuts: "Tastenkombinationen, Tastatur, Hotkeys, Push-to-Talk, Taste",
    notifications: "Mitteilungen, Push, Hinweise",
    "notifications.messages": "Popup, Nachrichtenton, Push",
    "notifications.reactions": "Emoji",
    "notifications.live": "Live-Hinweise, Stream",
    "notifications.servers": "Stummschalten, Erwähnungen",
    "notifications.lockScreen": "Inhalt verbergen, Vorschau",
    privacy: "Privatsphäre, Sichtbarkeit",
    "privacy.requests":
      "Nachrichtenanfragen, Freundschaftsanfragen, Profilkarte",
    "privacy.savedConversations": "Offline, Speicher, Verlauf",
    "privacy.trustedDomains": "Links, Webseiten",
    advanced: "Konto-ID, Support",
    app: "Installieren, Herunterladen, Desktop-App, Web-App",
    about: "Version, Was ist neu, Versionshinweise, Impressum, Lizenzen",
  },
  {
    detail: "Settings › {area}",
    profile:
      "Profile picture, avatar, display name, banner, about me, bio, status, server tag, profile card",
    security: "Account, sign-in, login, email, uploads, storage, data export",
    "security.password": "Change password",
    "security.passkeys": "Fingerprint, security key",
    "security.twoFactor": "Two-factor, 2FA, two-step sign-in, recovery codes",
    "security.devices": "Sessions, sign out, log out",
    "security.deleteAccount": "Remove account",
    feedback: "Report a bug, idea",
    blocked: "Block list",
    appearance: "Look, design",
    "appearance.language":
      "German, English, time format, clock, 12-hour, 24-hour, am, pm",
    "appearance.colorScheme":
      "Theme, light, dark, light mode, dark mode, color scheme",
    "appearance.view":
      "Text size, font size, zoom, compact, animations, reduced motion, app icon, logo, data saver, smaller images, HDR, brightness, accessibility",
    "appearance.messages": "GIFs, autoplay, link previews, hide reactions",
    chat: "Writing messages, smileys, emoticons, typing indicator, spoilers",
    themes: "Colours, colors, palettes",
    audio: "Sound, volume, headset, headphones",
    "audio.input":
      "Input, mic, headset, gain, sensitivity, noise filter, noise suppression",
    "audio.pushToTalk": "PTT, voice activity",
    "audio.output": "Speakers, headphones, headset, volume, call sounds",
    "audio.voiceProcessing":
      "Echo cancellation, noise suppression, automatic gain",
    "audio.diagnostics": "Troubleshooting, connection",
    video: "Picture quality, webcam, bitrate, upload",
    "video.camera": "Webcam, background, blur",
    "video.live": "Screen share, share screen, stream, picture quality",
    shortcuts: "Keyboard, hotkeys, keybinds, push to talk, keys",
    notifications: "Alerts, push",
    "notifications.messages": "Pop-up, popup, message sound, push",
    "notifications.reactions": "Emoji",
    "notifications.live": "Live notices, stream",
    "notifications.servers": "Mute, mentions",
    "notifications.lockScreen": "Hide content, preview",
    privacy: "Visibility",
    "privacy.requests": "Message requests, friend requests, profile card",
    "privacy.savedConversations": "Offline, storage, history",
    "privacy.trustedDomains": "Links, websites",
    advanced: "Account ID, support",
    app: "Install, download, desktop app, web app",
    about: "Version, what's new, release notes, legal, imprint, licences",
  },
);
