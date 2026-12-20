// The own camera and Live (a screen): capture with its stream profile,
// the local preview, publishing on the seat's connection, and stopping.

import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import type { TrackKind } from "../ws/protocol.ts";
import { notify } from "../components/toasts.ts";
import {
  BackgroundError,
  backgroundFailure,
  backgroundOf,
  cameraBehind,
  replaceBackground,
} from "./background.ts";
import { playCallSound } from "./callSounds.ts";
import { canLeaveOutOwnSound } from "./capabilities.ts";
import type { MediaConnection } from "./mediasoupConnection.ts";
import { MediaError } from "./media.ts";
import { noteDiagnosticEvent } from "./diagnostics.ts";
import {
  type StreamKind,
  SOURCE_AUDIO_CONSTRAINTS,
  isOverconstrainedError,
  noteStreamProfileApply,
  sharesSourceAudio,
  useMediaSettings,
  videoConstraintLadder,
  videoConstraintsFor,
} from "./settings.ts";
import { callVoicePolicy, mayGoLive } from "./voicePolicy.ts";
import { useVoice } from "./voiceStore.ts";
import { forgetLiveCauses, OWN_LIVE } from "./liveCauses.ts";
import { setSourceAudio, takeSourceAudio } from "./localSourceAudio.ts";
import {
  applySendBitrate,
  captureEpoch,
  currentUserId,
  defaultGetDisplayMedia,
  defaultGetUserMedia,
  hasLiveTrack,
  hintTrack,
  screenHint,
  type LocalVideo,
  logVoice,
  publishingConnection,
  reportStreamOnce,
  type RtpSender,
  sendPub,
  setPub,
  stopTracks,
  voice,
} from "./sessionState.ts";

/** Long enough to read why the camera went off and press the button. */
const BACKGROUND_NOTICE_MS = 20_000;

function noteStream(kind: LocalVideo, started: boolean): void {
  const state = useVoice.getState();
  noteDiagnosticEvent({
    kind: started ? "stream-start" : "stream-stop",
    connection: "voice",
    detail: kind === "v" ? "camera" : "screen",
    streaming: state.camera || state.sharing,
  });
}

function liveVideoTracks(kind: StreamKind): MediaStreamTrack[] {
  // The camera's own track, not what a background effect makes of it.
  const streams =
    kind === "camera"
      ? [voice.cameraStream && cameraBehind(voice.cameraStream)]
      : [voice.screenStream];
  const tracks: MediaStreamTrack[] = [];
  for (const stream of streams) {
    const track = stream?.getVideoTracks()[0];
    if (!track) continue;
    const state = (track as MediaStreamTrack & { readyState?: string })
      .readyState;
    if (state === "ended") continue;
    tracks.push(track);
  }
  return tracks;
}

function applyTrackConstraints(
  track: MediaStreamTrack,
  constraints: MediaTrackConstraints,
): Promise<void> | null {
  const apply = (
    track as MediaStreamTrack & {
      applyConstraints?: (next: MediaTrackConstraints) => Promise<void>;
    }
  ).applyConstraints;
  if (!apply) return null;
  return apply.call(track, constraints);
}

const screenIsSharp = (): boolean =>
  useMediaSettings.getState().screenMode === "sharp";

/** A Live's mode changed (GEL-26): the screen track gets the matching
 * content hint and the senders their layer rates and degradation
 * preference, and the server hears the mode for its viewers (GEL-32).
 * The capture keeps running. */
export async function applyScreenMode(): Promise<void> {
  voice.screenStream
    ?.getVideoTracks()
    .forEach((track) => hintTrack(track, screenHint()));
  const pc = voice.seat.connection;
  if (!pc || useVoice.getState().status !== "joined") return;
  void publishingConnection()
    ?.setScreenMode(screenIsSharp())
    .catch(() => {});
  try {
    await voice.videoBudget.enqueue(pc);
  } catch {
    // sender caps are best-effort
  }
}

/**
 * Bitrate and FPS caps update on the sender immediately. Resolution uses
 * applyConstraints when the browser allows it; otherwise the next capture
 * picks up the profile and the settings form says so.
 */
