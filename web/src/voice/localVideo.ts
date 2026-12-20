// The own camera and Live (a screen): capture with its stream profile,
// the local preview, publishing on the seat's connection, and stopping.

import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import type { TrackKind } from "../ws/protocol.ts";
import { playCallSound } from "./callSounds.ts";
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
import { useVoice } from "./voiceStore.ts";
import { bindSourceAudio, setSourceAudio } from "./localSourceAudio.ts";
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
  const streams =
    kind === "camera" ? [voice.cameraStream] : [voice.screenStream];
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

async function captureScreen(): Promise<MediaStream> {
  const ladder = videoConstraintLadder(
    "screen",
    useMediaSettings.getState().screenProfile,
  );
  const getMedia = voice.deps?.getDisplayMedia ?? defaultGetDisplayMedia;
  // One browser picker supplies both tracks; profile fallback never reopens it.
  const asked = sharesSourceAudio();
  const stream = await getMedia({
    audio: asked ? { ...SOURCE_AUDIO_CONSTRAINTS } : false,
    video: ladder[0] ?? true,
  });
  voice.pendingDisplayStreams.add(stream);
  if (!asked) stream.getAudioTracks().forEach((track) => track.stop());
  voice.displaySound.set(stream, { asked });
  const track = stream.getVideoTracks()[0];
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

/** The chosen camera with its stream profile, for a call or a preview.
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
      return stream;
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

export async function refreshCamera(): Promise<void> {
  const pc = voice.seat.connection;
  if (!pc || !useVoice.getState().camera) return;
  const session = voice.seat.generation;
  const epoch = ++voice.cameraEpoch;
  let stream: MediaStream;
  try {
    stream = await captureCamera(reportProfileFallback);
  } catch (error) {
    if (isOverconstrainedError(error) && cameraCurrent(pc, session, epoch)) {
      voice.deps?.onError?.(
        new Error(translate(texts, "video.cameraProfileUnsupported")),
      );
    }
    return;
  }
  if (!cameraCurrent(pc, session, epoch)) {
    stopTracks(stream);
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

function endedListener(kind: LocalVideo): () => void {
  return () => {
    const state = useVoice.getState();
    if (kind === "v" && state.camera) stopLocalVideo("v");
    if (kind === "s" && state.sharing) stopLocalVideo("s");
  };
}

function bindEnded(stream: MediaStream, kind: LocalVideo): void {
  const onEnded = endedListener(kind);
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
function displayCancelled(error: unknown): boolean {
  return (error as { name?: unknown } | null)?.name === "NotAllowedError";
}

/** Why a preview shows no picture, in the words of a call; a refused access
 * is said as well, as the preview stays open without one. */
export function cameraErrorText(error: unknown): string {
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
      useVoice.setState({ camera: false });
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
    useVoice.setState(kind === "v" ? { camera: false } : { sharing: false });
    return;
  }
  const self = currentUserId();
  if (kind === "s") {
    const sound = voice.displaySound.get(stream);
    if (!sharesSourceAudio()) {
      // Switched off while the picker or the capture was still busy.
      stream.getAudioTracks().forEach((track) => track.stop());
      setSourceAudio("off");
    } else if (hasLiveTrack(stream, "audio")) setSourceAudio("sharing");
    else if (sound?.asked) setSourceAudio("unavailable");
    else setSourceAudio("off");
    for (const track of stream.getAudioTracks()) bindSourceAudio(stream, track);
  }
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
      const audio = stream
        .getAudioTracks()
        .find((track) => track.readyState !== "ended");
      if (audio) {
        const audioSender = await connection.publish({
          kind: "sa",
          track: audio,
          streamId: stream.id,
          epoch: uuid,
          parent: sender.producerId,
        });
        if (!current()) {
          if (connection.sender("sa") === audioSender)
            await connection
              .closeSource("sa", audioSender.producerId)
              .catch(() => {});
          return;
        }
        if (audio.readyState === "ended") {
          // Switched off, or gone, while the publish was under way: the room
          // has been told so. Close this producer only, never a newer sound.
          if (connection.sender("sa") === audioSender)
            await connection
              .closeSource("sa", audioSender.producerId)
              .catch(() => {});
        } else {
          if (self) setPub(self, "sa", true);
          sendPub("sa", true);
        }
      }
    }
    if (current()) {
      await voice.videoBudget.enqueue(connection);
      await applySendBitrate();
    }
  } catch (error) {
    if (current()) {
      if (error instanceof MediaError && error.code === "forbidden")
        // The seat's ticket predates a go_live grant: only a new one has it.
        voice.deps?.onError?.(
          new Error(translate(texts, "video.rejoinToGoLive")),
        );
      else reportStreamOnce(error instanceof Error ? error.message : "produce");
      stopLocalVideo(kind);
    }
  }
}
