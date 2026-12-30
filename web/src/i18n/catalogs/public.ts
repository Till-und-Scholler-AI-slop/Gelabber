import { defineCatalog } from "../catalog.ts";

// The public pages an instance can publish (src/public): the landing page,
// the legal pages, the feedback form, the help pages and the page on
// accessibility. They are static HTML built at build time in both languages,
// so every text here ends up in a file, never in the app.
// `public` is reserved in strict code, so the binding has another name and
// the export carries the file's.
const publicPages = defineCatalog(
  "public",
  {
    "meta.landingTitle": "Gelabber: Voicechat mit 4K-Streams für alle",
    "meta.landingDescription":
      "Reden, schreiben und Bildschirme zeigen in bis zu 4K mit 60 FPS. Kostenlos und Open Source, im Browser und als App für Windows und Linux.",
    "meta.pageTitle": "{page} – Gelabber",
    "meta.legalDescription": "{page} dieser Gelabber-Instanz.",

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

    // The help pages (GEL-206). What stands in „…“ is a label of the app;
    // render.test.tsx looks each one up in the app's catalogs.
    "meta.helpDescription":
      "Kurze Anleitungen zu Mikrofon, Live und Einladungen in Gelabber.",
    "help.index": "Hilfe",
    "help.microphone": "Mikrofon",
    "help.live": "Live gehen",
    "help.invites": "Leute einladen",
    "help.keys.title": "Tastenkürzel",
    "help.keys.body":
      "Klicke unten in der Seitenleiste auf deinen Namen und wähle unter „Hilfe und Feedback“ den Eintrag „Tastenkürzel“. Dort stehen alle festen Tasten von Gelabber. Auf Handys und Tablets fehlt dieser Eintrag.",

    "help.microphone.choose.title": "Mikrofon auswählen",
    "help.microphone.choose.body":
      "Öffne „Einstellungen“ und dort „Ton & Video“. Bei „Mikrofon“ wählst du das Gerät aus. Zeigt der Browser keine Gerätenamen, klicke auf „Gerätenamen anzeigen“ und erlaube den Zugriff.",
    "help.microphone.test.title": "Mikrofon testen",
    "help.microphone.test.body":
      "Klicke darunter auf „Mikrofon testen“ und dann auf „Test starten“. Sprich: Der Pegel muss sich bewegen. Der Test läuft nur auf deinem Gerät, niemand hört mit.",
    "help.microphone.silent.title": "Die anderen hören dich nicht",
    "help.microphone.silent.muted":
      "Schau im Sprachkanal nach, ob du stummgeschaltet bist.",
    "help.microphone.silent.ptt":
      "Bei „Push-to-Talk“ sendet dein Mikrofon nur, solange du die Taste hältst. Ohne Taste bleibt es stumm. Die Taste legst du in den Einstellungen unter „Tastenkürzel“ fest.",
    "help.microphone.silent.browser":
      "Erlaube Gelabber in den Website-Einstellungen des Browsers den Zugriff auf dein Mikrofon.",
    "help.microphone.silent.device":
      "Prüfe den Stummschalter am Headset und ob ein anderes Programm das Mikrofon benutzt.",
    "help.microphone.noise.title": "Hintergrundgeräusche",
    "help.microphone.noise.body":
      "Bei „Rauschfilter“ wählst du, wie viel gefiltert wird. „Stark“ entfernt auch mehr Tippen und Klicken, braucht aber mehr Rechenleistung. Für Musik wähle „Aus“.",

    "help.live.start.title": "Bildschirm zeigen",
    "help.live.start.join": "Tritt einem Sprachkanal bei.",
    "help.live.start.open": "Klicke auf „Live“ und dann auf „Live gehen“.",
    "help.live.start.source":
      "Wähle einen Bildschirm oder ein Fenster, in manchen Browsern auch einen Tab.",
    "help.live.start.who":
      "Alle im Sprachkanal können zusehen. Lässt sich „Live gehen“ nicht anklicken, darfst du auf diesem Server nicht live gehen.",
    "help.live.sound.title": "Ton",
    "help.live.sound.body":
      "Schalte im selben Menü „Ton mitsenden“ ein, bevor du startest. Im Browser wählst du den Ton zusätzlich im Freigabedialog aus. Je nach Browser und Quelle geht nur das Bild.",
    "help.live.picture.title": "Bild",
    "help.live.picture.body":
      "Unter „Qualität“ stellst du Auflösung und Bildrate ein. Zeigst du Text, schalte „Text scharf halten“ ein: Bei schwacher Verbindung sinkt dann zuerst die Bildrate, nicht die Auflösung.",
    "help.live.end.title": "Live beenden",
    "help.live.end.body":
      "Klicke auf „Live beenden“. Du bleibst im Sprachkanal.",
    "help.live.phone.title": "Am Handy",
    "help.live.phone.body":
      "Im Browser am Handy kannst du zuschauen, aber nicht selbst live gehen.",

    "help.invites.send.title": "Link verschicken",
    "help.invites.send.body":
      "Öffne das Menü des Servers und wähle „Leute einladen“. „Link kopieren“ kopiert den Einladungslink. Unter „An Freunde senden“ schickst du ihn als Direktnachricht.",
    "help.invites.send.missing":
      "Fehlt der Eintrag, darfst du auf diesem Server niemanden einladen.",
    "help.invites.options.title": "Link begrenzen",
    "help.invites.options.body":
      "Unter „Link-Optionen ändern“ legst du fest, wann der Link abläuft und wie oft er nutzbar ist.",
    "help.invites.revoke.title": "Link widerrufen",
    "help.invites.revoke.body":
      "Wer den Server verwaltet, findet alle Links in den „Servereinstellungen“ unter „Einladungen“ und kann sie dort widerrufen. Wer schon Mitglied ist, bleibt es.",
    "help.invites.join.title": "Einem Server beitreten",
    "help.invites.join.body":
      "Öffne den Link, den du bekommen hast. Oder klicke links bei den Servern auf „Server hinzufügen“ und füge den Link oder den Code ein. Auf manchen Servern muss erst jemand deine Anfrage annehmen.",

    // The page on accessibility (GEL-255). As on the help pages, what stands
    // in „…“ is a label of the app.
    "meta.accessibilityDescription":
      "Wie du Gelabber mit der Tastatur bedienst, was du anpassen kannst und was noch fehlt.",
    "accessibility.link": "Barrierefreiheit",
    "accessibility.title": "Tastatur und Barrierefreiheit",
    "accessibility.lead":
      "Wie du Gelabber mit der Tastatur bedienst, was du anpassen kannst und was noch fehlt. Alles gilt im Browser und in der Desktop-App, wenn nichts anderes dabeisteht. Diese Seite ist keine rechtliche Erklärung zur Barrierefreiheit.",
    "accessibility.keyboard.title": "Mit der Tastatur bedienen",
    "accessibility.keyboard.tab":
      "Mit Tab gehst du von einem Bereich zum nächsten. Als Erstes kommt „Zum Inhalt springen“.",
    "accessibility.keyboard.lists":
      "Die Listen der Server, Kanäle, Direktnachrichten, Mitglieder und Nachrichten sind für Tab je ein Halt. In der Liste gehst du mit ↑ und ↓ weiter. Nur in der Mitgliederliste der Desktop-App gehst du mit Tab von Person zu Person.",
    "accessibility.keyboard.menu":
      "Umschalt+F10 oder die Menütaste öffnet das Menü eines Eintrags oder einer Nachricht.",
    "accessibility.keyboard.escape":
      "Esc schließt Dialoge und Menüs. Danach bist du wieder an der Stelle, von der aus du sie geöffnet hast.",
    "accessibility.keyboard.focus":
      "Ein Rahmen zeigt, welches Element du gerade ausgewählt hast.",
    "accessibility.shortcuts.title": "Tastenkürzel",
    "accessibility.shortcuts.open":
      "Strg+Umschalt+7 öffnet eine Übersicht aller festen Tasten. Du kannst auch unten in der Seitenleiste auf deinen Namen klicken und unter „Hilfe und Feedback“ den Eintrag „Tastenkürzel“ wählen. Auf Handys und Tablets fehlt dieser Eintrag.",
    "accessibility.shortcuts.examples":
      "Strg+K öffnet einen Server, einen Kanal oder eine Unterhaltung. Strg+F sucht in der Unterhaltung. Auf dem Mac nimmst du ⌘ statt Strg.",
    "accessibility.shortcuts.own":
      "Die Tasten für den Sprachkanal, etwa für Stummschaltung und Push-to-Talk, legst du in den „Einstellungen“ unter „Tastenkürzel“ selbst fest.",
    "accessibility.motion.title": "Weniger Bewegung",
    "accessibility.motion.system":
      "Ist auf deinem Gerät weniger Bewegung eingestellt, stehen die Animationen in Gelabber still. In den „Einstellungen“ unter „Darstellung“ kannst du das bei „Bewegung reduzieren“ auch selbst festlegen.",
    "accessibility.motion.gifs":
      "GIFs und animierte Bilder in Nachrichten starten dann erst, wenn du auf sie zeigst oder sie startest. Das erreichst du auch, indem du „GIFs automatisch abspielen“ ausschaltest.",
    "accessibility.text.title": "Textgröße und Abstände",
    "accessibility.text.size":
      "Unter „Darstellung“ stellst du bei „Textgröße“ die ganze Oberfläche auf 75 bis 200 % ein. Ist das Fenster für die gewählte Größe zu schmal, nimmt Gelabber eine kleinere. „Textgröße der Nachrichten“ ändert nur den Text der Nachrichten, von 87,5 bis 125 %.",
    "accessibility.text.density":
      "„Abstände“ bestimmt, wie dicht die Listen der Server, Kanäle und Mitglieder stehen.",
    "accessibility.contrast.title": "Farben und Kontrast",
    "accessibility.contrast.presets":
      "In allen mitgelieferten Themes hat Text einen Kontrast von mindestens 4,5:1. Bei „Hoher Kontrast hell“ und „Hoher Kontrast dunkel“ sind es 7:1 für Text und 4,5:1 für Rahmen. Ist dein Gerät auf mehr Kontrast eingestellt, bietet Gelabber dir das passende unter „Themes“ an.",
    "accessibility.contrast.own":
      "Machst du ein eigenes Theme, steht unter „Kontrast prüfen“, was schwer lesbar ist. „Kontraste verbessern“ passt die Farben an. Speichern kannst du ein Theme auch mit zu wenig Kontrast.",
    "accessibility.contrast.saturation":
      "„Farbsättigung“ macht die Farben jedes Themes blasser, bis hin zu Graustufen.",
    "accessibility.contrast.hdr":
      "Im Browser zeigt „HDR-Helligkeit begrenzen“ HDR-Bilder und HDR-Videos nicht heller als die Oberfläche. Kann dein Browser das nicht, fehlt der Schalter.",
    "accessibility.reader.title": "Alt-Texte und Screenreader",
    "accessibility.reader.alt":
      "Zu Bildern, die du sendest, kannst du einen Alt-Text mit bis zu 1.000 Zeichen schreiben, vor dem Senden oder später über „Alt-Text hinzufügen“. Screenreader lesen ihn vor, und in der Bildansicht ist er zu sehen. Fehlt er, lesen sie den Dateinamen vor.",
    "accessibility.reader.messages":
      "Jede Nachricht hat für Screenreader einen Namen aus Absender und Uhrzeit. Im Browser können sie neue Nachrichten in der offenen Unterhaltung von selbst ansagen.",
    "accessibility.gaps.title": "Was noch fehlt",
    "accessibility.gaps.announce":
      "Die Desktop-App sagt neue Nachrichten nicht über Screenreader an.",
    "accessibility.gaps.rtl":
      "Für Sprachen, die von rechts nach links geschrieben werden, ist die Oberfläche nicht ausgelegt.",
    "accessibility.gaps.captions":
      "Für Gespräche und Live gibt es keine Untertitel.",
    "accessibility.gaps.whiteboard":
      "Auf dem Whiteboard kannst du nur mit Maus, Stift oder Finger zeichnen. Notizen gehen auch mit der Tastatur.",
    "accessibility.gaps.linuxMotion":
      "Auf manchen Linux-Desktops kann die Desktop-App nicht lesen, ob weniger Bewegung eingestellt ist. Wähle dort bei „Bewegung reduzieren“ selbst „An“.",
    "accessibility.report.title": "Etwas geht nicht?",
    "accessibility.report.body":
      "Schreib den Betreibern dieser Instanz über das <link>Feedback-Formular</link>, was nicht geht und womit du Gelabber bedienst.",
  },
  {
    "meta.landingTitle": "Gelabber: voice chat with 4K streams for everyone",
    "meta.landingDescription":
      "Talk, write and show your screen in up to 4K at 60 FPS. Free and open source, in the browser and as an app for Windows and Linux.",
    "meta.pageTitle": "{page} – Gelabber",
    "meta.legalDescription": "{page} of this Gelabber instance.",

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

    "meta.helpDescription":
      "Short guides to the microphone, Live and invites in Gelabber.",
    "help.index": "Help",
    "help.microphone": "Microphone",
    "help.live": "Go Live",
    "help.invites": "Invite people",
    "help.keys.title": "Keyboard shortcuts",
    "help.keys.body":
      "Click your name at the bottom of the sidebar and choose “Keyboard shortcuts” under “Help and feedback”. It lists every fixed key of Gelabber. Phones and tablets do not have this entry.",

    "help.microphone.choose.title": "Choose a microphone",
    "help.microphone.choose.body":
      "Open “Settings” and there “Sound & video”. Pick the device next to “Microphone”. If the browser shows no device names, click “Show device names” and allow access.",
    "help.microphone.test.title": "Test the microphone",
    "help.microphone.test.body":
      "Click “Test microphone” below it and then “Start test”. Speak: the level has to move. The test runs only on your device, nobody hears it.",
    "help.microphone.silent.title": "The others can’t hear you",
    "help.microphone.silent.muted":
      "Check in the voice channel whether you are muted.",
    "help.microphone.silent.ptt":
      "With “Push to talk” your microphone sends only while you hold the key. Without a key it stays muted. You set the key in the settings under “Shortcuts”.",
    "help.microphone.silent.browser":
      "Allow Gelabber to use your microphone in the browser’s site settings.",
    "help.microphone.silent.device":
      "Check the mute switch on your headset, and whether another program is using the microphone.",
    "help.microphone.noise.title": "Background noise",
    "help.microphone.noise.body":
      "“Noise filter” sets how much is filtered. “Strong” removes more typing and clicking too, but needs more computing power. For music, choose “Off”.",

    "help.live.start.title": "Show your screen",
    "help.live.start.join": "Join a voice channel.",
    "help.live.start.open": "Click “Live” and then “Go Live”.",
    "help.live.start.source":
      "Pick a screen or a window, in some browsers also a tab.",
    "help.live.start.who":
      "Everyone in the voice channel can watch. If you can’t click “Go Live”, you may not go live on this server.",
    "help.live.sound.title": "Sound",
    "help.live.sound.body":
      "Turn on “Share sound” in the same menu before you start. In the browser you also pick the sound in its sharing dialog. Some browsers and sources share only the picture.",
    "help.live.picture.title": "Picture",
    "help.live.picture.body":
      "Set the resolution and frame rate under “Quality”. If you show text, turn on “Keep text sharp”: on a weak connection the frame rate then drops first, not the resolution.",
    "help.live.end.title": "End your Live",
    "help.live.end.body": "Click “End Live”. You stay in the voice channel.",
    "help.live.phone.title": "On a phone",
    "help.live.phone.body":
      "In a phone’s browser you can watch, but not go live yourself.",

    "help.invites.send.title": "Send a link",
    "help.invites.send.body":
      "Open the server’s menu and choose “Invite people”. “Copy link” copies the invite link. Under “Send to friends” you send it as a direct message.",
    "help.invites.send.missing":
      "If the entry is missing, you may not invite anyone to this server.",
    "help.invites.options.title": "Limit a link",
    "help.invites.options.body":
      "Under “Change link options” you set when the link expires and how often it can be used.",
    "help.invites.revoke.title": "Revoke a link",
    "help.invites.revoke.body":
      "Whoever manages the server finds all links in the “Server settings” under “Invites” and can revoke them there. People who already joined stay members.",
    "help.invites.join.title": "Join a server",
    "help.invites.join.body":
      "Open the link you got. Or click “Add server” next to the servers on the left and paste the link or the code. On some servers someone has to accept your request first.",

    "meta.accessibilityDescription":
      "How to use Gelabber with the keyboard, what you can adjust and what is still missing.",
    "accessibility.link": "Accessibility",
    "accessibility.title": "Keyboard and accessibility",
    "accessibility.lead":
      "How to use Gelabber with the keyboard, what you can adjust and what is still missing. Everything applies to the browser and the desktop app unless it says otherwise. This page is not a legal accessibility statement.",
    "accessibility.keyboard.title": "Use the keyboard",
    "accessibility.keyboard.tab":
      "Tab takes you from one area to the next. The first stop is “Skip to content”.",
    "accessibility.keyboard.lists":
      "The lists of servers, channels, direct messages, members and messages are one Tab stop each. Inside a list, ↑ and ↓ move on. Only in the desktop app’s member list does Tab go from person to person.",
    "accessibility.keyboard.menu":
      "Shift+F10 or the menu key opens the menu of an entry or a message.",
    "accessibility.keyboard.escape":
      "Esc closes dialogs and menus. You are then back where you opened them.",
    "accessibility.keyboard.focus":
      "An outline shows which element you have selected.",
    "accessibility.shortcuts.title": "Keyboard shortcuts",
    "accessibility.shortcuts.open":
      "Ctrl+/ opens an overview of every fixed key. You can also click your name at the bottom of the sidebar and choose “Keyboard shortcuts” under “Help and feedback”. Phones and tablets do not have this entry.",
    "accessibility.shortcuts.examples":
      "Ctrl+K opens a server, a channel or a conversation. Ctrl+F searches the conversation. On a Mac, use ⌘ instead of Ctrl.",
    "accessibility.shortcuts.own":
      "You choose the keys for the voice channel, such as mute and push to talk, in the “Settings” under “Shortcuts”.",
    "accessibility.motion.title": "Less motion",
    "accessibility.motion.system":
      "If your device is set to less motion, the animations in Gelabber stay still. You can also decide this yourself in the “Settings” under “Appearance”, with “Reduce motion”.",
    "accessibility.motion.gifs":
      "GIFs and animated images in messages then play only when you point at them or start them. Turning off “Play GIFs automatically” does the same.",
    "accessibility.text.title": "Text size and spacing",
    "accessibility.text.size":
      "Under “Appearance”, “Text size” scales the whole interface from 75 to 200%. If the window is too narrow for the size you chose, Gelabber uses a smaller one. “Message text size” changes only the text of messages, from 87.5 to 125%.",
    "accessibility.text.density":
      "“Spacing” sets how close together the lists of servers, channels and members are.",
    "accessibility.contrast.title": "Colours and contrast",
    "accessibility.contrast.presets":
      "In every built-in theme, text has a contrast of at least 4.5:1. “High contrast light” and “High contrast dark” have 7:1 for text and 4.5:1 for borders. If your device is set to more contrast, Gelabber offers you the matching one under “Themes”.",
    "accessibility.contrast.own":
      "If you make your own theme, “Check contrast” lists what is hard to read. “Improve contrast” adjusts the colours. You can also save a theme with too little contrast.",
    "accessibility.contrast.saturation":
      "“Colour saturation” makes the colours of every theme paler, down to greyscale.",
    "accessibility.contrast.hdr":
      "In the browser, “Limit HDR brightness” shows HDR images and HDR videos no brighter than the interface. If your browser can’t do this, the switch is missing.",
    "accessibility.reader.title": "Alt texts and screen readers",
    "accessibility.reader.alt":
      "You can write an alt text of up to 1,000 characters for images you send, before sending or later with “Add alt text”. Screen readers read it out, and the image viewer shows it. Without one, they read out the file name.",
    "accessibility.reader.messages":
      "For screen readers, every message is named by its author and time. In the browser they can announce new messages in the open conversation on their own.",
    "accessibility.gaps.title": "What is still missing",
    "accessibility.gaps.announce":
      "The desktop app does not announce new messages to screen readers.",
    "accessibility.gaps.rtl":
      "The interface is not made for languages written from right to left.",
    "accessibility.gaps.captions":
      "There are no captions for conversations and Live.",
    "accessibility.gaps.whiteboard":
      "On the whiteboard you can draw only with a mouse, a pen or a finger. Notes also work with the keyboard.",
    "accessibility.gaps.linuxMotion":
      "On some Linux desktops, the desktop app can’t read whether less motion is set. There, choose “On” under “Reduce motion” yourself.",
    "accessibility.report.title": "Something doesn’t work?",
    "accessibility.report.body":
      "Use the <link>feedback form</link> to tell the operators of this instance what doesn’t work and how you use Gelabber.",
  },
);

export { publicPages as public };