export async function applyStreamProfile(kind: StreamKind): Promise<void> {
  const epoch =
    kind === "camera" ? ++voice.cameraProfileEpoch : ++voice.screenProfileEpoch;
  const current = () =>
    (kind === "camera"
      ? voice.cameraProfileEpoch
      : voice.screenProfileEpoch) === epoch;
  const pc = voice.seat.connection;
  if (pc) {
    try {
      await voice.videoBudget.enqueue(pc);
    } catch {
      // sender caps are best-effort
    }
  }
  if (!current()) return;
  const tracks = liveVideoTracks(kind);
  if (tracks.length === 0 || useVoice.getState().status !== "joined") {
    noteStreamProfileApply(kind, "idle");
    return;
  }
  const selected =
    kind === "camera"
      ? useMediaSettings.getState().cameraProfile
      : useMediaSettings.getState().screenProfile;
  const constraints = videoConstraintsFor(kind, selected);
  let allApplied = true;
  for (const track of tracks) {
    const pending = applyTrackConstraints(track, constraints);
    if (!pending) {
      allApplied = false;
      continue;
    }
    try {
      await pending;
    } catch {
      allApplied = false;
    }
    if (!current()) return;
  }
  noteStreamProfileApply(kind, allApplied ? "live" : "next");
}

export const streamProfileFallback = () =>
  translate(texts, "video.profileFallback");

function reportProfileFallback(): void {
  voice.deps?.onError?.(new Error(streamProfileFallback()));
}

/** Options newer than the DOM types. */
type DisplayOptions = DisplayMediaStreamOptions & {
  systemAudio?: "include" | "exclude";
  audio: boolean | (MediaTrackConstraints & { restrictOwnAudio?: boolean });
};

/** What to ask the browser's picker for. The call must not come back through
 * the sound of a shared screen: the browser leaves this page out of it, or
 * does not offer system sound at all. A browser that does not know
 * `systemAudio` ignores it, as any member a dictionary does not have, and
 * the bar warns instead (`carriesCall`). */
function displayOptions(
  video: MediaTrackConstraints | true,
  sound: boolean,
): DisplayOptions {
  if (!sound) return { audio: false, video };
  if (canLeaveOutOwnSound())
    return {
      audio: { ...SOURCE_AUDIO_CONSTRAINTS, restrictOwnAudio: true },
      video,
    };
  return {
    audio: { ...SOURCE_AUDIO_CONSTRAINTS },
    video,
    systemAudio: "exclude",
  };
}

/** The screen, window or tab the person picks. The stream is stopped with
 * the Live while it is in `pendingDisplayStreams`; the caller takes it out. */
export async function captureScreen(): Promise<MediaStream> {
  const ladder = videoConstraintLadder(
    "screen",
    useMediaSettings.getState().screenProfile,
  );
  const getMedia = voice.deps?.getDisplayMedia ?? defaultGetDisplayMedia;
  // One browser picker supplies both tracks; profile fallback never reopens it.
  const asked = sharesSourceAudio();
  const stream = await getMedia(displayOptions(ladder[0] ?? true, asked));
  voice.pendingDisplayStreams.add(stream);
  if (!asked) stream.getAudioTracks().forEach((track) => track.stop());
  const track = stream.getVideoTracks()[0];
  voice.displaySound.set(stream, {
    asked,
    carriesCall:
      track?.getSettings?.().displaySurface === "monitor" &&
      !canLeaveOutOwnSound(),
  });
  if (track?.applyConstraints) {
    for (let index = 0; index < ladder.length; index += 1) {
      try {
        await track.applyConstraints(ladder[index]);
        if (index > 0) reportProfileFallback();
        break;
      } catch (error) {
        if (track.readyState === "ended") break;
        if (!isOverconstrainedError(error) || index + 1 === ladder.length) {
          // Capture already succeeded. Keep the browser's usable source.
          reportProfileFallback();
          break;
        }
      }
    }
  }
  return stream;
}

/** The chosen camera with its stream profile and background, for a call or a
 * preview: with an effect no picture exists before the effect runs.
 * `fellBack` hears that it refused the profile and runs with a lower one. */
