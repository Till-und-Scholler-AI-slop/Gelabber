import { defineCatalog } from "../catalog.ts";

// The landing page (src/public/LandingPage.tsx), written out at build time
// in both languages. `demo.*` is what the app in the page says; it uses the
// app's own words. A number here was measured or looked up, and its note
// (`note.*`) says where and when.
export const landing = defineCatalog(
  "landing",
  {
    "nav.label": "Hauptnavigation",
    "nav.features": "Funktionen",
    "nav.host": "Selbst hosten",
    "nav.signIn": "Anmelden",
    "nav.download": "Herunterladen",
    "nav.scheme": "Zwischen hellem und dunklem Design wechseln",

    // A non-breaking hyphen (U+2011): the line does not break after "4K-".
    "hero.title": "Voicechat mit 4K‑Streams für alle.",
    "hero.lead":
      "Alle im Kanal können gleichzeitig live sein, mit bis zu 60 FPS. Kostenlos, Open Source und noch in der Beta.",
    "hero.download": "Herunterladen",
    "hero.downloadWindows": "Für Windows herunterladen",
    "hero.downloadLinux": "Für Linux herunterladen",
    "hero.browser": "Im Browser öffnen",

    "demo.label": "Gelabber zum Ausprobieren",
    "demo.hint":
      "Das kannst du bedienen. Klick einen Stream an oder geh selbst live.",
    "demo.server": "Wohnzimmer",
    "demo.textChannels": "Textkanäle",
    "demo.voiceChannels": "Sprachkanäle",
    "demo.general": "allgemein",
    "demo.games": "spiele",
    "demo.you": "Du",
    "demo.online": "Online",
    "demo.count": "{people} im Kanal · {lives} Live",
    "demo.views": "Ansicht",
    "demo.grid": "Raster",
    "demo.focus": "Fokus",
    "demo.cinema": "Kino",
    "demo.leaveCinema": "Kino verlassen",
    "demo.live": "Live",
    "demo.watch": "{name} groß zeigen",
    "demo.connected": "Verbunden",
    "demo.mute": "Mikrofon",
    "demo.deafen": "Ton",
    "demo.goLive": "Live gehen",
    "demo.stopLive": "Live beenden",
    "demo.leave": "Verlassen",
    "demo.left": "Du hast Sofa verlassen.",
    "demo.join": "Wieder beitreten",
    "demo.jump": "Leertaste oder Tippen: springen",
    "demo.composer": "Nachricht an #{channel}",
    "demo.send": "Senden",
    "demo.typing": "{name} schreibt …",
    "demo.today": "Heute",
    "demo.react": "Mit {emoji} reagieren",
    "demo.chat.general1": "Wer ist heute Abend dabei?",
    "demo.chat.general2": "Ich. Bin schon in Sofa und streame meine Runde.",
    "demo.chat.general3":
      "Mein Fuchs springt jetzt endlich. Ada testet gerade.",
    "demo.chat.general4": "14 Beeren! Der Busch ist gemein.",
    "demo.chat.games1": "Samstag wieder Rennabend? 20 Uhr?",
    "demo.chat.games2": "Passt. Wer verliert, malt das Siegerbild.",
    "demo.chat.games3": "Deshalb male ich seit drei Wochen.",
    "demo.answer1": "Komm in Sofa, Mira ist live.",
    "demo.answer2": "Klingt gut.",
    "demo.answer3": "Bin dabei!",

    "quality.title": "4K mit 60 FPS kostet nichts extra.",
    "quality.body":
      "Bei Discord brauchst du dafür Nitro. Ohne Nitro endet ein Stream bei 720p und 30 FPS.",
    "quality.slider": "Trennlinie zwischen 720p und 4K verschieben",
    "quality.note":
      "Dein Browser zeichnet beide Bilder gerade live: links 1280 × 720 Pixel mit 30 FPS, rechts in der Auflösung deines Bildschirms.",

    "features.title": "Probier es aus.",
    "themes.title": "14 Themes und ein Editor für dein eigenes.",
    "themes.body": "Klick eins an, dann siehst du diese Seite darin.",
    "themes.pick": "Theme {name}",
    "ptt.title": "Push‑to‑Talk, auch mitten im Spiel.",
    "ptt.body":
      "Die Desktop‑App hört auf deine Taste, während ein anderes Programm im Vordergrund ist.",
    "ptt.hold": "Halte V gedrückt",
    "ptt.open": "Alle hören dich",
    "noise.title": "Rauschunterdrückung auf deinem Rechner.",
    "noise.body":
      "Gelabber filtert Tastatur und Lüfter, bevor dein Ton den Rechner verlässt.",
    "noise.toggle": "Rauschunterdrückung",
    "volume.title": "Jede Stimme hat ihren eigenen Regler.",
    "volume.body":
      "Ist dir jemand zu laut, drehst du nur diese Person leiser. Bei den anderen ändert sich nichts.",
    "volume.of": "Lautstärke von {name}",
    "access.title": "Du bestimmst, wer welchen Kanal sieht.",
    "access.body":
      "Ein Kanal ist für alle offen, für bestimmte Rollen oder für einzelne Leute.",
    "access.as": "Ansicht als",
    "access.guest": "Mitglied",
    "access.team": "Team",
    "access.owner": "Inhaber",
    "access.rules": "regeln",
    "access.chat": "plaudern",
    "access.planning": "planung",
    "access.recordings": "aufnahmen",
    "access.notes": "notizen",
    "server.title": "Öffentlich oder nur mit Einladung.",
    "server.body":
      "Stell deinen Server in „Entdecken“ oder lade nur Leute ein, die du kennst.",
    "server.who": "Wer kann beitreten?",
    "server.public": "Alle",
    "server.invited": "Nur Eingeladene",
    "server.listed": "Steht in „Entdecken“",
    "server.unlisted": "Beitritt nur über deinen Link",
    "server.join": "Beitreten",
    "server.joined": "Beigetreten",

    "memory.title":
      "Im Leerlauf braucht der ganze Server 261 MB Arbeitsspeicher.",
    "memory.body":
      "Mit Datenbank und Dateispeicher. Das Bild zeigt 8 GB, jedes Kästchen sind 8 MB.",
    "memory.server": "Server im Leerlauf",
    "memory.call": "Mit 8 Leuten im Videocall",
    "memory.app": "Desktop‑App im Sprachkanal",
    "memory.free": "Frei",

    "compare.title": "Gelabber und Discord ohne Nitro",
    "compare.what": "Funktion",
    "compare.discord": "Discord ohne Nitro",
    "compare.stream": "Streamen",
    "compare.streamUs": "bis 4K mit 60 FPS",
    "compare.streamThem": "bis 720p mit 30 FPS",
    "compare.files": "Größte Datei im Chat",
    "compare.filesUs": "25 MB",
    "compare.filesThem": "20 MB",
    "compare.themes": "Farbige Themes",
    "compare.themesUs": "14 und ein Editor",
    "compare.themesThem": "nur mit Nitro",
    "compare.code": "Quellcode",
    "compare.codeUs": "offen, MIT‑Lizenz",
    "compare.codeThem": "nicht öffentlich",
    "compare.host": "Auf eigenem Server betreiben",
    "compare.hostUs": "ja, mit Docker",
    "compare.hostThem": "nein",
    "compare.installer": "Installer für Windows",
    "compare.installerUs": "34 MB",
    "compare.installerThem": "107 MB",
    "compare.phone": "App für Mac und Handy",
    "compare.phoneUs": "nein, dort läuft es im Browser",
    "compare.phoneThem": "ja",

    "open.title": "Open Source",
    "open.body":
      "Der ganze Code steht auf GitHub. gelabber.com läuft mit genau diesem Code.",
    "open.link": "Code auf GitHub",
    "open.rust": "Rust",
    "open.rustBody": "Server und Desktop‑App sind in Rust geschrieben.",
    "open.native": "Kein Electron",
    "open.nativeBody":
      "Die Desktop‑App ist ein natives Programm. Darin steckt kein Browser.",
    "open.media": "Eigener Medienserver",
    "open.mediaBody":
      "Stimme und Bild laufen über den Server, auf dem Gelabber läuft. Ein fremder Anrufdienst ist nicht beteiligt.",
    "open.licence": "MIT‑Lizenz",
    "open.licenceBody": "Du darfst den Code benutzen, ändern und weitergeben.",

    "host.title": "Betreib deinen eigenen Server.",
    "host.body":
      "Du brauchst Docker, eigene Passwörter in der Datei .env und diese drei Befehle.",
    "host.terminal": "Terminal",
    "host.run": "Ausführen",
    "host.memory": "Speicher ansehen",
    "host.copy": "Kopieren",
    "host.copied": "Kopiert",
    "host.docs": "Dokumentation",
    "host.hosted":
      "Kein eigener Server? <link>Melde dich auf gelabber.com an</link> und nutze es dort kostenlos.",

    "door.title": "Komm rein.",
    "door.create": "Konto erstellen",
    "download.title": "Herunterladen",
    "download.windows": "Installer, 34 MB",
    "download.linux": "Archiv, 45 MB",
    "download.arch": "Paketquelle einrichten",
    "download.browser": "Browser",
    "download.browserHint": "Ohne Installation, auch auf Mac und Handy",
    "download.unsigned":
      "Der Installer ist noch nicht signiert. Windows fragt beim ersten Start nach.",

    "note.label": "Quellen und Messungen",
    "note.streaming":
      "<link>Discord‑Hilfe, „Go Live and Screen Share“</link>, abgerufen am 15. Dezember 2026.",
    "note.files":
      "<link>Discord‑Hilfe, „File Attachments FAQ“</link>, abgerufen am 15. Dezember 2026.",
    "note.themes":
      "<link>Discord‑Hilfe, „What are Nitro & Nitro Basic?“</link>, abgerufen am 15. Dezember 2026.",
    "note.installer":
      "Dateigrößen vom 15. Dezember 2026: Gelabber 0.19.0 und Discord 1.0.9059 für Windows.",
    "note.server":
      "Gemessen am 15. Dezember 2026 mit „docker stats“: Server 0.19.0 mit allen acht Containern auf einem Mac mit Apple‑Chip, MinIO dabei emuliert. Jeweils der höchste Wert, im Leerlauf und in einem Call mit acht Browsern, Kamera und Mikrofon an. 1 MB sind hier 1024 KB.",
    "note.app":
      "Gemessen am 16. November 2026: Desktop‑App 0.11 unter Linux in einem Sprachkanal mit 8 bis 14 Personen.",
    "note.marks":
      "Discord und Nitro sind Marken der Discord Inc. Gelabber gehört nicht zu Discord.",

    "footer.label": "Rechtliches und Sprache",
    "footer.licence": "Gelabber · MIT‑Lizenz",
  },
  {
    "nav.label": "Main navigation",
    "nav.features": "Features",
    "nav.host": "Self-hosting",
    "nav.signIn": "Sign in",
    "nav.download": "Download",
    "nav.scheme": "Switch between light and dark",

    "hero.title": "Voice chat with 4K streams for everyone.",
    "hero.lead":
      "Everyone in the channel can be live at the same time, at up to 60 FPS. Free, open source and still in beta.",
    "hero.download": "Download",
    "hero.downloadWindows": "Download for Windows",
    "hero.downloadLinux": "Download for Linux",
    "hero.browser": "Open in browser",

    "demo.label": "Gelabber to try out",
    "demo.hint": "This one works. Click a stream, or go live yourself.",
    "demo.server": "Living room",
    "demo.textChannels": "Text channels",
    "demo.voiceChannels": "Voice channels",
    "demo.general": "general",
    "demo.games": "games",
    "demo.you": "You",
    "demo.online": "Online",
    "demo.count": "{people} in the channel · {lives} live",
    "demo.views": "View",
    "demo.grid": "Grid",
    "demo.focus": "Focus",
    "demo.cinema": "Cinema",
    "demo.leaveCinema": "Leave cinema",
    "demo.live": "Live",
    "demo.watch": "Show {name} large",
    "demo.connected": "Connected",
    "demo.mute": "Microphone",
    "demo.deafen": "Sound",
    "demo.goLive": "Go live",
    "demo.stopLive": "Stop live",
    "demo.leave": "Leave",
    "demo.left": "You left Sofa.",
    "demo.join": "Join again",
    "demo.jump": "Space or tap: jump",
    "demo.composer": "Message #{channel}",
    "demo.send": "Send",
    "demo.typing": "{name} is typing…",
    "demo.today": "Today",
    "demo.react": "React with {emoji}",
    "demo.chat.general1": "Who’s around tonight?",
    "demo.chat.general2": "Me. I’m already in Sofa, streaming my lap.",
    "demo.chat.general3": "My fox can finally jump. Ada is testing it.",
    "demo.chat.general4": "14 berries! That bush is mean.",
    "demo.chat.games1": "Race night again on Saturday? 8 pm?",
    "demo.chat.games2": "Works for me. The loser paints the winner’s picture.",
    "demo.chat.games3": "Which is why I’ve been painting for three weeks.",
    "demo.answer1": "Come to Sofa, Mira is live.",
    "demo.answer2": "Sounds good.",
    "demo.answer3": "I’m in!",

    "quality.title": "4K at 60 FPS costs nothing extra.",
    "quality.body":
      "On Discord you need Nitro for that. Without Nitro, a stream stops at 720p and 30 FPS.",
    "quality.slider": "Move the line between 720p and 4K",
    "quality.note":
      "Your browser is drawing both pictures live: 1280 × 720 pixels at 30 FPS on the left, your screen’s own resolution on the right.",

    "features.title": "Try it out.",
    "themes.title": "14 themes, and an editor for your own.",
    "themes.body": "Click one to see this page in it.",
    "themes.pick": "Theme {name}",
    "ptt.title": "Push-to-talk, even in the middle of a game.",
    "ptt.body":
      "The desktop app listens for your key while another program is in front.",
    "ptt.hold": "Hold V",
    "ptt.open": "Everyone hears you",
    "noise.title": "Noise suppression on your own computer.",
    "noise.body":
      "Gelabber filters keyboard and fan noise before your sound leaves the computer.",
    "noise.toggle": "Noise suppression",
    "volume.title": "Every voice has its own slider.",
    "volume.body":
      "If someone is too loud, you turn down just that person. Nothing changes for the others.",
    "volume.of": "Volume of {name}",
    "access.title": "You decide who sees which channel.",
    "access.body":
      "A channel is open to everyone, to certain roles or to single people.",
    "access.as": "View as",
    "access.guest": "Member",
    "access.team": "Team",
    "access.owner": "Owner",
    "access.rules": "rules",
    "access.chat": "chatter",
    "access.planning": "planning",
    "access.recordings": "recordings",
    "access.notes": "notes",
    "server.title": "Public, or by invite only.",
    "server.body":
      "List your server in “Discover”, or invite only the people you know.",
    "server.who": "Who can join?",
    "server.public": "Everyone",
    "server.invited": "Invited people",
    "server.listed": "Listed in “Discover”",
    "server.unlisted": "Joining takes your link",
    "server.join": "Join",
    "server.joined": "Joined",

    "memory.title": "Idle, the whole server needs 261 MB of memory.",
    "memory.body":
      "With its database and file storage. The picture shows 8 GB, each square is 8 MB.",
    "memory.server": "Server, idle",
    "memory.call": "With 8 people in a video call",
    "memory.app": "Desktop app in a voice channel",
    "memory.free": "Free",

    "compare.title": "Gelabber and Discord without Nitro",
    "compare.what": "Feature",
    "compare.discord": "Discord without Nitro",
    "compare.stream": "Streaming",
    "compare.streamUs": "up to 4K at 60 FPS",
    "compare.streamThem": "up to 720p at 30 FPS",
    "compare.files": "Largest file in chat",
    "compare.filesUs": "25 MB",
    "compare.filesThem": "20 MB",
    "compare.themes": "Colour themes",
    "compare.themesUs": "14 and an editor",
    "compare.themesThem": "only with Nitro",
    "compare.code": "Source code",
    "compare.codeUs": "open, MIT licence",
    "compare.codeThem": "not public",
    "compare.host": "Run it on your own server",
    "compare.hostUs": "yes, with Docker",
    "compare.hostThem": "no",
    "compare.installer": "Windows installer",
    "compare.installerUs": "34 MB",
    "compare.installerThem": "107 MB",
    "compare.phone": "App for Mac and phones",
    "compare.phoneUs": "no, it runs in the browser there",
    "compare.phoneThem": "yes",

    "open.title": "Open source",
    "open.body":
      "All the code is on GitHub. gelabber.com runs exactly this code.",
    "open.link": "Code on GitHub",
    "open.rust": "Rust",
    "open.rustBody": "The server and the desktop app are written in Rust.",
    "open.native": "No Electron",
    "open.nativeBody":
      "The desktop app is a native program. There is no browser inside it.",
    "open.media": "Its own media server",
    "open.mediaBody":
      "Voice and video pass through the server that Gelabber runs on. No third-party call service is involved.",
    "open.licence": "MIT licence",
    "open.licenceBody": "You may use, change and share the code.",

    "host.title": "Run your own server.",
    "host.body":
      "You need Docker, your own passwords in the .env file and these three commands.",
    "host.terminal": "Terminal",
    "host.run": "Run",
    "host.memory": "Check memory",
    "host.copy": "Copy",
    "host.copied": "Copied",
    "host.docs": "Documentation",
    "host.hosted":
      "No server of your own? <link>Sign up on gelabber.com</link> and use it there for free.",

    "door.title": "Come on in.",
    "door.create": "Create account",
    "download.title": "Download",
    "download.windows": "Installer, 34 MB",
    "download.linux": "Archive, 45 MB",
    "download.arch": "Set up the package repository",
    "download.browser": "Browser",
    "download.browserHint": "Nothing to install, also on Mac and phones",
    "download.unsigned":
      "The installer is not signed yet. Windows asks before its first start.",

    "note.label": "Sources and measurements",
    "note.streaming":
      "<link>Discord Help, “Go Live and Screen Share”</link>, read on 15 December 2026.",
    "note.files":
      "<link>Discord Help, “File Attachments FAQ”</link>, read on 15 December 2026.",
    "note.themes":
      "<link>Discord Help, “What are Nitro & Nitro Basic?”</link>, read on 15 December 2026.",
    "note.installer":
      "File sizes on 15 December 2026: Gelabber 0.19.0 and Discord 1.0.9059 for Windows.",
    "note.server":
      "Measured on 15 December 2026 with “docker stats”: server 0.19.0 with all eight containers on a Mac with an Apple chip, MinIO emulated there. The highest value each, idle and in a call of eight browsers with camera and microphone on. 1 MB is 1024 KB here.",
    "note.app":
      "Measured on 16 November 2026: desktop app 0.11 on Linux in a voice channel with 8 to 14 people.",
    "note.marks":
      "Discord and Nitro are trademarks of Discord Inc. Gelabber is not affiliated with Discord.",

    "footer.label": "Legal and language",
    "footer.licence": "Gelabber · MIT licence",
  },
);
