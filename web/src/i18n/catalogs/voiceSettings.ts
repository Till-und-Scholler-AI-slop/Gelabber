// Audio & video settings: the settings page, the quick call
// settings, push to talk and the microphone test.
import { defineCatalog } from "../catalog.ts";

export const voiceSettings = defineCatalog(
  "voiceSettings",
  {
    "diagnostics.title": "Diagnose",
    percent: "{percent} %",
    "form.intro":
      "Passe Mikrofon, Lautsprecher und Kamera an. Die Übertragung hat standardmäßig keine Bitratengrenze durch Gelabber.",
    "form.applyNote":
      "Änderungen gelten beim nächsten Start und werden, soweit unterstützt, auch auf laufende Streams angewendet.",
    "input.title": "Eingabe",
    "input.microphone": "Mikrofon",
    "input.testMicrophone": "Mikrofon testen",
    "input.gain": "Mikrofonverstärkung",
    "input.gainHint":
      "100 % fügt keine Verstärkung hinzu. Andere Werte laufen über Web Audio.",
    "input.filter": "Rauschfilter",
    "output.title": "Ausgabe",
    "output.speaker": "Lautsprecher",
    "output.speakerUnsupported":
      "Dieser Browser kann den Lautsprecher nicht wählen. Der Ton folgt der Ausgabe deines Geräts.",
    "output.speakerPhone": "Wo der Ton herauskommt, entscheidet dein Handy.",
    "output.calls": "Anrufe",
    "output.callsHint":
      "Über 100 % wird der Ton digital verstärkt. Nutze dafür Kopfhörer: Über Lautsprecher können die anderen sonst ihr eigenes Echo hören.",
    "output.liveSound": "Live-Ton",
    "output.liveSoundHint":
      "Der Ton von Lives hat eine eigene Lautstärke. Taub schaltet auch diesen Ton aus.",
    "output.muteLiveSound": "Live-Ton stummschalten",
    "output.ducking": "Live-Ton absenken, wenn jemand spricht",
    "output.duckingHint":
      "Lives werden leiser, solange du jemanden im Anruf sprechen hörst. Stimmen und Signaltöne bleiben gleich laut.",
    "output.duckingStrength": "Wie stark der Live-Ton sinkt",
    "output.ducking.light": "Leicht",
    "output.ducking.medium": "Mittel",
    "output.ducking.strong": "Stark",
    "output.duckingOwn": "Auch wenn du selbst sprichst",
    "output.spatial": "Räumlicher Klang",
    "output.spatialHint":
      "Jede Stimme kommt etwas von links oder rechts, passend zu ihrem Platz auf der Bühne. Mit einem Mono-Gerät hörst du keinen Unterschied.",
    "output.spatialUnsupported":
      "Dieser Browser kann das nur über den Standardlautsprecher.",
    "output.liveFloat": "Live auf anderen Seiten",
    "output.liveFloatHint":
      "Ein Live, dem du zuschaust, bleibt in einer Ecke sichtbar, während du woanders liest und schreibst.",
    "output.callSounds": "Signaltöne",
    "output.callSoundsHint": "Unten wählst du, welche Töne du im Anruf hörst.",
    "output.callSoundVolume": "Lautstärke der Signaltöne",
    "output.callSoundVolumeSpeakerHint":
      "Nutzt deinen gewählten Lautsprecher und die Wiedergabelautstärke.",
    "output.callSoundVolumeHint": "Nutzt die Wiedergabelautstärke.",
    "callSounds.play": "„{sound}“ abspielen",
    "callSounds.presence": "Kommen und Gehen",
    "callSounds.joinSelf": "Du trittst bei",
    "callSounds.joinOther": "Jemand tritt bei",
    "callSounds.leaveSelf": "Du gehst",
    "callSounds.leaveOther": "Jemand geht",
    "callSounds.controls": "Eigene Schalter",
    "callSounds.muteSelf": "Stumm",
    "callSounds.unmuteSelf": "Nicht mehr stumm",
    "callSounds.deafen": "Taub",
    "callSounds.undeafen": "Nicht mehr taub",
    "callSounds.cameraOn": "Kamera an",
    "callSounds.cameraOff": "Kamera aus",
    "callSounds.otherMute": "Andere schalten stumm",
    "callSounds.muteOther": "Jemand ist stumm",
    "callSounds.unmuteOther": "Jemand ist nicht mehr stumm",
    "callSounds.live": "Live",
    "callSounds.liveStart": "Live beginnt",
    "callSounds.liveEnd": "Live endet",
    "callSounds.viewers": "Zuschauer",
    "callSounds.viewerJoin": "Jemand schaut dir zu",
    "callSounds.viewerLeave": "Jemand schaut nicht mehr zu",
    "callSounds.ptt": "Push-to-Talk",
    "callSounds.pttOn": "Taste gedrückt",
    "callSounds.pttOff": "Taste losgelassen",
    "output.messageSoundLink":
      "Der Ton für Nachrichten steht unter Benachrichtigungen",
    "advanced.title": "Echo und Browserfilter",
    "advanced.subtitle": "Für Musik oder Lautsprecher",
    "advanced.echo": "Echo",
    "advanced.echoHint":
      "Echo-Unterdrückung (AEC). Bei Lautsprechern empfohlen. Für Musik mit Kopfhörern kannst du sie ausschalten.",
    "advanced.noise": "Rauschunterdrückung",
    "advanced.noiseHint": "Rauschunterdrückung des Browsers.",
    "advanced.autoGain": "Auto-Gain",
    "advanced.autoGainHint":
      "Auto-Gain des Browsers. Gleicht leise und laute Mikrofone auf einen hörbaren Pegel an.",
    "camera.title": "Kamera",
    "camera.device": "Gerät",
    "camera.preview": "Vorschau",
    "camera.previewHint": "Nur du siehst dieses Bild.",
    "camera.background": "Hintergrund",
    "camera.background.off": "Aus",
    "camera.background.blur": "Weichzeichnen",
    "camera.background.dusk": "Dämmerung",
    "camera.background.sea": "Meer",
    "camera.background.forest": "Wald",
    "camera.background.sand": "Sand",
    "camera.backgroundHint":
      "Die anderen sehen nur das fertige Bild. Berechnet wird es auf deinem Gerät.",
    "camera.askFirst": "Vorschau vor dem Einschalten",
    "camera.askFirstHint":
      "Die Kamerataste zeigt dir zuerst dein Bild. Die anderen sehen es erst, wenn du bestätigst.",
    "devices.revealMicFailed":
      "Der Browser gibt die Gerätenamen ohne Mikrofonzugriff nicht heraus.",
    "devices.revealMicHint":
      "Die Gerätenamen zeigt der Browser erst, wenn du den Mikrofonzugriff erlaubst.",
    "devices.revealMic": "Gerätenamen anzeigen",
    "devices.revealCameraFailed":
      "Der Browser gibt die Kameranamen ohne Kamerazugriff nicht heraus.",
    "devices.revealCameraHint":
      "Die Kameranamen zeigt der Browser erst, wenn du den Kamerazugriff erlaubst.",
    "devices.revealCamera": "Kameranamen anzeigen",
    "devices.default": "Standard",
    "devices.defaultNamed": "{name} (Standard)",
    "devices.chosen": "Gewähltes Gerät",
    "quality.label": "Qualität",
    "quality.resolution": "Auflösung",
    "quality.resolutionAuto": "Auto (bis 1080p)",
    "quality.frameRate": "Bildrate",
    "quality.frameRateAuto": "Auto (bis 30 FPS)",
    "quality.auto": "Automatisch",
    "quality.appliedLive": "Auf den laufenden Stream angewendet.",
    "quality.appliesNext":
      "Bitrate und FPS-Limit gelten sofort. Die Auflösung gilt ab dem nächsten Stream.",
    "live.title": "Live",
    "live.qualityHint":
      "Höhere Werte brauchen mehr Rechenleistung und Upload. Die erreichbare Qualität hängt von Quelle, Gerät und Verbindung ab.",
    "live.keepSharp": "Text scharf halten",
    "live.keepSharpOn":
      "Bei schwacher Verbindung sinkt zuerst die Bildrate, die Auflösung bleibt. Gut für Office und Terminal. Gilt sofort, auch im laufenden Live.",
    "live.keepSharpOff":
      "Bei schwacher Verbindung sinkt zuerst die Auflösung, das Bild bleibt flüssig. Gut für Spiele und Videos. Gilt sofort, auch im laufenden Live.",
    "live.autoWatch": "Neue Lives automatisch ansehen",
    "live.autoWatchHint":
      "Startet im Anruf jemand ein Live, siehst du es sofort, höchstens vier zugleich. Laufende Lives und der Ton bleiben, wie sie sind.",
    "live.soundLabel": "Ton im Live",
    "live.shareSound": "Ton mitsenden",
    "live.shareSoundHint":
      "Gilt ab deinem nächsten Live; Ausschalten wirkt sofort. Wähle den Ton im Browserdialog aus; je nach Browser und Quelle ist nur Video verfügbar. Der Live-Ton wird als Stereo-Musik übertragen, ohne Mikrofonfilter.",
    "upload.title": "Upload",
    "upload.noLimitBadge": "ohne Limit",
    "upload.economy": "Sparmodus",
    "upload.economyOn":
      "Ausdrückliche Obergrenzen: Sprache {voice} kbit/s, Live-Ton 128 kbit/s, Video gemeinsam {video}.",
    "upload.economyOff":
      "Für wenig Upload: Sprache {voice} kbit/s, Live-Ton 128 kbit/s, Video gemeinsam {video}.",
    "upload.videoLimit": "Video-Limit",
    "upload.economyLimit": "Sparmodus ({limit})",
    "upload.noLimit": "Ohne Limit",
    "upload.customLimit": "Eigenes Limit",
    "upload.customLimitUnit": "Mbit/s für alle Videos zusammen",
    "upload.customLimitLabel": "Eigenes gemeinsames Video-Limit (Mbit/s)",
    "upload.customLimitError":
      "Erlaubt sind {min} bis {max} Mbit/s. Bis dahin gilt weiter {limit}.",
    "upload.limitHint":
      "Der Browser passt die tatsächliche Bitrate an die Verbindung an. Das Limit ist eine Obergrenze, keine feste Datenrate.",
    "mode.enhanced": "Standard",
    "mode.enhancedHint":
      "Lokale Rauschunterdrückung (RNNoise) und Auto-Gain; Browserfilter als Ersatz",
    "mode.strong": "Stark",
    "mode.strongHint":
      "Entfernt mehr Tippen und Klicken (DeepFilterNet3). Braucht mehr Rechenleistung, lädt beim ersten Mal ein größeres Modell, 10 ms mehr Verzögerung; Standard als Ersatz",
    "mode.browser": "Browserfilter",
    "mode.browserHint": "Rauschunterdrückung und Auto-Gain deines Browsers",
    "mode.original": "Aus (Original / Musik)",
    "mode.originalHint":
      "Stereo sofern unterstützt, ohne Rauschfilter, Auto-Gain oder Sprechpausen-Erkennung",
    "ptt.send": "Senden",
    "ptt.modeLabel": "Sprachübertragung",
    "ptt.activity": "Sprachaktivierung",
    "ptt.activityHint": "Das Mikrofon sendet, sobald du sprichst.",
    "ptt.ptt": "Push-to-Talk",
    "ptt.pttHint": "Das Mikrofon sendet nur, solange du die Taste hältst.",
    "ptt.key": "Taste",
    "ptt.recording": "Taste oder Maustaste drücken … (Esc bricht ab)",
    "ptt.setKey": "Taste festlegen",
    "ptt.noKeyHint": "Ohne Taste bleibt dein Mikrofon in Anrufen stumm.",
    "ptt.keyHint":
      "Im Browser wirkt die Taste nur, solange Gelabber im Vordergrund ist. Die Desktop-App hört sie auch im Hintergrund.",
    "ptt.releaseDelay": "Nachlaufzeit",
    "ptt.releaseDelayHint":
      "So lange sendet das Mikrofon nach dem Loslassen weiter.",
    "ptt.keyLink": "Taste unter Tastenkürzel festlegen",
    "shortcuts.group": "Im Anruf",
    "shortcuts.action.pushToTalk": "Push-to-Talk",
    "shortcuts.action.mute": "Stummschalten",
    "shortcuts.action.deafen": "Taub schalten",
    "shortcuts.action.camera": "Kamera",
    "shortcuts.action.live": "Live gehen oder beenden",
    "shortcuts.action.leave": "Anruf verlassen",
    "shortcuts.action.voiceInput": "Sprachübertragung wechseln",
    "shortcuts.none": "Keine",
    "shortcuts.assign": "Belegen",
    "shortcuts.clear": "Leeren",
    "shortcuts.where": "Nur solange Gelabber den Fokus hat",
    "shortcuts.moveTitle": "Schon belegt",
    "shortcuts.move": "{keys} gehört schon zu „{action}“. Hierher verschieben?",
    "shortcuts.moveConfirm": "Verschieben",
    "shortcuts.refused.fixed":
      "Esc, Eingabe und Rücktaste lassen sich nicht belegen.",
    "shortcuts.refused.altGraph":
      "Mit Alt Gr geht es nicht, Alt Gr schreibt Zeichen.",
    "shortcuts.refused.modifierAlone":
      "Strg, Alt, Umschalt oder Super allein gehen nur für Push-to-Talk.",
    "shortcuts.refused.typing":
      "Dazu gehört Strg, Alt oder Super, sonst löst die Taste beim Schreiben aus. Allein geht nur eine Taste, die nichts schreibt, etwa F1 bis F24 oder Maustaste 4 und 5.",
    "shortcuts.refused.gelabber": "Diese Tasten nutzt Gelabber schon: {use}.",
    "shortcuts.refused.browser": "Diese Tasten behält der Browser für sich.",
    "shortcuts.use.textSize": "Textgröße",
    "shortcuts.use.copy": "Kopieren",
    "shortcuts.use.paste": "Einfügen",
    "shortcuts.use.undo": "Rückgängig",
    "gate.title": "Eingabeempfindlichkeit",
    "gate.autoHint":
      "Automatisch: Gelabber misst das Rauschen in deinem Raum und sendet nur, wenn du sprichst.",
    "gate.threshold": "Schwelle",
    "gate.thresholdHint":
      "Unter dieser Schwelle sendet dein Mikrofon Stille. Sprich und tippe: Beim Sprechen sollte der Balken über die Linie gehen, beim Tippen nicht.",
    "gate.meter": "Pegel deines Mikrofons",
    "trouble.title": "Fehlerbehebung",
    "trouble.software": "Video nur in Software kodieren",
    "trouble.softwareHint":
      "Gelabber wählt dann keinen Codec mehr wegen deiner Hardware. Am Ende entscheidet der Browser; welcher Encoder läuft, steht in der Diagnose. Gilt ab der nächsten Kamera oder dem nächsten Live.",
    "trouble.codec": "Bevorzugter Codec",
    "trouble.codecAuto": "Automatisch",
    "trouble.codecHint":
      "Gilt ab der nächsten Kamera oder dem nächsten Live. Können nicht alle im Anruf den Codec empfangen, wählt Gelabber automatisch.",
    "trouble.codecNotAllowed":
      "{codec} ist in diesem Anruf nicht möglich. Gelabber wählt den Codec automatisch.",
    "trouble.settings": "Einstellungen",
    "trouble.reset": "Auf Standard zurücksetzen",
    "trouble.resetHint":
      "Setzt die Audio- und Videoeinstellungen dieses Geräts zurück. Deine gewählten Geräte, der Hintergrund deiner Kamera, Push-to-Talk und die Lautstärken einzelner Personen bleiben.",
    "trouble.resetTitle": "Audio und Video zurücksetzen?",
    "trouble.resetConfirm": "Zurücksetzen",
    "trouble.resetDone": "Audio- und Videoeinstellungen zurückgesetzt.",
    "gate.db": "{db} dB",
    "gate.autoAt": "automatisch {db} dB",
    "gate.open": "Über der Schwelle: wird gesendet",
    "gate.closed": "Unter der Schwelle: Stille",
    "gate.idle":
      "Den Pegel siehst du während eines Anrufs oder hier mit „Pegel prüfen“.",
    "gate.check": "Pegel prüfen",
    "gate.stopCheck": "Prüfen beenden",
    "gate.checkFailed": "Das Mikrofon lässt sich gerade nicht prüfen.",
    "gate.pttOff":
      "Bei Push-to-Talk entscheidet die Taste. Die Schwelle ist dann aus.",
    "gate.originalOff":
      "Ohne Rauschfilter („Aus“) bleibt das Mikrofon unverarbeitet. Die Schwelle ist dann aus.",
    "micTest.title": "Mikrofon testen",
    "micTest.intro": "Prüfe dein Mikrofon und vergleiche die Rauschfilter.",
    "micTest.stopped":
      "Test beendet. Mikrofon und Aufnahmen wurden freigegeben.",
    "micTest.local":
      "Der Test läuft lokal, ohne Übertragung. Aufnahmen dauern höchstens acht Sekunden und werden beim Schließen gelöscht.",
    "micTest.mutedInCall":
      "Solange der Test läuft, bist du im Anruf stummgeschaltet.",
    "micTest.inputLevel": "Eingangspegel",
    "micTest.processed": "Nach dem Rauschfilter",
    "micTest.processing": "Rauschfilter",
    "micTest.clipping":
      "Übersteuerung erkannt. Verringere die Mikrofonverstärkung oder den Gerätepegel.",
    "micTest.stop": "Test beenden",
    "micTest.start": "Test starten",
    "micTest.stopRecording": "Aufnahme beenden",
    "micTest.startRecording": "A/B-Aufnahme starten",
    "micTest.recording": "Lokale Aufnahme läuft (maximal acht Sekunden).",
    "micTest.comparison": "Lokaler Audiovergleich",
    "micTest.inputClip": "Eingang (einschließlich Browser-Capture)",
    "micTest.deleteClips": "Aufnahmen löschen",
    "micTest.switchNote":
      "Ein Wechsel des Rauschfilters startet den Test neu und löscht die Aufnahmen.",
    "micTest.error.notAllowed":
      "Der Mikrofonzugriff wurde nicht erlaubt. Du kannst die Berechtigung in den Browser-Einstellungen ändern und es erneut versuchen.",
    "micTest.error.notFound":
      "Es wurde kein Mikrofon gefunden. Schließe ein Mikrofon an und versuche es erneut.",
    "micTest.error.notReadable":
      "Das Mikrofon ist gerade nicht verfügbar. Prüfe, ob eine andere Anwendung darauf zugreift.",
    "micTest.error.security":
      "Der Browser erlaubt hier keinen Mikrofonzugriff. Der Test benötigt eine sichere Verbindung oder localhost.",
    "micTest.error.unsupported":
      "Dein Browser unterstützt hier keinen Mikrofonzugriff. Nutze einen aktuellen Browser mit HTTPS oder localhost.",
    "micTest.error.ended":
      "Die Mikrofonverbindung wurde beendet. Du kannst den Test erneut starten.",
    "micTest.error.failed":
      "Der Mikrofontest konnte nicht gestartet werden. Prüfe dein Audiogerät und versuche es erneut.",
    "micTest.allowBrowser":
      "Bitte erlaube den lokalen Mikrofonzugriff im Browser.",
    "micTest.speak": "Sprich, um den Pegel zu prüfen.",
    "micTest.silent":
      "Dein Mikrofon sendet keinen Ton. Prüfe das Gerät oder wähle ein anderes.",
    "micTest.allow": "Bitte erlaube den lokalen Mikrofonzugriff.",
    "micTest.error.noiseFilter":
      "Rauschfilter ausgefallen. Beende den Test und starte ihn erneut.",
    "micTest.error.connectionEnded":
      "Mikrofonverbindung beendet. Starte den Test erneut.",
    "micTest.error.denied":
      "Mikrofonzugriff nicht erlaubt. Prüfe die Browserberechtigung.",
    "micTest.error.startFailed":
      "Mikrofontest konnte nicht starten. Prüfe Gerät und Berechtigung.",
    "micTest.recordingUnsupported":
      "Dieser Browser unterstützt keine lokale Aufnahme.",
    "micTest.recordingFailed":
      "Aufnahme fehlgeschlagen; Mikrofontest läuft weiter.",
    "micTest.recordingUnsupportedHere":
      "Lokale Aufnahme wird hier nicht unterstützt.",
    "quick.callSettings": "Anrufeinstellungen",
    "quick.unmuteLiveSound": "Live-Ton wieder einschalten",
    "quick.deafened": "Taubgeschaltet.",
    "quick.micDenied": "Kein Zugriff aufs Mikrofon.",
    "quick.namesAfterPermission":
      "Namen zeigt der Browser erst nach deiner Erlaubnis.",
    "quick.noKey": "Keine Taste festgelegt. Das Mikrofon bleibt stumm.",
    "ptt.onlyHere":
      "Dieser Server erlaubt keine Sprachaktivität, hier gilt nur Push-to-Talk. Deine Wahl gilt wieder in anderen Servern.",
    "quick.allSettings": "Alle Audioeinstellungen →",
    "quick.sendLevel": "Pegel, den die anderen hören",
    "quick.noiseFilter": "Rauschfilter",
    "quick.noSignal": "Kein Signal von diesem Gerät.",
    "quick.noOtherMic": "Kein weiteres Mikrofon gefunden.",
    "quick.filterHint.enhanced": "Filtert Rauschen auf diesem Gerät (RNNoise).",
    "quick.filterHint.strong":
      "Filtert auch Tippen und Klicken. Braucht mehr Rechenleistung, 10 ms mehr Verzögerung.",
    "quick.filterHint.browser": "Der Rauschfilter deines Browsers.",
    "quick.filterHint.original": "Kein Filter: Stereo, für Musik.",
    "fallback.running.enhanced": "Statt „{chosen}“ läuft „Standard“.",
    "fallback.running.browser":
      "Statt „{chosen}“ laufen die Rauschfilter des Browsers.",
    "fallback.running.none":
      "„{chosen}“ läuft nicht: Es ist gar kein Rauschfilter an.",
    "fallback.reason.slow":
      "Dieses Gerät ist dafür zu langsam. Schließe andere Programme und versuche es erneut.",
    "fallback.reason.underrun":
      "Der Filter kam mit dem Ton nicht hinterher. Schließe andere Programme und versuche es erneut.",
    "fallback.reason.error": "Der Filter ist ausgefallen. Versuche es erneut.",
    "fallback.reason.load":
      "Der Filter konnte nicht geladen werden. Prüfe deine Internetverbindung und versuche es erneut.",
    "fallback.reason.unsupported":
      "Dieser Browser kann ihn nicht ausführen. Nimm einen aktuellen Browser oder die Desktop-App.",
    "fallback.retry": "Erneut versuchen",
  },
  {
    "diagnostics.title": "Diagnostics",
    percent: "{percent}%",
    "form.intro":
      "Adjust your microphone, speakers and camera. By default, Gelabber puts no bitrate limit on what you send.",
    "form.applyNote":
      "Changes apply from the next start and, where supported, to running streams too.",
    "input.title": "Input",
    "input.microphone": "Microphone",
    "input.testMicrophone": "Test microphone",
    "input.gain": "Microphone gain",
    "input.gainHint": "100% adds no gain. Other values go through Web Audio.",
    "input.filter": "Noise filter",
    "output.title": "Output",
    "output.speaker": "Speaker",
    "output.speakerUnsupported":
      "This browser can’t choose the speaker. Sound follows your device’s output.",
    "output.speakerPhone": "Your phone decides where the sound comes out.",
    "output.calls": "Calls",
    "output.callsHint":
      "Above 100%, sound is boosted digitally. Use headphones for that: through speakers, the others may hear their own echo.",
    "output.liveSound": "Live audio",
    "output.liveSoundHint":
      "Live audio has its own volume. Deafen turns it off too.",
    "output.muteLiveSound": "Mute Live audio",
    "output.ducking": "Lower Live audio when someone speaks",
    "output.duckingHint":
      "Lives get quieter while you hear someone speak in the call. Voices and call sounds stay as loud as they are.",
    "output.duckingStrength": "How far Live audio goes down",
    "output.ducking.light": "Light",
    "output.ducking.medium": "Medium",
    "output.ducking.strong": "Strong",
    "output.duckingOwn": "Also when you speak yourself",
    "output.spatial": "Spatial audio",
    "output.spatialHint":
      "Each voice comes slightly from the left or right, matching its place on the stage. On a mono device you hear no difference.",
    "output.spatialUnsupported":
      "This browser can only do this through the default speaker.",
    "output.liveFloat": "Live on other pages",
    "output.liveFloatHint":
      "A Live you watch stays in view in a corner while you read and write elsewhere.",
    "output.callSounds": "Call sounds",
    "output.callSoundsHint": "Choose below which sounds you hear in a call.",
    "output.callSoundVolume": "Call sound volume",
    "output.callSoundVolumeSpeakerHint":
      "Uses your chosen speaker and the playback volume.",
    "output.callSoundVolumeHint": "Uses the playback volume.",
    "callSounds.play": "Play “{sound}”",
    "callSounds.presence": "Joining and leaving",
    "callSounds.joinSelf": "You join",
    "callSounds.joinOther": "Someone joins",
    "callSounds.leaveSelf": "You leave",
    "callSounds.leaveOther": "Someone leaves",
    "callSounds.controls": "Your own controls",
    "callSounds.muteSelf": "Muted",
    "callSounds.unmuteSelf": "Unmuted",
    "callSounds.deafen": "Deafened",
    "callSounds.undeafen": "Undeafened",
    "callSounds.cameraOn": "Camera on",
    "callSounds.cameraOff": "Camera off",
    "callSounds.otherMute": "Others mute",
    "callSounds.muteOther": "Someone is muted",
    "callSounds.unmuteOther": "Someone is unmuted",
    "callSounds.live": "Live",
    "callSounds.liveStart": "Live starts",
    "callSounds.liveEnd": "Live ends",
    "callSounds.viewers": "Viewers",
    "callSounds.viewerJoin": "Someone watches you",
    "callSounds.viewerLeave": "Someone stops watching",
    "callSounds.ptt": "Push to talk",
    "callSounds.pttOn": "Key pressed",
    "callSounds.pttOff": "Key released",
    "output.messageSoundLink": "Message sound is under Notifications",
    "advanced.title": "Echo and browser filters",
    "advanced.subtitle": "For music or speakers",
    "advanced.echo": "Echo",
    "advanced.echoHint":
      "Echo cancellation (AEC). Recommended with speakers. For music on headphones, you can turn it off.",
    "advanced.noise": "Noise suppression",
    "advanced.noiseHint": "The browser’s noise suppression.",
    "advanced.autoGain": "Auto gain",
    "advanced.autoGainHint":
      "The browser’s auto gain. Brings quiet and loud microphones to an audible level.",
    "camera.title": "Camera",
    "camera.device": "Device",
    "camera.preview": "Preview",
    "camera.previewHint": "Only you can see this picture.",
    "camera.background": "Background",
    "camera.background.off": "Off",
    "camera.background.blur": "Blur",
    "camera.background.dusk": "Dusk",
    "camera.background.sea": "Sea",
    "camera.background.forest": "Forest",
    "camera.background.sand": "Sand",
    "camera.backgroundHint":
      "The others only see the finished picture. Your device does the work.",
    "camera.askFirst": "Preview before turning on",
    "camera.askFirstHint":
      "The camera button shows you your picture first. The others see it only once you confirm.",
    "devices.revealMicFailed":
      "Your browser won’t share device names without microphone access.",
    "devices.revealMicHint":
      "Your browser shows device names once you allow microphone access.",
    "devices.revealMic": "Show device names",
    "devices.revealCameraFailed":
      "Your browser won’t share camera names without camera access.",
    "devices.revealCameraHint":
      "Your browser shows camera names once you allow camera access.",
    "devices.revealCamera": "Show camera names",
    "devices.default": "Default",
    "devices.defaultNamed": "{name} (default)",
    "devices.chosen": "Chosen device",
    "quality.label": "Quality",
    "quality.resolution": "Resolution",
    "quality.resolutionAuto": "Auto (up to 1080p)",
    "quality.frameRate": "Frame rate",
    "quality.frameRateAuto": "Auto (up to 30 FPS)",
    "quality.auto": "Automatic",
    "quality.appliedLive": "Applied to the running stream.",
    "quality.appliesNext":
      "Bitrate and FPS limit apply at once. Resolution applies from the next stream.",
    "live.title": "Live",
    "live.qualityHint":
      "Higher values need more processing power and upload. The quality you get depends on source, device and connection.",
    "live.keepSharp": "Keep text sharp",
    "live.keepSharpOn":
      "On a weak connection the frame rate drops first and the resolution stays. Good for office work and terminals. Applies at once, also during a Live.",
    "live.keepSharpOff":
      "On a weak connection the resolution drops first and motion stays smooth. Good for games and videos. Applies at once, also during a Live.",
    "live.autoWatch": "Watch new Lives automatically",
    "live.autoWatchHint":
      "When someone in the call starts a Live, you see it at once, four at most. Lives already running and the sound stay as they are.",
    "live.soundLabel": "Sound in a Live",
    "live.shareSound": "Share sound",
    "live.shareSoundHint":
      "Applies from your next Live; turning it off works at once. Pick the sound in the browser dialog; depending on browser and source, only video may be available. Live audio is sent as stereo music, without microphone filters.",
    "upload.title": "Upload",
    "upload.noLimitBadge": "no limit",
    "upload.economy": "Data saver",
    "upload.economyOn":
      "Explicit limits: voice {voice} kbit/s, Live audio 128 kbit/s, video {video} combined.",
    "upload.economyOff":
      "For low upload: voice {voice} kbit/s, Live audio 128 kbit/s, video {video} combined.",
    "upload.videoLimit": "Video limit",
    "upload.economyLimit": "Data saver ({limit})",
    "upload.noLimit": "No limit",
    "upload.customLimit": "Custom limit",
    "upload.customLimitUnit": "Mbit/s for all videos combined",
    "upload.customLimitLabel": "Custom combined video limit (Mbit/s)",
    "upload.customLimitError":
      "Enter {min} to {max} Mbit/s. Until then, {limit} still applies.",
    "upload.limitHint":
      "The browser adapts the actual bitrate to the connection. The limit is a cap, not a fixed rate.",
    "mode.enhanced": "Standard",
    "mode.enhancedHint":
      "Local noise suppression (RNNoise) and auto gain; browser filters as a fallback",
    "mode.strong": "Strong",
    "mode.strongHint":
      "Removes more typing and clicks (DeepFilterNet3). Needs more processing power, downloads a larger model the first time, 10 ms more delay; Standard as a fallback",
    "mode.browser": "Browser filters",
    "mode.browserHint": "Your browser’s noise suppression and auto gain",
    "mode.original": "Off (original / music)",
    "mode.originalHint":
      "Stereo where supported, without noise filter, auto gain or silence detection",
    "ptt.send": "Send",
    "ptt.modeLabel": "Voice transmission",
    "ptt.activity": "Voice activity",
    "ptt.activityHint": "Your microphone sends as soon as you speak.",
    "ptt.ptt": "Push to talk",
    "ptt.pttHint": "Your microphone sends only while you hold the key.",
    "ptt.key": "Key",
    "ptt.recording": "Press a key or mouse button… (Esc cancels)",
    "ptt.setKey": "Set key",
    "ptt.noKeyHint": "Without a key, your microphone stays muted in calls.",
    "ptt.keyHint":
      "In the browser, the key only works while Gelabber is in the foreground. The desktop app hears it in the background too.",
    "ptt.releaseDelay": "Release delay",
    "ptt.releaseDelayHint":
      "How long your microphone keeps sending after you let go.",
    "ptt.keyLink": "Set the key under Shortcuts",
    "shortcuts.group": "In a call",
    "shortcuts.action.pushToTalk": "Push to talk",
    "shortcuts.action.mute": "Mute",
    "shortcuts.action.deafen": "Deafen",
    "shortcuts.action.camera": "Camera",
    "shortcuts.action.live": "Go live or end Live",
    "shortcuts.action.leave": "Leave call",
    "shortcuts.action.voiceInput": "Switch voice input",
    "shortcuts.none": "None",
    "shortcuts.assign": "Assign",
    "shortcuts.clear": "Clear",
    "shortcuts.where": "Only while Gelabber has the focus",
    "shortcuts.moveTitle": "Already in use",
    "shortcuts.move": "{keys} already belongs to “{action}”. Move it here?",
    "shortcuts.moveConfirm": "Move",
    "shortcuts.refused.fixed": "Esc, Enter and Backspace cannot be assigned.",
    "shortcuts.refused.altGraph":
      "Combinations with AltGr cannot be assigned, AltGr types characters.",
    "shortcuts.refused.modifierAlone":
      "Ctrl, Alt, Shift or Super alone only work for push to talk.",
    "shortcuts.refused.typing":
      "Add Ctrl, Alt or Super, or the key fires while you write. On its own only a key that types nothing works, such as F1 to F24 or mouse buttons 4 and 5.",
    "shortcuts.refused.gelabber": "Gelabber already uses these keys: {use}.",
    "shortcuts.refused.browser": "The browser keeps these keys for itself.",
    "shortcuts.use.textSize": "Text size",
    "shortcuts.use.copy": "Copy",
    "shortcuts.use.paste": "Paste",
    "shortcuts.use.undo": "Undo",
    "gate.title": "Input sensitivity",
    "gate.autoHint":
      "Automatic: Gelabber measures the noise in your room and only sends while you speak.",
    "gate.threshold": "Threshold",
    "gate.thresholdHint":
      "Below this threshold your microphone sends silence. Speak and type: the bar should cross the line when you speak, not when you type.",
    "gate.meter": "Your microphone’s level",
    "trouble.title": "Troubleshooting",
    "trouble.software": "Encode video in software only",
    "trouble.softwareHint":
      "Gelabber then no longer picks a codec because of your hardware. The browser decides in the end; the diagnostics show which encoder runs. Applies from the next camera or Live.",
    "trouble.codec": "Preferred codec",
    "trouble.codecAuto": "Automatic",
    "trouble.codecHint":
      "Applies from the next camera or Live. If not everyone in the call can receive the codec, Gelabber chooses automatically.",
    "trouble.codecNotAllowed":
      "{codec} is not possible in this call. Gelabber chooses the codec automatically.",
    "trouble.settings": "Settings",
    "trouble.reset": "Reset to defaults",
    "trouble.resetHint":
      "Resets the audio and video settings of this device. Your chosen devices, camera background, push-to-talk and the volumes of individual people stay.",
    "trouble.resetTitle": "Reset audio and video?",
    "trouble.resetConfirm": "Reset",
    "trouble.resetDone": "Audio and video settings reset.",
    "gate.db": "{db} dB",
    "gate.autoAt": "automatic {db} dB",
    "gate.open": "Above the threshold: sending",
    "gate.closed": "Below the threshold: silence",
    "gate.idle": "You see the level in a call, or here with “Check level”.",
    "gate.check": "Check level",
    "gate.stopCheck": "Stop checking",
    "gate.checkFailed": "The microphone cannot be checked right now.",
    "gate.pttOff":
      "With push to talk, the key decides. The threshold is off then.",
    "gate.originalOff":
      "With the noise filter off the microphone stays unprocessed. The threshold is off then.",
    "micTest.title": "Test microphone",
    "micTest.intro": "Check your microphone and compare the noise filters.",
    "micTest.stopped":
      "Test ended. Microphone and recordings have been released.",
    "micTest.local":
      "The test runs locally and sends nothing. Recordings last eight seconds at most and are deleted when you close it.",
    "micTest.mutedInCall": "While the test runs, you are muted in the call.",
    "micTest.inputLevel": "Input level",
    "micTest.processed": "After the noise filter",
    "micTest.processing": "Noise filter",
    "micTest.clipping":
      "Clipping detected. Lower the microphone gain or the device level.",
    "micTest.stop": "Stop test",
    "micTest.start": "Start test",
    "micTest.stopRecording": "Stop recording",
    "micTest.startRecording": "Start A/B recording",
    "micTest.recording": "Recording locally (eight seconds at most).",
    "micTest.comparison": "Local audio comparison",
    "micTest.inputClip": "Input (including browser capture)",
    "micTest.deleteClips": "Delete recordings",
    "micTest.switchNote":
      "Switching the noise filter restarts the test and deletes the recordings.",
    "micTest.error.notAllowed":
      "Microphone access was not allowed. You can change the permission in your browser settings and try again.",
    "micTest.error.notFound":
      "No microphone was found. Connect a microphone and try again.",
    "micTest.error.notReadable":
      "The microphone isn’t available right now. Check whether another app is using it.",
    "micTest.error.security":
      "Your browser doesn’t allow microphone access here. The test needs a secure connection or localhost.",
    "micTest.error.unsupported":
      "Your browser doesn’t support microphone access here. Use a current browser with HTTPS or localhost.",
    "micTest.error.ended":
      "The microphone connection ended. You can start the test again.",
    "micTest.error.failed":
      "The microphone test could not start. Check your audio device and try again.",
    "micTest.allowBrowser":
      "Please allow local microphone access in your browser.",
    "micTest.speak": "Speak to check the level.",
    "micTest.silent":
      "Your microphone isn’t picking up any sound. Check the device or choose another one.",
    "micTest.allow": "Please allow local microphone access.",
    "micTest.error.noiseFilter":
      "Noise filter failed. Stop the test and start it again.",
    "micTest.error.connectionEnded":
      "Microphone connection ended. Start the test again.",
    "micTest.error.denied":
      "Microphone access not allowed. Check the browser permission.",
    "micTest.error.startFailed":
      "The microphone test couldn’t start. Check the device and permission.",
    "micTest.recordingUnsupported":
      "This browser doesn’t support local recording.",
    "micTest.recordingFailed":
      "Recording failed; the microphone test keeps running.",
    "micTest.recordingUnsupportedHere": "Local recording isn’t supported here.",
    "quick.callSettings": "Call settings",
    "quick.unmuteLiveSound": "Unmute Live audio",
    "quick.deafened": "Deafened.",
    "quick.micDenied": "No access to the microphone.",
    "quick.namesAfterPermission":
      "Your browser shows names once you allow access.",
    "quick.noKey": "No key set. Your microphone stays muted.",
    "ptt.onlyHere":
      "This server doesn’t allow voice activity, so only push to talk works here. Your choice applies again on other servers.",
    "quick.allSettings": "All audio settings →",
    "quick.sendLevel": "Level the others hear",
    "quick.noiseFilter": "Noise filter",
    "quick.noSignal": "No signal from this device.",
    "quick.noOtherMic": "No other microphone found.",
    "quick.filterHint.enhanced": "Filters noise on this device (RNNoise).",
    "quick.filterHint.strong":
      "Also filters typing and clicks. Needs more computing power and adds 10 ms of delay.",
    "quick.filterHint.browser": "Your browser's own noise filter.",
    "quick.filterHint.original": "No filter: stereo, for music.",
    "fallback.running.enhanced": "“Standard” is running instead of “{chosen}”.",
    "fallback.running.browser":
      "Your browser’s noise filters are running instead of “{chosen}”.",
    "fallback.running.none": "“{chosen}” isn’t running: no noise filter is on.",
    "fallback.reason.slow":
      "This device is too slow for it. Close other programs and try again.",
    "fallback.reason.underrun":
      "The filter couldn’t keep up with the audio. Close other programs and try again.",
    "fallback.reason.error": "The filter stopped working. Try again.",
    "fallback.reason.load":
      "The filter couldn’t be loaded. Check your internet connection and try again.",
    "fallback.reason.unsupported":
      "This browser can’t run it. Use a current browser or the desktop app.",
    "fallback.retry": "Try again",
  },
);
