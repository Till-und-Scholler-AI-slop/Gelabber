// The voice module's state and the small steps every part of a call uses:
// one VoiceSession object (see resetVoiceForTests), the user, the gateway
// announcements, the microphone's mute state and the send bitrates.

import type { MicProcessor } from "./audioProcessing.ts";
import { AutoWatch } from "./autoWatch.ts";
import { releaseBackground } from "./background.ts";
import { prioritizeSender } from "./mediaPriority.ts";
import { useSession } from "../auth/store.ts";
import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { randomUuid } from "../lib/uuid.ts";
import type { ChannelAudioQuality } from "../servers/types.ts";
import type { Gateway } from "../ws/client.ts";
import type { ClientFrame, LiveLimit, TrackKind } from "../ws/protocol.ts";
import { newMediaPath, type MediaPath, type OpenMedia } from "./media.ts";
import { MediaPeer, MediaRetry } from "./mediaPeer.ts";
import type { LeftCall } from "./leftCall.ts";
import type { PageReturn } from "./pageReturn.ts";
import { LivePreviewSender } from "./livePreviewSender.ts";
import { ReceivedAudio } from "./receivedAudio.ts";
import { VideoLimits } from "./videoLimits.ts";
import type {
  MediaConnection,
  MediaConnectionOptions,
  ReceivedSource,
} from "./mediasoupConnection.ts";
import {
  type ScreenMode,
  type StreamProfileId,
  sourceAudioBitrate,
  useMediaSettings,
} from "./settings.ts";
import { pushToTalkOpen } from "./pushToTalk.ts";
import { callAudioBitrate, type VoicePolicy } from "./voicePolicy.ts";
import { showsMuted, useVoice, type VoiceMic } from "./voiceStore.ts";
import { LiveViewers } from "./watchers.ts";

export type VoiceGateway = Pick<
  Gateway,
  | "send"
  | "onSig"
  | "onErr"
  | "onReady"
  | "onResync"
  | "onPathDoubt"
  | "check"
  | "onAccount"
  | "silent"
  | "reconnect"
>;

export type VoiceDeps = {
  gateway: VoiceGateway;
  userId: () => string | null;
  createMediaConnection: (options: MediaConnectionOptions) => MediaConnection;
  getUserMedia: (constraints: MediaStreamConstraints) => Promise<MediaStream>;
  getDisplayMedia: (
    constraints: MediaStreamConstraints,
  ) => Promise<MediaStream>;
  /** Resolves once the capture has delivered a picture, rejects when none
   * came. */
  firstPicture?: (stream: MediaStream) => Promise<void>;
  fetchTicket?: (channelId: string) => Promise<{
    ticket: string;
    media_path: string;
    ice_servers: RTCIceServer[];
  }>;
  openMedia?: OpenMedia;
  onError?: (error: unknown) => void;
  /** The jitter of the reconnect backoff, in [0, 1): Math.random. */
  random?: () => number;
};

/**
 * Everything the voice modules keep between calls of their functions. A
 * reset replaces the whole object, so a field added here is reset without
 * being listed anywhere else.
 */
