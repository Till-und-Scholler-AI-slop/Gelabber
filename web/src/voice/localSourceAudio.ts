// The own Live's sound: the browser picker's audio track, switched off while
// it runs.

import { sharesSourceAudio } from "./settings.ts";
import {
  useVoice,
  type SourceAudioStatus,
  type VoiceState,
} from "./voiceStore.ts";
import {
  currentUserId,
  hasLiveTrack,
  hintTrack,
  sendPub,
  setPub,
  voice,
} from "./sessionState.ts";

/** The own Live's sound. */
export function setSourceAudio(status: SourceAudioStatus): void {
  useVoice.setState({ sourceAudio: { s: status } });
}

/** Follows the sound `stream` brought along for a Live, and what became of
 * it: the picker may have given none. */
export function takeSourceAudio(stream: MediaStream): SourceAudioStatus {
  for (const track of stream.getAudioTracks()) bindSourceAudio(stream, track);
  if (!sharesSourceAudio()) {
    // Switched off while the picker or the capture was still busy.
    stream.getAudioTracks().forEach((track) => track.stop());
    return "off";
  }
  if (hasLiveTrack(stream, "audio")) return "sharing";
  return voice.displaySound.get(stream)?.asked ? "unavailable" : "off";
}

/** The own Live sends the others their own voices. */
export function liveCarriesCall({
  sourceAudio,
  localScreen,
}: Pick<VoiceState, "sourceAudio" | "localScreen">): boolean {
  return (
    sourceAudio.s === "sharing" &&
    localScreen !== null &&
    voice.displaySound.get(localScreen)?.carriesCall === true
  );
}

function bindSourceAudio(stream: MediaStream, track: MediaStreamTrack): void {
  hintTrack(track, "music");
  track.addEventListener("ended", () => {
    if (voice.screenStream === stream) stopLocalSourceAudio();
  });
}

/** The sound leaves, the video stays: "ended" when the source went away by
 * itself, "off" when the user switched it off, "unavailable" when the Live's
 * new source brought none. */
export function stopLocalSourceAudio(
  status: SourceAudioStatus = "ended",
): void {
  const connection = voice.seat.connection;
  if (connection)
    void connection.closeSource("sa").catch((error) => {
      if (voice.seat.connection === connection) voice.deps?.onError?.(error);
    });
  for (const track of voice.screenStream?.getAudioTracks() ?? []) track.stop();
  const self = currentUserId();
  if (self) setPub(self, "sa", false);
  sendPub("sa", false);
  setSourceAudio(status);
}

/**
 * The stream-sound choice changed. Switching it off takes the sound out of a
 * running Live at once. Switching it on would need the browser's picker
 * again, so it waits for the next Live.
 */
export function applySourceAudioChoice(): void {
  const wanted = sharesSourceAudio();
  const stream = voice.screenStream;
  if (!stream || wanted) return;
  if (hasLiveTrack(stream, "audio")) stopLocalSourceAudio("off");
  else if (useVoice.getState().sourceAudio.s !== "off") setSourceAudio("off");
}