export async function captureCamera(
  fellBack: () => void,
): Promise<MediaStream> {
  const { cameraProfile, videoInputId } = useMediaSettings.getState();
  const ladder = videoConstraintLadder("camera", cameraProfile, videoInputId);
  const getMedia = voice.deps?.getUserMedia ?? defaultGetUserMedia;
  for (let index = 0; ; index += 1) {
    try {
      const stream = await getMedia({
        audio: false,
        video: ladder[index] ?? true,
      });
      if (index > 0) fellBack();
      const { cameraBackground } = useMediaSettings.getState();
      return cameraBackground === "off"
        ? stream
        : await replaceBackground(stream, cameraBackground);
    } catch (error) {
      const more = index + 1 < ladder.length;
      if (!more || !isOverconstrainedError(error)) throw error;
    }
  }
}

function enqueueCameraCommit(job: () => Promise<void>): Promise<void> {
  const run = voice.cameraCommitChain.then(job, job);
  voice.cameraCommitChain = run.then(
    () => undefined,
    () => undefined,
  );
  return run;
}

function cameraCurrent(
  pc: MediaConnection,
  session: number,
  epoch: number,
): boolean {
  return (
    voice.seat.connection === pc &&
    voice.seat.generation === session &&
    voice.cameraEpoch === epoch &&
    useVoice.getState().status === "joined" &&
    useVoice.getState().camera
  );
}

/** The camera goes off rather than show the room. The notice says why and
 * offers it back without an effect. */
function cameraOffForBackground(error: BackgroundError): void {
  if (useVoice.getState().localCamera) stopLocalVideo("v");
  else useVoice.setState({ camera: false });
  notify(
    translate(texts, "video.backgroundCameraOff", { reason: error.message }),
    {
      duration: BACKGROUND_NOTICE_MS,
      action: {
        label: translate(texts, "video.backgroundWithout"),
        onClick: () => {
          useMediaSettings.getState().patch({ cameraBackground: "off" });
          const { status, camera } = useVoice.getState();
          if (status !== "joined" || camera || !callVoicePolicy().camera)
            return;
          useVoice.setState({ camera: true });
          void startLocalVideo("v");
        },
      },
    },
  );
}

/** Whether the picture on air has the background the settings ask for. */
const backgroundApplied = (): boolean =>
  !voice.cameraStream ||
  backgroundOf(voice.cameraStream) ===
    useMediaSettings.getState().cameraBackground;

/** Puts the camera on air anew, as the settings now ask for it. */
export async function refreshCamera(): Promise<void> {
  if (!useVoice.getState().camera) return;
  // Others see no more of a room that is to be hidden while the effect starts.
  const applied = backgroundApplied();
  voice.cameraStream?.getVideoTracks().forEach((track) => {
    track.enabled = applied;
  });
  const pc = voice.seat.connection;
  // Nothing is on air yet, or no connection to swap the picture on: a fresh
  // start replaces the one under way.
  if (!pc || !voice.cameraStream) {
    if (!applied || captureOpen("v")) await startLocalVideo("v");
    return;
  }
  const session = voice.seat.generation;
  const epoch = ++voice.cameraEpoch;
  let stream: MediaStream;
  try {
    stream = await captureCamera(reportProfileFallback);
  } catch (error) {
    if (voice.cameraEpoch !== epoch || !useVoice.getState().camera) return;
    if (error instanceof BackgroundError) cameraOffForBackground(error);
    else if (!applied) {
      stopLocalVideo("v");
      voice.deps?.onError?.(new Error(cameraErrorText(error)));
    } else if (
      isOverconstrainedError(error) &&
      cameraCurrent(pc, session, epoch)
    )
      voice.deps?.onError?.(
        new Error(translate(texts, "video.cameraProfileUnsupported")),
      );
    return;
  }
  if (!cameraCurrent(pc, session, epoch)) {
    stopTracks(stream);
    // The connection was rebuilt meanwhile, and took the hidden picture along.
    if (voice.cameraEpoch === epoch && !applied) await refreshCamera();
    return;
  }
  const track = stream.getVideoTracks()[0];
  if (!track) {
    stopTracks(stream);
    return;
  }
  track.enabled = false;
  voice.pendingCameraStreams.add(stream);
  await enqueueCameraCommit(async () => {
    if (!cameraCurrent(pc, session, epoch)) {
      stopTracks(stream);
      voice.pendingCameraStreams.delete(stream);
      return;
    }
    bindEnded(stream, "v");
    const sender = cameraSender();
    const previous = sender?.track ?? null;
    try {
      await pc.publish({
        kind: "v",
        track,
        streamId: stream.id,
        epoch: captureEpoch(stream),
      });
    } catch (error) {
      stopTracks(stream);
      voice.pendingCameraStreams.delete(stream);
      if (cameraCurrent(pc, session, epoch)) {
        voice.deps?.onError?.(
          error instanceof Error
            ? error
            : new Error(translate(texts, "video.cameraSwitchFailed")),
        );
        if (!applied) stopLocalVideo("v");
      }
      return;
    }
    if (!cameraCurrent(pc, session, epoch)) {
      if (
        voice.seat.generation === session &&
        voice.seat.connection === pc &&
        useVoice.getState().camera
      ) {
        try {
          if (previous && voice.cameraStream)
            await pc.publish({
              kind: "v",
              track: previous,
              streamId: voice.cameraStream.id,
              epoch: captureEpoch(voice.cameraStream),
            });
          else await pc.closeSource("v");
        } catch {
          // seat.connection may already be tearing down
        }
      }
      stopTracks(stream);
      voice.pendingCameraStreams.delete(stream);
      return;
    }
    const old = voice.cameraStream;
    voice.cameraStream = stream;
    track.enabled = true;
    useVoice.setState({ camera: true, localCamera: stream });
    voice.pendingCameraStreams.delete(stream);
    stopTracks(old);
    await voice.videoBudget.enqueue(pc);
  });
}