export type VoiceSession = {
  deps: VoiceDeps | null;
  /** The gateway, settings, volume and device listeners are attached. */
  bound: boolean;
  unsubscribeUserVolumes: (() => void) | null;
  unsubscribeVoicePlaces: (() => void) | null;
  unsubscribeLiveVolumes: (() => void) | null;
  unsubscribeLiveCauses: (() => void) | null;
  unsubscribePushToTalk: (() => void) | null;
  /** The chosen filter asked to try again (GEL-28, GEL-233): capture once
   * more. */
  unsubscribeFilterRetry: (() => void) | null;
  /** The server cache is watched for what the call's server allows. */
  unsubscribeVoicePolicy: (() => void) | null;
  /** What the call's server allowed when the call last followed it
   * (GEL-84); null outside a call. */
  policy: VoicePolicy | null;
  /** The quality of the call's channel its microphone sends with (GEL-158). */
  audioQuality: ChannelAudioQuality | null;
  /** Remember a deliberate mute while temporarily deafened, also across
   * room switches. */
  preDeafenMuted: boolean;
  /** Microphone tests running, also outside a call: a call joined meanwhile
   * starts closed (GEL-170). */
  microphoneTests: number;
  /** The page looked for a call to resume after a reload (GEL-290). */
  resumeChecked: boolean;
  soundOnJoin: boolean;
  /** One stream toast per join. Further failures stay in the console. */
  streamReported: boolean;
  awaitingJoin: { serverId: string; channelId: string } | null;
  /** Sends a join again that the server lost, while one is known to be. */
  repeatJoin: (() => void) | null;
  /** A Live (screen) the gateway has not confirmed yet: going live needs
   * `go_live`, and a refusal has to end the capture, not leave it running
   * for nobody. */
  awaitingScreen: { serverId: string; channelId: string } | null;
  republishOnJoin: boolean;
  announced: Set<TrackKind>;
  /** The others in the call, for their cues: since when they are here (as
   * far as their latest join says) and whether they are muted. */
  peers: Map<string, { since: number; muted: boolean }>;

  /** Seat media peer. `joinVoice` / `leaveVoice` hold this object. */
  seat: MediaPeer;
  seatRecoverySlot: RecoverySlot;
  seatRetry: MediaRetry;
  /** When the media server revoked the seat unasked (`unauthorized`,
   * `gone`). "connected" does not clear it: a server that revokes every
   * rebuilt seat would otherwise loop for ever. */
  seatRevocations: number[];
  /** The seat's generation whose rebuild came due while the account's place
   * was asked for (GEL-350): it is made up for once that is known. */
  heldRebuild: number | null;
  /** What this join learned about its way to the media server; it names
   * the cause when the seat cannot be built again (GEL-237). */
  mediaPath: MediaPath;
  /** Seat connections whose `start` is through. Before that a connection is
   * the seat's already, for the server's events, but its device has not
   * loaded and it turns every publication down. */
  startedConnections: WeakSet<MediaConnection>;
  /** The seat generation whose start has not reached its connection yet;
   * 0 when none is under way. A gateway reconnect leaves such a start be. */
  seatStarting: number;
  videoBudget: VideoLimits;
  /** Each browser capture lifetime has one UUID, shared with its source
   * audio. A Live keeps its UUID when it changes its source. */
  captureEpochs: WeakMap<MediaStream, string>;

  localStream: MediaStream | null;
  rawMicStream: MediaStream | null;
  activeMicGain: MicProcessor | null;
  micForceBrowser: boolean;
  micEpoch: number;
  /** A microphone prompt that a seat rebuild overtook. Its answer belonged to
   * the old connection and was dropped with it, and a rebuild does not ask for
   * the microphone on its own: the next connection has to. */
  micOvertaken: boolean;
  /** Which join a microphone prompt belongs to. A rebuild keeps it, a new
   * join (another channel, or leaving and joining again) moves it on, so an
   * answer from an earlier join never takes over the current one's capture. */
  micJoin: number;
  /** The join whose own microphone capture has begun. A rebuild that
   * overtook a start before that step captures for it. */
  micCaptureJoin: number;
  /** Why the call has no microphone, until one is captured again. */
  micFailure: "unavailable" | "denied" | null;
  /** The audio inputs when the microphone last failed, `null` if unknown.
   * A device change retries only once these differ: a microphone busy in
   * another app is not asked again for each speaker or webcam. */
  micFailureInputs: string | null;
  /** The chosen microphone went away and the default one stands in: it comes
   * back when the chosen one does. */
  micFellBack: boolean;
  /** Captures whose loss has been handled already: unplugging fires both the
   * track's `ended` and the device list's `devicechange`. */
  micLossHandled: WeakSet<MediaStream>;
  pendingMicRaw: Set<MediaStream>;
  requestedMicPause: WeakMap<
    MediaConnection,
    { producer: string; paused: boolean }
  >;
  audioCommitChain: Promise<void>;

  cameraStream: MediaStream | null;
  screenStream: MediaStream | null;
  cameraEpoch: number;
  screenEpoch: number;
  cameraProfileEpoch: number;
  screenProfileEpoch: number;
  /** Bumped by every switch of the Live's source: the newest one counts. */
  sourceSwitchEpoch: number;
  sourceSwitches: Promise<void>;
  cameraCommitChain: Promise<void>;
  pendingCameraStreams: Set<MediaStream>;
  /** Screen captures beside the Live's current one, which stop with it: one
   * just picked, and one a switch replaces. */
  pendingDisplayStreams: Set<MediaStream>;
  /** Epoch of the start whose picker or camera prompt has not answered yet. */
  openCaptures: Map<LocalVideo, number>;
  /** Whether a display capture was asked for sound, and whether its sound
   * has the call in it: a whole screen's, in a browser that cannot leave
   * this page out. */
  displaySound: WeakMap<MediaStream, { asked: boolean; carriesCall: boolean }>;

  receivedIdentity: WeakMap<MediaStreamTrack, ReceivedSource>;
  receivedAudio: ReceivedAudio;
  /** Video still arriving on the open media peer, keyed by publisher. */
  receivedVideo: Map<string, Partial<Record<"v" | "s", MediaStream>>>;
  /** GEL-454: owners whose Live this client watches and who left the room
   * while its picture still arrived. A seat that comes back keeps the
   * watch; a picture that ends first ends the Live and the watch. */
  watchedAway: Set<string>;
  /** The Lives watched without a click (GEL-222). */
  autoWatch: AutoWatch;
  /** The call left last, until the sign-out. */
  leftCall: LeftCall | null;
  /** Who watches the own Live. Kept over a reconnect, so whoever still
   * watches then is no new viewer. */
  viewers: LiveViewers;
  /** Whether the system ended the call while the page was hidden (GEL-350),
   * once the session is bound. */
  pageReturn: PageReturn | null;
  /** GEL-226: what the call last heard of the own Live's limit, and when. */
  sentLimit: { limit: LiveLimit | null; at: number };
  /** The own Live's preview image for those who have not joined (GEL-222). */
  livePreview: LivePreviewSender;
};

