// Another screen or window in the own Live while it runs (GEL-212): the
// producer, the watchers and the Live's capture UUID stay, only its tracks
// change. Nobody hears of an end or a start.

import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import {
  applySourceAudioChoice,
  setSourceAudio,
  stopLocalSourceAudio,
  takeSourceAudio,
} from "./localSourceAudio.ts";
import {
  bindEnded,
  captureScreen,
  displayCancelled,
  publishLocal,
  publishSound,
  stopLocalVideo,
} from "./localVideo.ts";
import {
  applySendBitrate,
  captureEpoch,
  hasLiveTrack,
  hintTrack,
  logVoice,
  publishingConnection,
  screenHint,
  stopTracks,
  voice,
} from "./sessionState.ts";
import { noteStreamProfileApply } from "./settings.ts";
import { useVoice } from "./voiceStore.ts";

/** A source that shows nothing for this long is given up: a minimised window
 * may never deliver a picture. */
const FIRST_PICTURE_MS = 5_000;

/** Resolves once `stream` has delivered a picture. */
export function firstPicture(stream: MediaStream): Promise<void> {
  const track = stream.getVideoTracks()[0];
  if (!track) return Promise.reject(new Error("no picture"));
  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  return new Promise<void>((resolve, reject) => {
    const failed = () => settle(() => reject(new Error("no picture")));
    const shown = () => settle(resolve);
    const timer = setTimeout(failed, FIRST_PICTURE_MS);
    const settle = (done: () => void) => {
      clearTimeout(timer);
      track.removeEventListener("ended", failed);
      video.removeEventListener("loadeddata", shown);
      video.srcObject = null;
      done();
    };
    track.addEventListener("ended", failed);
    video.addEventListener("loadeddata", shown);
    video.srcObject = new MediaStream([track]);
    void video.play().catch(() => {});
  });
}

function switchFailed(error: unknown): void {
  logVoice("warn", "source-switch", {
    detail:
      error instanceof Error
        ? `${error.name}: ${error.message}`
        : String(error),
  });
  voice.deps?.onError?.(
    new Error(translate(texts, "video.sourceSwitchFailed")),
  );
}

/** Picks another source and shows it in the running Live. The old one runs
 * until the new one has a picture and is sent; it stays when the picker is
 * called off or the new one fails. */
export async function switchLiveSource(): Promise<void> {
  if (!voice.screenStream) return;
  const live = captureEpoch(voice.screenStream);
  const turn = ++voice.sourceSwitchEpoch;
  // Neither ended meanwhile nor overtaken by a later pick. A rebuild of the
  // seat's connection leaves the Live as it is.
  const wanted = () =>
    voice.sourceSwitchEpoch === turn &&
    voice.screenStream !== null &&
    captureEpoch(voice.screenStream) === live;
  let stream: MediaStream | null = null;
  try {
    stream = await captureScreen();
    if (!wanted()) return giveBack(stream);
    await (voice.deps?.firstPicture ?? firstPicture)(stream);
    if (!hasLiveTrack(stream, "video")) throw new Error("source ended");
  } catch (error) {
    if (stream) giveBack(stream);
    if (wanted() && !displayCancelled(error)) switchFailed(error);
    return;
  }
  const picked = stream;
  // One at a time: what a failed switch goes back to is on the wire.
  const run = voice.sourceSwitches.then(() =>
    wanted() ? replaceSource(picked) : giveBack(picked),
  );
  voice.sourceSwitches = run.catch(() => undefined);
  await run;
}

async function replaceSource(stream: MediaStream): Promise<void> {
  const previous = voice.screenStream!;
  voice.captureEpochs.set(stream, captureEpoch(previous));
  bindEnded(stream, "s");
  for (const track of stream.getVideoTracks()) hintTrack(track, screenHint());
  show(stream, previous);
  try {
    await send(stream);
    giveBack(previous);
  } catch (error) {
    if (voice.screenStream === stream) {
      show(previous, stream);
      if (hasLiveTrack(previous, "video")) {
        // Its sound may have been switched off meanwhile.
        applySourceAudioChoice();
        switchFailed(error);
      } else stopLocalVideo("s");
    } else giveBack(previous);
    giveBack(stream);
  }
}

function giveBack(stream: MediaStream): void {
  voice.pendingDisplayStreams.delete(stream);
  stopTracks(stream);
}

/** Makes `next` the Live's source. `other` runs on beside it and stops with
 * the Live. */
function show(next: MediaStream, other: MediaStream): void {
  voice.pendingDisplayStreams.delete(next);
  voice.pendingDisplayStreams.add(other);
  voice.screenStream = next;
  useVoice.setState({ localScreen: next });
}

/** Puts the Live's new source on the wire, its sound after its picture.
 * Throws when the connection refused the picture. Without a connection that
 * publishes, the seat's next one takes it. */
async function send(stream: MediaStream): Promise<void> {
  const connection = publishingConnection();
  const shown = () => voice.screenStream === stream;
  const onAir = () => voice.seat.connection === connection && shown();
  if (connection) {
    try {
      const [track] = stream.getVideoTracks();
      if (track && !(await connection.replaceTrack("s", track)))
        await publishLocal("s", stream);
    } catch (error) {
      if (onAir()) throw error;
    }
  }
  if (!shown()) return;
  noteStreamProfileApply("screen", "idle");
  const sound = takeSourceAudio(stream);
  if (sound === "sharing") setSourceAudio(sound);
  else stopLocalSourceAudio(sound);
  if (!connection || !onAir()) return;
  try {
    await publishSound(connection, stream, onAir);
  } catch {
    if (onAir()) stopLocalSourceAudio("unavailable");
  }
  if (!onAir()) return;
  await voice.videoBudget.enqueue(connection).catch(() => {});
  await applySendBitrate();
}