function cameraSender(): RtpSender | undefined {
  const cam = voice.cameraStream?.getVideoTracks()[0];
  if (!cam) return undefined;
  return voice.seat.connection
    ?.senders()
    .find((sender) => sender.track === cam);
}

function endedListener(stream: MediaStream, kind: LocalVideo): () => void {
  return () => {
    const state = useVoice.getState();
    const failure = backgroundFailure(stream);
    if (kind === "v" && state.camera) {
      if (failure) cameraOffForBackground(failure);
      else stopLocalVideo("v");
    }
    // The end of a source the Live no longer shows does not end the Live.
    if (kind === "s" && state.sharing && voice.screenStream === stream)
      stopLocalVideo("s");
  };
}

export function bindEnded(stream: MediaStream, kind: LocalVideo): void {
  const onEnded = endedListener(stream, kind);
  for (const track of stream.getVideoTracks()) {
    track.addEventListener("ended", onEnded);
  }
}

function videoEpoch(kind: LocalVideo): number {
  return kind === "v" ? voice.cameraEpoch : voice.screenEpoch;
}

export function bumpVideoEpoch(kind: LocalVideo): number {
  return kind === "v" ? ++voice.cameraEpoch : ++voice.screenEpoch;
}

/** Stopping bumps the epoch, so an abandoned start is not open. A rebuild of
 * the seat's connection leaves an open start its epoch. */
export function captureOpen(kind: LocalVideo): boolean {
  return voice.openCaptures.get(kind) === videoEpoch(kind);
}

/** A camera that is missing, busy or broken: `NotFoundError` and
 * `NotReadableError` of getUserMedia. A refused permission or a closed
 * prompt is the user's own answer and gets no message. */
function cameraUnavailable(error: unknown): boolean {
  const name = (error as { name?: unknown } | null)?.name;
  return name === "NotFoundError" || name === "NotReadableError";
}

/** A display capture the user called off: a browser's picker answers that
 * with `NotAllowedError`. Everything else is a capture that could not start. */
export function displayCancelled(error: unknown): boolean {
  return (error as { name?: unknown } | null)?.name === "NotAllowedError";
}

/** Why a preview shows no picture, in the words of a call; a refused access
 * is said as well, as the preview stays open without one. */
export function cameraErrorText(error: unknown): string {
  if (error instanceof BackgroundError) return error.message;
  if (isOverconstrainedError(error))
    return translate(texts, "video.cameraProfileUnsupported");
  if ((error as { name?: unknown } | null)?.name === "NotAllowedError")
    return translate(texts, "video.cameraBlocked");
  return translate(texts, "video.cameraUnavailable");
}