/** The epochs an answer is held to. They only ever move on, also across a
 * reset: an answer from before it must not match the new session's. */
export const VOICE_EPOCHS = [
  "micEpoch",
  "micJoin",
  "cameraEpoch",
  "screenEpoch",
  "cameraProfileEpoch",
  "screenProfileEpoch",
  "sourceSwitchEpoch",
] as const;

export function createVoiceSession(previous?: VoiceSession): VoiceSession {
  const receivedIdentity = new WeakMap<MediaStreamTrack, ReceivedSource>();
  const session: VoiceSession = {
    deps: null,
    bound: false,
    unsubscribeUserVolumes: null,
    unsubscribeVoicePlaces: null,
    unsubscribeLiveVolumes: null,
    unsubscribeLiveCauses: null,
    unsubscribePushToTalk: null,
    unsubscribeFilterRetry: null,
    unsubscribeVoicePolicy: null,
    policy: null,
    audioQuality: null,
    preDeafenMuted: false,
    microphoneTests: 0,
    resumeChecked: false,
    soundOnJoin: false,
    streamReported: false,
    awaitingJoin: null,
    repeatJoin: null,
    awaitingScreen: null,
    republishOnJoin: false,
    announced: new Set(),
    peers: new Map(),

    seat: new MediaPeer(),
    seatRecoverySlot: new Map(),
    seatRetry: new MediaRetry(() => (session.deps?.random ?? Math.random)()),
    seatRevocations: [],
    heldRebuild: null,
    mediaPath: newMediaPath(),
    startedConnections: new WeakSet(),
    seatStarting: 0,
    videoBudget: new VideoLimits(() => session.seat, profileForVideoTrack),
    captureEpochs: new WeakMap(),

    localStream: null,
    rawMicStream: null,
    activeMicGain: null,
    micForceBrowser: false,
    micEpoch: 0,
    micOvertaken: false,
    micJoin: 0,
    micCaptureJoin: -1,
    micFailure: null,
    micFailureInputs: null,
    micFellBack: false,
    micLossHandled: new WeakSet(),
    pendingMicRaw: new Set(),
    requestedMicPause: new WeakMap(),
    audioCommitChain: Promise.resolve(),

    cameraStream: null,
    screenStream: null,
    cameraEpoch: 0,
    screenEpoch: 0,
    cameraProfileEpoch: 0,
    screenProfileEpoch: 0,
    sourceSwitchEpoch: 0,
    sourceSwitches: Promise.resolve(),
    cameraCommitChain: Promise.resolve(),
    pendingCameraStreams: new Set(),
    pendingDisplayStreams: new Set(),
    openCaptures: new Map(),
    displaySound: new WeakMap(),

    receivedIdentity,
    receivedAudio: new ReceivedAudio({
      identity: (track) => receivedIdentity.get(track),
      self: currentUserId,
      voiceAttached: applyLocalAudio,
    }),
    receivedVideo: new Map(),
    watchedAway: new Set(),
    autoWatch: new AutoWatch(),
    leftCall: null,
    pageReturn: null,
    viewers: new LiveViewers(),
    sentLimit: { limit: null, at: -Infinity },
    livePreview: new LivePreviewSender((error) =>
      logVoice("warn", "live-preview", {
        detail: error instanceof Error ? error.message : String(error),
      }),
    ),
  };
  if (previous) for (const key of VOICE_EPOCHS) session[key] = previous[key];
  return session;
}

