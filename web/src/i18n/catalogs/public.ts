import { defineCatalog } from "../catalog.ts";

// The public pages an instance can publish (src/public): the landing page,
// the legal pages and the feedback form. Built at build time in both
// languages, so every text here ends up in a static file, never in the app.
// `public` is reserved in strict code, so the binding has another name and
// the export carries the file's.
const publicPages = defineCatalog(
  "public",
  {
    "meta.landingTitle":
      "Gelabber: Voice, Chat und mehrere Live-Streams für deine Gaming-Runde",
    "meta.pageTitle": "{page} | Gelabber",
    "meta.legalDescription": "{page} dieser Gelabber-Instanz.",

    "theme.label": "Farbschema",
    "theme.system": "System",
    "theme.light": "Hell",
    "theme.dark": "Dunkel",
    "theme.toggleToLight": "Zu hellem Design wechseln",
    "theme.toggleToDark": "Zu dunklem Design wechseln",

    "landing.nav.label": "Hauptnavigation",
    "landing.nav.live": "01_LIVE",
    "landing.nav.private": "02_PRIVAT",
    "landing.nav.selfHost": "03_DOCKER",
    "landing.nav.download": "04_DESKTOP",
    "landing.nav.source": "05_QUELLCODE",
    "landing.nav.sourcePlain": "Quellcode",
    "landing.nav.signIn": "Anmelden",
    "landing.cta.invite": "Einladung anfragen",
    "landing.cta.desktopShort": "Desktop-App: Win · Linux · Arch",
    "landing.cta.selfHost": "Selbst hosten",
    "landing.invite.subject": "Einladung für Gelabber",
    "landing.skipToContent": "Zum Inhalt springen",

    "landing.hero.lead":
      "Sprachkanäle, Chat und mehrere Live-Bildschirme gleichzeitig für deine Gaming-Runde, unter MIT-Lizenz.",
    "landing.hero.betaTitle": "[OFFENE BETA AUF EINLADUNG]",
    "landing.hero.betaBody":
      "Aktiv in Entwicklung. Funktionen ändern sich noch und manches kann haken. Dein Feedback hilft direkt weiter.",
    "landing.hero.betaFeedback": "Feedback geben",
    "landing.hero.betaIssues": "GitHub Issues",

    "landing.room.name": "Sofa",
    "landing.room.server": "Wohnzimmer",
    "landing.room.summary": "4 im Kanal · 3 live",
    "landing.room.previewLabel": "App-Vorschau",
    "landing.room.viewLabel": "Ansicht im Sprachkanal",
    "landing.room.grid": "Raster",
    "landing.room.focus": "Fokus",
    "landing.room.liveBadge": "LIVE",
    "landing.room.connected": "Verbunden",
    "landing.room.noise": "lokale Rauschunterdrückung aktiv",
    "landing.room.streamMiraAlt":
      "Live-Stream von Mira: Koop-Action-RPG im Dungeon, wie im Sprachkanal geteilt.",
    "landing.room.streamJonasAlt":
      "Live-Stream von Jonas: nächtliches Straßenrennen, wie im Sprachkanal geteilt.",
    "landing.room.streamLenaAlt":
      "Live-Stream von Lena: Voxel-Aufbauspiel im Dorf, wie im Sprachkanal geteilt.",

    "landing.screenshotAlt":
      "Gelabber im Browser: ein Server mit seinen Kanälen und dem Chat, während jemand im Sprachkanal live ist.",

    "landing.lives.title": "Alle teilen gleichzeitig.",
    "landing.lives.body":
      "Wer im Sprachkanal live geht, zeigt allen einen Bildschirm oder ein Fenster. Mehrere Streams laufen parallel, und du wechselst jederzeit zwischen Raster, Fokus und Vollbild.",
    "landing.lives.detail":
      "Eigener mediasoup-SFU und lokale Rauschunterdrückung im Client. Kein Audio verlässt deinen Server zur Verarbeitung.",

    "landing.private.title": "Privat ab dem ersten Raum.",
    "landing.private.body":
      "Einer Community trittst du nur über einen Einladungslink bei. Nichts ist öffentlich sichtbar, solange der Inhaber es nicht freigibt.",
    "landing.private.specAccessKey": "ZUGANG",
    "landing.private.specAccessVal": "Einladungslink, privat ab Raum 1",
    "landing.private.specMediaKey": "MEDIEN",
    "landing.private.specMediaVal": "eigener mediasoup-SFU, mehrere Streams parallel",
    "landing.private.specAudioKey": "AUDIO",
    "landing.private.specAudioVal": "lokale Rauschunterdrückung im Client",

    "landing.open.title": "Open Source unter MIT-Lizenz",
    "landing.open.body":
      "Die gehostete Instanz läuft mit demselben Quellcode, den du auf eigener Hardware startest. Kein gesonderter Fork, keine versteckten Schranken.",

    "landing.selfHost.title": "Auf deinem eigenen Server.",
    "landing.selfHost.body":
      "Drei Befehle starten Gelabber mit Docker Compose, sobald die Passwörter in .env stehen. Die Betriebsanleitung erklärt TLS, TURN, Backups und Updates.",
    "landing.selfHost.guide": "Betriebsanleitung lesen",
    "landing.selfHost.copy": "Kopieren",
    "landing.selfHost.copied": "Kopiert",

    "landing.download.title": "Im Browser oder als Desktop-App.",
    "landing.download.body":
      "Native App für Linux und Windows mit globalem Push-to-Talk und eigenem Updater. Auf dem Smartphone läuft Gelabber direkt als Web-App.",
    "landing.download.cta": "Desktop-App herunterladen",
    "landing.download.platforms":
      "Windows (Setup .exe), Linux (.tar.gz) und Arch Linux (pacman) über GitHub Releases.",
    "landing.desktop.link": "Desktop-App einrichten",
    "landing.download.beta":
      "Beta-Hinweis zu Download und Anmeldung: Gelabber ist aktiv in Entwicklung. Funktionen ändern sich noch und vereinzelt kann etwas haken. Probleme meldest du jederzeit über Feedback oder GitHub.",

    "landing.join.title": "Mitmachen oder betreiben lassen",
    "landing.join.body":
      "Die gehostete Instanz ist kostenlos und in der Einladungs-Beta auf Deutsch und Englisch. Melde dich mit bestehendem Konto an oder frag einen Zugang für deine Gaming-Runde an.",
    "landing.managed.title": "Eigene Instanz, von uns betrieben",
    "landing.managed.body":
      "Eigene Adresse und eigene Daten, ohne Serverpflege. Erzähl uns kurz von deiner Gruppe, und wir melden uns.",
    "landing.managed.write": "Schreib an {email}",

    "landing.footer.label": "Rechtliches und Sprache",
    "landing.footer.licence": "Gelabber · MIT-Lizenz",

    "legal.imprint": "Impressum",
    "legal.privacy": "Datenschutz",
    "legal.terms": "Nutzungsbedingungen",
    "legal.navLabel": "Rechtliches",
    "legal.signIn": "Anmelden",
    "legal.imprintLead": "Angaben nach § 5 DDG.",
    "legal.operator": "Betreiber",
    "legal.contact": "Kontakt",
    "legal.email": "E-Mail",
    "legal.phone": "Telefon",
    "legal.responsible": "Verantwortlich für den Inhalt",
    "legal.report": "Inhalte melden",
    // The report action's label in the app. It moves to the discovery
    // catalog's key for that action once that package is in the base (#522).
    "legal.reportAction": "Melden",
    "legal.reportText":
      "Rechtswidrige Inhalte meldest du über „{action}“ am Server oder an <link>{email}</link>.",
    "legal.onlyOtherLanguage": "Dieser Text liegt nur auf Englisch vor.",

    "meta.feedbackTitle": "Feedback zu Gelabber",
    "meta.feedbackDescription":
      "Eine Idee, ein Problem oder Lob an die Betreiber dieser Gelabber-Instanz.",
    "feedback.link": "Feedback",
    "feedback.title": "Feedback zu Gelabber",
    "feedback.betaNote":
      "Gelabber ist in der Beta: sag uns direkt, wenn etwas hakt, fehlt oder gut läuft.",
    "feedback.lead":
      "Kein Konto, aber etwas zu sagen? Schreib den Betreibern dieser Instanz eine Idee, ein Problem oder Lob. Wir schicken dir einen Bestätigungslink; erst damit kommt dein Feedback an.",
    "feedback.kind.legend": "Worum geht es?",
    "feedback.kind.idea": "Idee",
    "feedback.kind.problem": "Problem",
    "feedback.kind.praise": "Lob",
    "feedback.text.label": "Deine Nachricht",
    "feedback.text.hint": "Höchstens 4.000 Zeichen.",
    "feedback.email.label": "Deine E-Mail-Adresse",
    "feedback.email.hint":
      "Nur für die Bestätigung und eine Antwort. Sie wird nirgends gezeigt.",
    "feedback.honeypot": "Website (leer lassen)",
    "feedback.privacy": "Mehr dazu unter <link>Datenschutz</link>.",
    "feedback.submit": "Feedback senden",
    "feedback.sent.title": "Fast geschafft.",
    "feedback.sent.body":
      "Wir haben dir eine Mail geschickt. Öffne den Link darin innerhalb von 24 Stunden, dann kommt dein Feedback bei den Betreibern an. Keine Mail da? Schau im Spam-Ordner nach oder <link>schick das Formular noch einmal</link>.",
    "feedback.thanks.title": "Danke!",
    "feedback.thanks.body":
      "Dein Feedback ist bei den Betreibern angekommen. Wenn sie antworten, bekommst du eine Mail.",
    "feedback.expired.title": "Link abgelaufen.",
    "feedback.expired.body":
      "Dieser Link ist ungültig oder älter als 24 Stunden, und dein Feedback wurde nicht verschickt. <link>Schick es bitte noch einmal</link>.",
    "feedback.error.title": "Das hat nicht geklappt.",
    "feedback.error.body":
      "Dein Feedback wurde nicht verschickt. Vielleicht kamen von deinem Anschluss gerade zu viele Nachrichten, oder eine Angabe fehlte. <link>Versuch es später noch einmal</link>.",
  },
  {
    "meta.landingTitle":
      "Gelabber: voice, chat and multiple live screens for your gaming group",
    "meta.pageTitle": "{page} | Gelabber",
    "meta.legalDescription": "{page} of this Gelabber instance.",

    "theme.label": "Colour scheme",
    "theme.system": "System",
    "theme.light": "Light",
    "theme.dark": "Dark",
    "theme.toggleToLight": "Switch to light appearance",
    "theme.toggleToDark": "Switch to dark appearance",

    "landing.nav.label": "Main navigation",
    "landing.nav.live": "01_LIVE",
    "landing.nav.private": "02_PRIVATE",
    "landing.nav.selfHost": "03_DOCKER",
    "landing.nav.download": "04_DESKTOP",
    "landing.nav.source": "05_SOURCE",
    "landing.nav.sourcePlain": "Source code",
    "landing.nav.signIn": "Sign in",
    "landing.cta.invite": "Request an invite",
    "landing.cta.desktopShort": "Desktop app: Win · Linux · Arch",
    "landing.cta.selfHost": "Host it yourself",
    "landing.invite.subject": "Gelabber invite",
    "landing.skipToContent": "Skip to content",

    "landing.hero.lead":
      "Voice rooms, chat and several live screens at once for your gaming group, under the MIT licence.",
    "landing.hero.betaTitle": "[INVITATION-ONLY OPEN BETA]",
    "landing.hero.betaBody":
      "Under active development. Features still change and rough edges happen. Your feedback shapes what comes next.",
    "landing.hero.betaFeedback": "Send feedback",
    "landing.hero.betaIssues": "GitHub Issues",

    "landing.room.name": "Sofa",
    "landing.room.server": "Living Room",
    "landing.room.summary": "4 in the channel · 3 live",
    "landing.room.previewLabel": "App preview",
    "landing.room.viewLabel": "Voice channel layout",
    "landing.room.grid": "Grid",
    "landing.room.focus": "Focus",
    "landing.room.liveBadge": "LIVE",
    "landing.room.connected": "Connected",
    "landing.room.noise": "local noise suppression active",
    "landing.room.streamMiraAlt":
      "Mira's live stream: co-op action RPG dungeon gameplay shared in the voice channel.",
    "landing.room.streamJonasAlt":
      "Jonas's live stream: midnight neon street racing gameplay shared in the voice channel.",
    "landing.room.streamLenaAlt":
      "Lena's live stream: voxel sandbox village building gameplay shared in the voice channel.",

    "landing.screenshotAlt":
      "Gelabber in the browser: a server with its channels and chat while someone is live in a voice channel.",

    "landing.lives.title": "Everyone shares at once.",
    "landing.lives.body":
      "Whoever goes live in a voice room shares a screen or a window with everyone. Several streams run side by side, and you switch between grid, focus and full window.",
    "landing.lives.detail":
      "Self-hosted mediasoup SFU with local noise suppression in the client. No audio leaves your server for processing.",

    "landing.private.title": "Private from the first room.",
    "landing.private.body":
      "Members only join a community through an invite link. Nothing is publicly listed unless the owner decides to turn discovery on.",
    "landing.private.specAccessKey": "ACCESS",
    "landing.private.specAccessVal": "Invite link, private from room 1",
    "landing.private.specMediaKey": "MEDIA",
    "landing.private.specMediaVal": "Self-hosted mediasoup SFU, parallel streams",
    "landing.private.specAudioKey": "AUDIO",
    "landing.private.specAudioVal": "Local noise suppression in the client",

    "landing.open.title": "Open source under the MIT licence",
    "landing.open.body":
      "The hosted instance runs the exact same source code you can deploy on your own hardware. No separate fork and no hidden paywalls.",

    "landing.selfHost.title": "On your own server.",
    "landing.selfHost.body":
      "Three commands start Gelabber with Docker Compose once the passwords in .env are set. The operator guide covers TLS, TURN, backups and updates.",
    "landing.selfHost.guide": "Read the operator guide",
    "landing.selfHost.copy": "Copy",
    "landing.selfHost.copied": "Copied",

    "landing.download.title": "In the browser or on desktop.",
    "landing.download.body":
      "Native app for Linux and Windows with global push-to-talk and its own updater. On phones, Gelabber runs directly as a web app.",
    "landing.download.cta": "Download desktop app",
    "landing.download.platforms":
      "Windows (setup .exe), Linux (.tar.gz) and Arch Linux (pacman) via GitHub Releases.",
    "landing.desktop.link": "Set up the desktop app",
    "landing.download.beta":
      "Beta notice for downloads and sign-up: Gelabber is under active development. Features still change and rough edges happen. Report problems any time via Feedback or GitHub.",

    "landing.join.title": "Join the beta or let us host it",
    "landing.join.body":
      "The hosted instance is free during the invitation-only beta, in German and English. Sign in with an existing account or ask for access for your gaming group.",
    "landing.managed.title": "A dedicated instance, run by us",
    "landing.managed.body":
      "Your own address and your own data, without looking after a server. Tell us about your group and we will get back to you.",
    "landing.managed.write": "Write to {email}",

    "landing.footer.label": "Legal and language",
    "landing.footer.licence": "Gelabber · MIT licence",

    "legal.imprint": "Imprint",
    "legal.privacy": "Privacy",
    "legal.terms": "Terms",
    "legal.navLabel": "Legal",
    "legal.signIn": "Sign in",
    "legal.imprintLead": "Information according to § 5 DDG.",
    "legal.operator": "Operator",
    "legal.contact": "Contact",
    "legal.email": "Email",
    "legal.phone": "Phone",
    "legal.responsible": "Responsible for the content",
    "legal.report": "Report content",
    "legal.reportAction": "Report",
    "legal.reportText":
      "Report unlawful content with “{action}” on the server or to <link>{email}</link>.",
    "legal.onlyOtherLanguage": "This text is only available in German.",

    "meta.feedbackTitle": "Feedback on Gelabber",
    "meta.feedbackDescription":
      "An idea, a problem or praise for the operators of this Gelabber instance.",
    "feedback.link": "Feedback",
    "feedback.title": "Feedback on Gelabber",
    "feedback.betaNote":
      "Gelabber is in beta: let us know directly when something breaks, feels off or works well.",
    "feedback.lead":
      "No account, but something to say? Send the operators of this instance an idea, a problem or praise. We'll send you a confirmation link; your feedback only arrives once you open it.",
    "feedback.kind.legend": "What is it about?",
    "feedback.kind.idea": "Idea",
    "feedback.kind.problem": "Problem",
    "feedback.kind.praise": "Praise",
    "feedback.text.label": "Your message",
    "feedback.text.hint": "At most 4,000 characters.",
    "feedback.email.label": "Your email address",
    "feedback.email.hint":
      "Only for the confirmation and a reply. It is not shown anywhere.",
    "feedback.honeypot": "Website (leave empty)",
    "feedback.privacy": "More under <link>Privacy</link>.",
    "feedback.submit": "Send feedback",
    "feedback.sent.title": "Almost there.",
    "feedback.sent.body":
      "We've sent you an email. Open the link in it within 24 hours and your feedback reaches the operators. No email? Check your spam folder or <link>send the form again</link>.",
    "feedback.thanks.title": "Thank you!",
    "feedback.thanks.body":
      "Your feedback has reached the operators. If they reply, you'll get an email.",
    "feedback.expired.title": "Link expired.",
    "feedback.expired.body":
      "This link is invalid or older than 24 hours, and your feedback was not sent. <link>Please send it again</link>.",
    "feedback.error.title": "That didn't work.",
    "feedback.error.body":
      "Your feedback was not sent. Perhaps too many messages came from your connection just now, or something was missing. <link>Please try again later</link>.",
  },
);

export { publicPages as public };