/** `opened` is a capture that runs already: the camera's preview. */
export async function startLocalVideo(
  kind: LocalVideo,
  opened?: MediaStream,
): Promise<void> {
  const epoch = bumpVideoEpoch(kind);
  voice.openCaptures.set(kind, epoch);
  // Stopping this kind, leaving the seat and a newer start all move the
  // epoch on. A rebuild of the seat's connection does not: the picker or
  // prompt may answer whenever the user is done with it.
  const newest = () => videoEpoch(kind) === epoch;
  // A display capture owns its video and optional browser-selected audio.
  let stream: MediaStream;
  try {
    stream =
      opened ??
      (await (kind === "v"
        ? captureCamera(reportProfileFallback)
        : captureScreen()));
  } catch (error) {
    if (error instanceof BackgroundError) {
      if (newest()) cameraOffForBackground(error);
      return;
    }
    if (isOverconstrainedError(error) && newest()) {
      voice.deps?.onError?.(
        new Error(
          translate(
            texts,
            kind === "v"
              ? "video.cameraProfileUnsupported"
              : "video.screenProfileUnsupported",
          ),
        ),
      );
    } else if (kind === "v" && cameraUnavailable(error) && newest()) {
      // Otherwise the button just springs back and nothing says why.
      voice.deps?.onError?.(
        new Error(translate(texts, "video.cameraUnavailable")),
      );
    } else if (kind !== "v" && !displayCancelled(error) && newest()) {
      // The same for a Live: only a cancel needs no word.
      logVoice("warn", "capture", {
        track: kind,
        detail:
          error instanceof Error
            ? `${error.name}: ${error.message}`
            : String(error),
      });
      voice.deps?.onError?.(new Error(translate(texts, "video.screenFailed")));
    }
    if (kind === "v" && newest()) {
      // A start that was to replace a picture with another background.
      if (!backgroundApplied()) stopLocalVideo("v");
      else useVoice.setState({ camera: false });
    }
    if (kind === "s" && newest()) {
      useVoice.setState({ sharing: false });
    }
    return;
  } finally {
    if (voice.openCaptures.get(kind) === epoch) voice.openCaptures.delete(kind);
  }
  voice.pendingDisplayStreams.delete(stream);
  if (!newest()) {
    stopTracks(stream);
    return;
  }
  // The source can end while its profile is still being applied ("stop
  // sharing", a closed portal session). Its "ended" event is gone by now, so
  // nothing would ever take this capture down again.
  if (!hasLiveTrack(stream, "video")) {
    stopTracks(stream);
    const failure = backgroundFailure(stream);
    if (failure) cameraOffForBackground(failure);
    else
      useVoice.setState(kind === "v" ? { camera: false } : { sharing: false });
    return;
  }
  const self = currentUserId();
  if (kind === "s") setSourceAudio(takeSourceAudio(stream));
  bindEnded(stream, kind);
  // On air from here: the picker or prompt has answered with a live capture.
  const before = useVoice.getState();
  if (!(kind === "v" ? before.localCamera : before.localScreen))
    playCallSound(kind === "v" ? "cameraOn" : "liveStart");
  if (kind === "v") {
    stopTracks(voice.cameraStream);
    voice.cameraStream = stream;
    useVoice.setState({ camera: true, localCamera: stream });
  } else {
    stopTracks(voice.screenStream);
    voice.screenStream = stream;
    stream.getVideoTracks().forEach((track) => hintTrack(track, screenHint()));
    useVoice.setState({ sharing: true, localScreen: stream });
  }
  noteStreamProfileApply(kind === "v" ? "camera" : "screen", "idle");
  if (self) setPub(self, kind, true);
  noteStream(kind, true);
  // Yield so the local tile paints before publishing.
  await Promise.resolve();
  if (!newest()) return;
  // Without a connection that publishes, the seat's next one takes it.
  await publishLocal(kind, stream);
}