export let voice = createVoiceSession();

/** A fresh session in place of the current one, which it returns: after a
 * reset nothing of a call is left (resetVoiceForTests). */
export function renewVoiceSession(): VoiceSession {
  const previous = voice;
  voice = createVoiceSession(previous);
  return previous;
}

export function captureEpoch(stream: MediaStream): string {
  let epoch = voice.captureEpochs.get(stream);
  if (!epoch) {
    epoch = randomUuid();
    voice.captureEpochs.set(stream, epoch);
  }
  return epoch;
}

export type Direction = "send" | "recv";

export type RecoverySlot = Map<Direction, ReturnType<typeof setTimeout>>;

export function logVoice(
  level: "info" | "warn",
  step: string,
  extra?: Record<string, string | number | boolean | undefined>,
): void {
  const state = useVoice.getState();
  const fields = {
    step,
    user: currentUserId() ?? undefined,
    channel: state.channelId ?? undefined,
    server: state.serverId ?? undefined,
    ...extra,
  };
  if (level === "warn") console.warn("[gelabber:voice]", fields);
  else console.info("[gelabber:voice]", fields);
}

export function currentUserId(): string | null {
  return voice.deps?.userId && voice.deps.userId !== currentUserId
    ? voice.deps.userId()
    : (useSession.getState().user?.id ?? null);
}

export async function defaultGetUserMedia(
  constraints: MediaStreamConstraints,
): Promise<MediaStream> {
  return navigator.mediaDevices.getUserMedia(constraints);
}

export async function defaultGetDisplayMedia(
  constraints: MediaStreamConstraints,
): Promise<MediaStream> {
  return navigator.mediaDevices.getDisplayMedia(constraints);
}

export function hintTrack(
  track: MediaStreamTrack,
  hint: "speech" | "detail" | "music" | "text",
): void {
  try {
    (track as MediaStreamTrack & { contentHint?: string }).contentHint = hint;
  } catch {
    // contentHint is best-effort
  }
}

export function setPub(userId: string, kind: TrackKind, on: boolean): void {
  const state = useVoice.getState();
  const current = state.participants[userId] ?? { pubs: [] };
  const has = current.pubs.includes(kind);
  const pubs = on
    ? has
      ? current.pubs
      : [...current.pubs, kind]
    : current.pubs.filter((item) => kind !== item);
  useVoice.setState({
    participants: {
      ...state.participants,
      [userId]: { pubs },
    },
  });
}

export function stopTracks(stream: MediaStream | null): void {
  stream?.getTracks().forEach((track) => track.stop());
  if (stream) releaseBackground(stream);
}

/** What the client captures itself: the camera, or a Live. */
export type LocalVideo = "v" | "s";

/** The seat's connection once it takes publications. What is captured or
 * changed while it starts is published by `startPeer` when the start is
 * through. */
export function publishingConnection(): MediaConnection | null {
  const connection = voice.seat.connection;
  return connection && voice.startedConnections.has(connection)
    ? connection
    : null;
}

export function hasLiveTrack(
  stream: MediaStream | null,
  kind: "audio" | "video",
): boolean {
  return Boolean(
    stream
      ?.getTracks()
      .some((track) => track.kind === kind && track.readyState !== "ended"),
  );
}

/** The microphone state the call bar shows. */
export function syncMicState(): void {
  const mic: VoiceMic =
    voice.micFailure ?? (pushToTalkOpen() ? "live" : "ptt-idle");
  if (useVoice.getState().mic !== mic) useVoice.setState({ mic });
}

export function applyLocalAudio(): void {
  const state = useVoice.getState();
  const micOff = showsMuted(state) || state.deafened || state.modMuted;
  // Push-to-talk with its key up silences the track only: the producer
  // stays resumed, so pressing the key needs no round trip to the server.
  const silent = micOff || !pushToTalkOpen();
  syncMicState();
  voice.localStream?.getAudioTracks().forEach((track) => {
    track.enabled = !silent;
  });
  voice.rawMicStream?.getAudioTracks().forEach((track) => {
    track.enabled = !silent;
  });
  const connection = voice.seat.connection;
  const sender = connection?.sender("a");
  if (connection && sender) {
    const previous = voice.requestedMicPause.get(connection);
    if (
      previous?.producer !== sender.producerId ||
      previous.paused !== micOff
    ) {
      const request = { producer: sender.producerId, paused: micOff };
      voice.requestedMicPause.set(connection, request);
      void connection.setSourcePaused("a", micOff).catch((error) => {
        if (voice.requestedMicPause.get(connection) === request)
          voice.requestedMicPause.delete(connection);
        if (voice.seat.connection === connection) voice.deps?.onError?.(error);
      });
    }
  }
  voice.receivedAudio.applyPlayback();
}

export async function applySendBitrate(): Promise<void> {
  const pc = voice.seat.connection,
    generation = voice.seat.generation;
  const bitrate = callAudioBitrate();
  for (const sender of voice.seat.connection?.senders() ?? []) {
    if (sender.track?.kind !== "audio") continue;
    const params = sender.getParameters();
    if (!params.encodings.length) continue;
    for (const encoding of params.encodings) {
      const cap = sender.sourceKind === "sa" ? sourceAudioBitrate() : bitrate;
      if (cap === null) delete encoding.maxBitrate;
      else encoding.maxBitrate = cap;
    }
    try {
      await sender.setParameters(params);
    } catch {
      // Chromium rejects setParameters before the first description.
    }
    await prioritizeSender(
      sender,
      "audio",
      () =>
        voice.seat.connection === pc && voice.seat.generation === generation,
    );
  }
}

/** The content hint of a Live by its mode (GEL-26): "text" when it keeps
 * text sharp, otherwise "detail" as before. */
export function screenHint(
  mode: ScreenMode = useMediaSettings.getState().screenMode,
): "text" | "detail" {
  return mode === "sharp" ? "text" : "detail";
}

export function profileForVideoTrack(track: MediaStreamTrack): StreamProfileId {
  const camera = voice.cameraStream
    ?.getVideoTracks()
    .some((item) => item === track);
  if (camera) return useMediaSettings.getState().cameraProfile;
  return useMediaSettings.getState().screenProfile;
}

/** A frame about the call's own seat. The server refuses it without one, and
 * that refusal ends the call, so a join it lost goes first. */
export function sendSeatFrame(frame: ClientFrame): void {
  voice.repeatJoin?.();
  voice.deps?.gateway.send(frame);
}

export function sendPub(kind: TrackKind, on: boolean): void {
  const state = useVoice.getState();
  if (!state.serverId || !state.channelId) return;
  if (on) voice.announced.add(kind);
  else voice.announced.delete(kind);
  if (kind === "s") {
    voice.awaitingScreen = on
      ? { serverId: state.serverId, channelId: state.channelId }
      : null;
    // Each announcement starts over without a limit.
    voice.sentLimit = { ...voice.sentLimit, limit: null };
  }
  sendSeatFrame({
    op: "sig",
    t: on ? "p" : "u",
    s: state.serverId,
    c: state.channelId,
    k: kind,
  });
}

export function reportStreamOnce(detail?: string): void {
  logVoice("warn", "stream", { detail });
  if (voice.streamReported) return;
  voice.streamReported = true;
  voice.deps?.onError?.(new Error(translate(texts, "error.streamFailed")));
}