export function stopLocalVideo(kind: LocalVideo): void {
  if (kind === "s") {
    for (const pending of voice.pendingDisplayStreams) stopTracks(pending);
    voice.pendingDisplayStreams.clear();
  }
  const state = useVoice.getState();
  if (kind === "v" && !state.camera && !state.localCamera) return;
  if (kind === "s" && !state.sharing && !state.localScreen) return;
  if (kind === "v") {
    voice.cameraEpoch += 1;
    for (const pending of voice.pendingCameraStreams) stopTracks(pending);
    voice.pendingCameraStreams.clear();
  } else voice.screenEpoch += 1;
  const stream = kind === "v" ? voice.cameraStream : voice.screenStream;
  // Only what was on air goes off: not a prompt or picker called off.
  if (kind === "v" ? state.localCamera : state.localScreen)
    playCallSound(kind === "v" ? "cameraOff" : "liveEnd");
  if (kind === "v") {
    voice.cameraStream = null;
    useVoice.setState({ camera: false, localCamera: null });
  } else {
    voice.screenStream = null;
    voice.viewers.clear();
    forgetLiveCauses(OWN_LIVE);
    useVoice.setState({ sharing: false, localScreen: null });
  }
  const self = currentUserId();
  if (self) setPub(self, kind, false);
  sendPub(kind, false);
  const connection = voice.seat.connection;
  const kinds: TrackKind[] = kind === "v" ? [kind] : ["sa", kind];
  for (const source of kinds) {
    if (connection)
      void connection.closeSource(source).catch((error) => {
        if (voice.seat.connection === connection) voice.deps?.onError?.(error);
      });
  }
  stopTracks(stream);
  if (kind === "s") {
    setSourceAudio("off");
    if (self) setPub(self, "sa", false);
    sendPub("sa", false);
  }
  if (voice.seat.connection)
    void voice.videoBudget.enqueue(voice.seat.connection);
  noteStreamProfileApply(kind === "v" ? "camera" : "screen", "idle");
  noteStream(kind, false);
}

/** Sends the sound of the Live's source `stream` under the picture that is
 * sent, unless another source took its place meanwhile. `current`: the Live
 * still runs on `connection`. */
export async function publishSound(
  connection: MediaConnection,
  stream: MediaStream,
  current: () => boolean,
): Promise<void> {
  const audio = stream
    .getAudioTracks()
    .find((track) => track.readyState !== "ended");
  const picture = connection.sender("s");
  if (!audio || !picture || voice.screenStream !== stream) return;
  const sender = await connection.publish({
    kind: "sa",
    track: audio,
    streamId: stream.id,
    epoch: captureEpoch(stream),
    parent: picture.producerId,
  });
  const close = async () => {
    // This producer only, never a newer sound.
    if (connection.sender("sa") === sender)
      await connection.closeSource("sa", sender.producerId).catch(() => {});
  };
  if (!current()) return close();
  // The switch to another source decides about the sound.
  if (voice.screenStream !== stream) return;
  // Switched off, or gone, while the publish was under way: the room has
  // been told so.
  if (audio.readyState === "ended") return close();
  const self = currentUserId();
  if (self) setPub(self, "sa", true);
  sendPub("sa", true);
}

export async function publishLocal(
  kind: LocalVideo,
  stream: MediaStream,
): Promise<void> {
  const connection = publishingConnection();
  if (!connection) return;
  const mine = voice.seat.generation,
    epoch = videoEpoch(kind),
    uuid = captureEpoch(stream);
  const current = () =>
    voice.seat.connection === connection &&
    voice.seat.generation === mine &&
    videoEpoch(kind) === epoch;
  const video = stream
    .getVideoTracks()
    .find((track) => track.readyState !== "ended");
  if (!video) return;
  try {
    if (!current()) return;
    // The server learns the Live's mode right after its producer exists.
    if (kind === "s")
      void connection.setScreenMode(screenIsSharp()).catch(() => {});
    const sender = await connection.publish({
      kind,
      track: video,
      streamId: stream.id,
      epoch: uuid,
    });
    if (!current()) {
      if (connection.sender(kind) === sender)
        await connection.closeSource(kind, sender.producerId).catch(() => {});
      return;
    }
    const self = currentUserId();
    if (self) setPub(self, kind, true);
    sendPub(kind, true);
    if (kind === "s") {
      voice.livePreview.announced();
      await publishSound(connection, stream, current);
    }
    if (current()) {
      await voice.videoBudget.enqueue(connection);
      await applySendBitrate();
    }
  } catch (error) {
    if (current()) {
      if (error instanceof MediaError && error.code === "forbidden") {
        // The server knew better than the cached rights: the Live menu
        // offers a new seat from here on.
        useVoice.setState({ liveSeat: "outdated" });
        voice.deps?.onError?.(
          new Error(
            translate(
              texts,
              mayGoLive() ? "live.rejoinNeeded" : "live.notAllowed",
            ),
          ),
        );
      } else
        reportStreamOnce(error instanceof Error ? error.message : "produce");
      stopLocalVideo(kind);
    }
  }
}
