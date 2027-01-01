import * as callSounds from "./callSounds.ts";
import { retryNoiseFilter, useAudioProcessing } from "./audioProcessing.ts";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import type {
  AccountFrame,
  ClientFrame,
  ErrFrame,
  SigEvent,
} from "../ws/protocol.ts";
import {
  MediaError,
  type MediaClientFrame,
  type MediaServerFrame,
  type MediaSocket,
} from "./media.ts";
import {
  configureVoice,
  dismissLostCall,
  joinVoice,
  leaveVoice,
  muteForMicrophoneTest,
  pressCamera,
  resetVoiceForTests,
  resumeCall,
  toggleCamera,
  toggleDeafen,
  toggleMute,
  toggleStartMute,
  renewLiveSeat,
  toggleShare,
  toggleSourceWatch,
  turnCameraOn,
  retryPlayback,
  setLiveViewMode,
  useVoice,
  voiceSessionForTests,
} from "./session.ts";
import {
  closeLiveHint,
  followLiveCauses,
  useLiveCauses,
} from "./liveCauses.ts";
import type {
  MediaConnection,
  MediaConnectionOptions,
  MediaPublication,
  MediaSender,
  ReceivedSource,
} from "./mediasoupConnection.ts";
import {
  createMediaConnection,
  setBrowserSdkImportForTests,
} from "./mediasoupConnection.ts";
import { switchLiveSource } from "./liveSource.ts";
import type { TrackKind } from "../ws/protocol.ts";
import { resetSessionForTests, useSession } from "../auth/session.ts";
import { releaseUserScope } from "../auth/release.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { queryClient, setQueryScope } from "../queryClient.ts";
import { serverKeys } from "../servers/queries.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";
import type {
  ChannelAudioQuality,
  Permission,
  ServerDetail,
} from "../servers/types.ts";
import { usePushToTalk } from "./pushToTalk.ts";
import { ApiError, type ApiErrorCode } from "../api/client.ts";
import { randomUuid } from "../lib/uuid.ts";
import { buildDiagnosticExport, useVoiceDiagnostics } from "./diagnostics.ts";
import { videoBitrateCeiling } from "./videoLimits.ts";
import { resetLiveVolumesForTests, useLiveVolumes } from "./liveVolume.ts";
import { resetUserVolumesForTests, useUserVolumes } from "./userVolume.ts";
import { QUIET_MS } from "./testTiming.ts";
import { LOST_SEAT_BUDGET_MS, MEDIA_REQUEST_DEADLINE_MS } from "./mediaPeer.ts";
import { REJOIN_WINDOW_MS } from "./callIntent.ts";
import { applyLocalAudio } from "./sessionState.ts";
import { IDLE_VOICE } from "./voiceStore.ts";
import { useToasts } from "../components/toasts.ts";
import {
  applyVoiceSig,
  resetVoiceRoster,
  useVoiceRoster,
  voiceOf,
} from "./roster.ts";
import {
  resetMediaSettingsForTests,
  useMediaSettings,
  videoConstraintsFor,
} from "./settings.ts";
import { signIn } from "../auth/session.testing.ts";

// Session tests cover event decisions; native playback is exercised separately.
vi.mock("./callSounds.ts", () => ({
  playCallSound: vi.fn(),
  unlockCallSounds: vi.fn(),
  stopCallSounds: vi.fn(),
  setCallSoundsDeafened: vi.fn(),
}));

// There is no picture to take here (livePreviewImage.browser.test.ts).
vi.mock("./livePreviewImage.ts", () => ({
  livePreviewImage: async () => new Blob(["picture"]),
}));

type MutableSender = Omit<MediaSender, "track"> & {
  track: MediaStreamTrack | null;
};
class FakeConnection implements MediaConnection {
  closed = false;
  started = false;
  tracks = 0;
  audio: MediaStreamTrack | null = null;
  audioEnabledWhenAdded: boolean[] = [];
  senderRows: MutableSender[] = [];
  publicationInputs: MediaPublication[] = [];
  private codecSignatures = new Map<TrackKind, string>();
  private receivedRows = new Map<string, ReceivedSource>();
  iceServers: RTCIceServer[];
  states = { send: "new", recv: "new" };
  restartCalls: string[] = [];
  getStats = async (): Promise<import("./diagnostics.ts").StatsEntry[]> => [];
  constructor(
    readonly options: MediaConnectionOptions,
    readonly holdReplace?: Promise<void>,
    readonly holdPublish?: Promise<void>,
    readonly holdStart?: Promise<void>,
  ) {
    this.iceServers = options.iceServers;
  }
  startedToSend: boolean | undefined;
  async start(_capabilities: unknown, sends?: boolean): Promise<void> {
    this.startedToSend = sends;
    if (this.holdStart) await this.holdStart;
    this.started = true;
  }
  async publish(input: MediaPublication): Promise<MediaSender> {
    if (this.closed) throw new Error("closed");
    // The real connection's answer while its device has not loaded yet.
    if (!this.started) throw new MediaError("unsupported_codec");
    this.publicationInputs.push(input);
    if (this.holdPublish && input.track.kind === "video")
      await this.holdPublish;
    const existing = this.sender(input.kind);
    const signature = JSON.stringify(this.options.codecOptions(input.kind));
    if (existing && this.codecSignatures.get(input.kind) === signature) {
      await existing.replaceTrack(input.track);
      return existing;
    }
    const result = await this.options.request(
      "produce",
      {
        k: input.kind,
        epoch: input.epoch,
        rtp: { codecs: [], encodings: [{}] },
        parent: input.parent,
        paused: input.paused,
        expectedOldProducerId: existing?.producerId,
      },
      input.deadlineEpochMs,
    );
    if (this.closed) throw new Error("closed");
    this.tracks++;
    if (input.track.kind === "audio")
      this.audioEnabledWhenAdded.push(input.track.enabled);
    let params: import("./mediasoupConnection.ts").RtpSenderParameters = {
      encodings: input.track.kind === "video" ? [{}, {}] : [{}],
      transactionId: `tx-${this.tracks}`,
    };
    const sender: MutableSender = {
      sourceKind: input.kind,
      producerId: result.producerId,
      track: input.track,
      rtpSender: undefined,
      replaceTrack: async (track) => {
        if (this.holdReplace) await this.holdReplace;
        sender.track = track;
        if (input.kind === "a") this.audio = track;
      },
      getParameters: () => ({
        ...params,
        encodings: params.encodings.map((p) => ({ ...p })),
      }),
      setParameters: async (next) => {
        if (next.transactionId !== params.transactionId)
          throw new Error("InvalidModificationError");
        params = { ...next, encodings: next.encodings.map((p) => ({ ...p })) };
      },
    };
    this.senderRows = this.senderRows.filter((held) => held !== existing);
    this.senderRows.push(sender);
    this.codecSignatures.set(input.kind, signature);
    if (input.kind === "a") this.audio = input.track;
    return sender;
  }
  sender(kind: TrackKind): MutableSender | undefined {
    return this.senderRows.find((s) => s.sourceKind === kind);
  }
  senders(): MutableSender[] {
    return this.senderRows;
  }
  videoChoice() {
    return { roomCodecs: null, encoders: null, decodesAv1: null };
  }
  consumers(): ReceivedSource[] {
    return [...this.receivedRows.values()];
  }
  receive(
    owner: string,
    kind: TrackKind,
    stream: MediaStream,
    consumerId = `consumer-${owner}-${kind}`,
    generation = "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
  ): ReceivedSource {
    const track = stream.getTracks()[0]!;
    const source = {
      consumerId,
      producerId: `producer-${owner}-${kind}`,
      owner,
      k: kind,
      epoch: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
      generation,
      parent: kind === "sa" ? `producer-${owner}-s` : undefined,
      kind: track.kind,
      rtpParameters: { codecs: [], encodings: [{ ssrc: 17 }] },
      paused: false,
      track,
      stream,
      consumer: { close: vi.fn(), pause: vi.fn(), resume: vi.fn() },
    } as unknown as ReceivedSource;
    this.receivedRows.set(consumerId, source);
    this.options.onConsumer(source);
    return source;
  }
  removeReceived(source: ReceivedSource): void {
    if (this.receivedRows.get(source.consumerId) === source)
      this.receivedRows.delete(source.consumerId);
    this.options.onConsumerClosed(source);
  }
  async replaceTrack(
    kind: TrackKind,
    track: MediaStreamTrack,
  ): Promise<boolean> {
    if (this.closed) throw new Error("closed");
    const sender = this.sender(kind);
    if (!sender) return false;
    await sender.replaceTrack(track);
    return true;
  }
  async closeSource(
    kind: TrackKind,
    expectedProducerId?: string,
  ): Promise<void> {
    const sender = this.sender(kind);
    if (
      sender &&
      (expectedProducerId === undefined ||
        sender.producerId === expectedProducerId)
    ) {
      this.senderRows = this.senderRows.filter((s) => s !== sender);
      await this.options.request("closeProducer", {
        producerId: sender.producerId,
      });
    }
  }
  async setSourcePaused(kind: TrackKind, paused: boolean): Promise<void> {
    const sender = this.sender(kind);
    if (sender)
      await this.options.request(paused ? "pauseProducer" : "resumeProducer", {
        producerId: sender.producerId,
      });
  }
  async setScreenMode(): Promise<void> {}
  transportState(direction: "send" | "recv"): string {
    return this.states[direction];
  }
  async restartIce(direction: "send" | "recv"): Promise<void> {
    this.restartCalls.push(direction);
    await this.options.request("restartIce", { transportId: direction });
  }
  setTransportState(direction: "send" | "recv", state: string): void {
    this.states[direction] = state;
    this.options.onTransportState(direction, state);
  }
  handleEvent(): void {}
  close(): void {
    this.closed = true;
    this.senderRows = [];
    for (const source of [...this.receivedRows.values()])
      this.removeReceived(source);
  }
}

let trackSeq = 0;

type FakeTrack = MediaStreamTrack & { stopped: boolean };

function fakeTrack(kind: "audio" | "video", id?: string): FakeTrack {
  trackSeq += 1;
  const listeners = new Map<string, Set<EventListenerOrEventListenerObject>>();
  const track = {
    kind,
    get readyState() {
      return track.stopped ? "ended" : "live";
    },
    enabled: true,
    id: id ?? `${kind}-${trackSeq}`,
    stopped: false,
    stop() {
      track.stopped = true;
    },
    addEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject,
    ) {
      const held = listeners.get(type) ?? new Set();
      held.add(listener);
      listeners.set(type, held);
    },
    removeEventListener(
      type: string,
      listener: EventListenerOrEventListenerObject,
    ) {
      listeners.get(type)?.delete(listener);
    },
    dispatchEvent(event: Event) {
      if (event.type === "ended") track.stopped = true;
      for (const listener of listeners.get(event.type) ?? []) {
        if (typeof listener === "function") listener(event);
        else listener.handleEvent(event);
      }
      return true;
    },
  };
  return track as unknown as FakeTrack;
}

function fakeStream(id = "mic"): MediaStream {
  const track = fakeTrack("audio", `${id}-a`);
  return {
    id,
    getTracks: () => [track],
    getAudioTracks: () => [track],
    getVideoTracks: () => [],
  } as unknown as MediaStream;
}

function fakeVideoStream(id: string, withAudio = false): MediaStream {
  const video = fakeTrack("video", `${id}-v`);
  const audio = fakeTrack("audio", `${id}-a`);
  const tracks = withAudio ? [video, audio] : [video];
  return {
    id,
    getTracks: () => tracks,
    getAudioTracks: () => (withAudio ? [audio] : []),
    getVideoTracks: () => [video],
  } as unknown as MediaStream;
}

function trackStopped(track: MediaStreamTrack | null | undefined): boolean {
  return Boolean(track && (track as FakeTrack).stopped);
}

function streamStopped(stream: MediaStream | null | undefined): boolean {
  return Boolean(stream?.getTracks().every((track) => trackStopped(track)));
}

/** Apply this sender's next parameters, then pause before the caller continues. */
function holdNextSetParameters(sender: MediaSender): {
  entered: Promise<void>;
  release: () => void;
} {
  const original = sender.setParameters?.bind(sender);
  const gate = Promise.withResolvers<void>();
  let enteredResolve!: () => void;
  const entered = new Promise<void>((resolve) => {
    enteredResolve = resolve;
  });
  let used = false;
  sender.setParameters = async (params) => {
    await original?.(params);
    if (used) return;
    used = true;
    enteredResolve();
    await gate.promise;
  };
  return { entered, release: gate.resolve };
}

function videoBitrates(
  peer: MediaConnection | undefined,
): Array<number | undefined> {
  return (peer?.senders() ?? [])
    .filter((sender) => sender.track?.kind === "video")
    .map((sender) => {
      const encodings = sender.getParameters().encodings;
      return encodings.every((e) => e.maxBitrate !== undefined)
        ? encodings.reduce((sum, e) => sum + e.maxBitrate!, 0)
        : undefined;
    });
}

/** What the user was told. */
function messages(errors: unknown[]): string[] {
  return errors.map((error) => (error as Error).message);
}

/** A Live whose capture could not start. */
/** The error texts the call wrote to the console at `step`. */
function loggedDetails(step: string): unknown[] {
  return vi
    .mocked(console.warn)
    .mock.calls.flatMap(([, fields]) =>
      fields?.step === step ? [fields.detail] : [],
    );
}

const CAPTURE_FAILED = "Live nicht gestartet.";
const BALANCED_CEILING = videoBitrateCeiling(1280, 720, 30);
const ECONOMY_CEILING = videoBitrateCeiling(854, 480, 15);

function install(opts?: {
  media?: boolean;
  ticketFail?: boolean;
  ticketError?: (index: number) => Error | undefined;
  gateTicket?: (index: number) => Promise<void> | void;
  iceServersFor?: (index: number) => RTCIceServer[];
  holdDisplay?: Promise<void>;
  /** Per getDisplayMedia call index (0-based). An open picker. */
  gateDisplay?: (callIndex: number) => Promise<void> | void;
  /** Per getUserMedia call index (0-based). Controlled promise resolution. */
  gateMedia?: (
    callIndex: number,
    constraints: MediaStreamConstraints,
  ) => Promise<void> | void;
  /** Optional stream factory after the gate opens. */
  mediaStreamFor?: (
    callIndex: number,
    constraints: MediaStreamConstraints,
  ) => MediaStream;
  failMedia?: (
    callIndex: number,
    constraints: MediaStreamConstraints,
  ) => boolean;
  /** Thrown instead of a generic denial. OverconstrainedError is retried. */
  mediaError?: (
    callIndex: number,
    constraints: MediaStreamConstraints,
  ) => Error | undefined;
  displayStreamFor?: (
    callIndex: number,
    constraints: MediaStreamConstraints,
  ) => MediaStream;
  displayError?: (
    callIndex: number,
    constraints: MediaStreamConstraints,
  ) => Error | undefined;
  /** A picked source shows its first picture once this resolves. */
  firstPicture?: (stream: MediaStream) => Promise<void>;
  holdReplaceTrack?: Promise<void>;
  holdPublish?: Promise<void>;
  /** Per connection (0-based): its `start` waits for this, as while its
   * device is still loading. */
  holdStart?: (index: number) => Promise<void> | undefined;
  produceError?: (kind: TrackKind) => Error | undefined;
  /** What each ticket allows, read when it is minted: as the media server,
   * a socket refuses a microphone (`a`) or camera (`v`) its ticket does
   * not (GEL-84). */
  grants?: () => { a: boolean; v: boolean };
  /** The server's answer to a "produce" waits for this. */
  gateProduce?: (kind: TrackKind) => Promise<void> | undefined;
  /** Hold the versioned Join response while rejection/cancellation is tested. */
  holdJoin?: boolean;
  /** Per media socket (0-based): the SFU refuses it (a 429 upgrade), so it
   * closes without answering its join. */
  refuseMedia?: (socketIndex: number) => boolean;
  /** The network went: the newest media socket looks open and says nothing. */
  deadLine?: () => boolean;
  /** Per media socket (0-based): the SFU answers its join with this error
   * code, as `gone` when it could not check the ticket. */
  joinError?: (socketIndex: number) => string | undefined;
}) {
  const sent: ClientFrame[] = [];
  const mediaSent: MediaClientFrame[] = [];
  let onSig: ((event: SigEvent) => void) | undefined;
  let onErr: ((err: ErrFrame) => void) | undefined;
  let onReady: (() => void) | undefined;
  let onResync: (() => void) | undefined;
  let onPathDoubt: (() => void) | undefined;
  let gatewayChecks = 0;
  let onAccount: ((frame: AccountFrame) => void) | undefined;
  let onMedia: ((frame: MediaServerFrame) => void) | undefined;
  let lingering: ((frame: MediaServerFrame) => void) | undefined;
  const mediaSockets: MediaSocket[] = [];
  const peers: FakeConnection[] = [];
  const errors: unknown[] = [];
  const streams: MediaStream[] = [];
  let getUserMediaCalls = 0;
  let getDisplayMediaCalls = 0;
  let ticketCalls = 0;
  let ticketGrant: { a: boolean; v: boolean } | undefined;
  let lastUserMedia: MediaStreamConstraints | undefined;
  let lastDisplayMedia: MediaStreamConstraints | undefined;
  let gatewaySilent = false;
  let gatewayReconnects = 0;

  configureVoice({
    userId: () => "u-self",
    gateway: {
      send: (frame) => {
        sent.push(frame);
      },
      onSig: (listener) => {
        onSig = listener;
        return () => {
          onSig = undefined;
        };
      },
      onErr: (listener) => {
        onErr = listener;
        return () => {
          onErr = undefined;
        };
      },
      onReady: (listener) => {
        onReady = listener;
        return () => {
          onReady = undefined;
        };
      },
      onResync: (listener) => {
        onResync = listener;
        return () => {
          onResync = undefined;
        };
      },
      onPathDoubt: (listener) => {
        onPathDoubt = listener;
        return () => {
          onPathDoubt = undefined;
        };
      },
      check: () => {
        gatewayChecks += 1;
      },
      onAccount: (listener) => {
        onAccount = listener;
        return () => {
          onAccount = undefined;
        };
      },
      silent: () => gatewaySilent,
      reconnect: () => {
        gatewayReconnects += 1;
      },
    },
    createMediaConnection: (options) => {
      const peer = new FakeConnection(
        options,
        opts?.holdReplaceTrack,
        opts?.holdPublish,
        opts?.holdStart?.(peers.length),
      );
      peers.push(peer);
      return peer;
    },
    getUserMedia: async (constraints) => {
      const callIndex = getUserMediaCalls;
      getUserMediaCalls += 1;
      lastUserMedia = constraints;
      const mediaError = opts?.mediaError?.(callIndex, constraints);
      if (mediaError) {
        if (opts?.gateMedia) await opts.gateMedia(callIndex, constraints);
        throw mediaError;
      }
      if (opts?.media === false || opts?.failMedia?.(callIndex, constraints)) {
        if (opts?.gateMedia) await opts.gateMedia(callIndex, constraints);
        throw new Error("denied");
      }
      const stream = opts?.mediaStreamFor
        ? opts.mediaStreamFor(callIndex, constraints)
        : constraints.video
          ? fakeVideoStream(`local-cam-${callIndex}`)
          : fakeStream(`mic-${callIndex}`);
      streams[callIndex] = stream;
      if (opts?.gateMedia) await opts.gateMedia(callIndex, constraints);
      return stream;
    },
    getDisplayMedia: async (constraints) => {
      const callIndex = getDisplayMediaCalls;
      getDisplayMediaCalls += 1;
      lastDisplayMedia = constraints;
      if (opts?.gateDisplay) await opts.gateDisplay(callIndex);
      else if (opts?.holdDisplay) await opts.holdDisplay;
      const displayError = opts?.displayError?.(callIndex, constraints);
      if (displayError) throw displayError;
      return (
        opts?.displayStreamFor?.(callIndex, constraints) ??
        fakeVideoStream("local-scr", true)
      );
    },
    firstPicture: opts?.firstPicture ?? (async () => {}),
    fetchTicket: async () => {
      const index = ticketCalls++;
      if (opts?.gateTicket) await opts.gateTicket(index);
      const error = opts?.ticketError?.(index);
      if (error) throw error;
      if (opts?.ticketFail) throw new Error("ticket");
      ticketGrant = opts?.grants?.();
      return {
        ticket: "abcdefghjkmn",
        media_path: "/media/ws",
        ice_servers: opts?.iceServersFor?.(index) ?? [
          { urls: ["stun:127.0.0.1:3478"] },
        ],
      };
    },
    openMedia: () => {
      const closeHandlers = new Set<() => void>();
      let alive = true;
      const refused = opts?.refuseMedia?.(mediaSockets.length) ?? false;
      const joinError = opts?.joinError?.(mediaSockets.length);
      const grant = ticketGrant;
      const socket: MediaSocket = {
        send: (frame) => {
          mediaSent.push(frame);
          if (frame.op === "j" && opts?.holdJoin) return;
          if (opts?.deadLine?.()) return;
          if (refused) {
            queueMicrotask(() => socket.close());
            return;
          }
          const refusedByTicket =
            frame.op === "produce" &&
            grant !== undefined &&
            ((frame.k === "a" && !grant.a) || (frame.k === "v" && !grant.v));
          const error = refusedByTicket
            ? "forbidden"
            : frame.op === "?"
              ? "bad_request"
              : frame.op === "produce"
                ? opts?.produceError?.(frame.k)?.message
                : frame.op === "j"
                  ? joinError
                  : undefined;
          if (error) {
            queueMicrotask(() =>
              (onMedia ?? lingering)?.({
                op: "err",
                id: frame.id,
                e: error,
              }),
            );
            return;
          }
          const answer = () => {
            if (!alive) return;
            (onMedia ?? lingering)?.({
              op: "result",
              id: frame.id,
              data:
                frame.op === "j"
                  ? {
                      c: "voice",
                      u: "u-self",
                      v: 4,
                      generation: randomUuid(),
                      routerRtpCapabilities: { codecs: [] },
                    }
                  : frame.op === "produce"
                    ? { producerId: "producer-" + frame.id }
                    : frame.op === "restartIce"
                      ? {
                          iceParameters: {
                            usernameFragment: "x",
                            password: "y",
                          },
                        }
                      : {},
            });
          };
          const gate =
            frame.op === "produce" ? opts?.gateProduce?.(frame.k) : undefined;
          if (gate) void gate.then(answer);
          else queueMicrotask(answer);
        },
        close() {
          if (!alive) return;
          alive = false;
          for (const handler of [...closeHandlers]) handler();
        },
        onFrame(handler) {
          onMedia = handler;
          lingering = handler;
          return () => {
            if (onMedia === handler) onMedia = undefined;
          };
        },
        onClose(handler) {
          if (!alive) {
            handler();
            return () => {};
          }
          closeHandlers.add(handler);
          return () => {
            closeHandlers.delete(handler);
          };
        },
      };
      mediaSockets.push(socket);
      return socket;
    },
    onError: (error) => errors.push(error),
    random: () => 0.5,
  });

  return {
    sent,
    mediaSent,
    peers,
    errors,
    streams,
    emitSig: (event: SigEvent) => onSig?.(event),
    emitErr: (err: ErrFrame) => onErr?.(err),
    emitReady: () => onReady?.(),
    emitResync: () => onResync?.(),
    emitPathDoubt: () => onPathDoubt?.(),
    gatewayChecks: () => gatewayChecks,
    emitAccount: (frame: AccountFrame) => onAccount?.(frame),
    emitMedia: (frame: MediaServerFrame) => (onMedia ?? lingering)?.(frame),
    closeMedia: () => mediaSockets.at(-1)?.close(),
    /** Nothing came from the gateway for as long as a dead socket needs. */
    silenceGateway: () => {
      gatewaySilent = true;
    },
    /** A new gateway socket opened and the server's voice roster came. */
    reopenGateway: (snap: { u: string; c: string }[], server = "srv") => {
      onReady?.();
      gatewaySilent = false;
      onSig?.({ op: "sig", t: "r", s: server, snap } as SigEvent);
    },
    gatewayReconnects: () => gatewayReconnects,
    getUserMediaCalls: () => getUserMediaCalls,
    getDisplayMediaCalls: () => getDisplayMediaCalls,
    ticketCalls: () => ticketCalls,
    lastUserMedia: () => lastUserMedia,
    lastDisplayMedia: () => lastDisplayMedia,
  };
}

// The session's timers and clock run on Vitest's fake timers; `until` moves
// them on between its checks. The reconnect backoff's jitter is fixed
// (install), so each delay is its base delay.
beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

/** Fake time between two checks of `until`. */
const STEP_MS = 10;

/**
 * vi.waitFor on the fake clock: runs `check` until it passes, moving the
 * clock on by STEP_MS between tries and letting what that wakes run. Fails
 * with the check's own error once `within` ms of fake time have passed.
 * The default stays below the session's 10 s deadlines (ICE recovery, media
 * requests), so a wait cannot pass through a deadline's fallback instead of
 * the path the test names; a test that waits for a deadline passes more.
 */
async function until<T>(
  check: () => T | Promise<T>,
  within = 3_000,
): Promise<T> {
  for (let waited = 0; ; waited += STEP_MS) {
    try {
      return await check();
    } catch (error) {
      if (waited >= within) throw error;
    }
    await vi.advanceTimersByTimeAsync(STEP_MS);
  }
}

/** The `Audio` elements the call plays through, as they are made. */
function playback() {
  const elements: Playback[] = [];
  class Playback {
    autoplay = false;
    muted = false;
    volume = 1;
    srcObject: MediaStream | null = null;
    attributes: Record<string, string> = {};
    pause = vi.fn();
    play = vi.fn(async () => undefined);
    constructor() {
      elements.push(this);
    }
    setAttribute(k: string, value: string) {
      this.attributes[k] = value;
    }
  }
  vi.stubGlobal("Audio", Playback);
  return elements;
}

/** Browser audio with a gain; each output stream is numbered. */
function gainContexts() {
  const contexts: Context[] = [];
  class Context {
    state = "running";
    onstatechange: (() => void) | null = null;
    constructor() {
      contexts.push(this);
    }
    resume = async () => {};
    close = async () => {
      this.state = "closed";
    };
    createMediaStreamSource() {
      return { connect() {}, disconnect() {} };
    }
    createGain() {
      return { gain: { value: 1 }, connect() {}, disconnect() {} };
    }
    createMediaStreamDestination() {
      return { stream: fakeStream(`processed-${contexts.length}`) };
    }
  }
  return { contexts, Context };
}

/** The audio inputs the browser lists; dispatch `devicechange` on the result
 * when they change. */
function stubInputs(inputs: () => string[]): EventTarget {
  const devices = new EventTarget();
  vi.stubGlobal("navigator", {
    mediaDevices: Object.assign(devices, {
      enumerateDevices: async () =>
        inputs().map((deviceId) => ({ kind: "audioinput", deviceId })),
    }),
  });
  return devices;
}

/** A call joined with its first microphone. Every later capture, `gates[n]`,
 * is held back until its gate resolves. */
async function joinedWithGates() {
  const gates: PromiseWithResolvers<void>[] = [];
  const env = install({
    gateMedia: async (i) => {
      while (gates.length <= i) gates.push(Promise.withResolvers<void>());
      await gates[i]!.promise;
    },
    mediaStreamFor: (i, constraints) =>
      constraints.video ? fakeVideoStream(`cam-${i}`) : fakeStream(`mic-${i}`),
  });
  joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
  await until(() => expect(env.getUserMediaCalls()).toBe(1));
  gates[0]!.resolve();
  await until(() => expect(env.peers[0]?.audio).toBeTruthy());
  return { ...env, gates };
}

describe("voice session", () => {
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    resetUserVolumesForTests();
    trackSeq = 0;
    vi.restoreAllMocks();
  });

  // GEL-820: the first call of a page waited for the SDK after its ticket.
  it("fetches the media SDK while a call's ticket is requested", () => {
    const load = vi.fn(() => new Promise<never>(() => {}));
    setBrowserSdkImportForTests(load);
    onTestFinished(() => setBrowserSdkImportForTests(undefined));
    const ticket = Promise.withResolvers<void>();
    const gateTicket = vi.fn(() => ticket.promise);
    install({ gateTicket });
    configureVoice({ createMediaConnection });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    expect(gateTicket).toHaveBeenCalledOnce();
    expect(load).toHaveBeenCalledOnce();
  });

  it("sounds only for new room arrivals and known departures, not snapshots or reconnect replays", () => {
    const { emitSig, emitReady } = install();
    const sound = vi
      .spyOn(callSounds, "playCallSound")
      .mockImplementation(() => {});
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    expect(sound).not.toHaveBeenCalled();
    const event = {
      op: "sig" as const,
      t: "j" as const,
      s: "srv",
      c: "voice",
      u: "peer",
    };
    emitSig({ ...event, replay: true });
    emitSig({ ...event, u: "u-self" });
    emitSig({ ...event, u: "u-self" });
    expect(sound.mock.calls).toEqual([["joinSelf"]]);
    sound.mockClear();
    emitSig(event); // already present
    emitSig({ ...event, c: "other", u: "other" });
    emitSig({ ...event, t: "r", snap: [{ u: "peer", c: "voice" }] });
    emitSig({ ...event, t: "l", u: "unknown" });
    expect(sound).not.toHaveBeenCalled();
    emitSig({ ...event, u: "new" });
    emitSig({ ...event, u: "new" });
    emitSig({ ...event, t: "l", u: "new" });
    emitSig({ ...event, t: "l", u: "new" });
    expect(sound.mock.calls).toEqual([["joinOther"], ["leaveOther"]]);
    sound.mockClear();
    emitReady();
    emitSig({ ...event, u: "u-self" });
    emitSig({ ...event, replay: true });
    expect(sound).not.toHaveBeenCalled();
  });

  it("plays own control feedback once and no leave cue for an unacknowledged join", () => {
    install();
    const sound = vi
      .spyOn(callSounds, "playCallSound")
      .mockImplementation(() => {});
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    toggleMute();
    toggleMute();
    toggleDeafen();
    toggleDeafen();
    expect(sound.mock.calls).toEqual([
      ["muteSelf"],
      ["unmuteSelf"],
      ["deafen"],
      ["undeafen"],
    ]);
    sound.mockClear();
    leaveVoice();
    expect(sound).not.toHaveBeenCalled();
  });

  it("sounds my own leave once the join was acknowledged", () => {
    const { emitSig } = install();
    const sound = vi
      .spyOn(callSounds, "playCallSound")
      .mockImplementation(() => {});
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    leaveVoice();
    expect(sound.mock.calls).toEqual([["joinSelf"], ["leaveSelf"]]);
  });

  it("sounds when someone else in the call mutes, but not how they arrive", () => {
    const { emitSig, emitReady } = install();
    let clock = 1_000_000;
    vi.spyOn(Date, "now").mockImplementation(() => clock);
    const sound = vi
      .spyOn(callSounds, "playCallSound")
      .mockImplementation(() => {});
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    const base = { op: "sig" as const, s: "srv", c: "voice" };
    emitSig({ ...base, t: "j", u: "u-self" });
    // Already there, muted or not.
    emitSig({ ...base, t: "j", u: "ada", m: true, replay: true });
    emitSig({ ...base, t: "j", u: "bob", replay: true });
    // A seat that arrives muted: the flag follows its join.
    emitSig({ ...base, t: "j", u: "cleo" });
    emitSig({ ...base, t: "m", u: "cleo", on: true });
    sound.mockClear();
    clock += 2500;
    emitSig({ ...base, t: "m", u: "ada", on: true }); // no change
    emitSig({ ...base, t: "m", u: "u-self", on: true }); // mine
    emitSig({ ...base, t: "m", u: "dan", on: true }); // not here
    emitSig({ ...base, c: "other", t: "m", u: "bob", on: true });
    expect(sound).not.toHaveBeenCalled();
    emitSig({ ...base, t: "m", u: "bob", on: true });
    emitSig({ ...base, t: "d", u: "bob", on: true });
    emitSig({ ...base, t: "m", u: "bob", on: true }); // the deafen's repeat
    emitSig({ ...base, t: "m", u: "ada", on: false });
    emitSig({ ...base, t: "m", u: "cleo", on: false });
    expect(sound.mock.calls).toEqual([
      ["muteOther"],
      ["unmuteOther"],
      ["unmuteOther"],
    ]);
    sound.mockClear();
    // A reconnect replays the call: nobody changed.
    emitReady();
    emitSig({ ...base, t: "j", u: "u-self" });
    emitSig({ ...base, t: "j", u: "ada", replay: true });
    emitSig({ ...base, t: "m", u: "ada", on: true });
    expect(sound).not.toHaveBeenCalled();
    // Someone who left and comes back arrives anew.
    clock += 2500;
    emitSig({ ...base, t: "l", u: "ada" });
    emitSig({ ...base, t: "j", u: "ada" });
    emitSig({ ...base, t: "m", u: "ada", on: true });
    expect(sound.mock.calls).toEqual([["leaveOther"], ["joinOther"]]);
  });

  it("sounds the others' Live starting and ending, not one the call replays", () => {
    const { emitSig, emitReady } = install();
    let clock = 1_000_000;
    vi.spyOn(Date, "now").mockImplementation(() => clock);
    const sound = vi
      .spyOn(callSounds, "playCallSound")
      .mockImplementation(() => {});
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    const base = { op: "sig" as const, s: "srv", c: "voice" };
    emitSig({ ...base, t: "j", u: "u-self" });
    // Live already: the occupant replay is a join and its publications.
    emitSig({ ...base, t: "j", u: "ada", replay: true });
    emitSig({ ...base, t: "p", u: "ada", k: "s" });
    emitSig({ ...base, t: "p", u: "ada", k: "sa" });
    emitSig({ ...base, t: "j", u: "bob", replay: true });
    sound.mockClear();
    clock += 2500;
    emitSig({ ...base, t: "p", u: "ada", k: "s" }); // still the same Live
    emitSig({ ...base, t: "p", u: "bob", k: "v" }); // a camera
    emitSig({ ...base, t: "p", u: "u-self", k: "s" }); // mine
    emitSig({ ...base, c: "other", t: "p", u: "dan", k: "s" });
    emitSig({ ...base, t: "u", u: "bob", k: "s" }); // never live
    expect(sound).not.toHaveBeenCalled();
    emitSig({ ...base, t: "p", u: "bob", k: "s" });
    emitSig({ ...base, t: "u", u: "ada", k: "sa" });
    emitSig({ ...base, t: "u", u: "ada", k: "s" });
    expect(sound.mock.calls).toEqual([
      ["liveStart", { remote: true }],
      ["liveEnd", { remote: true }],
    ]);
    sound.mockClear();
    // Bob's Live after my reconnect is the one he had.
    emitReady();
    emitSig({ ...base, t: "j", u: "u-self" });
    emitSig({ ...base, t: "j", u: "bob", replay: true });
    emitSig({ ...base, t: "p", u: "bob", k: "s" });
    // And after his: his seat comes back and announces it again.
    clock += 2500;
    emitSig({ ...base, t: "l", u: "bob" });
    emitSig({ ...base, t: "j", u: "bob" });
    emitSig({ ...base, t: "p", u: "bob", k: "s" });
    expect(sound.mock.calls).toEqual([["leaveOther"], ["joinOther"]]);
  });

  it("sounds my own camera and Live when they go on and off air", async () => {
    const { peers } = install();
    const sound = vi
      .spyOn(callSounds, "playCallSound")
      .mockImplementation(() => {});
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    toggleCamera();
    // The prompt is still open: nothing is on air yet.
    expect(sound).not.toHaveBeenCalled();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).toBeTruthy());
    toggleCamera();
    toggleShare();
    expect(sound.mock.calls).toEqual([
      ["cameraOn"],
      ["liveStart"],
      ["cameraOff"],
      ["liveEnd"],
    ]);
  });

  it("sounds who starts and stops watching my Live, not what a reconnect repeats", async () => {
    const { emitSig, emitReady, peers } = install();
    let clock = 1_000_000;
    vi.spyOn(performance, "now").mockImplementation(() => clock);
    const sound = vi
      .spyOn(callSounds, "playCallSound")
      .mockImplementation(() => {});
    const heard = (event: () => void) => {
      clock += 2000;
      sound.mockClear();
      event();
      return sound.mock.calls.map(([cue]) => cue);
    };
    const base = { op: "sig" as const, s: "srv", c: "voice" };
    const watches = (u: string, owners: string[], replay?: boolean) =>
      emitSig({ ...base, t: "w", u, w: owners, ...(replay ? { replay } : {}) });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    for (const u of ["ada", "bob", "cleo"])
      emitSig({ ...base, t: "j", u, replay: true });
    emitSig({ ...base, t: "j", u: "u-self" });
    await until(() => expect(peers.length).toBe(1));
    // Not live: whoever watches someone else, or still held a watch of me.
    expect(heard(() => watches("ada", ["bob"]))).toEqual([]);
    expect(heard(() => watches("cleo", ["u-self"]))).toEqual([]);
    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).toBeTruthy());

    expect(heard(() => watches("ada", ["bob", "u-self"]))).toEqual([
      "viewerJoin",
    ]);
    expect(heard(() => watches("ada", ["u-self"]))).toEqual([]);
    expect(heard(() => watches("u-self", ["bob"]))).toEqual([]);
    expect(heard(() => watches("ada", []))).toEqual(["viewerLeave"]);
    // One sound for several at once.
    expect(
      heard(() => {
        watches("ada", ["u-self"]);
        watches("bob", ["u-self"]);
      }),
    ).toEqual(["viewerJoin"]);
    // Deafened, neither starts nor stops are heard.
    toggleDeafen();
    expect(heard(() => watches("cleo", []))).toEqual([]);
    toggleDeafen();

    // The gateway comes back: its replay, and who is back after me.
    expect(
      heard(() => {
        emitReady();
        emitSig({ ...base, t: "j", u: "ada", replay: true });
        watches("ada", ["u-self"], true);
        emitSig({ ...base, t: "j", u: "u-self" });
      }),
    ).toEqual([]);
    expect(
      heard(() => {
        emitSig({ ...base, t: "j", u: "bob" });
        watches("bob", ["u-self"]);
      }),
    ).toEqual(["joinOther"]);

    // Leaving the call ends the watch too; its own cue comes last and wins.
    expect(heard(() => emitSig({ ...base, t: "l", u: "bob" }))).toEqual([
      "viewerLeave",
      "leaveOther",
    ]);

    // The Live ends: the watches ending with it are no news.
    toggleShare();
    expect(heard(() => watches("ada", []))).toEqual([]);
  });

  it("says nothing for a Live called off in the picker", async () => {
    const picker = Promise.withResolvers<void>();
    const { peers } = install({ gateDisplay: () => picker.promise });
    const sound = vi
      .spyOn(callSounds, "playCallSound")
      .mockImplementation(() => {});
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    toggleShare();
    toggleShare();
    picker.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(useVoice.getState().sharing).toBe(false);
    expect(sound).not.toHaveBeenCalled();
  });

  it("join click sets local state before any ICE work", () => {
    const { sent, mediaSent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });

    const state = useVoice.getState();
    expect(state.status).toBe("joined");
    expect(state.channelId).toBe("voice");
    expect(state.participants["u-self"]).toEqual({ pubs: [] });
    expect(sent[0]).toEqual({ op: "sig", t: "j", s: "srv", c: "voice" });
    expect(
      sent.filter((frame) => frame.op === "sig").map((frame) => frame.t),
    ).toEqual(["j"]);
    expect(mediaSent.some((frame) => frame.op === "produce")).toBe(false);
  });

  it("joins to watch: the Lives asked for are watched once media stands", async () => {
    const { mediaSent } = install();
    joinVoice({
      serverId: "srv",
      channelId: "voice",
      channelName: "Lounge",
      watch: ["ada", "u-self"],
    });
    // Watching at once, never oneself.
    expect(useVoice.getState().sourceSubscriptions).toEqual({
      ada: { s: true },
    });
    await until(() => {
      expect(
        mediaSent.some(
          (frame) =>
            frame.op === "w" &&
            frame.u === "ada" &&
            frame.k === "s" &&
            frame.on === true,
        ),
      ).toBe(true);
    });
  });

  /** The join's replay of `owners`, each live: it comes before the own `j`. */
  function replayLives(emit: (event: SigEvent) => void, ...owners: string[]) {
    for (const u of owners) {
      const base = {
        op: "sig" as const,
        s: "srv",
        c: "voice",
        u,
        replay: true,
      };
      emit({ ...base, t: "j" });
      emit({ ...base, t: "p", k: "s" });
    }
  }

  it("announces the join's watches to the gateway once the join is acknowledged", () => {
    const { sent, emitSig } = install();
    joinVoice({
      serverId: "srv",
      channelId: "voice",
      channelName: "Lounge",
      watch: ["ada", "bob", "u-self"],
    });
    const watches = () =>
      sent.filter((frame) => frame.op === "sig" && frame.t === "w");
    // No seat yet: a refusal now would read as a refused join.
    expect(watches()).toEqual([]);
    replayLives(emitSig, "ada", "bob");
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    expect(watches()).toEqual([
      { op: "sig", t: "w", s: "srv", c: "voice", o: "ada", k: "s", on: true },
      { op: "sig", t: "w", s: "srv", c: "voice", o: "bob", k: "s", on: true },
    ]);
  });

  it("GEL-180: hides cameras at the media server, again on every new seat, and tells nobody else", async () => {
    useUserVolumes.getState().setCameraHidden("ada", true);
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    f.emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    const cameras = () =>
      f.mediaSent
        .filter((frame) => frame.op === "w" && frame.k === "v")
        .map((frame) => "on" in frame && [frame.u, frame.on]);
    const connected = () =>
      until(() => expect(useVoice.getState().connection).toBe("connected"));
    await connected();
    // Before anything else on the seat, so her camera never arrives.
    expect(f.mediaSent.slice(0, 2).map((frame) => frame.op)).toEqual([
      "j",
      "w",
    ]);
    expect(cameras()).toEqual([["ada", false]]);

    useUserVolumes.getState().setCameraHidden("bob", true);
    useUserVolumes.getState().setVolume("bob", 0.5);
    useUserVolumes.getState().reset("ada");
    expect(cameras()).toEqual([
      ["ada", false],
      ["bob", false],
      ["ada", true],
    ]);

    f.mediaSent.length = 0;
    f.closeMedia();
    // Without a seat nothing is sent; the new one hears what holds then.
    useUserVolumes.getState().setCameraHidden("cleo", true);
    expect(f.mediaSent).toEqual([]);
    await until(() => expect(f.mediaSent.length).toBeGreaterThan(0));
    await connected();
    expect(cameras()).toEqual([
      ["bob", false],
      ["cleo", false],
    ]);
    expect(
      f.sent.filter((frame) => frame.op === "sig" && frame.t === "w"),
    ).toEqual([]);
  });

  it("toggleSourceWatch tells the gateway, also without media watches", () => {
    const { sent, emitSig } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    expect(useVoice.getState().sourceWatchSupported).toBe(false);
    toggleSourceWatch("ada");
    toggleSourceWatch("ada");
    toggleSourceWatch("u-self");
    expect(
      sent.filter((frame) => frame.op === "sig" && frame.t === "w"),
    ).toEqual([
      { op: "sig", t: "w", s: "srv", c: "voice", o: "ada", k: "s", on: true },
      { op: "sig", t: "w", s: "srv", c: "voice", o: "ada", k: "s", on: false },
    ]);
  });

  it("a toggle before the join's ack waits for the ack's announcement", () => {
    const { sent, emitSig } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    toggleSourceWatch("ada");
    toggleSourceWatch("bob");
    toggleSourceWatch("bob");
    const watches = () =>
      sent.filter((frame) => frame.op === "sig" && frame.t === "w");
    expect(watches()).toEqual([]);
    replayLives(emitSig, "ada", "bob");
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    expect(watches()).toEqual([
      { op: "sig", t: "w", s: "srv", c: "voice", o: "ada", k: "s", on: true },
    ]);
  });

  /** In the room with media up, watching Ada's Live, whose picture arrives. */
  async function watchingAda() {
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    const base = { op: "sig" as const, s: "srv", c: "voice" };
    f.emitSig({ ...base, t: "j", u: "u-self" });
    await until(() =>
      expect(useVoice.getState().sourceWatchSupported).toBe(true),
    );
    f.emitSig({ ...base, t: "j", u: "ada" });
    f.emitSig({ ...base, t: "p", u: "ada", k: "s" });
    toggleSourceWatch("ada");
    const picture = f.peers[0]!.receive("ada", "s", fakeVideoStream("live-1"));
    expect(useVoice.getState().remote.ada?.s).toBe(picture.stream);
    f.sent.length = 0;
    f.mediaSent.length = 0;
    const watchFrames = () => ({
      gateway: f.sent.filter((frame) => frame.op === "sig" && frame.t === "w"),
      media: f.mediaSent
        .filter((frame) => frame.op === "w")
        .map((frame) => ({ u: frame.u, k: frame.k, on: frame.on })),
    });
    return { ...f, base, picture, watchFrames };
  }

  it("GEL-226: what limits a Live is kept by its owner, and ends with the Live", async () => {
    const f = await watchingAda();
    const limits = () => useVoice.getState().liveLimits;
    f.emitSig({ ...f.base, t: "q", u: "ada", r: "bw" });
    expect(limits()).toEqual({ ada: "bw" });
    // Her camera does not touch it, the end of the Live does.
    f.emitSig({ ...f.base, t: "p", u: "ada", k: "v" });
    f.emitSig({ ...f.base, t: "q", u: "ada", r: "cpu" });
    expect(limits()).toEqual({ ada: "cpu" });
    f.emitSig({ ...f.base, t: "u", u: "ada", k: "s" });
    expect(limits()).toEqual({});
    f.emitSig({ ...f.base, t: "p", u: "ada", k: "s" });
    f.emitSig({ ...f.base, t: "q", u: "ada", r: "cpu" });
    f.emitSig({ ...f.base, t: "q", u: "ada" });
    expect(limits()).toEqual({});
  });

  it("GEL-226: a closed hint stays closed through the owner's reconnect, not into the next Live", async () => {
    const f = await watchingAda();
    closeLiveHint("ada", "download");
    const closed = () =>
      useLiveCauses.getState().lives.ada?.closed.has("download") ?? false;
    f.emitSig({ ...f.base, t: "l", u: "ada" });
    f.emitSig({ ...f.base, t: "j", u: "ada" });
    f.emitSig({ ...f.base, t: "p", u: "ada", k: "s" });
    expect(closed()).toBe(true);
    f.emitSig({ ...f.base, t: "u", u: "ada", k: "s" });
    expect(closed()).toBe(false);
  });

  it("GEL-226: tells the call what limits the own Live, at most every five seconds", async () => {
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    const base = { op: "sig" as const, s: "srv", c: "voice" };
    f.emitSig({ ...base, t: "j", u: "u-self" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    toggleShare();
    const published = () =>
      f.sent.filter((frame) => frame.op === "sig" && frame.t === "p").at(-1);
    await until(() => expect(published()).toMatchObject({ k: "s" }));
    const screen = {
      stats: { width: 640, height: 360, fps: 30, codec: "H264", bitrateBps: 1 },
      strain: {
        limitation: null as "cpu" | "bandwidth" | null,
        sourcePixels: 1280 * 720,
        maxFps: 30,
        hardware: null,
        froze: false,
        loss: null,
      },
    };
    let now = 0;
    /** Two-second reports with this reason, for so long. */
    const last = (limitation: "cpu" | "bandwidth" | null, seconds: number) => {
      useVoiceDiagnostics.setState({
        pictures: { screen: screen.stats },
        strains: { screen: { ...screen.strain, limitation } },
      });
      for (const end = now + seconds * 1_000; now < end; now += 2_000)
        followLiveCauses(now);
    };
    const told = () =>
      f.sent.flatMap((frame) =>
        frame.op === "sig" && frame.t === "q" ? [frame.r] : [],
      );
    last("bandwidth", 8);
    expect(told()).toEqual([]);
    last("bandwidth", 6);
    expect(told()).toEqual(["bw"]);
    // Both change at once: the call hears where it ended up.
    last("cpu", 12);
    expect(told()).toEqual(["bw", "cpu"]);
    // A new seat knows nothing of it.
    f.emitReady();
    last("cpu", 6);
    expect(told()).toEqual(["bw", "cpu"]);
    f.emitSig({ ...base, t: "j", u: "u-self" });
    last("cpu", 2);
    expect(told()).toEqual(["bw", "cpu", "cpu"]);
    last(null, 14);
    expect(told()).toEqual(["bw", "cpu", "cpu", null]);
  });

  it("GEL-454: a Live that ends takes the watch along; the next one asks again", async () => {
    const f = await watchingAda();
    f.emitSig({ ...f.base, t: "u", u: "ada", k: "s" });
    expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(false);
    // The media server and the gateway keep a watch across Lives: both
    // hear that this one ended.
    expect(f.watchFrames()).toEqual({
      gateway: [
        {
          op: "sig",
          t: "w",
          s: "srv",
          c: "voice",
          o: "ada",
          k: "s",
          on: false,
        },
      ],
      media: [{ u: "ada", k: "s", on: false }],
    });
    // Ada's next Live: "Zuschauen" again, no picture until it is clicked.
    f.emitSig({ ...f.base, t: "p", u: "ada", k: "s" });
    const next = f.peers[0]!.receive(
      "ada",
      "s",
      fakeVideoStream("live-2"),
      "consumer-ada-s-2",
    );
    expect(useVoice.getState().remote.ada?.s).toBeUndefined();
    toggleSourceWatch("ada");
    expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(true);
    expect(useVoice.getState().remote.ada?.s).toBe(next.stream);
  });

  it("GEL-454: a Live that runs on keeps its watch through the owner's reconnects", async () => {
    const f = await watchingAda();
    // Ada's gateway comes back while her Live's picture still arrives.
    f.emitSig({ ...f.base, t: "l", u: "ada" });
    f.emitSig({ ...f.base, t: "j", u: "ada" });
    f.emitSig({ ...f.base, t: "p", u: "ada", k: "s" });
    // Her media seat comes back while she stays in the room.
    f.peers[0]!.removeReceived(f.picture);
    const again = f.peers[0]!.receive(
      "ada",
      "s",
      fakeVideoStream("live-1-again"),
      "consumer-ada-s-2",
    );
    expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(true);
    expect(useVoice.getState().remote.ada?.s).toBe(again.stream);
    expect(f.watchFrames()).toEqual({ gateway: [], media: [] });
  });

  it("GEL-454: a Live whose owner left ends with its picture, in either order", async () => {
    for (const pictureFirst of [false, true]) {
      const f = await watchingAda();
      if (pictureFirst) f.peers[0]!.removeReceived(f.picture);
      f.emitSig({ ...f.base, t: "l", u: "ada" });
      if (!pictureFirst) {
        // Gone from the room, the picture still arrives: not over yet.
        expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(true);
        f.peers[0]!.removeReceived(f.picture);
      }
      expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(false);
      expect(f.watchFrames().media).toEqual([{ u: "ada", k: "s", on: false }]);
      // She comes back and goes live again: it asks again.
      f.emitSig({ ...f.base, t: "j", u: "ada" });
      f.emitSig({ ...f.base, t: "p", u: "ada", k: "s" });
      f.peers[0]!.receive("ada", "s", fakeVideoStream("live-2"), "c-2");
      expect(useVoice.getState().remote.ada?.s).toBeUndefined();
      resetVoiceForTests();
      resetVoiceRoster();
    }
  });

  /** The viewer's own connection comes back: the gateway (`keepMedia`) or
   * both, as after a laptop's sleep. Returns once the media seat stands
   * again and has sent what it watches. */
  async function viewerReconnects(
    f: Awaited<ReturnType<typeof watchingAda>>,
    keepMedia: boolean,
    replay: (emit: (event: SigEvent) => void) => void,
  ) {
    // A view mode follows the watches on a new seat: once it is sent, so
    // are they.
    setLiveViewMode("bob", "sharp");
    if (!keepMedia) f.closeMedia();
    f.emitReady();
    replay(f.emitSig);
    f.emitSig({ ...f.base, t: "j", u: "u-self" });
    if (!keepMedia)
      await until(() =>
        expect(
          f.mediaSent.filter((frame) => frame.op === "viewMode"),
        ).toHaveLength(2),
      );
  }

  it("GEL-454: a Live that ended while the viewer was away takes the watch along", async () => {
    for (const keepMedia of [true, false]) {
      const f = await watchingAda();
      // Away; Ada's Live ends meanwhile, and no `u` reaches the viewer.
      if (keepMedia) f.peers[0]!.removeReceived(f.picture);
      await viewerReconnects(f, keepMedia, (emit) =>
        // The room's replay: Ada is there, her Live is not.
        emit({ ...f.base, t: "j", u: "ada", replay: true }),
      );
      expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(false);
      // Neither the gateway's new seat nor a new media seat hears of it;
      // a media seat that stayed hears that it ended.
      expect(f.watchFrames()).toEqual({
        gateway: [],
        media: keepMedia ? [{ u: "ada", k: "s", on: false }] : [],
      });
      // Her next Live asks again.
      f.emitSig({ ...f.base, t: "p", u: "ada", k: "s" });
      f.peers.at(-1)!.receive("ada", "s", fakeVideoStream("live-2"), "c-2");
      expect(useVoice.getState().remote.ada?.s).toBeUndefined();
      resetVoiceForTests();
      resetVoiceRoster();
    }
  });

  it("GEL-454: a Live that runs on keeps its watch through the viewer's reconnect", async () => {
    for (const keepMedia of [true, false]) {
      const f = await watchingAda();
      await viewerReconnects(f, keepMedia, (emit) => replayLives(emit, "ada"));
      expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(true);
      expect(f.watchFrames()).toEqual({
        gateway: [
          {
            op: "sig",
            t: "w",
            s: "srv",
            c: "voice",
            o: "ada",
            k: "s",
            on: true,
          },
        ],
        // A new media seat is told again; one that stayed still knows.
        media: keepMedia ? [] : [{ u: "ada", k: "s", on: true }],
      });
      resetVoiceForTests();
      resetVoiceRoster();
    }
  });

  it("GEL-454: a Live whose owner is away at the viewer's reconnect ends with its picture", async () => {
    const f = await watchingAda();
    await viewerReconnects(f, true, () => {});
    // Not in the room's replay, but her picture still arrives.
    expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(true);
    f.peers[0]!.removeReceived(f.picture);
    expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(false);
    expect(f.watchFrames().media).toEqual([{ u: "ada", k: "s", on: false }]);
  });

  it("GEL-454: a Live whose owner left ends when the viewer's media connection is rebuilt", async () => {
    const f = await watchingAda();
    f.emitSig({ ...f.base, t: "l", u: "ada" });
    expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(true);
    const warn = vi.spyOn(console, "warn");
    // The viewer's media connection drops and is rebuilt, without Ada's
    // picture.
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(2));
    expect(useVoice.getState().sourceSubscriptions.ada?.s).toBe(false);
    // The closed connection is not asked: the next one sends what is left.
    expect(
      warn.mock.calls.filter(([, fields]) => fields?.step === "watch-end"),
    ).toEqual([]);
    warn.mockRestore();
    expect(f.watchFrames().gateway).toEqual([
      { op: "sig", t: "w", s: "srv", c: "voice", o: "ada", k: "s", on: false },
    ]);
    // She comes back and goes live again: it asks again.
    f.emitSig({ ...f.base, t: "j", u: "ada" });
    f.emitSig({ ...f.base, t: "p", u: "ada", k: "s" });
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    f.peers[1]!.receive("ada", "s", fakeVideoStream("live-2"), "c-2");
    expect(useVoice.getState().remote.ada?.s).toBeUndefined();
    expect(f.watchFrames().media).toEqual([]);
  });

  it("GEL-454: joining to watch a Live that ended meanwhile watches only those still live", async () => {
    const { sent, mediaSent, emitSig } = install();
    joinVoice({
      serverId: "srv",
      channelId: "voice",
      channelName: "Lounge",
      watch: ["ada", "bob"],
    });
    // Ada's Live ended between the click and the join; Bob's runs.
    emitSig({
      op: "sig",
      t: "j",
      s: "srv",
      c: "voice",
      u: "ada",
      replay: true,
    });
    replayLives(emitSig, "bob");
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    expect(useVoice.getState().sourceSubscriptions).toEqual({
      ada: { s: false },
      bob: { s: true },
    });
    expect(
      sent.filter((frame) => frame.op === "sig" && frame.t === "w"),
    ).toEqual([
      { op: "sig", t: "w", s: "srv", c: "voice", o: "bob", k: "s", on: true },
    ]);
    setLiveViewMode("bob", "sharp");
    await until(() =>
      expect(mediaSent.some((frame) => frame.op === "viewMode")).toBe(true),
    );
    expect(
      mediaSent
        .filter((frame) => frame.op === "w")
        .map(({ u, on }) => ({ u, on })),
    ).toEqual([{ u: "bob", on: true }]);
  });

  it("re-sends every watch after the gateway comes back", async () => {
    for (const keepMedia of [false, true]) {
      const f = install();
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      f.emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
      if (keepMedia) await until(() => expect(f.peers[0]?.audio).toBeTruthy());
      toggleSourceWatch("ada");
      toggleSourceWatch("bob");
      toggleSourceWatch("bob");
      f.sent.length = 0;
      f.emitReady();
      // reannounceActive (media kept) and the plain rejoin both re-send.
      replayLives(f.emitSig, "ada", "bob");
      f.emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
      expect(
        f.sent.filter((frame) => frame.op === "sig" && frame.t === "w"),
      ).toEqual([
        { op: "sig", t: "w", s: "srv", c: "voice", o: "ada", k: "s", on: true },
      ]);
      if (keepMedia)
        expect(
          f.sent.some(
            (frame) => frame.op === "sig" && frame.t === "p" && frame.k === "a",
          ),
        ).toBe(true);
      resetVoiceForTests();
      resetVoiceRoster();
    }
  });

  it("tells the media server how this viewer wants a Live, once media stands", async () => {
    const { mediaSent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    const viewModes = () =>
      mediaSent
        .filter((frame) => frame.op === "viewMode")
        .map(({ u, sharp }) => ({ u, sharp }));
    // Chosen before the seat stands: sent once it does.
    setLiveViewMode("ada", "sharp");
    setLiveViewMode("u-self", "smooth");
    expect(useVoice.getState().liveViewModes).toEqual({ ada: "sharp" });
    expect(viewModes()).toEqual([]);
    await until(() => expect(viewModes()).toEqual([{ u: "ada", sharp: true }]));
    setLiveViewMode("bob", "smooth");
    setLiveViewMode("ada", null);
    expect(useVoice.getState().liveViewModes).toEqual({ bob: "smooth" });
    expect(viewModes()).toEqual([
      { u: "ada", sharp: true },
      { u: "bob", sharp: false },
      { u: "ada", sharp: null },
    ]);
  });

  it("publishes via correlated v4 media WS and keeps presence on chat WS", async () => {
    const { sent, mediaSent, peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => {
      expect(mediaSent.some((frame) => frame.op === "produce")).toBe(true);
    });
    expect(peers).toHaveLength(1);
    expect(peers[0]?.tracks).toBe(1);
    expect(peers[0]?.iceServers[0]?.urls).toEqual(["stun:127.0.0.1:3478"]);
    expect(mediaSent.map((frame) => frame.op)).toContain("produce");
    expect(
      mediaSent.every((frame) => Number.isInteger(frame.id) && frame.id > 0),
    ).toBe(true);
    expect(mediaSent[0]).toEqual({ op: "j", id: 1, tk: "abcdefghjkmn", v: 4 });
    expect(
      sent.filter((frame) => frame.op === "sig").map((frame) => frame.t),
    ).toEqual(["j", "p"]);
  });

  it("rolls back the seat when the media ticket fails", async () => {
    const { sent, errors } = install({ ticketFail: true });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    expect(useVoice.getState().status).toBe("joined");
    await until(() => expect(useVoice.getState().status).toBe("idle"));
    expect(errors).toHaveLength(1);
    expect(sent.at(-1)).toEqual({ op: "sig", t: "l", s: "srv", c: "voice" });
  });

  it("asks for a reload when the call's SDK chunk failed to load", async () => {
    const { errors, sent } = install({
      holdStart: () => Promise.reject(new MediaError("sdk_load_failed")),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(useVoice.getState().status).toBe("idle"));
    expect(errors).toEqual([
      new Error("Anruf nicht geladen. Lade Gelabber neu."),
    ]);
    expect(sent.at(-1)).toEqual({ op: "sig", t: "l", s: "srv", c: "voice" });
  });

  it("asks for a new ticket when the media server revokes the seat", async () => {
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    f.emitMedia({ op: "err", e: "unauthorized" });
    // The ticket endpoint decides: it grants, so the seat is rebuilt.
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(f.ticketCalls()).toBe(2);
    expect(useVoice.getState().status).toBe("joined");
    expect(f.errors).toEqual([]);
    expect(f.sent.some((frame) => frame.op === "sig" && frame.t === "l")).toBe(
      false,
    );
  });

  it("ends the call with the ticket endpoint's answer after a revoked seat", async () => {
    const refused = new ApiError("forbidden", 403, "Forbidden.");
    const f = install({
      ticketError: (index) => (index === 1 ? refused : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    f.emitMedia({ op: "err", e: "unauthorized" });
    await until(() => expect(useVoice.getState().status).toBe("idle"));
    expect(f.errors).toEqual([refused]);
    expect(f.sent.at(-1)).toEqual({ op: "sig", t: "l", s: "srv", c: "voice" });
  });

  it("rebuilds the seat without a notice when the media server is gone", async () => {
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    f.emitMedia({ op: "err", e: "gone" });
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(useVoice.getState().status).toBe("joined");
    expect(f.errors).toEqual([]);
  });

  it("takes a new ticket when the media server could not check the first one", async () => {
    // Right after a Redis outage the SFU answers the join with `gone`: the
    // ticket was not checked, not refused (GEL-36).
    const f = install({
      joinError: (index) => (index === 0 ? "gone" : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    expect(f.ticketCalls()).toBe(2);
    expect(f.mediaSent.filter((frame) => frame.op === "j")).toHaveLength(2);
    expect(useVoice.getState().status).toBe("joined");
    expect(useVoice.getState().lostCall).toBeNull();
    expect(f.errors).toEqual([]);
    expect(f.sent.some((frame) => frame.op === "sig" && frame.t === "l")).toBe(
      false,
    );
  });

  it("gives up on a ticket the media server keeps failing to check", async () => {
    const f = install({ joinError: () => "gone" });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await vi.advanceTimersByTimeAsync(60000);
    expect(f.ticketCalls()).toBe(8);
    expect(f.errors).toHaveLength(1);
    expect(useVoice.getState().status).toBe("idle");
    expect(useVoice.getState().lostCall?.channelId).toBe("voice");
    expect(vi.getTimerCount()).toBe(0);
  });

  it("rolls back local join when the server forbids it", () => {
    const { emitErr, errors } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    expect(
      voiceOf(useVoiceRoster.getState().byServer, "srv", "u-self"),
    ).not.toBeNull();
    emitErr({ op: "err", e: "forbidden", s: "srv", c: "voice" });
    expect(useVoice.getState().status).toBe("idle");
    expect(errors).toHaveLength(1);
    // The sidebar no longer lists me in a channel I was refused.
    expect(voiceOf(useVoiceRoster.getState().byServer, "srv", "u-self")).toBe(
      null,
    );
  });

  it("tracks other participants from sig frames, not chat events", () => {
    const { emitSig } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-bob" });
    emitSig({
      op: "sig",
      t: "p",
      s: "srv",
      c: "voice",
      u: "u-bob",
      k: "a",
    });
    expect(useVoice.getState().participants["u-bob"]).toEqual({ pubs: ["a"] });
    emitSig({ op: "sig", t: "l", s: "srv", c: "voice", u: "u-bob" });
    expect(useVoice.getState().participants["u-bob"]).toBeUndefined();
  });

  it("leave clears local state immediately and closes the peer", async () => {
    const { sent, peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    leaveVoice();
    expect(useVoice.getState().status).toBe("idle");
    expect(peers[0]?.closed).toBe(true);
    expect(sent.at(-1)).toEqual({ op: "sig", t: "l", s: "srv", c: "voice" });
  });

  it("captures voice with echo cancellation on a single channel", async () => {
    const { lastUserMedia, peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    expect(lastUserMedia()).toEqual({
      audio: {
        echoCancellation: true,
        noiseSuppression: true,
        autoGainControl: true,
        channelCount: 1,
        sampleRate: { ideal: 48_000 },
      },
      video: false,
    });
  });

  it("does not leave the seat on a later channel bad_request", () => {
    const { emitErr, emitSig, errors } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    emitErr({ op: "err", e: "bad_request", s: "srv", c: "voice" });
    emitErr({ op: "err", e: "bad_request" });
    expect(useVoice.getState().status).toBe("joined");
    expect(errors).toHaveLength(0);
  });

  // GEL-113: the gateway refuses the join of someone with a timeout.
  it("ends a join the gateway refuses for a timeout, saying so", () => {
    const { emitErr, errors } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    emitErr({ op: "err", e: "timed_out", s: "srv", c: "voice" });
    expect(useVoice.getState().status).toBe("idle");
    expect(errors).toEqual([
      expect.objectContaining({
        code: "timed_out",
        message: "Du hast auf diesem Server eine Auszeit.",
      }),
    ]);
  });

  // GEL-157: and of a new member still in the server's waiting period.
  it("ends a join the gateway refuses for a waiting period, saying so", () => {
    const { emitErr, errors } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    emitErr({ op: "err", e: "waiting_period", s: "srv", c: "voice" });
    expect(useVoice.getState().status).toBe("idle");
    expect(errors).toEqual([
      expect.objectContaining({
        code: "waiting_period",
        message: "Du kannst auf diesem Server bald schreiben.",
      }),
    ]);
  });

  // GEL-162, GEL-205: the refusal is about the status or a seat in the
  // room view, not the call.
  it.each(["voice_status", "voice_seat"])(
    "goes on joining when the gateway refuses a %s",
    (r) => {
      const { emitErr, errors } = install();
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      emitErr({ op: "err", e: "rate_limited", r, s: "srv", c: "voice" });
      emitErr({ op: "err", e: "forbidden", r, s: "srv", c: "voice" });
      expect(useVoice.getState().status).toBe("joined");
      expect(errors).toEqual([]);
    },
  );

  // GEL-158, GEL-160: the channel filled up or the owner asked everyone
  // again while the join was on its way.
  it.each([
    ["channel_full", "Dieser Kanal ist voll."],
    ["rules_not_accepted", "Akzeptiere die Regeln, um mitzumachen."],
  ])("ends a join the gateway refuses with %s, saying so", (r, says) => {
    const { emitErr, errors } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    emitErr({ op: "err", e: "forbidden", r, s: "srv", c: "voice" });
    expect(useVoice.getState().status).toBe("idle");
    expect(errors.map((error) => apiErrorMessage(error as ApiError))).toEqual([
      says,
    ]);
  });

  it("drops users who left while the socket was down", () => {
    const { emitSig, emitReady } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-bob" });
    expect(useVoice.getState().participants["u-bob"]).toBeDefined();
    emitReady();
    expect(useVoice.getState().participants["u-bob"]).toBeUndefined();
    expect(useVoice.getState().participants["u-self"]).toBeDefined();
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-cara" });
    expect(useVoice.getState().participants["u-cara"]).toBeDefined();
    expect(useVoice.getState().participants["u-bob"]).toBeUndefined();
  });

  it("keeps the first start and its microphone when the chat socket is ready mid-join", async () => {
    const ticket = Promise.withResolvers<void>();
    const f = install({
      gateTicket: (index) => (index === 0 ? ticket.promise : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    // The gateway (re)opens while the first start still waits for its ticket.
    f.emitReady();
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    ticket.resolve();
    await until(() => expect(f.peers.at(-1)?.audio).toBeTruthy());
    expect(f.peers).toHaveLength(1);
    expect(f.getUserMediaCalls()).toBe(1);
    expect(useVoice.getState().mic).toBe("live");
  });

  it("captures the microphone on a rebuild that overtook the join before its capture", async () => {
    const start = Promise.withResolvers<void>();
    const f = install({
      holdStart: (index) => (index === 0 ? start.promise : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.peers).toHaveLength(1));
    // The media socket drops while the first connection is still starting.
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(2));
    start.resolve();
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(f.getUserMediaCalls()).toBe(1);
    expect(f.errors).toEqual([]);
  });

  it("leaves an open media peer alone when the chat socket reconnects", async () => {
    const { emitSig, emitReady, peers, mediaSent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() =>
      expect(mediaSent.some((frame) => frame.op === "j")).toBe(true),
    );
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    emitReady();
    expect(peers).toHaveLength(1);
    expect(mediaSent.filter((frame) => frame.op === "j")).toHaveLength(1);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("rebuilds the media peer after the transport closes", async () => {
    const { emitReady, mediaSent, peers, closeMedia } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() =>
      expect(mediaSent.filter((frame) => frame.op === "j")).toHaveLength(1),
    );
    closeMedia();
    await until(() =>
      expect(mediaSent.filter((frame) => frame.op === "j")).toHaveLength(2),
    );
    expect(peers).toHaveLength(2);
    emitReady();
    expect(mediaSent.filter((frame) => frame.op === "j")).toHaveLength(2);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("rejoins on its own after the SFU evicts it and refuses the first reconnect", async () => {
    // A heartbeat eviction closes the socket; the first new socket then meets
    // the pending-socket cap (#286) and closes before its join is answered.
    const { emitReady, mediaSent, closeMedia, errors } = install({
      refuseMedia: (index) => index === 1,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() =>
      expect(mediaSent.filter((frame) => frame.op === "j")).toHaveLength(1),
    );
    closeMedia();
    await until(() =>
      expect(mediaSent.filter((frame) => frame.op === "j")).toHaveLength(3),
    );
    emitReady();
    expect(useVoice.getState().status).toBe("joined");
    expect(errors).toEqual([]);
  });

  it("publishes a microphone allowed while the media connection was rebuilt", async () => {
    const prompt = Promise.withResolvers<void>();
    const f = install({
      gateMedia: (index) => (index === 0 ? prompt.promise : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    // The permission prompt is still open when the media socket drops.
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(2));
    await until(() =>
      expect(
        f.mediaSent.filter((frame) => frame.op === "j").length,
      ).toBeGreaterThanOrEqual(2),
    );
    prompt.resolve();
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(streamStopped(f.streams[0])).toBe(true);
    expect(f.peers[0]?.audio).toBeFalsy();
    expect(f.errors).toEqual([]);
  });

  it("asks the next connection for the microphone when the prompt is answered mid-rebuild", async () => {
    const prompt = Promise.withResolvers<void>();
    let holdSecond: (() => void) | undefined;
    const f = install({
      gateMedia: (index) => (index === 0 ? prompt.promise : undefined),
      holdStart: (index) =>
        index === 1
          ? new Promise<void>((resolve) => {
              holdSecond = resolve;
            })
          : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    f.closeMedia();
    await until(() => expect(holdSecond).toBeDefined());
    // Answered while the next connection is still loading its device.
    prompt.resolve();
    await until(() => expect(streamStopped(f.streams[0])).toBe(true));
    holdSecond!();
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(f.getUserMediaCalls()).toBe(2);
  });

  it("republishes a screen share without waiting for the resumed microphone prompt", async () => {
    const first = Promise.withResolvers<void>();
    const second = Promise.withResolvers<void>();
    let holdSecond: (() => void) | undefined;
    const f = install({
      gateMedia: (index) =>
        index === 0 ? first.promise : index === 1 ? second.promise : undefined,
      holdStart: (index) =>
        index === 1
          ? new Promise<void>((resolve) => {
              holdSecond = resolve;
            })
          : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    await until(() => expect(f.peers[0]?.started).toBe(true));
    toggleShare();
    await until(() =>
      expect(
        f.peers[0]?.publicationInputs.some((input) => input.kind === "s"),
      ).toBe(true),
    );
    f.closeMedia();
    await until(() => expect(holdSecond).toBeDefined());
    first.resolve();
    await until(() => expect(streamStopped(f.streams[0])).toBe(true));
    holdSecond!();
    // The new prompt stays open; the share goes out on the rebuilt connection.
    await until(() => expect(f.getUserMediaCalls()).toBe(2));
    await until(() =>
      expect(
        f.peers[1]?.publicationInputs.some((input) => input.kind === "s"),
      ).toBe(true),
    );
    expect(f.peers[1]?.audio).toBeFalsy();
    second.resolve();
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(f.errors).toEqual([]);
  });

  it("a second rebuild overtakes the resumed capture", async () => {
    const first = Promise.withResolvers<void>();
    const second = Promise.withResolvers<void>();
    const f = install({
      gateMedia: (index) =>
        index === 0 ? first.promise : index === 1 ? second.promise : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(2));
    await until(() =>
      expect(f.mediaSent.filter((frame) => frame.op === "j")).toHaveLength(2),
    );
    first.resolve();
    // The resumed capture for the rebuilt connection asks again ...
    await until(() => expect(f.getUserMediaCalls()).toBe(2));
    // ... and is overtaken by the next rebuild while its prompt is open.
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(3));
    await until(() =>
      expect(f.mediaSent.filter((frame) => frame.op === "j")).toHaveLength(3),
    );
    second.resolve();
    await until(() => expect(f.peers[2]?.audio).toBeTruthy());
    expect(f.getUserMediaCalls()).toBe(3);
    expect(f.peers[1]?.audio).toBeFalsy();
    expect(f.errors).toEqual([]);
  });

  it("resumes the microphone when a rebuild overtakes the resumed capture's publish", async () => {
    const prompt = Promise.withResolvers<void>();
    const produce = Promise.withResolvers<void>();
    let produceGated = false;
    const f = install({
      gateMedia: (index) => (index === 0 ? prompt.promise : undefined),
      gateProduce: (kind) => {
        if (kind !== "a" || produceGated) return undefined;
        produceGated = true;
        return produce.promise;
      },
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(2));
    await until(() =>
      expect(f.mediaSent.filter((frame) => frame.op === "j")).toHaveLength(2),
    );
    prompt.resolve();
    // The resumed capture is granted and its publish is in flight ...
    await until(() => expect(produceGated).toBe(true));
    // ... when the media server sends the seat into another rebuild while
    // the socket is still open.
    f.emitMedia({ op: "err", e: "unavailable" });
    produce.resolve();
    await until(() => expect(f.peers[2]?.audio).toBeTruthy());
    expect(f.peers[1]?.audio).toBeFalsy();
    expect(f.errors).toEqual([]);
  });

  it("leaves the resumed capture to the next rebuild when the socket closes during its publish", async () => {
    const prompt = Promise.withResolvers<void>();
    const produce = Promise.withResolvers<void>();
    let produceGated = false;
    const f = install({
      gateMedia: (index) => (index === 0 ? prompt.promise : undefined),
      gateProduce: (kind) => {
        if (kind !== "a" || produceGated) return undefined;
        produceGated = true;
        return produce.promise;
      },
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    f.closeMedia();
    await until(() =>
      expect(f.mediaSent.filter((frame) => frame.op === "j")).toHaveLength(2),
    );
    prompt.resolve();
    await until(() => expect(produceGated).toBe(true));
    // The socket drops between the answer and the publish; its rebuild has
    // not started yet.
    f.closeMedia();
    produce.resolve();
    await until(() => expect(f.peers[2]?.audio).toBeTruthy());
    expect(f.getUserMediaCalls()).toBe(3);
    expect(f.errors).toEqual([]);
  });

  it("does not capture for a connection whose socket already closed", async () => {
    const prompt = Promise.withResolvers<void>();
    const f = install({
      gateMedia: (index) => (index === 0 ? prompt.promise : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    f.closeMedia();
    await until(() => expect(f.peers[1]?.started).toBe(true));
    // The rebuilt connection loses its socket too; the prompt is answered
    // before the next rebuild starts.
    f.closeMedia();
    prompt.resolve();
    await until(() => expect(f.peers[2]?.audio).toBeTruthy());
    expect(f.getUserMediaCalls()).toBe(2);
    expect(f.errors).toEqual([]);
  });

  it("reports a failed resumed capture once, as a call without a microphone", async () => {
    const prompt = Promise.withResolvers<void>();
    let holdSecond: (() => void) | undefined;
    vi.spyOn(console, "warn");
    const f = install({
      gateMedia: (index) => (index === 0 ? prompt.promise : undefined),
      mediaError: (index) =>
        index === 1
          ? Object.assign(new Error("Could not start audio source"), {
              name: "NotReadableError",
            })
          : undefined,
      holdStart: (index) =>
        index === 1
          ? new Promise<void>((resolve) => {
              holdSecond = resolve;
            })
          : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    f.closeMedia();
    await until(() => expect(holdSecond).toBeDefined());
    prompt.resolve();
    await until(() => expect(streamStopped(f.streams[0])).toBe(true));
    holdSecond!();
    await until(() => expect(f.errors).toHaveLength(1));
    expect(messages(f.errors)).toEqual([
      "Das Mikrofon ist gerade nicht verfügbar, du hörst nur zu.",
    ]);
    expect(useAudioProcessing.getState().message).toBe(
      "Mikrofon startet nicht, du hörst nur zu",
    );
    expect(loggedDetails("microphone")).toEqual([
      "NotReadableError: Could not start audio source",
    ]);
    // The next rebuild does not ask again.
    f.closeMedia();
    await until(() =>
      expect(f.mediaSent.filter((frame) => frame.op === "j")).toHaveLength(3),
    );
    await until(() => expect(f.peers[2]?.started).toBe(true));
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(2);
    expect(f.errors).toHaveLength(1);
  });

  it("does not carry a pending microphone resume into the next join", async () => {
    const prompt = Promise.withResolvers<void>();
    const f = install({
      gateMedia: (index) => (index === 0 ? prompt.promise : undefined),
      holdStart: (index) =>
        index === 1 ? new Promise<void>(() => {}) : undefined,
      mediaError: (index) =>
        index === 1
          ? Object.assign(new Error("Permission denied"), {
              name: "NotAllowedError",
            })
          : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(2));
    // Answered while the rebuilt connection is still loading: the resume
    // waits for it ...
    prompt.resolve();
    await until(() => expect(streamStopped(f.streams[0])).toBe(true));
    // ... but the user joins another channel and refuses the microphone.
    joinVoice({ serverId: "srv", channelId: "other", channelName: "Other" });
    await until(() => expect(f.errors).toHaveLength(1));
    expect(f.getUserMediaCalls()).toBe(2);
    // A rebuild of that join does not ask on behalf of the earlier one.
    f.closeMedia();
    await until(() => expect(f.peers[3]?.started).toBe(true));
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(2);
    expect(f.errors).toHaveLength(1);
  });

  it("does not ask again for a microphone refused while the connection was rebuilt", async () => {
    const prompt = Promise.withResolvers<void>();
    const f = install({
      gateMedia: (index) => (index === 0 ? prompt.promise : undefined),
      mediaError: (index) =>
        index === 0
          ? Object.assign(new Error("Permission denied"), {
              name: "NotAllowedError",
            })
          : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(2));
    await until(() =>
      expect(f.mediaSent.filter((frame) => frame.op === "j")).toHaveLength(2),
    );
    prompt.resolve();
    await until(() => expect(f.errors).toHaveLength(1));
    expect(messages(f.errors)).toEqual([
      "Mikrofonzugriff nicht erlaubt, du hörst nur zu.",
    ]);
    // A later rebuild does not ask either.
    f.closeMedia();
    await until(() => expect(f.peers).toHaveLength(3));
    await until(() =>
      expect(f.mediaSent.filter((frame) => frame.op === "j")).toHaveLength(3),
    );
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(1);
    expect(f.peers[1]?.audio).toBeFalsy();
    expect(f.peers[2]?.audio).toBeFalsy();
    expect(f.errors).toHaveLength(1);
  });

  it("leaves a prompt from an earlier join to the new join's own capture", async () => {
    const first = Promise.withResolvers<void>();
    const second = Promise.withResolvers<void>();
    const f = install({
      gateMedia: (index) =>
        index === 0 ? first.promise : index === 1 ? second.promise : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    joinVoice({ serverId: "srv", channelId: "other", channelName: "Other" });
    await until(() => expect(f.getUserMediaCalls()).toBe(2));
    first.resolve();
    await until(() => expect(streamStopped(f.streams[0])).toBe(true));
    second.resolve();
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(2);
    expect(f.errors).toEqual([]);
    expect(useVoice.getState().channelId).toBe("other");
  });

  it("re-announces active tracks after the gateway join is confirmed", async () => {
    const { sent, peers, emitReady, emitSig, emitErr, getDisplayMediaCalls } =
      install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    toggleShare();
    await until(() =>
      expect(
        sent.some(
          (frame) => frame.op === "sig" && frame.t === "p" && frame.k === "s",
        ),
      ).toBe(true),
    );
    emitSig({ op: "sig", t: "p", s: "srv", c: "voice", u: "u-self", k: "s" });
    const displays = getDisplayMediaCalls();
    emitReady();
    const afterReady = sent.length;
    expect(sent.at(-1)).toEqual({ op: "sig", t: "j", s: "srv", c: "voice" });
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    expect(sent.slice(afterReady)).toEqual([
      { op: "sig", t: "p", s: "srv", c: "voice", k: "a" },
      { op: "sig", t: "p", s: "srv", c: "voice", k: "s" },
    ]);
    expect(getDisplayMediaCalls()).toBe(displays);
    expect(useVoice.getState().sharing).toBe(true);
    // go_live was taken away meanwhile: the Live ends, the seat stays.
    emitErr({ op: "err", e: "forbidden", s: "srv", c: "voice" });
    expect(useVoice.getState().sharing).toBe(false);
    expect(useVoice.getState().status).toBe("joined");
    expect(getDisplayMediaCalls()).toBe(displays);
  });

  it("unpublishes announced tracks when the media attempt is unavailable", async () => {
    const { emitMedia, peers, sent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    await until(() =>
      expect(
        sent.some(
          (frame) => frame.op === "sig" && frame.t === "p" && frame.k === "a",
        ),
      ).toBe(true),
    );
    toggleShare();
    await until(() =>
      expect(
        sent.some(
          (frame) => frame.op === "sig" && frame.t === "p" && frame.k === "s",
        ),
      ).toBe(true),
    );
    expect(useVoice.getState().sharing).toBe(true);
    const before = sent.length;
    emitMedia({ op: "err", e: "unavailable" });
    expect(useVoice.getState().status).toBe("joined");
    expect(useVoice.getState().camera).toBe(false);
    expect(useVoice.getState().sharing).toBe(false);
    expect(useVoice.getState().localScreen).toBeNull();
    expect(sent.slice(before).filter((frame) => frame.op === "sig")).toEqual([
      { op: "sig", t: "u", s: "srv", c: "voice", k: "a" },
      { op: "sig", t: "u", s: "srv", c: "voice", k: "s" },
    ]);
    expect(sent.some((frame) => frame.op === "sig" && frame.t === "l")).toBe(
      false,
    );
  });

  it("keeps a Live when an unscoped publication denial arrives", async () => {
    const { emitMedia, errors, mediaSent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() =>
      expect(mediaSent.some((frame) => frame.op === "j")).toBe(true),
    );
    toggleShare();
    expect(useVoice.getState().sharing).toBe(true);
    emitMedia({ op: "err", e: "forbidden" });
    expect(useVoice.getState().status).toBe("joined");
    expect(useVoice.getState().sharing).toBe(true);
    expect(errors.map((error) => (error as Error).message)).toContain(
      "Dafür fehlt dir das Recht.",
    );
  });

  it("toggles mute immediately, then sends the sync frame", async () => {
    const { sent, peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    const before = sent.length;
    toggleMute();
    expect(useVoice.getState().muted).toBe(true);
    expect(useVoice.getState().deafened).toBe(false);
    expect(peers[0]?.audio?.enabled).toBe(false);
    expect(
      voiceOf(useVoiceRoster.getState().byServer, "srv", "u-self")?.muted,
    ).toBe(true);
    expect(sent.slice(before)).toEqual([
      { op: "sig", t: "m", s: "srv", c: "voice", on: true },
    ]);
  });

  it("opens the microphone only while the push-to-talk key is held", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const page = new EventTarget();
    vi.stubGlobal("window", page);
    vi.stubGlobal(
      "document",
      Object.assign(new EventTarget(), {
        visibilityState: "visible",
      }),
    );
    const key = (type: string) =>
      page.dispatchEvent(Object.assign(new Event(type), { code: "F13" }));
    try {
      useMediaSettings.getState().patch({
        voiceInput: "ptt",
        shortcuts: { pushToTalk: { key: "F13", label: "" } },
        pttReleaseDelay: 100,
      });
      const { sent, peers } = install();
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      await until(() => expect(peers[0]?.audio).toBeTruthy());
      expect(peers[0]?.audio?.enabled).toBe(false);
      // The call bar tells a held-back microphone from a broken one.
      expect(useVoice.getState().mic).toBe("ptt-idle");
      const before = sent.length;
      // Its cues: on an open microphone, and at the release itself.
      const cues: [string, boolean | undefined][] = [];
      vi.spyOn(callSounds, "playCallSound").mockImplementation((cue) => {
        cues.push([cue, peers[0]?.audio?.enabled]);
      });
      key("keydown");
      key("keydown");
      expect(peers[0]?.audio?.enabled).toBe(true);
      expect(useVoice.getState().mic).toBe("live");
      key("keyup");
      expect(cues).toEqual([
        ["pttOn", true],
        ["pttOff", true],
      ]);
      // The release delay keeps the end of a word.
      expect(peers[0]?.audio?.enabled).toBe(true);
      vi.advanceTimersByTime(100);
      expect(peers[0]?.audio?.enabled).toBe(false);
      // Mute wins over the key.
      toggleMute();
      key("keydown");
      expect(peers[0]?.audio?.enabled).toBe(false);
      key("keyup");
      toggleMute();
      expect(cues.slice(2).map(([cue]) => cue)).toEqual([
        "muteSelf",
        "unmuteSelf",
      ]);
      // The key is the user's alone: no mute flag for the others.
      expect(sent.slice(before)).toEqual([
        { op: "sig", t: "m", s: "srv", c: "voice", on: true },
        { op: "sig", t: "m", s: "srv", c: "voice", on: false },
      ]);
      // A running microphone test keeps the key closed and silent.
      const heard = cues.length;
      const endTest = muteForMicrophoneTest();
      key("keydown");
      expect(peers[0]?.audio?.enabled).toBe(false);
      key("keyup");
      endTest();
      expect(cues).toHaveLength(heard);
      // Back to voice activity: the microphone sends again.
      useMediaSettings.getState().patch({ voiceInput: "activity" });
      expect(peers[0]?.audio?.enabled).toBe(true);
      expect(useVoice.getState().mic).toBe("live");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("deafens immediately and mutes the session without waiting", async () => {
    const { sent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    const before = sent.length;
    toggleDeafen();
    expect(useVoice.getState().deafened).toBe(true);
    expect(useVoice.getState().muted).toBe(true);
    expect(sent.slice(before)).toEqual([
      { op: "sig", t: "m", s: "srv", c: "voice", on: true },
      { op: "sig", t: "d", s: "srv", c: "voice", on: true },
    ]);
    toggleDeafen();
    expect(useVoice.getState().deafened).toBe(false);
    expect(useVoice.getState().muted).toBe(false);
  });

  it.each([
    { serverId: "srv", channelId: "other" },
    { serverId: "other-server", channelId: "voice" },
  ])(
    "preserves deliberate mute when switching to $serverId/$channelId",
    async (target) => {
      const f = install();
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      await until(() => expect(f.peers[0]?.audio).toBeTruthy());
      toggleMute();
      const before = f.sent.length;
      joinVoice({ ...target, channelName: "New room" });
      expect(useVoice.getState().muted).toBe(true);
      expect(useVoice.getState().deafened).toBe(false);
      expect(f.sent.slice(before)).toEqual([
        { op: "sig", t: "l", s: "srv", c: "voice" },
        { op: "sig", t: "j", s: target.serverId, c: target.channelId },
        {
          op: "sig",
          t: "m",
          s: target.serverId,
          c: target.channelId,
          on: true,
        },
      ]);
      expect(
        voiceOf(useVoiceRoster.getState().byServer, target.serverId, "u-self")
          ?.muted,
      ).toBe(true);
      await until(() => expect(f.peers[1]?.audio).toBeTruthy());
      expect(f.peers[0]?.closed).toBe(true);
      expect(f.peers[1].audioEnabledWhenAdded).toEqual([false]);
      expect(f.peers[1]?.audio?.enabled).toBe(false);
    },
  );

  it.each([false, true])(
    "restores the pre-deafen mute choice (%s) after an explicit switch",
    async (initiallyMuted) => {
      const f = install();
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      await until(() => expect(f.peers[0]?.audio).toBeTruthy());
      if (initiallyMuted) toggleMute();
      toggleDeafen();
      const before = f.sent.length;
      joinVoice({ serverId: "srv", channelId: "other", channelName: "Other" });
      expect(useVoice.getState()).toMatchObject({
        muted: true,
        deafened: true,
      });
      expect(f.sent.slice(before)).toEqual([
        { op: "sig", t: "l", s: "srv", c: "voice" },
        { op: "sig", t: "j", s: "srv", c: "other" },
        { op: "sig", t: "m", s: "srv", c: "other", on: true },
        { op: "sig", t: "d", s: "srv", c: "other", on: true },
      ]);
      await until(() => expect(f.peers[1]?.audio).toBeTruthy());
      expect(f.peers[1].audioEnabledWhenAdded).toEqual([false]);
      const beforeHearing = f.sent.length;
      toggleDeafen();
      expect(useVoice.getState()).toMatchObject({
        muted: initiallyMuted,
        deafened: false,
      });
      expect(f.peers[1]?.audio?.enabled).toBe(!initiallyMuted);
      expect(f.sent.slice(beforeHearing)).toEqual([
        ...(initiallyMuted
          ? []
          : [{ op: "sig", t: "m", s: "srv", c: "other", on: false }]),
        { op: "sig", t: "d", s: "srv", c: "other", on: false },
      ]);
    },
  );

  it("resynchronizes preserved flags on gateway reconnect", () => {
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    toggleMute();
    toggleDeafen();
    joinVoice({ serverId: "srv", channelId: "other", channelName: "Other" });
    const before = f.sent.length;
    f.emitReady();
    expect(f.sent.slice(before)).toEqual([
      { op: "sig", t: "j", s: "srv", c: "other" },
      { op: "sig", t: "m", s: "srv", c: "other", on: true },
      { op: "sig", t: "d", s: "srv", c: "other", on: true },
    ]);
    toggleDeafen();
    expect(useVoice.getState()).toMatchObject({ muted: true, deafened: false });
  });

  it("explicit unmute while deafened clears the old mute memory", () => {
    install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    toggleMute();
    toggleDeafen();
    joinVoice({ serverId: "srv", channelId: "other", channelName: "Other" });
    toggleMute();
    expect(useVoice.getState()).toMatchObject({
      muted: false,
      deafened: false,
    });
    toggleDeafen();
    toggleDeafen();
    expect(useVoice.getState()).toMatchObject({
      muted: false,
      deafened: false,
    });
  });

  it("starts the next call after leave as the last one left off", () => {
    const { sent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    toggleMute();
    toggleDeafen();
    leaveVoice();
    expect(useMediaSettings.getState()).toMatchObject({
      joinMuted: true,
      joinDeafened: true,
    });
    const before = sent.length;
    joinVoice({ serverId: "srv", channelId: "other", channelName: "Other" });
    expect(useVoice.getState()).toMatchObject({ muted: true, deafened: true });
    // The others see the flags from the seat on, in socket order.
    expect(sent.slice(before)).toEqual([
      { op: "sig", t: "j", s: "srv", c: "other" },
      { op: "sig", t: "m", s: "srv", c: "other", on: true },
      { op: "sig", t: "d", s: "srv", c: "other", on: true },
    ]);
    expect(
      voiceOf(useVoiceRoster.getState().byServer, "srv", "u-self"),
    ).toMatchObject({ muted: true, deafened: true });
    // The mute choice under deafen came along too.
    toggleDeafen();
    expect(useVoice.getState()).toMatchObject({ muted: true, deafened: false });
    toggleMute();
    leaveVoice();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    expect(useVoice.getState()).toMatchObject({
      muted: false,
      deafened: false,
    });
  });

  it("sets the next call's microphone and headset from outside a call", () => {
    const { sent } = install();
    toggleDeafen();
    expect(useMediaSettings.getState()).toMatchObject({
      joinMuted: false,
      joinDeafened: true,
    });
    // Opening the microphone while deafened turns the headset on, as in a call.
    toggleMute();
    expect(useMediaSettings.getState()).toMatchObject({
      joinMuted: false,
      joinDeafened: false,
    });
    toggleMute();
    toggleDeafen();
    toggleDeafen();
    expect(useMediaSettings.getState()).toMatchObject({
      joinMuted: true,
      joinDeafened: false,
    });
    // Nothing to tell the server, and no call started.
    expect(sent).toEqual([]);
    expect(useVoice.getState().status).not.toBe("joined");
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    expect(useVoice.getState()).toMatchObject({ muted: true, deafened: false });
    expect(sent).toEqual([
      { op: "sig", t: "j", s: "srv", c: "voice" },
      { op: "sig", t: "m", s: "srv", c: "voice", on: true },
    ]);
  });

  it("joins muted to watch and keeps that for the next join", () => {
    const { sent } = install();
    joinVoice({
      serverId: "srv",
      channelId: "voice",
      channelName: "Lounge",
      watch: ["peer"],
      muted: true,
    });
    expect(useVoice.getState()).toMatchObject({
      muted: true,
      deafened: false,
      camera: false,
    });
    expect(sent).toEqual([
      { op: "sig", t: "j", s: "srv", c: "voice" },
      { op: "sig", t: "m", s: "srv", c: "voice", on: true },
    ]);
    leaveVoice();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    expect(useVoice.getState().muted).toBe(true);
  });

  it("disposes late old-room capture and keeps new-room capture muted", async () => {
    const gate = Promise.withResolvers<void>();
    const f = install({
      gateMedia: (index) => (index === 0 ? gate.promise : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.getUserMediaCalls()).toBe(1));
    toggleMute();
    joinVoice({ serverId: "srv", channelId: "other", channelName: "Other" });
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(f.peers[1].audioEnabledWhenAdded).toEqual([false]);
    gate.resolve();
    await until(() => expect(streamStopped(f.streams[0])).toBe(true));
    expect(f.getUserMediaCalls()).toBe(2);
    expect(useVoice.getState()).toMatchObject({
      channelId: "other",
      muted: true,
    });
  });

  it("tells a listener without a microphone in German, not the browser's words", async () => {
    const { peers, errors } = install({
      mediaError: () =>
        Object.assign(new Error("Requested device not found"), {
          name: "NotFoundError",
        }),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(errors).toHaveLength(1));
    expect(messages(errors)).toEqual([
      "Kein Mikrofon gefunden, du hörst nur zu.",
    ]);
    expect(peers).toHaveLength(1);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("keeps the call's microphone and says the switch failed when the new one is missing", async () => {
    const { peers, errors } = install({
      mediaError: (index) =>
        index === 1
          ? Object.assign(new Error("Requested device not found"), {
              name: "NotFoundError",
            })
          : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    const sending = peers[0]!.audio;
    useMediaSettings.getState().patch({ audioInputId: "missing-mic" });
    await until(() => expect(errors).toHaveLength(1));
    expect(messages(errors)).toEqual([
      "Kein Mikrofon gefunden, der Wechsel hat nicht geklappt.",
    ]);
    expect(peers[0]!.audio).toBe(sending);
  });

  it("says so when the camera is missing or busy, and nothing after a refusal", async () => {
    let failure = Object.assign(new Error("no camera"), {
      name: "NotFoundError",
    });
    const { peers, errors } = install({
      mediaError: (_call, constraints) =>
        constraints.video ? failure : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    const attempt = async () => {
      toggleCamera();
      expect(useVoice.getState().camera).toBe(true);
      await until(() => expect(useVoice.getState().camera).toBe(false));
    };
    await attempt();
    expect(errors.map((error) => (error as Error).message)).toEqual([
      "Die Kamera ist nicht verfügbar.",
    ]);
    // What a browser throws for a camera another app holds.
    failure = Object.assign(new Error("Could not start video source"), {
      name: "NotReadableError",
    });
    await attempt();
    expect(errors).toHaveLength(2);
    // The user said no, or closed the prompt.
    failure = Object.assign(new Error("denied"), { name: "NotAllowedError" });
    await attempt();
    expect(errors).toHaveLength(2);
    expect(useVoice.getState().localCamera).toBeNull();
  });

  it("says so when a Live cannot be captured, and nothing after a cancel", async () => {
    let failure: Error = new DOMException(
      "Could not start video source",
      "NotReadableError",
    );
    vi.spyOn(console, "warn");
    const env = install({ displayError: () => failure });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers[0]?.audio).toBeTruthy());
    const share = async () => {
      toggleShare();
      expect(useVoice.getState().sharing).toBe(true);
      await until(() => expect(useVoice.getState().sharing).toBe(false));
    };
    await share();
    expect(messages(env.errors)).toEqual([CAPTURE_FAILED]);
    expect(loggedDetails("capture")).toEqual([
      "NotReadableError: Could not start video source",
    ]);
    // What a capture that broke down for another reason is rejected with.
    failure = new DOMException("Error starting screen capture", "AbortError");
    await share();
    expect(messages(env.errors)).toEqual([CAPTURE_FAILED, CAPTURE_FAILED]);
    // The user closed the picker: his own answer.
    failure = new DOMException("Permission denied", "NotAllowedError");
    await share();
    expect(env.errors).toHaveLength(2);
    expect(useVoice.getState().localScreen).toBeNull();
    expect(
      env.mediaSent.some((frame) => frame.op === "produce" && frame.k !== "a"),
    ).toBe(false);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("says nothing about a capture that failed after the share was called off", async () => {
    const picker = Promise.withResolvers<void>();
    const env = install({
      gateDisplay: () => picker.promise,
      displayError: () =>
        new DOMException("Could not start video source", "NotReadableError"),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers[0]?.audio).toBeTruthy());
    toggleShare();
    await Promise.resolve();
    toggleShare();
    expect(useVoice.getState().sharing).toBe(false);
    picker.resolve();
    await vi.advanceTimersByTimeAsync(0);
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(env.errors).toHaveLength(0);
    expect(useVoice.getState().sharing).toBe(false);
  });

  it("shows a local camera preview before any publication", async () => {
    const publication = Promise.withResolvers<void>();
    const { sent, mediaSent, peers } = install({
      holdPublish: publication.promise,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    toggleCamera();
    expect(useVoice.getState().camera).toBe(true);
    expect(useVoice.getState().localCamera).toBeNull();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    expect(
      sent.filter((frame) => frame.op === "sig" && frame.t === "p"),
    ).toEqual(
      expect.arrayContaining([
        { op: "sig", t: "p", s: "srv", c: "voice", k: "a" },
      ]),
    );
    expect(
      mediaSent.some((frame) => frame.op === "produce" && frame.k === "v"),
    ).toBe(false);
    publication.resolve();

    await until(() =>
      expect(
        mediaSent.some((frame) => frame.op === "produce" && frame.k === "v"),
      ).toBe(true),
    );
  });

  it("publishes a screen share once it is captured", async () => {
    const publication = Promise.withResolvers<void>();
    const { mediaSent, peers } = install({
      holdPublish: publication.promise,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    toggleShare();
    expect(useVoice.getState().sharing).toBe(true);
    await until(() => expect(useVoice.getState().localScreen).toBeTruthy());
    expect(
      mediaSent.some((frame) => frame.op === "produce" && frame.k === "s"),
    ).toBe(false);
    publication.resolve();

    await until(() =>
      expect(
        mediaSent.some((frame) => frame.op === "produce" && frame.k === "s"),
      ).toBe(true),
    );
    const videoSenders = peers[0]?.senderRows.filter(
      (sender) => sender.track?.kind === "video",
    );
    const audioSenders = peers[0]?.senderRows.filter(
      (sender) => sender.track && sender.track.kind !== "video",
    );
    expect(videoSenders).toHaveLength(1);
    expect(audioSenders).toHaveLength(1);
  });

  it("ends a Live the server refuses and says why", async () => {
    const { emitErr, emitSig, errors, peers, sent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    toggleShare();
    await until(() =>
      expect(
        sent.some(
          (frame) => frame.op === "sig" && frame.t === "p" && frame.k === "s",
        ),
      ).toBe(true),
    );
    const stream = useVoice.getState().localScreen;
    expect(stream).toBeTruthy();
    // Without go_live the gateway answers the screen and its sound alike.
    emitErr({ op: "err", e: "forbidden", s: "srv", c: "voice" });
    emitErr({ op: "err", e: "forbidden", s: "srv", c: "voice" });
    expect(useVoice.getState().sharing).toBe(false);
    expect(useVoice.getState().localScreen).toBeNull();
    expect(streamStopped(stream)).toBe(true);
    expect(sent).toContainEqual({
      op: "sig",
      t: "u",
      s: "srv",
      c: "voice",
      k: "s",
    });
    expect(messages(errors)).toEqual([
      "Auf diesem Server darfst du nicht live gehen.",
    ]);
    // The seat stays.
    expect(useVoice.getState().status).toBe("joined");
  });

  it("keeps a Live the server has accepted when a later refusal comes", async () => {
    const { emitErr, emitSig, errors, peers, sent } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    toggleShare();
    await until(() =>
      expect(
        sent.some(
          (frame) => frame.op === "sig" && frame.t === "p" && frame.k === "s",
        ),
      ).toBe(true),
    );
    emitSig({ op: "sig", t: "p", s: "srv", c: "voice", u: "u-self", k: "s" });
    emitErr({ op: "err", e: "forbidden", s: "srv", c: "voice" });
    expect(useVoice.getState().sharing).toBe(true);
    expect(messages(errors)).not.toContain(
      "Auf diesem Server darfst du nicht live gehen.",
    );
  });

  it("stops camera locally first, then unpubs", async () => {
    const { sent, peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    const before = sent.length;
    toggleCamera();
    expect(useVoice.getState().camera).toBe(false);
    expect(useVoice.getState().localCamera).toBeNull();
    expect(sent.slice(before)).toEqual([
      { op: "sig", t: "u", s: "srv", c: "voice", k: "v" },
    ]);
  });

  it("ignores camera and share while not in a channel", () => {
    install();
    toggleCamera();
    toggleShare();
    expect(useVoice.getState().camera).toBe(false);
    expect(useVoice.getState().sharing).toBe(false);
  });

  it("gives a capture back when its source ended before it could start", async () => {
    // "Stop sharing" while the stream profile is still being applied: the
    // picker has answered, and the track's only "ended" event is already gone.
    const ended = (id: string) => {
      const stream = fakeVideoStream(id, true);
      const video = stream.getVideoTracks()[0]!;
      video.applyConstraints = async () => {
        video.dispatchEvent(new Event("ended"));
        throw new DOMException("Track ended", "InvalidStateError");
      };
      return stream;
    };
    const captures = [ended("ended-share")];
    // A camera that is unplugged while its prompt is open.
    const camera = fakeVideoStream("ended-cam");
    camera.getVideoTracks()[0]!.stop();
    const env = install({
      displayStreamFor: (index) => captures[index]!,
      mediaStreamFor: (index, constraints) =>
        constraints.video ? camera : fakeStream(`mic-${index}`),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    await until(() => expect(env.peers[0]?.audio).toBeTruthy());

    toggleShare();
    await until(() => expect(useVoice.getState().sharing).toBe(false));
    expect(useVoice.getState().localScreen).toBeNull();
    expect(useVoice.getState().participants["u-self"]?.pubs).not.toContain("s");
    expect(streamStopped(captures[0])).toBe(true);

    toggleCamera();
    await until(() => expect(useVoice.getState().camera).toBe(false));
    expect(useVoice.getState().localCamera).toBeNull();
    expect(useVoice.getState().participants["u-self"]?.pubs).not.toContain("v");

    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(
      env.mediaSent.some((frame) => frame.op === "produce" && frame.k !== "a"),
    ).toBe(false);
    expect(env.errors).toHaveLength(0);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("captures camera and share once when both start while the seat is still connecting", async () => {
    const ticket = Promise.withResolvers<void>();
    const prompt = Promise.withResolvers<void>();
    const picker = Promise.withResolvers<void>();
    const env = install({
      gateTicket: () => ticket.promise,
      gateMedia: (_index, constraints) =>
        constraints.video ? prompt.promise : undefined,
      gateDisplay: () => picker.promise,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    toggleCamera();
    toggleShare();
    ticket.resolve();
    await until(() => expect(env.peers[0]?.audio).toBeTruthy());
    await vi.advanceTimersByTimeAsync(0);
    // Camera and microphone; the share picker only once.
    expect(env.getUserMediaCalls()).toBe(2);
    expect(env.getDisplayMediaCalls()).toBe(1);

    prompt.resolve();
    picker.resolve();
    await until(() => {
      expect(env.peers[0]!.sender("v")?.track).toBeTruthy();
      expect(env.peers[0]!.sender("s")?.track).toBeTruthy();
    });
    expect(streamStopped(useVoice.getState().localCamera)).toBe(false);
    expect(
      trackStopped(useVoice.getState().localScreen?.getVideoTracks()[0]),
    ).toBe(false);
    expect(env.getUserMediaCalls()).toBe(2);
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(env.errors).toHaveLength(0);
  });

  it("does not reopen a picker cancelled while the seat finished connecting", async () => {
    const ticket = Promise.withResolvers<void>();
    const picker = Promise.withResolvers<void>();
    const publish = Promise.withResolvers<void>();
    const env = install({
      gateTicket: () => ticket.promise,
      gateDisplay: () => picker.promise,
      displayError: () =>
        new DOMException("Freigabe abgebrochen", "NotAllowedError"),
      holdPublish: publish.promise,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    toggleCamera();
    toggleShare();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    ticket.resolve();
    // The connect is past its last look at the buttons: the camera publishes.
    await until(() =>
      expect(
        env.peers[0]?.publicationInputs.some((input) => input.kind === "v"),
      ).toBe(true),
    );
    picker.resolve();
    await until(() => expect(useVoice.getState().sharing).toBe(false));

    publish.resolve();
    await until(() => expect(env.peers[0]!.sender("v")?.track).toBeTruthy());
    await vi.advanceTimersByTimeAsync(0);
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(useVoice.getState().sharing).toBe(false);
    expect(useVoice.getState().localScreen).toBeNull();
    expect(env.errors).toHaveLength(0);
  });

  it.each([
    ["camera", "v"],
    ["Live", "s"],
  ] as const)(
    "publishes a %s captured while the seat's connection is still starting",
    async (_name, kind) => {
      const start = Promise.withResolvers<void>();
      const capture = Promise.withResolvers<void>();
      const env = install({
        holdStart: () => start.promise,
        gateMedia: (_index, constraints) =>
          constraints.video ? capture.promise : undefined,
        gateDisplay: () => capture.promise,
      });
      const local = () => {
        const state = useVoice.getState();
        return kind === "v" ? state.localCamera : state.localScreen;
      };
      const on = () => {
        const state = useVoice.getState();
        return kind === "v" ? state.camera : state.sharing;
      };
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
      (kind === "v" ? toggleCamera : toggleShare)();
      // The seat has its connection, whose device has not loaded yet.
      await until(() => expect(env.peers).toHaveLength(1));
      expect(env.peers[0]!.started).toBe(false);
      capture.resolve();
      await until(() => expect(local()).toBeTruthy());
      await vi.advanceTimersByTimeAsync(0);
      // Nothing was asked of that connection, and nothing was given up.
      expect(env.peers[0]!.publicationInputs).toEqual([]);
      expect(on()).toBe(true);
      expect(env.errors).toHaveLength(0);

      start.resolve();
      await until(() => expect(env.peers[0]!.sender(kind)?.track).toBeTruthy());
      const stream = local()!;
      expect(env.peers[0]!.sender(kind)?.track).toBe(
        stream.getVideoTracks()[0],
      );
      expect(trackStopped(stream.getVideoTracks()[0])).toBe(false);
      expect(on()).toBe(true);
      expect(useVoice.getState().participants["u-self"]?.pubs).toContain(kind);
      expect(env.getDisplayMediaCalls()).toBe(kind === "v" ? 0 : 1);
      // The camera once, and the microphone.
      expect(env.getUserMediaCalls()).toBe(kind === "v" ? 2 : 1);
      expect(env.errors).toHaveLength(0);
    },
  );

  it("applies the selected Opus bitrate on the sender encodings", async () => {
    useMediaSettings.getState().patch({ quality: "high", economyMode: true });
    const { peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.senderRows.length).toBeGreaterThan(0));
    await until(() =>
      expect(
        peers[0]?.senderRows[0]?.getParameters?.().encodings[0]?.maxBitrate,
      ).toBe(128_000),
    );
    expect(peers[0]?.senderRows[0]?.getParameters?.().transactionId).toBe(
      "tx-1",
    );
  });

  it("captures with AEC off when the user turned it off", async () => {
    useMediaSettings.getState().patch({ echoCancellation: false });
    const { lastUserMedia, peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers.length).toBe(1));
    expect(lastUserMedia()).toEqual({
      audio: {
        echoCancellation: false,
        noiseSuppression: true,
        autoGainControl: true,
        channelCount: 1,
        sampleRate: { ideal: 48_000 },
      },
      video: false,
    });
  });

  it("replaces the mic track when the input device changes, without leaving", async () => {
    const { peers, getUserMediaCalls } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    const first = peers[0]?.audio;
    expect(getUserMediaCalls()).toBe(1);
    useMediaSettings.getState().patch({ audioInputId: "mic-usb" });
    await until(() => expect(getUserMediaCalls()).toBe(2));
    await until(() => expect(peers[0]?.audio).not.toBe(first));
    expect(useVoice.getState().status).toBe("joined");
    expect(peers[0]?.audio).toBeTruthy();
  });

  it("keeps mute/deafen consistent when output volume changes", async () => {
    const { peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    toggleMute();
    expect(peers[0]?.audio?.enabled).toBe(false);
    useMediaSettings.getState().patch({ outputVolume: 0.2 });
    expect(useVoice.getState().muted).toBe(true);
    expect(peers[0]?.audio?.enabled).toBe(false);
    toggleMute();
    expect(peers[0]?.audio?.enabled).toBe(true);
  });

  it("does not recapture the mic when only input gain changes", async () => {
    const { peers, getUserMediaCalls } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    expect(getUserMediaCalls()).toBe(1);
    useMediaSettings.getState().patch({ inputGain: 0.4 });
    useMediaSettings.getState().patch({ inputGain: 1.6 });
    await Promise.resolve();
    expect(getUserMediaCalls()).toBe(1);
    expect(useVoice.getState().status).toBe("joined");
    useMediaSettings.getState().patch({ noiseSuppression: false });
    await until(() => expect(getUserMediaCalls()).toBe(2));
    await until(() => expect(peers[0]?.audio).toBeTruthy());
  });

  it("sets GainNode.value in place, retaining the graph at identity until leave", async () => {
    class FakeGain {
      gain = { value: 1 };
      connect(): void {}
      disconnect(): void {}
    }
    class FakeCtx {
      state: AudioContextState = "running";
      gain = new FakeGain();
      resume = async (): Promise<void> => {
        this.state = "running";
      };
      close = async (): Promise<void> => {
        this.state = "closed";
      };
      createMediaStreamSource(): { connect(): void } {
        return { connect() {} };
      }
      createGain(): FakeGain {
        return this.gain;
      }
      createMediaStreamDestination(): { stream: MediaStream } {
        return { stream: fakeStream() };
      }
    }
    const created: FakeCtx[] = [];
    const Prev = (globalThis as unknown as { AudioContext?: unknown })
      .AudioContext;
    (globalThis as unknown as { AudioContext: unknown }).AudioContext =
      class extends FakeCtx {
        constructor() {
          super();
          created.push(this);
        }
      };
    try {
      const { peers, getUserMediaCalls } = install();
      joinVoice({
        serverId: "srv",
        channelId: "voice",
        channelName: "Lounge",
      });
      await until(() => expect(peers[0]?.audio).toBeTruthy());
      expect(created).toHaveLength(0);
      useMediaSettings.getState().patch({ inputGain: 0.5 });
      await until(() => expect(created).toHaveLength(1));
      expect(created[0]?.gain.gain.value).toBe(0.5);
      expect(getUserMediaCalls()).toBe(1);
      const boosted = peers[0]?.audio;
      useMediaSettings.getState().patch({ inputGain: 1.5 });
      await until(() => expect(created[0]?.gain.gain.value).toBe(1.5));
      expect(created).toHaveLength(1);
      expect(created[0]?.state).toBe("running");
      expect(getUserMediaCalls()).toBe(1);
      expect(peers[0]?.audio).toBe(boosted);
      useMediaSettings.getState().patch({ inputGain: 1 });
      await until(() => expect(created[0]?.gain.gain.value).toBe(1));
      expect(created[0]?.state).toBe("running");
      expect(getUserMediaCalls()).toBe(1);
      expect(peers[0]?.audio).toBe(boosted);
      leaveVoice();
      expect(created[0]?.state).toBe("closed");
    } finally {
      (globalThis as unknown as { AudioContext?: unknown }).AudioContext = Prev;
    }
  });

  it("restores the previous sender when a gain insert becomes stale", async () => {
    class FakeGain {
      gain = { value: 1 };
      connect(): void {}
      disconnect(): void {}
    }
    class FakeCtx {
      state: AudioContextState = "running";
      resume = async (): Promise<void> => {};
      close = async (): Promise<void> => {
        this.state = "closed";
      };
      createMediaStreamSource(): { connect(): void } {
        return { connect() {} };
      }
      createGain(): FakeGain {
        return new FakeGain();
      }
      createMediaStreamDestination(): { stream: MediaStream } {
        return { stream: fakeStream("gain-dest") };
      }
    }
    const contexts: FakeCtx[] = [];
    const Prev = (globalThis as unknown as { AudioContext?: unknown })
      .AudioContext;
    (globalThis as unknown as { AudioContext: unknown }).AudioContext =
      class extends FakeCtx {
        constructor() {
          super();
          contexts.push(this);
        }
      };
    try {
      const replaceGate = Promise.withResolvers<void>();
      const replaceStarted = Promise.withResolvers<void>();
      const { peers, getUserMediaCalls } = install({
        failMedia: (callIndex) => callIndex === 1,
      });
      joinVoice({
        serverId: "srv",
        channelId: "voice",
        channelName: "Lounge",
      });
      await until(() => expect(peers[0]?.audio).toBeTruthy());
      const previous = peers[0]?.audio;
      const sender = peers[0]?.senderRows.find(
        (s) => s.track?.kind === "audio",
      );
      const replace = sender?.replaceTrack?.bind(sender);
      expect(replace).toBeTruthy();
      let replacements = 0;
      sender!.replaceTrack = async (next) => {
        replacements += 1;
        if (replacements === 1) {
          replaceStarted.resolve();
          await replaceGate.promise;
        }
        await replace!(next);
      };

      useMediaSettings.getState().patch({ inputGain: 0.5 });
      await replaceStarted.promise;
      useMediaSettings.getState().patch({ audioInputId: "missing-mic" });
      await until(() => expect(getUserMediaCalls()).toBe(2));
      replaceGate.resolve();

      await until(() => expect(replacements).toBe(2));
      expect(sender?.track).toBe(previous);
      expect(peers[0]?.audio).toBe(previous);
      expect(trackStopped(previous)).toBe(false);
      expect(contexts[0]?.state).toBe("closed");
    } finally {
      (globalThis as unknown as { AudioContext?: unknown }).AudioContext = Prev;
    }
  });

  it("rolls back a processor that fails during replaceTrack and commits a healthy browser fallback", async () => {
    const { contexts, Context } = gainContexts();
    const previousContext = globalThis.AudioContext;
    (globalThis as unknown as { AudioContext: unknown }).AudioContext = Context;
    try {
      const env = install();
      useMediaSettings
        .getState()
        .patch({ processingMode: "browser", inputGain: 0.5 });
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      await until(() => expect(env.peers[0]?.audio).toBeTruthy());
      const sender = env.peers[0]!.senderRows[0]!,
        previous = sender.track;
      const replace = sender.replaceTrack!.bind(sender),
        gate = Promise.withResolvers<void>(),
        started = Promise.withResolvers<void>();
      const replacements: Array<MediaStreamTrack | null> = [];
      sender.replaceTrack = async (next) => {
        replacements.push(next);
        if (replacements.length === 1) {
          started.resolve();
          await gate.promise;
        }
        await replace(next);
      };
      useMediaSettings.getState().patch({ audioInputId: "new-mic" });
      await started.promise;
      const candidate = contexts[1]!;
      candidate.state = "closed";
      candidate.onstatechange?.(); // It is not yet active: the persistent usable state must catch this.
      gate.resolve();
      await until(() => expect(env.getUserMediaCalls()).toBe(3));
      await until(() =>
        expect(sender.track).toBe(env.streams[2]!.getAudioTracks()[0]),
      );
      expect(replacements[1]).toBe(previous);
      expect(trackStopped(env.streams[1]!.getAudioTracks()[0])).toBe(true);
      expect(trackStopped(replacements[0])).toBe(true);
      expect(
        env.errors.some(
          (error) =>
            error instanceof Error &&
            error.message.includes("der Browser filtert weiter"),
        ),
      ).toBe(true);
      expect(useVoice.getState().status).toBe("joined");
    } finally {
      globalThis.AudioContext = previousContext;
    }
  });

  it("adopts native fallback without rebuilding the rejected gain context", async () => {
    const contexts: Array<{ state: string }> = [];
    class Context {
      state = "suspended";
      constructor() {
        contexts.push(this);
      }
      resume = async () => {
        throw new Error("resume rejected");
      };
      close = async () => {
        this.state = "closed";
      };
    }
    const previousContext = globalThis.AudioContext,
      previousWorklet = globalThis.AudioWorkletNode;
    (globalThis as unknown as { AudioContext: unknown }).AudioContext = Context;
    (globalThis as unknown as { AudioWorkletNode: unknown }).AudioWorkletNode =
      class {};
    try {
      const env = install();
      useMediaSettings.getState().patch({ inputGain: 1.5 });
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      await until(() => expect(env.peers[0]?.audio).toBeTruthy());
      expect(env.getUserMediaCalls()).toBe(2);
      expect(contexts).toHaveLength(1);
      expect(env.peers[0]!.senderRows[0]!.track).toBe(
        env.streams[1]!.getAudioTracks()[0],
      );
      expect(trackStopped(env.streams[0]!.getAudioTracks()[0])).toBe(true);
      expect(trackStopped(env.streams[1]!.getAudioTracks()[0])).toBe(false);
      expect(useAudioProcessing.getState()).toMatchObject({
        actual: "browser",
        inputGain: 1,
        contextState: null,
      });
    } finally {
      globalThis.AudioContext = previousContext;
      globalThis.AudioWorkletNode = previousWorklet;
    }
  });

  // GEL-233: "Erneut versuchen" brings the chosen filter back without a reload.
  it("captures with the chosen filter again when the user retries after it failed", async () => {
    const worklets: Array<{ onprocessorerror: (() => void) | null }> = [];
    vi.stubGlobal(
      "AudioContext",
      class {
        state = "running";
        sampleRate = 48_000;
        onstatechange: (() => void) | null = null;
        audioWorklet = { addModule: async () => {} };
        resume = async () => {};
        close = async () => {
          this.state = "closed";
        };
        createMediaStreamSource() {
          return { connect() {}, disconnect() {} };
        }
        createGain() {
          return { gain: { value: 1 }, connect() {}, disconnect() {} };
        }
        createMediaStreamDestination() {
          return { stream: fakeStream(`processed-${worklets.length}`) };
        }
      },
    );
    vi.stubGlobal(
      "AudioWorkletNode",
      class {
        onprocessorerror: (() => void) | null = null;
        port = {
          onmessage: null as
            ((event: { data: { ready: boolean } }) => void) | null,
          postMessage() {},
          close() {},
        };
        constructor() {
          worklets.push(this);
          queueMicrotask(() =>
            this.port.onmessage?.({ data: { ready: true } }),
          );
        }
        connect() {}
        disconnect() {}
      },
    );
    const hash =
      "36b452c00605322d6e342a38097a592bf2542b96412815a7754d491524824cbd";
    const digest = vi
      .spyOn(globalThis.crypto.subtle, "digest")
      .mockImplementation(
        async () =>
          Uint8Array.from(hash.match(/../g)!, (part) => parseInt(part, 16))
            .buffer,
      );
    vi.stubGlobal(
      "fetch",
      vi.fn(
        async () => new Response(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])),
      ),
    );
    try {
      const asked: MediaStreamConstraints[] = [];
      const env = install({
        mediaStreamFor: (index, constraints) => {
          asked.push(constraints);
          return fakeStream(`mic-${index}`);
        },
      });
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      await until(() =>
        expect(useAudioProcessing.getState().actual).toBe("enhanced"),
      );
      // RNNoise fails mid-call: the browser's filters stand in.
      worklets.at(-1)!.onprocessorerror?.();
      await until(() =>
        expect(useAudioProcessing.getState()).toMatchObject({
          actual: "browser",
          standIn: "error",
        }),
      );
      expect(asked.at(-1)?.audio).toMatchObject({ noiseSuppression: true });
      expect(env.errors.length).toBeGreaterThan(0);
      // "Erneut versuchen": Standard again, with the browser's filter off.
      expect(retryNoiseFilter()).toBe(true);
      await until(() =>
        expect(useAudioProcessing.getState().actual).toBe("enhanced"),
      );
      expect(asked.at(-1)?.audio).toMatchObject({ noiseSuppression: false });
    } finally {
      digest.mockRestore();
      vi.unstubAllGlobals();
    }
  });

  it("does not let a retired processor failure detach a healthy mic replacement", async () => {
    const { contexts, Context } = gainContexts();
    const previousContext = globalThis.AudioContext;
    (globalThis as unknown as { AudioContext: unknown }).AudioContext = Context;
    try {
      const env = install({ failMedia: (index) => index === 2 });
      useMediaSettings
        .getState()
        .patch({ processingMode: "browser", inputGain: 0.5 });
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      await until(() => expect(env.peers[0]?.audio).toBeTruthy());
      const sender = env.peers[0]!.senderRows[0]!,
        replace = sender.replaceTrack!.bind(sender),
        gate = Promise.withResolvers<void>();
      const replacements: Array<MediaStreamTrack | null> = [];
      sender.replaceTrack = async (next) => {
        replacements.push(next);
        if (replacements.length === 1) {
          await gate.promise;
        }
        await replace(next);
      };
      useMediaSettings.getState().patch({ audioInputId: "healthy-next-mic" });
      await until(() => expect(replacements).toHaveLength(1));
      contexts[0]!.state = "closed";
      contexts[0]!.onstatechange?.();
      gate.resolve();
      await vi.advanceTimersByTimeAsync(QUIET_MS);
      expect(sender.track?.id).toBe("processed-2-a");
      expect(replacements).toHaveLength(1);
      expect(env.getUserMediaCalls()).toBe(2);
      expect(trackStopped(env.streams[1]!.getAudioTracks()[0])).toBe(false);
    } finally {
      globalThis.AudioContext = previousContext;
    }
  });

  it("keeps the newest mic when overlapping device picks finish out of order", async () => {
    const { peers, streams, getUserMediaCalls, errors, gates } =
      await joinedWithGates();
    const initial = peers[0]?.audio;

    useMediaSettings.getState().patch({ audioInputId: "mic-a" });
    await until(() => expect(getUserMediaCalls()).toBe(2));
    useMediaSettings.getState().patch({ audioInputId: "mic-b" });
    await until(() => expect(getUserMediaCalls()).toBe(3));

    gates[2]!.resolve(); // B first
    await until(() => expect(peers[0]?.audio).not.toBe(initial));
    const winner = peers[0]?.audio;
    expect(winner?.id).toBe("mic-2-a");

    gates[1]!.resolve(); // late A
    await Promise.resolve();
    await Promise.resolve();
    await until(() => expect(streamStopped(streams[1]!)).toBe(true));
    expect(peers[0]?.audio).toBe(winner);
    expect(trackStopped(winner)).toBe(false);
    expect(useVoice.getState().status).toBe("joined");
    expect(errors).toHaveLength(0);
  });

  it("stops a late mic capture after leave and does not throw on null peer", async () => {
    const { peers, streams, getUserMediaCalls, errors, gates } =
      await joinedWithGates();

    useMediaSettings.getState().patch({ audioInputId: "mic-usb" });
    await until(() => expect(getUserMediaCalls()).toBe(2));
    leaveVoice();
    expect(useVoice.getState().status).toBe("idle");
    expect(peers[0]?.closed).toBe(true);

    gates[1]!.resolve();
    await Promise.resolve();
    await Promise.resolve();
    await until(() => expect(streamStopped(streams[1]!)).toBe(true));
    expect(useVoice.getState().status).toBe("idle");
    expect(errors).toHaveLength(0);
  });

  it("does not turn the camera back on when a device switch finishes after off", async () => {
    const { streams, getUserMediaCalls, errors, gates } =
      await joinedWithGates();

    toggleCamera();
    await until(() => expect(getUserMediaCalls()).toBe(2));
    gates[1]!.resolve();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    expect(useVoice.getState().camera).toBe(true);

    useMediaSettings.getState().patch({ videoInputId: "cam-usb" });
    await until(() => expect(getUserMediaCalls()).toBe(3));
    toggleCamera();
    expect(useVoice.getState().camera).toBe(false);
    expect(useVoice.getState().localCamera).toBeNull();

    gates[2]!.resolve();
    await Promise.resolve();
    await Promise.resolve();
    await until(() => expect(streamStopped(streams[2]!)).toBe(true));
    expect(useVoice.getState().camera).toBe(false);
    expect(useVoice.getState().localCamera).toBeNull();
    expect(errors).toHaveLength(0);
  });

  it("does not let the initial mic overwrite a device pick that finished first", async () => {
    const gates = [
      Promise.withResolvers<void>(),
      Promise.withResolvers<void>(),
    ];
    const { peers, streams, getUserMediaCalls } = install({
      gateMedia: async (i) => {
        await gates[i]?.promise;
      },
      mediaStreamFor: (i, constraints) => {
        if (constraints.video) return fakeVideoStream(`cam-${i}`);
        return fakeStream(`mic-${i}`);
      },
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(getUserMediaCalls()).toBe(1));
    // Peer exists before initial gum resolves, so a device change can race it.
    await until(() => expect(peers.length).toBe(1));
    useMediaSettings.getState().patch({ audioInputId: "mic-usb" });
    await until(() => expect(getUserMediaCalls()).toBe(2));
    gates[1]!.resolve();
    await until(() => expect(peers[0]?.audio?.id).toBe("mic-1-a"));
    const winner = peers[0]?.audio;
    gates[0]!.resolve();
    await Promise.resolve();
    await Promise.resolve();
    await until(() => expect(streamStopped(streams[0]!)).toBe(true));
    expect(peers[0]?.audio).toBe(winner);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("keeps the previous mic when replaceTrack rejects", async () => {
    const { peers, getUserMediaCalls, errors } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    const first = peers[0]?.audio;
    const sender = peers[0]?.senderRows.find((s) => s.track?.kind === "audio");
    expect(sender?.replaceTrack).toBeTruthy();
    sender!.replaceTrack = async () => {
      throw new Error("replace failed");
    };
    useMediaSettings.getState().patch({ audioInputId: "mic-usb" });
    await until(() => expect(getUserMediaCalls()).toBe(2));
    await until(() => expect(errors.length).toBeGreaterThan(0));
    expect(peers[0]?.audio).toBe(first);
    expect(trackStopped(first)).toBe(false);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("applies mute to a mic that finishes after mute was toggled", async () => {
    const { peers, getUserMediaCalls, gates } = await joinedWithGates();
    useMediaSettings.getState().patch({ audioInputId: "mic-usb" });
    await until(() => expect(getUserMediaCalls()).toBe(2));
    toggleMute();
    expect(useVoice.getState().muted).toBe(true);
    gates[1]!.resolve();
    await until(() => expect(peers[0]?.audio?.id).toBe("mic-1-a"));
    expect(peers[0]?.audio?.enabled).toBe(false);
  });

  it("stops diagnostics on leave, rejoin, and logout", async () => {
    const env = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() =>
      expect(useVoiceDiagnostics.getState().polling.voice).toBe(true),
    );
    leaveVoice();
    expect(useVoiceDiagnostics.getState().polling.voice).toBe(false);
    expect(
      useVoiceDiagnostics.getState().phases.map((phase) => phase.phase),
    ).toContain("voice-only");

    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() =>
      expect(useVoiceDiagnostics.getState().polling.voice).toBe(true),
    );
    expect(useVoiceDiagnostics.getState().polling.watch).toBe(false);
    leaveVoice();
    expect(useVoiceDiagnostics.getState().polling.voice).toBe(false);

    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() =>
      expect(useVoiceDiagnostics.getState().polling.voice).toBe(true),
    );
    signIn("u-self", "Ada");
    useSession.setState({ status: "anonymous", user: null });
    expect(useVoiceDiagnostics.getState().polling.voice).toBe(false);
    expect(JSON.stringify(buildDiagnosticExport())).not.toContain(
      "ada@example.com",
    );
    expect(JSON.stringify(buildDiagnosticExport())).not.toContain(
      "abcdefghjkmn",
    );
    resetSessionForTests();
    expect(env.peers.length).toBeGreaterThan(0);
  });

  it("records stream and device changes without the device id", async () => {
    const { peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.audio).toBeTruthy());
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    toggleCamera();
    expect(useVoice.getState().camera).toBe(false);
    useMediaSettings.getState().patch({ audioInputId: "mic-secret" });
    const events = useVoiceDiagnostics.getState().events;
    expect(
      events.some(
        (event) => event.kind === "stream-start" && event.detail === "camera",
      ),
    ).toBe(true);
    expect(
      events.some(
        (event) => event.kind === "stream-stop" && event.detail === "camera",
      ),
    ).toBe(true);
    expect(
      events.some(
        (event) =>
          event.kind === "device-change" && event.detail === "audio-input",
      ),
    ).toBe(true);
    const phases = useVoiceDiagnostics
      .getState()
      .phases.map((phase) => phase.phase);
    expect(phases).toEqual(["voice-only", "stream-on", "stream-off"]);
    expect(JSON.stringify(events)).not.toContain("mic-secret");
  });
});

describe("source and transport continuity", () => {
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
  });

  async function connected(options?: Parameters<typeof install>[0]) {
    const env = install(options);
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers[0]?.audio).toBeTruthy());
    return env;
  }

  it("keeps all capture tracks when only the media socket reconnects", async () => {
    const env = await connected();
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());

    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).toBeTruthy());

    const before = useVoice.getState();
    const mic = env.peers[0]!.audio;
    env.closeMedia();
    await until(() => expect(env.peers).toHaveLength(2));
    for (const key of ["localCamera", "localScreen"] as const) {
      expect(useVoice.getState()[key]).toBe(before[key]);
      expect(streamStopped(before[key])).toBe(false);
      expect(
        env.peers[1]!.senderRows.some(
          (sender) => sender.track === before[key]!.getVideoTracks()[0],
        ),
      ).toBe(true);
    }
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(env.getUserMediaCalls()).toBe(2);
    expect(env.peers[1]!.audio).toBe(mic);
    leaveVoice();
    for (const key of ["localCamera", "localScreen"] as const)
      expect(streamStopped(before[key])).toBe(true);
    expect(trackStopped(mic)).toBe(true);
  });

  it("leaves a quality change to a reconnecting connection's own start", async () => {
    const start = Promise.withResolvers<void>();
    const env = await connected({
      holdStart: (index) => (index === 1 ? start.promise : undefined),
    });
    const mic = env.peers[0]!.audio;
    env.closeMedia();
    await until(() => expect(env.peers).toHaveLength(2));
    // The new connection's device has not loaded: it can publish nothing.
    useMediaSettings.getState().patch({ economyMode: true, quality: "high" });
    await vi.advanceTimersByTimeAsync(0);
    expect(env.peers[1]!.publicationInputs).toEqual([]);
    expect(env.errors).toHaveLength(0);

    start.resolve();
    await until(() => expect(env.peers[1]!.audio).toBe(mic));
    await until(() =>
      expect(
        env.peers[1]!.sender("a")?.getParameters().encodings[0]?.maxBitrate,
      ).toBe(128_000),
    );
    expect(
      env.peers[1]!.publicationInputs.filter((input) => input.kind === "a"),
    ).toHaveLength(1);
    expect(env.errors).toHaveLength(0);
  });

  it.each([
    ["a running Live", false],
    ["a Live whose picker is still open", true],
  ] as const)(
    "ends %s when the reconnected seat gets no media",
    async (_name, open) => {
      const picker = Promise.withResolvers<void>();
      const late = fakeVideoStream("late-live");
      const env = await connected({
        holdDisplay: open ? picker.promise : undefined,
        displayStreamFor: () => late,
      });
      const pubs = () => useVoice.getState().participants["u-self"]?.pubs;
      toggleShare();
      if (!open)
        await until(() => expect(env.peers[0]!.sender("s")).toBeTruthy());
      env.closeMedia();
      await until(() => expect(env.peers[1]?.audio).toBeTruthy());
      if (!open)
        await until(() => expect(env.peers[1]!.sender("s")).toBeTruthy());
      expect(useVoice.getState().sharing).toBe(true);

      // The recovery is through. Later the server has no seat for the media.
      env.peers[1]!.setTransportState("send", "connected");
      env.emitMedia({ op: "err", e: "unavailable" });
      expect(useVoice.getState().sharing).toBe(false);
      expect(pubs()).not.toContain("s");
      expect(messages(env.errors)).toEqual(["Kein freier Sprachplatz."]);

      // A pick that comes after that starts nothing.
      picker.resolve();
      await until(() => expect(streamStopped(late)).toBe(true));
      expect(useVoice.getState().sharing).toBe(false);
      expect(useVoice.getState().localScreen).toBeNull();
      expect(useVoice.getState().status).toBe("joined");
    },
  );

  it.each([
    ["camera prompt", "v"],
    ["share picker", "s"],
  ] as const)(
    "publishes what a %s answers after media recovery on the new connection",
    async (_name, kind) => {
      const answer = Promise.withResolvers<void>();
      const env = await connected({
        gateMedia: (_index, constraints) =>
          constraints.video ? answer.promise : undefined,
        gateDisplay: () => answer.promise,
      });
      const on = () =>
        kind === "v" ? useVoice.getState().camera : useVoice.getState().sharing;
      (kind === "v" ? toggleCamera : toggleShare)();
      await Promise.resolve();
      env.closeMedia();
      await until(() => expect(env.peers[1]?.audio).toBeTruthy());
      // Still asked: the button stays pressed, and nothing is sent yet.
      expect(on()).toBe(true);
      expect(env.peers[1]!.sender(kind)).toBeUndefined();

      answer.resolve();
      await until(() => expect(env.peers[1]!.sender(kind)?.track).toBeTruthy());
      const stream =
        kind === "v"
          ? useVoice.getState().localCamera!
          : useVoice.getState().localScreen!;
      expect(env.peers[1]!.sender(kind)?.track).toBe(
        stream.getVideoTracks()[0],
      );
      expect(trackStopped(stream.getVideoTracks()[0])).toBe(false);
      expect(on()).toBe(true);
      expect(useVoice.getState().participants["u-self"]?.pubs).toContain(kind);
      // One prompt or picker, and no second microphone capture.
      expect(env.getDisplayMediaCalls()).toBe(kind === "v" ? 0 : 1);
      expect(env.getUserMediaCalls()).toBe(kind === "v" ? 2 : 1);
      expect(env.errors).toHaveLength(0);
    },
  );

  it.each([
    ["waits for its ticket", "ticket"],
    ["is still starting", "start"],
  ] as const)(
    "hands a share picked while the seat's next connection %s to that connection",
    async (_name, held) => {
      const gate = Promise.withResolvers<void>();
      const picker = Promise.withResolvers<void>();
      const env = await connected({
        gateTicket: (index) =>
          held === "ticket" && index > 0 ? gate.promise : undefined,
        holdStart: (index) =>
          held === "start" && index > 0 ? gate.promise : undefined,
        holdDisplay: picker.promise,
      });
      toggleShare();
      await Promise.resolve();
      env.closeMedia();
      // The old connection is gone, the next one cannot publish yet.
      await until(() =>
        held === "ticket"
          ? expect(env.ticketCalls()).toBe(2)
          : expect(env.peers).toHaveLength(2),
      );
      expect(env.peers[0]!.closed).toBe(true);
      picker.resolve();
      await until(() => expect(useVoice.getState().localScreen).toBeTruthy());
      await vi.advanceTimersByTimeAsync(0);
      const stream = useVoice.getState().localScreen!;
      expect(useVoice.getState().sharing).toBe(true);
      expect(env.peers.flatMap((peer) => peer.publicationInputs)).toEqual(
        env.peers[0]!.publicationInputs,
      );
      expect(env.errors).toHaveLength(0);

      gate.resolve();
      await until(() =>
        expect(env.peers[1]?.sender("s")?.track).toBe(
          stream.getVideoTracks()[0],
        ),
      );
      expect(trackStopped(stream.getVideoTracks()[0])).toBe(false);
      expect(useVoice.getState().sharing).toBe(true);
      expect(env.getDisplayMediaCalls()).toBe(1);
      expect(env.errors).toHaveLength(0);
    },
  );

  it("keeps a share whose profile is still being applied when the connection is rebuilt", async () => {
    const stream = fakeVideoStream("pending-profile");
    const gate = Promise.withResolvers<void>();
    const apply = vi.fn(() => gate.promise);
    stream.getVideoTracks()[0]!.applyConstraints = apply;
    const env = await connected({ displayStreamFor: () => stream });
    toggleShare();
    await until(() => expect(apply).toHaveBeenCalled());
    env.closeMedia();
    await until(() => expect(env.peers[1]?.audio).toBeTruthy());
    expect(streamStopped(stream)).toBe(false);
    expect(useVoice.getState().sharing).toBe(true);

    gate.resolve();
    await until(() =>
      expect(env.peers[1]!.sender("s")?.track).toBe(stream.getVideoTracks()[0]),
    );
    expect(useVoice.getState().localScreen).toBe(stream);
    expect(streamStopped(stream)).toBe(false);
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(env.errors).toHaveLength(0);
  });

  it("gives up a picker that is still open when the seat is left", async () => {
    const picker = Promise.withResolvers<void>();
    const late = fakeVideoStream("late-share");
    const env = await connected({
      gateDisplay: (index) => (index === 0 ? picker.promise : undefined),
      displayStreamFor: () => late,
    });
    toggleShare();
    await Promise.resolve();
    leaveVoice();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers[1]?.audio).toBeTruthy());
    expect(useVoice.getState().sharing).toBe(false);

    // The answer belongs to the seat that is gone.
    picker.resolve();
    await until(() => expect(streamStopped(late)).toBe(true));
    expect(useVoice.getState().sharing).toBe(false);
    expect(useVoice.getState().localScreen).toBeNull();
    expect(env.peers[1]!.sender("s")).toBeUndefined();
    expect(env.errors).toHaveLength(0);
  });

  it("bounds failed ticket retries and reports one failure", async () => {
    const env = install({
      ticketError: (i) => (i > 0 ? new Error("offline") : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers).toHaveLength(1));
    env.closeMedia();
    await vi.advanceTimersByTimeAsync(60000);
    expect(env.ticketCalls()).toBe(8);
    expect(env.peers).toHaveLength(1);
    expect(env.getUserMediaCalls()).toBe(1);
    expect(env.errors).toHaveLength(1);
    expect(useVoice.getState().status).toBe("idle");
    expect(vi.getTimerCount()).toBe(0);
    await vi.advanceTimersByTimeAsync(60000);
    expect(env.ticketCalls()).toBe(8);
  });

  it("cancels pending transport recovery on leave", async () => {
    const gate = Promise.withResolvers<void>();
    const env = install({
      gateTicket: (i) => (i > 0 ? gate.promise : undefined),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers).toHaveLength(1));
    env.closeMedia();
    await vi.advanceTimersByTimeAsync(300);
    expect(env.ticketCalls()).toBe(2);
    leaveVoice();
    gate.resolve();
    await vi.advanceTimersByTimeAsync(60000);
    expect(env.peers).toHaveLength(1);
    expect(env.streams.every(streamStopped)).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  describe("another source in a running Live (GEL-212)", () => {
    const SWITCH_FAILED = "Quelle nicht gewechselt. Dein Live läuft weiter.";
    const picture = (stream: MediaStream) => stream.getVideoTracks()[0]!;
    const sound = (stream: MediaStream) => stream.getAudioTracks()[0]!;
    const live = () => useVoice.getState().localScreen;

    /** A call whose Live shows `sources[0]`; the picker gives the next one
     * each time it opens. */
    async function running(
      sources: MediaStream[],
      options?: Parameters<typeof install>[0],
    ) {
      useMediaSettings.getState().patch({ sourceAudioShare: "on" });
      const env = await connected({
        displayStreamFor: (index) => sources[index]!,
        ...options,
      });
      toggleShare();
      await until(() =>
        expect(env.peers[0]!.sender("s")?.track).toBe(picture(sources[0]!)),
      );
      await vi.advanceTimersByTimeAsync(0);
      vi.mocked(callSounds.playCallSound).mockClear();
      env.sent.length = 0;
      env.mediaSent.length = 0;
      const signals = (kind: TrackKind) =>
        env.sent.flatMap((frame) =>
          frame.op === "sig" && "k" in frame && frame.k === kind
            ? [frame.t]
            : [],
        );
      /** Nobody in the room heard of an end or a start. */
      const goesOn = () => {
        expect(signals("s")).toEqual([]);
        expect(env.mediaSent.map((frame) => frame.op)).not.toContain(
          "closeProducer",
        );
        expect(callSounds.playCallSound).not.toHaveBeenCalled();
        expect(useVoice.getState().sharing).toBe(true);
      };
      return { ...env, signals, goesOn };
    }

    it("shows the new one under the same producer, its sound with it", async () => {
      const [old, next] = [
        fakeVideoStream("old", true),
        fakeVideoStream("next", true),
      ];
      const env = await running([old, next]);
      const peer = env.peers[0]!;
      const producers = ["s", "sa"].map(
        (kind) => peer.sender(kind as TrackKind)?.producerId,
      );
      env.emitSig({
        op: "sig",
        t: "w",
        s: "srv",
        c: "voice",
        u: "ada",
        w: ["u-self"],
      } as unknown as SigEvent);
      vi.mocked(callSounds.playCallSound).mockClear();

      await switchLiveSource();

      expect(live()).toBe(next);
      expect(peer.sender("s")?.track).toBe(picture(next));
      expect(peer.sender("sa")?.track).toBe(sound(next));
      expect(
        [peer.sender("s"), peer.sender("sa")].map((x) => x?.producerId),
      ).toEqual(producers);
      expect(env.mediaSent.map((frame) => frame.op)).not.toContain("produce");
      expect(streamStopped(old)).toBe(true);
      expect(streamStopped(next)).toBe(false);
      expect(useVoice.getState().sourceAudio).toEqual({ s: "sharing" });
      expect(env.errors).toEqual([]);
      env.goesOn();
    });

    it("keeps the old one running until the new one has a picture", async () => {
      const shown = Promise.withResolvers<void>();
      const [old, next] = [fakeVideoStream("old"), fakeVideoStream("next")];
      const env = await running([old, next], {
        firstPicture: () => shown.promise,
      });
      const done = switchLiveSource();
      await vi.advanceTimersByTimeAsync(1_000);
      expect(env.peers[0]!.sender("s")?.track).toBe(picture(old));
      expect(live()).toBe(old);
      expect(streamStopped(old)).toBe(false);
      shown.resolve();
      await done;
      expect(env.peers[0]!.sender("s")?.track).toBe(picture(next));
      expect(streamStopped(old)).toBe(true);
    });

    it.each([
      {
        name: "a picker called off",
        options: {
          displayError: (index: number) =>
            index === 1 ? new DOMException("no", "NotAllowedError") : undefined,
        },
        told: [],
      },
      {
        name: "a capture that cannot start",
        options: {
          displayError: (index: number) =>
            index === 1
              ? new DOMException("no", "NotReadableError")
              : undefined,
        },
        told: [SWITCH_FAILED],
      },
      {
        name: "a source without a picture",
        options: { firstPicture: () => Promise.reject(new Error("none")) },
        told: [SWITCH_FAILED],
      },
    ])("stays with the old one after $name", async ({ options, told }) => {
      const [old, next] = [
        fakeVideoStream("old", true),
        fakeVideoStream("next", true),
      ];
      const env = await running([old, next], options);
      await switchLiveSource();
      expect(live()).toBe(old);
      expect(streamStopped(old)).toBe(false);
      expect(env.peers[0]!.sender("s")?.track).toBe(picture(old));
      expect(env.peers[0]!.sender("sa")?.track).toBe(sound(old));
      expect(messages(env.errors)).toEqual(told);
      env.goesOn();
    });

    it("goes back to the old one when the sender refuses the new one", async () => {
      const [old, next] = [
        fakeVideoStream("old", true),
        fakeVideoStream("next", true),
      ];
      vi.spyOn(console, "warn");
      const env = await running([old, next]);
      env.peers[0]!.sender("s")!.replaceTrack = async () => {
        throw new DOMException("no", "InvalidModificationError");
      };
      await switchLiveSource();
      expect(live()).toBe(old);
      expect(streamStopped(old)).toBe(false);
      expect(streamStopped(next)).toBe(true);
      expect(useVoice.getState().sourceAudio).toEqual({ s: "sharing" });
      expect(loggedDetails("source-switch")).toEqual([
        "InvalidModificationError: no",
      ]);
      expect(messages(env.errors)).toEqual([SWITCH_FAILED]);
      env.goesOn();
    });

    it("goes on without sound when the new source brings none, and with it again", async () => {
      const sources = [
        fakeVideoStream("loud", true),
        fakeVideoStream("silent"),
        fakeVideoStream("loud-again", true),
      ];
      const env = await running(sources);
      const peer = env.peers[0]!;
      await switchLiveSource();
      expect(useVoice.getState().sourceAudio).toEqual({ s: "unavailable" });
      await until(() => expect(peer.sender("sa")).toBeUndefined());
      expect(env.signals("sa")).toEqual(["u"]);
      expect(env.signals("s")).toEqual([]);

      await switchLiveSource();
      expect(useVoice.getState().sourceAudio).toEqual({ s: "sharing" });
      expect(peer.sender("sa")?.track).toBe(sound(sources[2]!));
      expect(env.signals("sa")).toEqual(["u", "p"]);
      expect(env.signals("s")).toEqual([]);
      expect(env.errors).toEqual([]);
    });

    it("throws a choice away that comes after the Live ended", async () => {
      const picker = Promise.withResolvers<void>();
      const [old, next] = [fakeVideoStream("old"), fakeVideoStream("next")];
      const env = await running([old, next], {
        gateDisplay: (index) => (index === 1 ? picker.promise : undefined),
      });
      const done = switchLiveSource();
      // "Stop sharing" in the browser, or the window closed.
      picture(old).dispatchEvent(new Event("ended"));
      expect(useVoice.getState().sharing).toBe(false);
      expect(env.signals("s")).toEqual(["u"]);
      picker.resolve();
      await done;
      expect(streamStopped(next)).toBe(true);
      expect(live()).toBeNull();
      expect(useVoice.getState().sharing).toBe(false);
      expect(env.peers[0]!.sender("s")).toBeUndefined();
      expect(env.errors).toEqual([]);
    });

    it("stops both sources when the Live ends during the switch", async () => {
      const sender = Promise.withResolvers<void>();
      const [old, next] = [fakeVideoStream("old"), fakeVideoStream("next")];
      const env = await running([old, next], {
        holdReplaceTrack: sender.promise,
      });
      const done = switchLiveSource();
      await vi.advanceTimersByTimeAsync(0);
      toggleShare();
      expect(streamStopped(old) && streamStopped(next)).toBe(true);
      sender.resolve();
      await done;
      expect(live()).toBeNull();
      expect(env.peers[0]!.sender("s")).toBeUndefined();
      expect(env.errors).toEqual([]);
    });

    it("does not end with the source it no longer shows", async () => {
      const [old, next] = [fakeVideoStream("old"), fakeVideoStream("next")];
      const env = await running([old, next]);
      await switchLiveSource();
      picture(old).dispatchEvent(new Event("ended"));
      env.goesOn();
      expect(live()).toBe(next);
      picture(next).dispatchEvent(new Event("ended"));
      expect(useVoice.getState().sharing).toBe(false);
    });

    it.each(["the picker", "the first picture"] as const)(
      "survives a reconnect while waiting for %s",
      async (step) => {
        const gate = Promise.withResolvers<void>();
        const [old, next] = [
          fakeVideoStream("old", true),
          fakeVideoStream("next", true),
        ];
        const env = await running([old, next], {
          gateDisplay: (index) =>
            step === "the picker" && index === 1 ? gate.promise : undefined,
          firstPicture: async () => {
            if (step === "the first picture") await gate.promise;
          },
        });
        const done = switchLiveSource();
        await vi.advanceTimersByTimeAsync(0);
        env.closeMedia();
        await until(() =>
          expect(env.peers[1]?.sender("s")?.track).toBe(picture(old)),
        );
        gate.resolve();
        await done;
        expect(env.peers[1]!.sender("s")?.track).toBe(picture(next));
        expect(env.peers[1]!.sender("sa")?.track).toBe(sound(next));
        expect(env.peers[1]!.publicationInputs.at(-1)!.epoch).toBe(
          env.peers[0]!.publicationInputs.find((x) => x.kind === "s")!.epoch,
        );
        expect(env.errors).toEqual([]);
      },
    );

    it("is sent by the next connection when this one closes during the switch", async () => {
      const ticket = Promise.withResolvers<void>();
      const [old, next] = [fakeVideoStream("old"), fakeVideoStream("next")];
      const env = await running([old, next], {
        gateTicket: (index) => (index === 1 ? ticket.promise : undefined),
      });
      env.closeMedia();
      await until(() => expect(env.ticketCalls()).toBe(2));
      await switchLiveSource();
      expect(live()).toBe(next);
      expect(streamStopped(old)).toBe(true);
      ticket.resolve();
      await until(() =>
        expect(env.peers[1]?.sender("s")?.track).toBe(picture(next)),
      );
      expect(env.errors).toEqual([]);
    });
  });

  it("leaves ended display capture off until the next explicit toggle", async () => {
    const env = await connected();
    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).toBeTruthy());
    const screen = useVoice.getState().localScreen!;
    Object.defineProperty(screen.getVideoTracks()[0], "readyState", {
      value: "ended",
    });
    env.closeMedia();
    await until(() => expect(env.peers).toHaveLength(2));
    expect(useVoice.getState().sharing).toBe(false);
    expect(useVoice.getState().localScreen).toBeNull();
    expect(env.getDisplayMediaCalls()).toBe(1);
    toggleShare();
    await until(() => expect(env.getDisplayMediaCalls()).toBe(2));
  });

  it("uses freshly minted TURN credentials on transport replacement", async () => {
    const env = install({
      iceServersFor: (i) => [
        {
          urls: ["turn:127.0.0.1:3478"],
          username: `lease-${i}`,
          credential: `test-${i}`,
        },
      ],
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers).toHaveLength(1));
    expect(env.peers[0]!.iceServers[0]?.username).toBe("lease-0");
    env.closeMedia();
    await until(() => expect(env.peers).toHaveLength(2));
    expect(env.peers[1]!.iceServers[0]?.username).toBe("lease-1");
    expect(env.getUserMediaCalls()).toBe(1);
  });

  it("shares the video budget between camera and screen without lowering audio bitrate", async () => {
    const env = await connected();
    toggleCamera();
    await until(() =>
      expect(
        env.peers[0]?.senderRows.filter((s) => s.track?.kind === "video"),
      ).toHaveLength(1),
    );
    toggleShare();
    await until(() =>
      expect(
        env.peers[0]?.senderRows.filter((s) => s.track?.kind === "video"),
      ).toHaveLength(2),
    );
    const video = env.peers[0]!.senderRows.filter(
      (s) => s.track?.kind === "video",
    );
    await until(() =>
      expect(
        video.map((s) => s.getParameters!().encodings[0]?.maxBitrate),
      ).toEqual([BALANCED_CEILING, BALANCED_CEILING]),
    );
    expect(
      video.map((s) => s.getParameters!().encodings[0]?.maxFramerate),
    ).toEqual([30, 30]);
    const audio = env.peers[0]!.senderRows.find(
      (s) => s.track?.kind === "audio",
    )!;
    expect(audio.getParameters!().encodings[0]?.maxBitrate).toBeUndefined();
    toggleShare();
    await until(() =>
      expect(video[0]!.getParameters!().encodings[0]?.maxBitrate).toBe(
        BALANCED_CEILING,
      ),
    );
  });

  it("does not toast an ICE restart failure that the rebuild handles", async () => {
    const env = await connected();
    env.peers[0]!.restartIce = async () => {
      throw new MediaError("connection_closed");
    };
    env.peers[0]!.setTransportState("send", "failed");
    await until(() => expect(env.peers).toHaveLength(2));
    expect(env.errors).toEqual([]);
  });

  it("does not toast a fatal connection error that the rebuild handles", async () => {
    const env = await connected();
    // What the real connection does: report, close, then say "failed".
    const peer = env.peers[0]!;
    peer.restartIce = async () => {
      throw new MediaError("connection_closed");
    };
    peer.options.onError(new MediaError("sdk_timeout"), true);
    peer.close();
    peer.setTransportState("recv", "failed");
    await until(() => expect(env.peers).toHaveLength(2));
    expect(env.errors).toEqual([]);
  });

  it("does not toast a microphone publish failure that the rebuild retries", async () => {
    let refusals = 0;
    const env = await connected({
      produceError: (kind) =>
        kind === "a" && refusals++ === 1
          ? new Error("produce_failed")
          : undefined,
    });
    env.closeMedia();
    await until(() => expect(env.peers[2]?.audio).toBeTruthy());
    expect(env.errors).toEqual([]);
  });

  it("ends the call when the media server keeps revoking each rebuilt seat", async () => {
    const env = await connected();
    for (let rebuilt = 1; rebuilt <= 3; rebuilt += 1) {
      env.emitMedia({ op: "err", e: "unauthorized" });
      await until(() => expect(env.peers[rebuilt]?.audio).toBeTruthy());
      // Each rebuilt seat comes up: "connected" must not clear the count.
      env.peers[rebuilt]!.setTransportState("send", "connected");
      env.peers[rebuilt]!.setTransportState("recv", "connected");
      expect(useVoice.getState().status).toBe("joined");
      expect(useVoice.getState().connection).toBe("connected");
    }
    // The fourth within a minute: the call ends with a way back, and says
    // that the servers disagree, not that the seat was refused (GEL-237).
    env.emitMedia({ op: "err", e: "unauthorized" });
    expect(useVoice.getState().status).toBe("idle");
    expect(useVoice.getState().lostCall?.cause).toBe("seatConflict");
    expect(messages(env.errors)).toEqual([
      "Verbindung getrennt. Tritt noch einmal bei.",
    ]);
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(env.peers).toHaveLength(4);
  });

  /** Fails each seat's send transport until the call gives up; how many
   * seats it built. */
  async function failEachSeat(env: Awaited<ReturnType<typeof connected>>) {
    let seat = 0;
    while (useVoice.getState().status === "joined") {
      await until(() => expect(env.peers[seat]?.audio).toBeTruthy());
      env.peers[seat]!.setTransportState("send", "failed");
      // The ICE restart's deadline, then the rebuild's backoff.
      await vi.advanceTimersByTimeAsync(15_000);
      seat += 1;
    }
    return seat;
  }

  it("GEL-237: a join whose media never connects ends as blocked on the person's side", async () => {
    const env = await connected();
    expect(await failEachSeat(env)).toBe(8);
    expect(useVoice.getState().lostCall?.cause).toBe("networkBlocked");
    expect(messages(env.errors)).toEqual([
      "Verbindung blockiert. Prüfe Firewall und VPN.",
    ]);
  });

  it("GEL-237: a join whose media connected once is not called blocked", async () => {
    const env = await connected();
    env.peers[0]!.setTransportState("send", "connected");
    const lost = Date.now();
    // GEL-290: it keeps trying for minutes, not seven times.
    expect(await failEachSeat(env)).toBeGreaterThan(8);
    expect(Date.now() - lost).toBeGreaterThanOrEqual(LOST_SEAT_BUDGET_MS);
    expect(useVoice.getState().lostCall?.cause).toBe("connectionLost");
    expect(messages(env.errors)).toEqual([
      "Verbindung verloren. Tritt noch einmal bei.",
    ]);
  });

  it("GEL-237: a media server that stops answering ends the call as not responding", async () => {
    // The first seat works; every later socket closes without an answer.
    const env = await connected({ refuseMedia: (index) => index > 0 });
    env.peers[0]!.setTransportState("send", "connected");
    env.closeMedia();
    // GEL-290: a call that worked waits minutes for its server to return.
    await vi.advanceTimersByTimeAsync(60_000);
    expect(useVoice.getState().status).toBe("joined");
    expect(useVoice.getState().connection).toBe("reconnecting");
    await vi.advanceTimersByTimeAsync(LOST_SEAT_BUDGET_MS);
    expect(useVoice.getState().status).toBe("idle");
    expect(useVoice.getState().lostCall?.cause).toBe("serverDown");
    expect(messages(env.errors)).toEqual([
      "Der Sprachserver antwortet nicht. Versuche es später.",
    ]);
  });

  it("GEL-237: a first join the media server leaves unanswered says it is not responding", async () => {
    const env = install({ holdJoin: true });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await vi.advanceTimersByTimeAsync(MEDIA_REQUEST_DEADLINE_MS + 1_000);
    expect(useVoice.getState().status).toBe("idle");
    expect(useVoice.getState().lostCall?.cause).toBe("serverDown");
    expect(messages(env.errors)).toEqual([
      "Der Sprachserver antwortet nicht. Versuche es später.",
    ]);
  });

  it("does not toast each ICE failure but still rebuilds on unauthorized", async () => {
    const env = await connected();
    for (let i = 0; i < 12; i++) env.emitMedia({ op: "err", e: "ice_failed" });
    expect(useVoice.getState().status).toBe("joined");
    expect(env.peers[0]?.closed).toBe(false);
    expect(env.errors).toHaveLength(0);
    env.emitMedia({ op: "err", e: "unauthorized" });
    expect(env.peers[0]?.closed).toBe(true);
    await until(() => expect(env.peers).toHaveLength(2));
    expect(useVoice.getState().status).toBe("joined");
  });

  it("captures camera and screen with the selected profile constraints", async () => {
    useMediaSettings.getState().patch({
      cameraProfile: "economy",
      screenProfile: "detail",
    });
    const env = await connected();
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    expect(env.lastUserMedia()).toEqual({
      audio: false,
      video: videoConstraintsFor("camera", "economy"),
    });
    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).toBeTruthy());
    expect(env.lastDisplayMedia()).toEqual({
      audio: false,
      video: videoConstraintsFor("screen", "detail"),
    });
    const video = env.peers[0]!.senderRows.filter(
      (s) => s.track?.kind === "video",
    );
    await until(() =>
      expect(
        video.map((s) => s.getParameters!().encodings[0]?.maxBitrate),
      ).toEqual([
        videoBitrateCeiling(854, 480, 15),
        videoBitrateCeiling(1920, 1080, 30),
      ]),
    );
    expect(
      video.map((s) => s.getParameters!().encodings[0]?.maxFramerate),
    ).toEqual([15, 30]);

    env.peers[0]!.getStats = async () =>
      video.map((sender, index) => ({
        id: `video-${index}`,
        type: "outbound-rtp",
        kind: "video",
        timestamp: Date.now(),
        trackIdentifier: sender.track!.id,
        bytesSent: 1000,
      }));
    await until(() =>
      expect(useVoiceDiagnostics.getState().latest?.voice?.flows).toHaveLength(
        2,
      ),
    );
    const exported = buildDiagnosticExport();
    const flows = exported.samples.at(-1)!.voice!.flows;
    expect(flows.map((flow) => flow.source)).toEqual(["camera", "screen"]);
    expect(flows.map((flow) => flow.configuredMaxBitrateBps)).toEqual([
      2 * videoBitrateCeiling(854, 480, 15),
      2 * videoBitrateCeiling(1920, 1080, 30),
    ]);
    expect(flows.map((flow) => flow.configuredMaxFps)).toEqual([15, 30]);
    expect(exported.samples.at(-1)?.caps.videoSendBudget).toBe(
      2 * videoBitrateCeiling(854, 480, 15) +
        2 * videoBitrateCeiling(1920, 1080, 30),
    );
    expect(exported.settings.cameraProfile).toBe("economy");
    expect(exported.settings.screenProfile).toBe("detail");
  });

  it("leaves out the camera's full layer as soon as the connection says so", async () => {
    const env = await connected();
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    const peer = env.peers[0]!;
    const camera = peer.sender("v")!;
    const sent = () => camera.getParameters().encodings.map((e) => e.active);
    for (const spared of [true, false]) {
      Object.assign(camera, { sparesFullLayer: spared });
      peer.options.onFullLayer!();
      // Well before the look every 2 s would notice.
      await until(() => expect(sent().includes(false)).toBe(spared), 1_000);
    }
  });

  it("applies 4K/60 to camera and Live and updates the shared upload cap live", async () => {
    useMediaSettings
      .getState()
      .patch({ cameraProfile: "2160p60", screenProfile: "2160p60" });
    const env = await connected();
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    expect(env.lastUserMedia()?.video).toEqual({
      width: { ideal: 3840, max: 3840 },
      height: { ideal: 2160, max: 2160 },
      frameRate: { ideal: 60, max: 60 },
    });
    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).toBeTruthy());
    expect(env.lastDisplayMedia()?.video).toEqual(
      videoConstraintsFor("screen", "2160p60"),
    );
    const video = () =>
      env.peers[0]!.senderRows.filter(
        (sender) => sender.track?.kind === "video",
      );
    await until(() =>
      expect(
        video().map((sender) => sender.getParameters!().encodings[0]),
      ).toEqual(
        Array(2).fill({
          maxBitrate: videoBitrateCeiling(3840, 2160, 60),
          maxFramerate: 60,
          priority: "low",
        }),
      ),
    );
    useMediaSettings.getState().patch({ videoUploadLimit: 9_000_000 });
    await until(() =>
      expect(
        video().map((sender) =>
          sender.getParameters!().encodings.reduce(
            (sum, e) => sum + (e.maxBitrate ?? 0),
            0,
          ),
        ),
      ).toEqual([4_500_000, 4_500_000]),
    );
    const screen = useVoice.getState().localScreen!.getVideoTracks()[0]!;
    const applied = vi.fn(async () => {});
    screen.applyConstraints = applied;
    useMediaSettings.getState().patch({ screenProfile: "1440p24" });
    await until(() =>
      expect(applied).toHaveBeenCalledWith(
        videoConstraintsFor("screen", "1440p24"),
      ),
    );
    await until(() =>
      expect(
        video().map(
          (sender) => sender.getParameters!().encodings[0]?.maxFramerate,
        ),
      ).toEqual([60, 24]),
    );
    const total = video().reduce(
      (sum, sender) =>
        sum + (sender.getParameters!().encodings[0]?.maxBitrate ?? 0),
      0,
    );
    expect(total).toBeLessThanOrEqual(9_000_000);
    expect(
      env.peers[0]!.senderRows.find((sender) => sender.track?.kind === "audio")
        ?.getParameters!().encodings[0]?.maxBitrate,
    ).toBeUndefined();
    expect(useVoice.getState().status).toBe("joined");
  });

  it("applies a live profile on the sender and the track when the browser allows it", async () => {
    const env = await connected();
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    const track = useVoice.getState().localCamera!.getVideoTracks()[0]!;
    let applied: MediaTrackConstraints | undefined;
    (
      track as MediaStreamTrack & {
        applyConstraints?: (next: MediaTrackConstraints) => Promise<void>;
      }
    ).applyConstraints = async (next) => {
      applied = next;
    };
    useMediaSettings.getState().patch({ cameraProfile: "detail" });
    await until(() =>
      expect(useMediaSettings.getState().cameraProfileApply).toBe("live"),
    );
    expect(applied).toEqual(videoConstraintsFor("camera", "detail"));
    const video = env.peers[0]!.senderRows.find(
      (s) => s.track?.kind === "video",
    );
    expect(video?.getParameters?.().encodings[0]?.maxBitrate).toBe(
      videoBitrateCeiling(1920, 1080, 30),
    );
    expect(video?.getParameters?.().encodings[0]?.maxFramerate).toBe(30);
    const audio = env.peers[0]!.senderRows.find(
      (s) => s.track?.kind === "audio",
    );
    expect(audio?.getParameters?.().encodings[0]?.maxBitrate).toBeUndefined();
    expect(useVoice.getState().muted).toBe(false);
    expect(useVoice.getState().deafened).toBe(false);
  });

  it("marks the next stream when applyConstraints is rejected and still caps the sender", async () => {
    const env = await connected();
    toggleMute();
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    const track = useVoice.getState().localCamera!.getVideoTracks()[0]!;
    (
      track as MediaStreamTrack & {
        applyConstraints?: (next: MediaTrackConstraints) => Promise<void>;
      }
    ).applyConstraints = async () => {
      const error = new Error("rejected");
      error.name = "OverconstrainedError";
      throw error;
    };
    useMediaSettings.getState().patch({
      cameraProfile: "economy",
      quality: "high",
    });
    await until(() =>
      expect(useMediaSettings.getState().cameraProfileApply).toBe("next"),
    );
    const video = env.peers[0]!.senderRows.find(
      (s) => s.track?.kind === "video",
    );
    expect(video?.getParameters?.().encodings[0]?.maxBitrate).toBe(
      ECONOMY_CEILING,
    );
    expect(video?.getParameters?.().encodings[0]?.maxFramerate).toBe(15);
    const audio = env.peers[0]!.senderRows.find(
      (s) => s.track?.kind === "audio",
    );
    expect(audio?.getParameters?.().encodings[0]?.maxBitrate).toBeUndefined();
    expect(useVoice.getState().muted).toBe(true);
    expect(useVoice.getState().deafened).toBe(false);
    expect(useVoice.getState().camera).toBe(true);
  });

  it("splits one sender share across simulcast encodings", async () => {
    const env = await connected();
    toggleCamera();
    await until(() =>
      expect(
        env.peers[0]?.senderRows.filter((s) => s.track?.kind === "video"),
      ).toHaveLength(1),
    );
    const video = env.peers[0]!.senderRows.find(
      (s) => s.track?.kind === "video",
    )!;
    video.getParameters!().encodings.push({});
    useMediaSettings.getState().patch({ cameraProfile: "economy" });
    await until(() =>
      expect(video.getParameters!().encodings.map((e) => e.maxBitrate)).toEqual(
        [ECONOMY_CEILING, ECONOMY_CEILING],
      ),
    );
    expect(video.getParameters!().encodings.map((e) => e.maxFramerate)).toEqual(
      [15, 15],
    );
  });

  it("does not reopen the display picker after rejected capture constraints", async () => {
    useMediaSettings
      .getState()
      .patch({ screenProfile: "detail", sourceAudioShare: "on" });
    const error = new Error("profile rejected");
    error.name = "OverconstrainedError";
    const env = install({ displayError: () => error });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers.length).toBe(1));

    toggleShare();
    await until(() => expect(useVoice.getState().sharing).toBe(false));
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(useVoice.getState().status).toBe("joined");
    expect(useVoice.getState().localScreen).toBeNull();
    expect(env.peers[0]?.closed).toBe(false);
  });

  it("keeps the newer budgets when an older profile update resumes", async () => {
    useMediaSettings.getState().patch({ videoUploadLimit: 2_500_000 });
    const env = await connected();
    toggleCamera();
    toggleShare();
    await until(() =>
      expect(videoBitrates(env.peers[0])).toEqual([1_250_000, 1_250_000]),
    );
    const camera = env.peers[0]!.senderRows.find(
      (sender) => sender.track?.kind === "video",
    )!;
    const held = holdNextSetParameters(camera);
    useMediaSettings.getState().patch({ cameraProfile: "detail" });
    await held.entered;
    useMediaSettings.getState().patch({ cameraProfile: "economy" });
    for (let i = 0; i < 20; i++) await Promise.resolve();
    held.release();
    // Detail then Sparsam, screen stays Ausgewogen. The stale screen share
    // from the Detail pass is 1_538_461.
    await until(() =>
      // The shares of allocateVideoBitrates, each floored per encoding.
      expect(videoBitrates(env.peers[0])).toEqual([454_834, 2_045_164]),
    );
    expect(
      env.peers[0]!.senderRows.filter(
        (sender) => sender.track?.kind === "video",
      ).map((sender) => sender.getParameters?.().encodings[0]?.maxFramerate),
    ).toEqual([15, 30]);
  });

  it("applies a stopped sender's freed budget on the same queue", async () => {
    useMediaSettings.getState().patch({ videoUploadLimit: 2_500_000 });
    const env = await connected();
    toggleCamera();
    toggleShare();
    await until(() =>
      expect(videoBitrates(env.peers[0])).toEqual([1_250_000, 1_250_000]),
    );
    const camera = env.peers[0]!.senderRows.find(
      (sender) => sender.track?.kind === "video",
    )!;
    const held = holdNextSetParameters(camera);
    useMediaSettings.getState().patch({ cameraProfile: "detail" });
    await held.entered;
    toggleShare();
    held.release();
    await until(() => expect(videoBitrates(env.peers[0])).toEqual([2_500_000]));
    expect(useVoice.getState().sharing).toBe(false);
    expect(useVoice.getState().camera).toBe(true);
  });
});

describe("authoritative mediasoup session lifecycle", () => {
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    resetUserVolumesForTests();
    resetLiveVolumesForTests();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });
  async function joined(options?: Parameters<typeof install>[0]) {
    const env = install(options);
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    await until(() => expect(env.peers[0]?.started).toBe(true));
    if (options?.media !== false)
      await until(() => expect(env.peers[0]?.audio).toBeTruthy());
    return env;
  }
  it("joins and publishes without crypto.randomUUID, as on a plain-http origin", async () => {
    const real = globalThis.crypto;
    vi.stubGlobal("crypto", {
      getRandomValues: (bytes: Uint8Array<ArrayBuffer>) =>
        real.getRandomValues(bytes),
    });
    const env = await joined();
    toggleShare();
    await until(() => expect(env.peers[0]!.sender("s")).toBeTruthy());
    const epochs = env.peers[0]!.publicationInputs.map((input) => input.epoch);
    expect(epochs).toHaveLength(2);
    for (const epoch of epochs)
      expect(epoch).toMatch(
        /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
      );
    expect(new Set(epochs).size).toBe(2);
    expect(env.errors).toHaveLength(0);
  });

  it("binds tiles to Consumer owner/k and preserves replacement tiles across stale closures", async () => {
    const env = await joined();
    const seat = env.peers[0]!;
    const first = seat.receive("u-bob", "v", fakeVideoStream("u-cara:s"));
    expect(useVoice.getState().remote["u-bob"]?.v).toBe(first.stream);
    expect(useVoice.getState().remote["u-cara"]).toBeUndefined();
    const current = seat.receive(
      "u-bob",
      "v",
      fakeVideoStream("random-native-stream"),
      "next-camera",
    );
    seat.removeReceived(first);
    expect(useVoice.getState().remote["u-bob"]?.v).toBe(current.stream);
    env.emitSig({ op: "sig", t: "l", s: "srv", c: "voice", u: "u-bob" });
    expect(useVoice.getState().remote["u-bob"]?.v).toBe(current.stream);
    env.emitReady();
    expect(useVoice.getState().remote["u-bob"]?.v).toBe(current.stream);
    seat.removeReceived(current);
    expect(useVoice.getState().remote["u-bob"]?.v).toBeUndefined();
  });
  it("hides an explicitly unpublished source while preserving another publisher", async () => {
    const env = await joined();
    const a = env.peers[0]!.receive("u-bob", "v", fakeVideoStream("native-a"));
    const b = env.peers[0]!.receive("u-cara", "v", fakeVideoStream("native-b"));
    env.emitSig({
      op: "sig",
      t: "u",
      s: "srv",
      c: "voice",
      u: "u-bob",
      k: "v",
    });
    expect(useVoice.getState().remote["u-bob"]?.v).toBeUndefined();
    expect(useVoice.getState().remote["u-cara"]?.v).toBe(b.stream);
    expect(trackStopped(a.track)).toBe(false);
  });
  it("keeps a listening seat after microphone denial without publishing any source", async () => {
    const env = await joined({ media: false });
    await until(() => expect(env.errors).toHaveLength(1));
    expect(useVoice.getState().status).toBe("joined");
    expect(env.peers[0]!.closed).toBe(false);
    expect(env.peers[0]!.senderRows).toHaveLength(0);
    expect(env.mediaSent.some((f) => f.op === "produce")).toBe(false);
    const source = env.peers[0]!.receive(
      "u-bob",
      "v",
      fakeVideoStream("received"),
    );
    expect(useVoice.getState().remote["u-bob"]?.v).toBe(source.stream);
  });
  it("keeps the existing muted capture and Producer after a codec change is rejected", async () => {
    let rejectReplacement = false;
    const env = await joined({
      produceError: (kind) =>
        rejectReplacement && kind === "a"
          ? new Error("unsupported_codec")
          : undefined,
    });
    const sender = env.peers[0]!.sender("a")!;
    const track = sender.track;
    toggleMute();
    rejectReplacement = true;
    useMediaSettings.getState().patch({ economyMode: true, quality: "phone" });
    await until(() => expect(env.errors).toHaveLength(1));
    expect(env.peers[0]!.sender("a")).toBe(sender);
    expect(env.peers[0]!.audio).toBe(track);
    expect(track?.enabled).toBe(false);
    expect(trackStopped(track)).toBe(false);
    expect(env.getUserMediaCalls()).toBe(1);
    expect(useVoice.getState().status).toBe("joined");
    expect(
      env.mediaSent.filter((f) => f.op === "produce").at(-1),
    ).toMatchObject({
      expectedOldProducerId: sender.producerId,
      epoch: env.peers[0]!.publicationInputs.find((x) => x.kind === "a")!.epoch,
    });
  });
  it("recovers send and receive ICE independently and cancels both deadlines on connection", async () => {
    const env = await joined();
    const seat = env.peers[0]!;
    seat.setTransportState("send", "failed");
    seat.setTransportState("recv", "failed");
    seat.setTransportState("send", "failed");
    await vi.advanceTimersByTimeAsync(0);
    expect(seat.restartCalls).toEqual(["send", "recv"]);
    seat.setTransportState("send", "connected");
    seat.setTransportState("recv", "connected");
    await vi.advanceTimersByTimeAsync(15000);
    expect(env.peers).toHaveLength(1);
    expect(env.getUserMediaCalls()).toBe(1);
    expect(useVoice.getState().status).toBe("joined");
  });
  it("reports the connection from joining through ICE and socket recovery", async () => {
    const env = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    expect(useVoice.getState().connection).toBe("connecting");
    await until(() => expect(env.peers[0]?.started).toBe(true));
    expect(useVoice.getState().connection).toBe("connected");
    const seat = env.peers[0]!;
    seat.setTransportState("send", "disconnected");
    seat.setTransportState("recv", "failed");
    expect(useVoice.getState().connection).toBe("reconnecting");
    // One direction back is not the call back.
    seat.setTransportState("send", "connected");
    expect(useVoice.getState().connection).toBe("reconnecting");
    seat.setTransportState("recv", "connected");
    expect(useVoice.getState().connection).toBe("connected");
    env.closeMedia();
    expect(useVoice.getState().connection).toBe("reconnecting");
    await until(() => expect(env.peers[1]?.started).toBe(true));
    expect(useVoice.getState().connection).toBe("connected");
    expect(useVoice.getState().status).toBe("joined");
    leaveVoice();
    expect(useVoice.getState().connection).toBe("idle");
  });
  it("keeps a call whose recovery gave up, to join it again", async () => {
    const env = await joined({
      ticketError: (index) => (index > 0 ? new Error("offline") : undefined),
    });
    env.closeMedia();
    await vi.advanceTimersByTimeAsync(60_000);
    const state = useVoice.getState();
    expect(state.status).toBe("idle");
    expect(state.connection).toBe("failed");
    // Offline, no seat reached the media server: no cause to name.
    expect(state.lostCall).toEqual({
      serverId: "srv",
      channelId: "voice",
      channelName: "Voice",
      cause: "connectionLost",
    });
    expect(messages(env.errors)).toContain(
      "Verbindung verloren. Tritt noch einmal bei.",
    );
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    expect(useVoice.getState().lostCall).toBeNull();
    expect(useVoice.getState().connection).toBe("connecting");
    // Put away instead of joined again.
    leaveVoice();
    useVoice.setState({
      connection: "failed",
      lostCall: {
        serverId: "srv",
        channelId: "voice",
        channelName: "Voice",
        cause: "connectionLost",
      },
    });
    dismissLostCall();
    expect(useVoice.getState()).toMatchObject({
      connection: "idle",
      lostCall: null,
    });
  });
  it("offers no rejoin for a refusal", async () => {
    install({
      ticketError: () => new ApiError("forbidden", 403, "forbidden"),
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    await until(() => expect(useVoice.getState().status).toBe("idle"));
    expect(useVoice.getState().connection).toBe("idle");
    expect(useVoice.getState().lostCall).toBeNull();
  });
  it("says when the microphone is refused or missing", async () => {
    const refused = await joined({
      media: false,
      mediaError: () =>
        new DOMException("Permission denied", "NotAllowedError"),
    });
    await until(() => expect(useVoice.getState().mic).toBe("denied"));
    expect(refused.peers[0]?.audio).toBeFalsy();
    leaveVoice();
    expect(useVoice.getState().mic).toBe("live");
    resetVoiceForTests();
    await joined({
      media: false,
      mediaError: () => new DOMException("none", "NotFoundError"),
    });
    await until(() => expect(useVoice.getState().mic).toBe("unavailable"));
  });
  it("falls back to the default microphone when the live one is unplugged", async () => {
    useMediaSettings.getState().patch({ audioInputId: "headset" });
    const env = await joined();
    const sending = env.peers[0]!.audio;
    const lost = env.streams[0]!.getAudioTracks()[0]!;
    expect(useVoice.getState().mic).toBe("live");
    lost.dispatchEvent(new Event("ended"));
    expect(useVoice.getState().mic).toBe("unavailable");
    expect(messages(env.errors)).toEqual([
      "Mikrofon getrennt, jetzt läuft das Standardgerät.",
    ]);
    await until(() => expect(env.peers[0]!.audio).not.toBe(sending));
    expect(useVoice.getState().mic).toBe("live");
    expect(env.getUserMediaCalls()).toBe(2);
    // The chosen device stays chosen for when it is back.
    expect(useMediaSettings.getState().audioInputId).toBe("headset");
    // A stopped capture is no loss.
    leaveVoice();
    lost.dispatchEvent(new Event("ended"));
    expect(env.errors).toHaveLength(1);
  });
  it("switches back to the chosen microphone when it is plugged in again", async () => {
    let inputs = ["default", "headset"];
    const devices = stubInputs(() => inputs);
    useMediaSettings.getState().patch({ audioInputId: "headset" });
    const env = await joined();
    inputs = ["default"];
    devices.dispatchEvent(new Event("devicechange"));
    await until(() => expect(env.getUserMediaCalls()).toBe(2));
    expect(messages(env.errors)).toEqual([
      "Mikrofon getrennt, jetzt läuft das Standardgerät.",
    ]);
    // The browser ends the old track as well: said once.
    env.streams[0]!.getAudioTracks()[0]!.dispatchEvent(new Event("ended"));
    await until(() =>
      expect(env.peers[0]!.audio).toBe(env.streams[1]!.getAudioTracks()[0]),
    );
    inputs = ["default", "headset"];
    devices.dispatchEvent(new Event("devicechange"));
    await until(() => expect(env.getUserMediaCalls()).toBe(3));
    expect(env.errors).toHaveLength(1);
  });
  it("takes the chosen microphone once it appears, without calling it lost", async () => {
    let inputs = ["default", "webcam"];
    const devices = stubInputs(() => inputs);
    useMediaSettings.getState().patch({ audioInputId: "headset" });
    const env = await joined({
      mediaStreamFor: (index) => {
        const stream = fakeStream(`mic-${index}`);
        // The chosen headset is not there yet: the first capture is the
        // system default.
        const deviceId = index === 0 ? "default" : "headset";
        Object.assign(stream.getAudioTracks()[0]!, {
          getSettings: () => ({ deviceId }),
        });
        return stream;
      },
    });
    // Another device coming or going is no loss of the one in use.
    inputs = ["default"];
    devices.dispatchEvent(new Event("devicechange"));
    await vi.advanceTimersByTimeAsync(0);
    expect(env.getUserMediaCalls()).toBe(1);
    expect(env.errors).toHaveLength(0);
    inputs = ["default", "headset"];
    devices.dispatchEvent(new Event("devicechange"));
    await until(() =>
      expect(env.peers[0]!.audio).toBe(env.streams[1]!.getAudioTracks()[0]),
    );
    expect(env.errors).toHaveLength(0);
    // Now it is the one in use, and unplugging it is a loss.
    inputs = ["default"];
    devices.dispatchEvent(new Event("devicechange"));
    await until(() => expect(env.getUserMediaCalls()).toBe(3));
    expect(messages(env.errors)).toEqual([
      "Mikrofon getrennt, jetzt läuft das Standardgerät.",
    ]);
  });
  it("uses a microphone plugged in during a call that had none", async () => {
    let inputs: string[] = [];
    const devices = stubInputs(() => inputs);
    const env = install({
      mediaError: (index) =>
        index === 0 ? new DOMException("none", "NotFoundError") : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    await until(() => expect(useVoice.getState().mic).toBe("unavailable"));
    // Another device without a microphone changes nothing.
    devices.dispatchEvent(new Event("devicechange"));
    await vi.advanceTimersByTimeAsync(0);
    expect(env.getUserMediaCalls()).toBe(1);
    inputs = ["default"];
    devices.dispatchEvent(new Event("devicechange"));
    await until(() =>
      expect(env.peers[0]!.audio).toBe(env.streams[1]!.getAudioTracks()[0]),
    );
    expect(useVoice.getState().mic).toBe("live");
  });
  it("retries a busy microphone only when the inputs change", async () => {
    let inputs = ["default"];
    const devices = stubInputs(() => inputs);
    const env = install({
      mediaError: (index) =>
        index === 0 ? new DOMException("busy", "NotReadableError") : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Voice" });
    await until(() => expect(useVoice.getState().mic).toBe("unavailable"));
    await vi.advanceTimersByTimeAsync(0);
    // Speakers or a webcam without a microphone: the same inputs, no retry.
    devices.dispatchEvent(new Event("devicechange"));
    await vi.advanceTimersByTimeAsync(0);
    devices.dispatchEvent(new Event("devicechange"));
    await vi.advanceTimersByTimeAsync(0);
    expect(env.getUserMediaCalls()).toBe(1);
    expect(env.errors).toHaveLength(1);
    inputs = ["default", "headset"];
    devices.dispatchEvent(new Event("devicechange"));
    await until(() =>
      expect(env.peers[0]!.audio).toBe(env.streams[1]!.getAudioTracks()[0]),
    );
  });
  it("follows the system default microphone when it changes", async () => {
    const devices = new EventTarget();
    let defaultGroup = "laptop";
    vi.stubGlobal("navigator", {
      mediaDevices: Object.assign(devices, {
        enumerateDevices: async () => [
          { kind: "audioinput", deviceId: "default", groupId: defaultGroup },
          { kind: "audioinput", deviceId: "laptop-mic", groupId: "laptop" },
          { kind: "audioinput", deviceId: "headset-mic", groupId: "headset" },
        ],
      }),
    });
    const env = await joined({
      mediaStreamFor: (index) => {
        const stream = fakeStream(`mic-${index}`);
        const groupId = index === 0 ? "laptop" : "headset";
        Object.assign(stream.getAudioTracks()[0]!, {
          getSettings: () => ({ deviceId: "default", groupId }),
        });
        return stream;
      },
    });
    // A device change that leaves the default where it is: no new capture.
    devices.dispatchEvent(new Event("devicechange"));
    await vi.advanceTimersByTimeAsync(0);
    expect(env.getUserMediaCalls()).toBe(1);
    defaultGroup = "headset";
    devices.dispatchEvent(new Event("devicechange"));
    await until(() =>
      expect(env.peers[0]!.audio).toBe(env.streams[1]!.getAudioTracks()[0]),
    );
    expect(env.errors).toEqual([]);
  });
  it("lets headset buttons mute and hang up while in a call", async () => {
    const handlers = new Map<string, (() => void) | null>();
    const active: boolean[] = [];
    vi.stubGlobal("navigator", {
      mediaSession: {
        setActionHandler: (action: string, handler: (() => void) | null) =>
          handlers.set(action, handler),
        setMicrophoneActive: (on: boolean) => {
          active.push(on);
        },
      },
    });
    await joined();
    expect(active).toEqual([true]);
    handlers.get("togglemicrophone")!();
    expect(useVoice.getState().muted).toBe(true);
    expect(active).toEqual([true, false]);
    handlers.get("hangup")!();
    expect(useVoice.getState().status).toBe("idle");
    expect(handlers.get("togglemicrophone")).toBeNull();
    expect(handlers.get("hangup")).toBeNull();
  });
  it("bounds ICE recovery and rebuilds with the same capture and preferences", async () => {
    const env = await joined();
    const mic = env.peers[0]!.audio;
    toggleMute();
    env.peers[0]!.setTransportState("recv", "failed");
    await vi.advanceTimersByTimeAsync(11000);
    expect(env.peers).toHaveLength(2);
    expect(env.peers[1]!.audio).toBe(mic);
    expect(mic?.enabled).toBe(false);
    expect(env.getUserMediaCalls()).toBe(1);
    expect(env.peers[0]!.closed).toBe(true);
    expect(useVoice.getState().muted).toBe(true);
  });
  it("gates source audio on explicit Watch and keeps source volume independent while Deafen wins", async () => {
    const elements = playback();
    const env = await joined();
    const seat = env.peers[0]!;
    const audio = seat.receive("u-bob", "sa", fakeStream("looks-like-voice"));
    const video = seat.receive("u-bob", "s", fakeVideoStream("random-id"));
    expect(
      elements.filter((el) => el.attributes["data-source-audio"]),
    ).toHaveLength(0);
    expect(useVoice.getState().remote["u-bob"]?.s).toBeUndefined();
    toggleSourceWatch("u-bob");
    const el = elements.find(
      (candidate) => candidate.attributes["data-source-audio"] === "s",
    )!;
    expect(el.srcObject).toBe(audio.stream);
    expect(useVoice.getState().remote["u-bob"]?.s).toBe(video.stream);
    useMediaSettings
      .getState()
      .patch({ sourceAudioVolume: 0.3, outputVolume: 0.8 });
    expect(el.volume).toBe(0.3);
    useMediaSettings
      .getState()
      .patch({ outputVolume: 0.1, sourceAudioMuted: true });
    expect(el.volume).toBe(0.3);
    expect(el.muted).toBe(true);
    toggleDeafen();
    expect(el.volume).toBe(0);
    toggleDeafen();
    expect(el.volume).toBe(0.3);
    expect(el.muted).toBe(true);
    toggleSourceWatch("u-bob");
    expect(el.srcObject).toBeNull();
    expect(el.pause).toHaveBeenCalled();
    toggleSourceWatch("u-bob");
    expect(
      elements.filter((candidate) => candidate.srcObject === audio.stream),
    ).toHaveLength(1);
  });
  it("sets one Live's sound alone and lowers all Lives without touching voices (GEL-215)", async () => {
    const elements = playback();
    const env = await joined();
    const seat = env.peers[0]!;
    const of = (source: { stream: MediaStream }) =>
      elements.find((el) => el.srcObject === source.stream)!;
    const voice = of(seat.receive("u-bob", "a", fakeStream("voice")));
    const watched = (owner: string) => {
      const audio = seat.receive(owner, "sa", fakeStream(`${owner}-live`));
      seat.receive(owner, "s", fakeVideoStream(`${owner}-picture`));
      toggleSourceWatch(owner);
      return of(audio);
    };
    const bob = watched("u-bob");
    const cara = watched("u-cara");
    useMediaSettings
      .getState()
      .patch({ sourceAudioVolume: 0.5, outputVolume: 0.8 });

    useLiveVolumes.getState().setVolume("u-bob", 1.6);
    expect(bob.volume).toBeCloseTo(0.8);
    expect(cara.volume).toBeCloseTo(0.5);

    useLiveVolumes.getState().setMuted("u-bob", true);
    expect([bob.muted, cara.muted, voice.muted]).toEqual([true, false, false]);
    useLiveVolumes.getState().setMuted("u-bob", false);

    useLiveVolumes.setState({ ducking: 0.25 });
    expect(bob.volume).toBeCloseTo(0.2);
    expect(cara.volume).toBeCloseTo(0.125);
    expect(voice.volume).toBeCloseTo(0.8);
    useLiveVolumes.setState({ ducking: 1 });
    expect(bob.volume).toBeCloseTo(0.8);
  });
  it("plays each participant at their own volume, mutes locally and lets Deafen win", async () => {
    const elements = playback();
    const env = await joined();
    const bob = env.peers[0]!.receive("u-bob", "a", fakeStream("bob"));
    const cara = env.peers[0]!.receive("u-cara", "a", fakeStream("cara"));
    const of = (source: { stream: MediaStream }) =>
      elements.find((el) => el.srcObject === source.stream)!;
    expect(of(bob)).not.toBe(of(cara));
    expect(of(bob).attributes["data-voice"]).toBe("u-bob");

    useMediaSettings.getState().patch({ outputVolume: 0.8 });
    useUserVolumes.getState().setVolume("u-bob", 0.5);
    expect(of(bob).volume).toBeCloseTo(0.4);
    expect(of(cara).volume).toBeCloseTo(0.8);

    useUserVolumes.getState().setMuted("u-cara", true);
    expect(of(cara).muted).toBe(true);
    expect(of(bob).muted).toBe(false);

    toggleDeafen();
    expect(of(bob).volume).toBe(0);
    expect(of(bob).muted).toBe(true);
    toggleDeafen();
    expect(of(bob).volume).toBeCloseTo(0.4);
    expect(of(bob).muted).toBe(false);
    expect(of(cara).muted).toBe(true);

    useUserVolumes.getState().reset("u-cara");
    expect(of(cara).muted).toBe(false);
    expect(of(cara).volume).toBeCloseTo(0.8);

    // A participant joining later starts at their remembered volume.
    leaveVoice();
    expect(elements.every((el) => el.srcObject === null)).toBe(true);
    const again = await joined();
    const back = again.peers[0]!.receive("u-bob", "a", fakeStream("bob-2"));
    expect(of(back).volume).toBeCloseTo(0.4);
  });
  it("keeps one subscription to the per-user levels across rebinds", async () => {
    let active = 0;
    const subscribe = useUserVolumes.subscribe;
    vi.spyOn(useUserVolumes, "subscribe").mockImplementation((listener) => {
      active += 1;
      const unsubscribe = subscribe(listener);
      return () => {
        active -= 1;
        unsubscribe();
      };
    });
    await joined();
    expect(active).toBe(1);
    leaveVoice();
    resetVoiceForTests();
    expect(active).toBe(0);
    await joined();
    configureVoice({});
    expect(active).toBe(1);
  });
  /** `blocked`: contexts start suspended and cannot resume (no gesture). */
  function boostAudio(blocked = false) {
    class Node {
      connect() {}
      disconnect() {}
    }
    const param = () => ({ value: 0 });
    const contexts: Context[] = [];
    class Context {
      state: AudioContextState = blocked ? "suspended" : "running";
      currentTime = 0;
      closed = false;
      gains: Array<{ gain: { value: number } }> = [];
      sources: MediaStream[] = [];
      resumable = !blocked;
      constructor() {
        contexts.push(this);
      }
      createDynamicsCompressor() {
        return Object.assign(new Node(), {
          threshold: param(),
          knee: param(),
          ratio: param(),
          attack: param(),
          release: param(),
        });
      }
      createMediaStreamDestination() {
        return Object.assign(new Node(), { stream: { id: "boost" } });
      }
      createGain() {
        const gain = Object.assign(new Node(), {
          gain: {
            value: 1,
            setTargetAtTime(value: number) {
              this.value = value;
            },
          },
        });
        this.gains.push(gain);
        return gain;
      }
      createMediaStreamSource(stream: MediaStream) {
        this.sources.push(stream);
        return new Node();
      }
      resume() {
        if (!this.resumable) return new Promise<void>(() => {});
        this.state = "running";
        return Promise.resolve();
      }
      async suspend() {
        this.state = "suspended";
      }
      async close() {
        this.closed = true;
      }
    }
    class Stream {
      constructor(private tracks: MediaStreamTrack[] = []) {}
      getTracks() {
        return [...this.tracks];
      }
      getAudioTracks() {
        return this.tracks.filter((track) => track.kind === "audio");
      }
      getVideoTracks() {
        return [];
      }
      addTrack(track: MediaStreamTrack) {
        if (!this.tracks.includes(track)) this.tracks.push(track);
      }
      removeTrack(track: MediaStreamTrack) {
        this.tracks = this.tracks.filter((item) => item !== track);
      }
    }
    vi.stubGlobal("AudioContext", Context);
    vi.stubGlobal("MediaStream", Stream);
    return contexts;
  }
  it("plays conversations above 100 % through a Web Audio boost and below it on the element", async () => {
    const elements = playback();
    const env = await joined();
    const contexts = boostAudio();
    env.peers[0]!.receive("u-bob", "a", fakeStream("bob"));
    const voice = elements.find((el) => el.srcObject)!;
    expect(voice.volume).toBe(1);
    expect(contexts).toHaveLength(0);

    useMediaSettings.getState().patch({ outputVolume: 1.5 });
    expect(voice.muted).toBe(true);
    const ctx = contexts[0]!;
    // The 1st gain is the limiter's makeup trim, the 2nd the element's.
    expect(ctx.gains[1]!.gain.value).toBe(1.5);
    expect(ctx.sources).toHaveLength(1);
    const out = elements.find(
      (el) => (el.srcObject as { id?: string } | null)?.id === "boost",
    )!;
    await until(() => expect(out.play).toHaveBeenCalled());

    // A second speaker joins the boosted mix.
    env.peers[0]!.receive("u-cara", "a", fakeStream("cara"));
    expect(ctx.sources).toHaveLength(2);

    // An output-device change reaches the boost output too.
    const setSinkId = vi.fn(async () => {});
    Object.assign(out, { setSinkId });
    useMediaSettings.getState().patch({ audioOutputId: "headset" });
    expect(setSinkId).toHaveBeenCalledWith("headset");

    toggleDeafen();
    expect(voice.muted).toBe(true);
    expect(voice.volume).toBe(0);
    expect(ctx.state).toBe("suspended");
    toggleDeafen();
    expect(voice.muted).toBe(true);
    expect(ctx.gains.at(-1)!.gain.value).toBe(1.5);

    // Down to 80 % and back reuses the idle context.
    useMediaSettings.getState().patch({ outputVolume: 0.8 });
    expect(voice.muted).toBe(false);
    expect(voice.volume).toBe(0.8);
    expect(ctx.state).toBe("suspended");
    useMediaSettings.getState().patch({ outputVolume: 1.5 });
    expect(voice.muted).toBe(true);
    await until(() => expect(ctx.state).toBe("running"));
    expect(contexts).toHaveLength(1);
    expect(ctx.closed).toBe(false);
  });
  it("plays at 100 % while the browser blocks the boost and boosts again on the click", async () => {
    const elements = playback();
    const env = await joined();
    const contexts = boostAudio(true);
    env.peers[0]!.receive("u-bob", "a", fakeStream("bob"));
    const voice = elements.find((el) => el.srcObject)!;
    useMediaSettings.getState().patch({ outputVolume: 1.5 });
    const ctx = contexts[0]!;
    expect(voice.muted).toBe(true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(useVoice.getState().playbackBlocked).toBe(true);
    expect(voice.muted).toBe(false);
    expect(voice.volume).toBe(1);
    // Slider moves do not mute it again before the click.
    useMediaSettings.getState().patch({ outputVolume: 1.8 });
    expect(voice.muted).toBe(false);

    ctx.resumable = true;
    retryPlayback();
    expect(voice.muted).toBe(true);
    await until(() => expect(useVoice.getState().playbackBlocked).toBe(false));
    expect(ctx.gains.at(-1)!.gain.value).toBe(1.8);
  });
  it("boosts one participant above 100 % and leaves the others on their element", async () => {
    const elements = playback();
    const env = await joined();
    const contexts = boostAudio();
    env.peers[0]!.receive("u-bob", "a", fakeStream("bob"));
    env.peers[0]!.receive("u-cara", "a", fakeStream("cara"));
    // Each microphone plays from a stream of its own here.
    const of = (userId: string) =>
      elements.find((el) => el.attributes["data-voice"] === userId)!;
    useMediaSettings.getState().patch({ outputVolume: 0.9 });
    useUserVolumes.getState().setVolume("u-bob", 2);
    const ctx = contexts[0]!;
    // The 1st gain is the limiter's makeup trim, the 2nd Bob's.
    expect(ctx.gains[1]!.gain.value).toBeCloseTo(1.8);
    expect(ctx.sources).toHaveLength(1);
    expect(of("u-bob").muted).toBe(true);
    expect(of("u-cara").muted).toBe(false);
    expect(of("u-cara").volume).toBeCloseTo(0.9);
    useUserVolumes.getState().setVolume("u-bob", 1);
    expect(of("u-bob").muted).toBe(false);
    expect(of("u-bob").volume).toBeCloseTo(0.9);
  });
  it("retries blocked source playback on the user gesture and ignores late failure after Consumer close", async () => {
    const elements = playback();
    const env = await joined();
    toggleSourceWatch("u-bob");
    const source = env.peers[0]!.receive("u-bob", "sa", fakeStream("source"));
    const el = elements.find(
      (candidate) => candidate.srcObject === source.stream,
    )!;
    el.play.mockRejectedValueOnce(new Error("NotAllowedError"));
    retryPlayback();
    await until(() => expect(useVoice.getState().playbackBlocked).toBe(true));
    retryPlayback();
    await until(() => expect(useVoice.getState().playbackBlocked).toBe(false));
    let reject!: (e: Error) => void;
    el.play.mockImplementationOnce(
      () =>
        new Promise((_resolve, no) => {
          reject = no;
        }),
    );
    retryPlayback();
    env.peers[0]!.removeReceived(source);
    reject(new Error("detached"));
    await Promise.resolve();
    await Promise.resolve();
    expect(el.srcObject).toBeNull();
    expect(useVoice.getState().playbackBlocked).toBe(false);
  });
  it("replays call audio when the page is shown again after an interruption", async () => {
    const elements = playback();
    let onVisibility: (() => void) | undefined;
    const page = {
      visibilityState: "visible",
      addEventListener: (type: string, listener: () => void) => {
        if (type === "visibilitychange") onVisibility = listener;
      },
      removeEventListener: () => undefined,
      querySelectorAll: () => [],
    };
    vi.stubGlobal("document", page);
    const env = await joined();
    toggleSourceWatch("u-bob");
    const source = env.peers[0]!.receive("u-bob", "sa", fakeStream("source"));
    const el = elements.find(
      (candidate) => candidate.srcObject === source.stream,
    )!;
    el.play.mockClear();
    expect(onVisibility).toBeTypeOf("function");

    // A phone call or the lock screen hides the page and pauses the element.
    page.visibilityState = "hidden";
    onVisibility!();
    expect(el.play).not.toHaveBeenCalled();
    page.visibilityState = "visible";
    onVisibility!();
    expect(el.play).toHaveBeenCalledTimes(1);
    expect(useVoice.getState().playbackBlocked).toBe(false);

    // A browser that wants a gesture first raises the "Ton starten" recovery.
    el.play.mockRejectedValueOnce(
      Object.assign(new Error("gesture"), { name: "NotAllowedError" }),
    );
    onVisibility!();
    await until(() => expect(useVoice.getState().playbackBlocked).toBe(true));
    retryPlayback();
    await until(() => expect(useVoice.getState().playbackBlocked).toBe(false));

    leaveVoice();
    el.play.mockClear();
    onVisibility!();
    expect(el.play).not.toHaveBeenCalled();
    expect(useVoice.getState().playbackBlocked).toBe(false);
  });

  it("ends only source audio first and then stops both captures when the parent video ends", async () => {
    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    const env = await joined();
    toggleShare();
    await until(() => expect(env.peers[0]?.sender("sa")).toBeTruthy());
    const capture = useVoice.getState().localScreen!;
    capture.getAudioTracks()[0]!.dispatchEvent(new Event("ended"));
    await until(() => expect(env.peers[0]?.sender("sa")).toBeUndefined());
    expect(useVoice.getState().sourceAudio.s).toBe("ended");
    expect(useVoice.getState().localScreen).toBe(capture);
    expect(trackStopped(capture.getVideoTracks()[0])).toBe(false);
    capture.getVideoTracks()[0]!.dispatchEvent(new Event("ended"));
    expect(useVoice.getState().localScreen).toBeNull();
    expect(streamStopped(capture)).toBe(true);
    expect(trackStopped(env.peers[0]!.audio)).toBe(false);
  });
});

describe("display-source audio", () => {
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    vi.unstubAllGlobals();
    trackSeq = 0;
  });

  async function joined(options?: Parameters<typeof install>[0]) {
    const env = install(options);
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(env.peers[0]?.audio).toBeTruthy());
    return env;
  }

  it("captures a Live's video and browser audio once and publishes separate music, preserving the mic", async () => {
    useMediaSettings
      .getState()
      .patch({ sourceAudioShare: "on", quality: "phone" });
    const elements = playback();
    const env = await joined();
    const mic = env.streams[0]?.getAudioTracks()[0];
    toggleShare();
    await until(() =>
      expect(
        env.mediaSent.some(
          (frame) => frame.op === "produce" && frame.k === "sa",
        ),
      ).toBe(true),
    );
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(env.lastDisplayMedia()?.audio).toEqual({
      echoCancellation: false,
      noiseSuppression: false,
      autoGainControl: false,
      channelCount: 2,
    });
    const capture = useVoice.getState().localScreen!;
    const audio = capture.getAudioTracks()[0]!;
    const sourceSender = env.peers[0]?.senderRows.find(
      (sender) => sender.track === audio,
    );
    expect(
      sourceSender?.getParameters?.().encodings[0]?.maxBitrate,
    ).toBeUndefined();
    expect(
      env.peers[0]?.senderRows
        .find((sender) => sender.track === mic)
        ?.getParameters?.().encodings[0]?.maxBitrate,
    ).toBeUndefined();
    expect(
      (audio as MediaStreamTrack & { contentHint: string }).contentHint,
    ).toBe("music");
    const manifests = env.mediaSent.filter((frame) => frame.op === "produce");
    expect(manifests.slice(-2).map((frame) => frame.k)).toEqual(["s", "sa"]);
    expect(
      elements.every((el) => !el.srcObject?.getTracks().includes(audio)),
    ).toBe(true);
    toggleMute();
    expect(mic?.enabled).toBe(false);
    expect(audio.enabled).toBe(true);
    leaveVoice();
    expect(streamStopped(capture)).toBe(true);
  });

  it("continues video with an unavailable-audio status when the browser supplies no audio", async () => {
    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    const env = await joined({
      displayStreamFor: () => fakeVideoStream("without-audio"),
    });
    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).toBeTruthy());
    expect(useVoice.getState().sourceAudio.s).toBe("unavailable");
    expect(useVoice.getState().sharing).toBe(true);
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(
      env.mediaSent.some((frame) => frame.op === "produce" && frame.k === "sa"),
    ).toBe(false);
    expect(env.errors).toEqual([]);
  });

  it("preserves capture, subscriptions and source preferences on media reconnect without a new picker", async () => {
    useMediaSettings.getState().patch({
      sourceAudioShare: "on",
      sourceAudioVolume: 0.4,
      sourceAudioMuted: true,
    });
    const env = await joined();
    toggleSourceWatch("u-bob");
    toggleShare();
    await until(() =>
      expect(
        env.mediaSent.some(
          (frame) => frame.op === "produce" && frame.k === "sa",
        ),
      ).toBe(true),
    );
    const capture = useVoice.getState().localScreen!;
    env.closeMedia();
    await until(() => expect(env.peers.length).toBe(2));
    await until(() =>
      expect(
        env.peers[1]?.senderRows.some(
          (sender) => sender.track === capture.getAudioTracks()[0],
        ),
      ).toBe(true),
    );
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(useVoice.getState().localScreen).toBe(capture);
    expect(streamStopped(capture)).toBe(false);
    expect(
      env.mediaSent.filter((frame) => frame.op === "w" && frame.on),
    ).toHaveLength(2);
    expect(useMediaSettings.getState()).toMatchObject({
      sourceAudioShare: "on",
      sourceAudioVolume: 0.4,
      sourceAudioMuted: true,
    });
  });

  it("cleans both source tracks after rejected source-audio production while keeping the microphone", async () => {
    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    const capture = fakeVideoStream("rejected-source", true);
    const env = await joined({
      displayStreamFor: () => capture,
      produceError: (kind) =>
        kind === "sa" ? new Error("negotiation_failed") : undefined,
    });
    toggleShare();
    await until(() =>
      expect(
        env.mediaSent.some(
          (frame) => frame.op === "produce" && frame.k === "sa",
        ),
      ).toBe(true),
    );
    const mic = env.streams[0]!.getAudioTracks()[0];
    await until(() => expect(useVoice.getState().localScreen).toBeNull());
    expect(streamStopped(capture)).toBe(true);
    expect(trackStopped(mic)).toBe(false);
    expect(useVoice.getState().status).toBe("joined");
    expect(useVoice.getState().sourceAudio.s).toBe("off");
  });

  it("ends a Live the media server refuses for want of go_live, and asks for a new seat before the next one", async () => {
    const capture = fakeVideoStream("stale-ticket", false);
    const env = await joined({
      displayStreamFor: () => capture,
      produceError: (kind) =>
        kind === "s" ? new Error("forbidden") : undefined,
    });
    toggleShare();
    await until(() => expect(env.errors).toHaveLength(1));
    expect(useVoice.getState().localScreen).toBeNull();
    expect(streamStopped(capture)).toBe(true);
    expect(useVoice.getState().status).toBe("joined");
    expect(env.errors.map((error) => (error as Error).message)).toEqual([
      "Tritt neu bei, um live zu gehen.",
    ]);
    toggleShare();
    expect(useVoice.getState().sharing).toBe(false);
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(
      env.sent.some(
        (frame) => frame.op === "sig" && frame.t === "p" && frame.k === "s",
      ),
    ).toBe(false);
  });

  it("falls back on the granted display track without reopening capture", async () => {
    useMediaSettings
      .getState()
      .patch({ screenProfile: "detail", sourceAudioShare: "on" });
    const stream = fakeVideoStream("fallback", true);
    const rejection = new Error("size");
    rejection.name = "OverconstrainedError";
    const apply = vi
      .fn()
      .mockRejectedValueOnce(rejection)
      .mockResolvedValue(undefined);
    stream.getVideoTracks()[0]!.applyConstraints = apply;
    const env = await joined({ displayStreamFor: () => stream });
    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).toBe(stream));
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(apply.mock.calls.map((call) => call[0])).toEqual([
      videoConstraintsFor("screen", "detail"),
      videoConstraintsFor("screen", "balanced"),
    ]);
    expect(streamStopped(stream)).toBe(false);
    expect(useVoice.getState().sourceAudio.s).toBe("sharing");
  });

  it("stops a granted video/audio capture immediately when leaving during profile application", async () => {
    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    const stream = fakeVideoStream("pending-profile", true);
    const gate = Promise.withResolvers<void>();
    const apply = vi.fn(() => gate.promise);
    stream.getVideoTracks()[0]!.applyConstraints = apply;
    const env = await joined({ displayStreamFor: () => stream });
    toggleShare();
    await until(() => expect(apply).toHaveBeenCalled());
    leaveVoice();
    expect(streamStopped(stream)).toBe(true);
    gate.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(useVoice.getState().localScreen).toBeNull();
    expect(
      env.mediaSent.some((frame) => frame.op === "produce" && frame.k === "sa"),
    ).toBe(false);
  });

  /** "p" and "u" the gateway heard for one source kind. */
  const announced = (env: ReturnType<typeof install>, kind: TrackKind) =>
    env.sent.flatMap((frame) =>
      frame.op === "sig" && "k" in frame && frame.k === kind ? [frame.t] : [],
    );

  it("asks the browser for no sound while the user has not chosen it", async () => {
    const env = await joined({
      displayStreamFor: (_index, constraints) =>
        fakeVideoStream("as-asked", Boolean(constraints.audio)),
    });
    toggleShare();
    await until(() => expect(env.peers[0]?.sender("s")).toBeTruthy());
    expect(env.lastDisplayMedia()?.audio).toBe(false);
    expect(useVoice.getState().sourceAudio.s).toBe("off");
    expect(env.peers[0]?.sender("sa")).toBeUndefined();
  });

  it("takes the sound out of a running share at once; a browser adds none without a new picker", async () => {
    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    const env = await joined();
    toggleShare();
    await until(() => expect(env.peers[0]?.sender("sa")).toBeTruthy());
    const capture = useVoice.getState().localScreen!;
    const video = env.peers[0]!.sender("s");

    useMediaSettings.getState().patch({ sourceAudioShare: "off" });
    await until(() => expect(env.peers[0]?.sender("sa")).toBeUndefined());
    expect(trackStopped(capture.getAudioTracks()[0])).toBe(true);
    expect(trackStopped(capture.getVideoTracks()[0])).toBe(false);
    // Switched off is not "ended": no notice about lost sound.
    expect(useVoice.getState().sourceAudio.s).toBe("off");
    expect(useVoice.getState().localScreen).toBe(capture);
    expect(env.peers[0]!.sender("s")).toBe(video);
    expect(announced(env, "sa")).toEqual(["p", "u"]);
    expect(announced(env, "s")).toEqual(["p"]);

    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    await Promise.resolve();
    await Promise.resolve();
    expect(env.getDisplayMediaCalls()).toBe(1);
    expect(useVoice.getState().sourceAudio.s).toBe("off");
    expect(env.peers[0]?.sender("sa")).toBeUndefined();
    expect(env.errors).toEqual([]);
  });

  it("forgets that the browser gave no sound once the user switches it off", async () => {
    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    await joined({ displayStreamFor: () => fakeVideoStream("without-audio") });
    toggleShare();
    await until(() =>
      expect(useVoice.getState().sourceAudio.s).toBe("unavailable"),
    );
    useMediaSettings.getState().patch({ sourceAudioShare: "off" });
    expect(useVoice.getState().sourceAudio.s).toBe("off");
    expect(useVoice.getState().sharing).toBe(true);
  });

  it("does not announce sound that was switched off while its publish was under way", async () => {
    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    const answer = Promise.withResolvers<void>();
    const env = await joined({
      gateProduce: (kind) => (kind === "sa" ? answer.promise : undefined),
    });
    toggleShare();
    await until(() =>
      expect(
        env.mediaSent.some(
          (frame) => frame.op === "produce" && frame.k === "sa",
        ),
      ).toBe(true),
    );
    const capture = useVoice.getState().localScreen!;
    useMediaSettings.getState().patch({ sourceAudioShare: "off" });
    expect(trackStopped(capture.getAudioTracks()[0])).toBe(true);
    expect(announced(env, "sa")).toEqual(["u"]);

    // The producer that arrives after all is closed, not announced.
    answer.resolve();
    await until(() =>
      expect(env.mediaSent.some((frame) => frame.op === "closeProducer")).toBe(
        true,
      ),
    );
    expect(env.peers[0]?.sender("sa")).toBeUndefined();
    expect(announced(env, "sa")).toEqual(["u"]);
    expect(useVoice.getState().participants["u-self"]?.pubs).toEqual([
      "a",
      "s",
    ]);
    expect(useVoice.getState().sourceAudio.s).toBe("off");
    // The video is not part of it.
    expect(env.peers[0]?.sender("s")).toBeTruthy();
    expect(trackStopped(capture.getVideoTracks()[0])).toBe(false);
    expect(useVoice.getState().sharing).toBe(true);
    expect(env.errors).toEqual([]);
  });

  it("shares no sound that was switched off while the picker was open", async () => {
    useMediaSettings.getState().patch({ sourceAudioShare: "on" });
    const picker = Promise.withResolvers<void>();
    const stream = fakeVideoStream("picked-late", true);
    const env = await joined({
      holdDisplay: picker.promise,
      displayStreamFor: () => stream,
    });
    toggleShare();
    await Promise.resolve();
    useMediaSettings.getState().patch({ sourceAudioShare: "off" });
    picker.resolve();
    await until(() => expect(env.peers[0]?.sender("s")).toBeTruthy());
    expect(env.lastDisplayMedia()?.audio).toBeTruthy();
    expect(trackStopped(stream.getAudioTracks()[0])).toBe(true);
    expect(trackStopped(stream.getVideoTracks()[0])).toBe(false);
    expect(useVoice.getState().sourceAudio.s).toBe("off");
    expect(
      env.mediaSent.some((frame) => frame.op === "produce" && frame.k === "sa"),
    ).toBe(false);
  });
});

describe("voice session reset", () => {
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    trackSeq = 0;
    vi.restoreAllMocks();
  });

  it("leaves nothing of a call behind; only the epochs move on", async () => {
    const { peers } = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(peers[0]?.sender("a")).toBeTruthy());
    toggleMute();
    toggleCamera();
    await until(() => expect(useVoice.getState().localCamera).toBeTruthy());
    const before = voiceSessionForTests().current;
    expect(before.bound).toBe(true);
    expect(before.seat.connection).not.toBeNull();
    expect(before.micEpoch).toBeGreaterThan(0);

    resetVoiceForTests();

    const { current, fresh, epochs } = voiceSessionForTests();
    expect(current).not.toBe(before);
    expect(Object.keys(current).sort()).toEqual(Object.keys(fresh).sort());
    for (const key of Object.keys(current) as (keyof typeof current)[]) {
      const value = current[key];
      if (epochs.includes(key)) {
        expect(value, key).toBe(before[key]);
      } else if (typeof value === "object" && value !== null) {
        expect(value, key).not.toBe(before[key]);
        if (value instanceof Map || value instanceof Set)
          expect(value.size, key).toBe(0);
      } else {
        expect(value, key).toEqual(fresh[key]);
      }
    }
    expect(current.seat.generation).toBe(0);
    expect(current.seatRetry.active).toBe(false);
    expect(current.receivedAudio.playbackBlocked).toBe(false);
    expect(useVoice.getState().status).toBe("idle");
  });
});

const LOUNGE = { serverId: "srv", channelId: "voice", channelName: "Lounge" };

function joins(sent: ClientFrame[]) {
  return sent.filter((frame) => frame.op === "sig" && frame.t === "j");
}

/** A page with its own sessionStorage; `reload` keeps the storage and
 * starts the voice module afresh, as a reload does. */
function page() {
  const store = new Map<string, string>();
  const sessionStorage = {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => void store.set(key, value),
    removeItem: (key: string) => void store.delete(key),
  };
  const target = Object.assign(new EventTarget(), { sessionStorage });
  vi.stubGlobal("window", target);
  return {
    store,
    /** Whether leaving the page now would make the browser ask. */
    asksBeforeLeaving: () => {
      const event = new Event("beforeunload", { cancelable: true });
      target.dispatchEvent(event);
      return event.defaultPrevented;
    },
    reload: () => {
      target.dispatchEvent(new Event("pagehide"));
      const kept = new Map(store);
      resetVoiceForTests();
      store.clear();
      for (const [key, value] of kept) store.set(key, value);
    },
  };
}

describe("GEL-290: a call is an intention that outlives interruptions", () => {
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    useToasts.setState({ toasts: [] });
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("rejoins the same channel after a reload, muted and deafened as before, and says so", async () => {
    const tab = page();
    install();
    joinVoice(LOUNGE);
    toggleDeafen();
    expect(tab.asksBeforeLeaving()).toBe(true);
    tab.reload();
    // The device's start flags say otherwise; the tab's call wins.
    useMediaSettings
      .getState()
      .patch({ joinMuted: false, joinDeafened: false });

    const f = install();
    resumeCall("u-self");
    expect(useVoice.getState()).toMatchObject({
      status: "joined",
      serverId: "srv",
      channelId: "voice",
      muted: true,
      deafened: true,
    });
    expect(joins(f.sent)).toEqual([
      { op: "sig", t: "j", s: "srv", c: "voice" },
    ]);
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    const [notice] = useToasts.getState().toasts;
    expect(notice?.message).toBe("Wieder im Anruf in Lounge");
    expect(notice?.action?.label).toBe("Verlassen");
    notice!.action!.onClick();
    expect(useVoice.getState().status).toBe("idle");
  });

  it("keeps an open microphone open, and a muted one muted after undeafening", () => {
    const tab = page();
    install();
    joinVoice(LOUNGE);
    toggleMute();
    toggleDeafen();
    toggleDeafen();
    tab.reload();
    install();
    resumeCall("u-self");
    expect(useVoice.getState()).toMatchObject({ muted: true, deafened: false });
  });

  it("does not rejoin after leaving on purpose", () => {
    const tab = page();
    install();
    joinVoice(LOUNGE);
    leaveVoice();
    expect(tab.asksBeforeLeaving()).toBe(false);
    tab.reload();
    const f = install();
    resumeCall("u-self");
    expect(useVoice.getState().status).toBe("idle");
    expect(joins(f.sent)).toEqual([]);
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("does not rejoin a channel the server refused", () => {
    const tab = page();
    const first = install();
    joinVoice(LOUNGE);
    first.emitErr({ op: "err", e: "forbidden", s: "srv", c: "voice" });
    expect(useVoice.getState().status).toBe("idle");
    tab.reload();
    const f = install();
    resumeCall("u-self");
    expect(joins(f.sent)).toEqual([]);
  });

  it("does not rejoin after five minutes, for another account, or twice", () => {
    for (const [userId, later] of [
      ["u-self", REJOIN_WINDOW_MS + 1],
      ["u-other", 0],
    ] as const) {
      const tab = page();
      install();
      joinVoice(LOUNGE);
      tab.reload();
      vi.advanceTimersByTime(later);
      const f = install();
      resumeCall(userId);
      expect(joins(f.sent), userId).toEqual([]);
      resumeCall("u-self");
      expect(joins(f.sent), userId).toEqual([]);
      resetVoiceForTests();
    }
  });

  it("does not join in a duplicated tab while the first one is still in the call", () => {
    const tab = page();
    install();
    joinVoice(LOUNGE);
    // A duplicate copies the storage of a page that never went away.
    const copy = new Map(tab.store);
    resetVoiceForTests();
    for (const [key, value] of copy) tab.store.set(key, value);
    const f = install();
    resumeCall("u-self");
    expect(joins(f.sent)).toEqual([]);
  });

  it("keeps rebuilding a lost connection while the network is away and is back at once with the gateway", async () => {
    let offline = false;
    const f = install({
      ticketError: () =>
        offline ? new ApiError("network", 0, "offline") : undefined,
    });
    joinVoice(LOUNGE);
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    f.peers[0]!.setTransportState("send", "connected");
    f.peers[0]!.setTransportState("recv", "connected");
    offline = true;
    f.closeMedia();
    // Far past the seven quick tries: still in the call, reconnecting.
    await vi.advanceTimersByTimeAsync(90_000);
    expect(useVoice.getState()).toMatchObject({
      status: "joined",
      connection: "reconnecting",
      lostCall: null,
    });
    expect(f.errors).toEqual([]);
    const tries = f.ticketCalls();
    offline = false;
    f.emitReady();
    // The next try does not wait out the backoff.
    await vi.advanceTimersByTimeAsync(0);
    expect(f.ticketCalls()).toBe(tries + 1);
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(useVoice.getState().status).toBe("joined");
  });
});

describe("GEL-1106: the media server restarts", () => {
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("looks for it every second, one try at a time, and is back with the first that answers", async () => {
    let down = false;
    const f = install({ refuseMedia: () => down });
    joinVoice(LOUNGE);
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    f.peers[0]!.setTransportState("send", "connected");
    f.peers[0]!.setTransportState("recv", "connected");
    const before = f.ticketCalls();
    down = true;
    f.closeMedia();
    // At 0.25, 0.75, 1.75 and 2.75 s.
    await vi.advanceTimersByTimeAsync(3_000);
    expect(f.ticketCalls() - before).toBe(4);
    down = false;
    await vi.advanceTimersByTimeAsync(1_000);
    expect(f.ticketCalls() - before).toBe(5);
    expect(f.peers[1]?.audio).toBeTruthy();
    expect(useVoice.getState()).toMatchObject({
      status: "joined",
      connection: "connected",
    });
  });
});

describe("GEL-304: a call moved to another device of the account", () => {
  const MOVED: AccountFrame = { op: "vm", s: "srv", c: "elsewhere" };

  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    useToasts.setState({ toasts: [] });
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("ends the call here without a leave, forgets it and says so, joining or joined", async () => {
    for (const joined of [false, true]) {
      const tab = page();
      const f = install();
      joinVoice(LOUNGE);
      if (joined) {
        f.emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
        await until(() => expect(f.peers[0]?.audio).toBeTruthy());
      }
      const before = f.sent.length;

      f.emitAccount(MOVED);

      expect(useVoice.getState().status, `joined: ${joined}`).toBe("idle");
      expect(f.sent.slice(before)).toEqual([]);
      expect(f.peers.every((peer) => peer.closed)).toBe(true);
      // The seat now belongs to the other device; the gateway moves it.
      expect(
        voiceOf(useVoiceRoster.getState().byServer, "srv", "u-self"),
      ).not.toBeNull();
      expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual(
        ["Der Anruf läuft jetzt auf einem anderen Gerät."],
      );
      expect(tab.asksBeforeLeaving()).toBe(false);
      tab.reload();
      const after = install();
      resumeCall("u-self");
      expect(joins(after.sent)).toEqual([]);
      resetVoiceForTests();
      resetVoiceRoster();
      useToasts.setState({ toasts: [] });
    }
  });

  it("drops the rejoin a reload still holds", () => {
    const tab = page();
    install();
    joinVoice(LOUNGE);
    tab.reload();
    const f = install();

    f.emitAccount(MOVED);
    resumeCall("u-self");

    expect(useVoice.getState().status).toBe("idle");
    expect(joins(f.sent)).toEqual([]);
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("changes nothing outside a call", () => {
    page();
    const f = install();

    f.emitAccount(MOVED);

    expect(useVoice.getState()).toEqual(IDLE_VOICE);
    expect(f.sent).toEqual([]);
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("asks the other devices to leave on the take-over join only, not when it is sent again", () => {
    const f = install();
    joinVoice({ ...LOUNGE, takeOver: true });
    f.emitReady();
    expect(joins(f.sent)).toStrictEqual([
      { op: "sig", t: "j", s: "srv", c: "voice", x: true },
      { op: "sig", t: "j", s: "srv", c: "voice" },
    ]);
  });

  it("joins without asking the other devices to leave otherwise", () => {
    const f = install();
    joinVoice(LOUNGE);
    expect(joins(f.sent)).toStrictEqual([
      { op: "sig", t: "j", s: "srv", c: "voice" },
    ]);
  });
});

describe("GEL-350: the page comes back after the system paused it", () => {
  const BACK = "Der Anruf war unterbrochen. Du bist wieder dabei.";
  const MOVED = "Der Anruf läuft jetzt auf einem anderen Gerät.";
  const ME = { u: "u-self", c: "voice" };
  const BOB = { u: "u-bob", c: "voice" };

  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    useToasts.setState({ toasts: [] });
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  const messages = () =>
    useToasts.getState().toasts.map((toast) => toast.message);

  /** A call that is still connecting, in a page that can be hidden and
   * shown. */
  function joining(
    opts?: Parameters<typeof install>[0],
    visibilityState = "visible",
  ) {
    page();
    let onVisibility = () => {};
    const shownPage = {
      visibilityState,
      addEventListener: (type: string, listener: () => void) => {
        if (type === "visibilitychange") onVisibility = listener;
      },
      removeEventListener: () => undefined,
      querySelectorAll: () => [],
    };
    vi.stubGlobal("document", shownPage);
    const f = install(opts);
    joinVoice(LOUNGE);
    f.emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    const turn = (visibilityState: string) => {
      shownPage.visibilityState = visibilityState;
      onVisibility();
    };
    return {
      ...f,
      hide: () => turn("hidden"),
      show: () => turn("visible"),
    };
  }

  /** The same with the call connected. */
  async function running(opts?: Parameters<typeof install>[0]) {
    const f = joining(opts);
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    expect(useVoice.getState().connection).toBe("connected");
    return f;
  }

  it("joins again once the media connection is found gone, still muted, and says so", async () => {
    const f = await running();
    toggleMute();
    f.hide();
    f.silenceGateway();
    f.closeMedia();
    f.show();
    // Where the account sits is not known yet.
    await vi.advanceTimersByTimeAsync(5_000);
    expect(f.gatewayReconnects()).toBe(1);
    expect(f.peers).toHaveLength(1);
    const sent = f.sent.length;

    f.reopenGateway([BOB]);

    expect(joins(f.sent.slice(sent))).toHaveLength(1);
    expect(messages()).toEqual([]);
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(useVoice.getState()).toMatchObject({
      connection: "connected",
      status: "joined",
      channelId: "voice",
      muted: true,
    });
    expect(messages()).toEqual([BACK]);
  });

  it("notices a media connection that is found gone only after the page came back", async () => {
    const f = await running();
    f.hide();
    f.show();
    f.closeMedia();
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(messages()).toEqual([BACK]);
  });

  it("takes neither silent people nor a page that kept its connections for a pause", async () => {
    const f = await running();
    f.emitSig({ op: "sig", t: "r", s: "srv", snap: [ME, BOB] } as SigEvent);
    f.hide();
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    const sent = f.sent.length;
    f.show();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(joins(f.sent.slice(sent))).toEqual([]);
    expect(f.peers).toHaveLength(1);
    expect(f.gatewayReconnects()).toBe(0);
    expect(messages()).toEqual([]);
  });

  it("joins a call that was given up in the background again, once", async () => {
    let refused = true;
    const f = await running({ refuseMedia: (index) => index > 0 && refused });
    f.hide();
    f.closeMedia();
    await until(
      () => expect(useVoice.getState().lostCall).not.toBeNull(),
      10 * 60_000,
    );
    useToasts.setState({ toasts: [] });
    const before = joins(f.sent).length;

    f.show();

    expect(useVoice.getState().status).toBe("joined");
    expect(joins(f.sent)).toHaveLength(before + 1);
    // It fails again: the user decides from here.
    await until(
      () => expect(useVoice.getState().lostCall).not.toBeNull(),
      10 * 60_000,
    );
    refused = false;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(useVoice.getState().status).toBe("idle");
    expect(joins(f.sent)).toHaveLength(before + 1);
    expect(messages()).not.toContain(BACK);
  });

  it("makes up for a rebuild that came due while the account's place was asked for", async () => {
    for (const due of ["in the hold", "before it"]) {
      const f = await running();
      f.hide();
      // The path is dead, and the media socket does not say so.
      f.peers[0]!.setTransportState("send", "failed");
      if (due === "before it") await vi.advanceTimersByTimeAsync(10_000);
      f.silenceGateway();
      f.show();
      await vi.advanceTimersByTimeAsync(11_000);
      expect(f.peers, due).toHaveLength(1);

      f.reopenGateway([BOB]);

      await until(() => expect(f.peers[1]?.audio, due).toBeTruthy());
      expect(useVoice.getState().connection, due).toBe("connected");
      expect(messages(), due).toEqual([BACK]);
      resetVoiceForTests();
      resetVoiceRoster();
      useToasts.setState({ toasts: [] });
    }
  });

  it("needs no rebuild once the path came back while the account's place was asked for", async () => {
    const f = await running();
    f.hide();
    f.peers[0]!.setTransportState("send", "failed");
    f.silenceGateway();
    f.show();
    await vi.advanceTimersByTimeAsync(11_000);
    f.peers[0]!.setTransportState("send", "connected");
    f.reopenGateway([BOB]);
    await vi.advanceTimersByTimeAsync(20_000);
    expect(f.peers).toHaveLength(1);
    expect(useVoice.getState().connection).toBe("connected");
  });

  it("keeps a rebuild that waits its turn when the page comes back", async () => {
    const f = await running();
    f.hide();
    f.peers[0]!.setTransportState("send", "failed");
    // The restart's deadline has passed, the rebuild waits 250 ms.
    await vi.advanceTimersByTimeAsync(10_100);
    expect(f.peers).toHaveLength(1);
    f.show();
    await until(() => expect(f.peers[1]?.audio).toBeTruthy());
    expect(messages()).toEqual([BACK]);
  });

  it("leaves the lost seat before it joins again", async () => {
    // The media server is away until the call is given up.
    let away = false;
    const f = await running({ refuseMedia: () => away });
    const sent = f.sent.length;
    const seatFrames = () =>
      f.sent
        .slice(sent)
        .flatMap((frame) =>
          frame.op === "sig" && (frame.t === "j" || frame.t === "l")
            ? [frame.t]
            : [],
        );
    f.hide();
    f.show();
    away = true;
    const off = useVoice.subscribe((next) => {
      if (next.lostCall) away = false;
    });
    f.closeMedia();
    await until(() => expect(seatFrames()).not.toEqual([]), 10 * 60_000);
    off();
    expect(seatFrames()).toEqual(["l", "j"]);
    expect(
      voiceOf(useVoiceRoster.getState().byServer, "srv", "u-self"),
    ).not.toBeNull();
    await until(() => expect(messages()).toContain(BACK));
    expect(useVoice.getState().status).toBe("joined");
  });

  it("does not join again when the account sits in a call on another device", async () => {
    for (const server of ["srv", "other"]) {
      const f = await running();
      f.hide();
      f.silenceGateway();
      f.closeMedia();
      f.show();
      const sent = f.sent.length;

      f.reopenGateway([{ u: "u-self", c: "elsewhere" }], server);

      expect(useVoice.getState().status, server).toBe("idle");
      expect(messages(), server).toEqual([MOVED]);
      await vi.advanceTimersByTimeAsync(60_000);
      expect(joins(f.sent.slice(sent)), server).toEqual([]);
      expect(f.peers, server).toHaveLength(1);
      resetVoiceForTests();
      resetVoiceRoster();
      useToasts.setState({ toasts: [] });
    }
  });

  it("stays in the call when the account sat in another one as well before the pause", async () => {
    const f = await running();
    const elsewhere = [{ u: "u-self", c: "stage" }, BOB];
    f.hide();
    applyVoiceSig({
      op: "sig",
      t: "r",
      s: "other",
      snap: elsewhere,
    } as SigEvent);
    f.silenceGateway();
    f.closeMedia();
    f.show();
    f.reopenGateway(elsewhere, "other");
    f.emitSig({ op: "sig", t: "r", s: "srv", snap: [BOB] } as SigEvent);
    await until(() => expect(messages()).toEqual([BACK]));
    expect(useVoice.getState()).toMatchObject({
      status: "joined",
      channelId: "voice",
    });
  });

  it("stays in the call when the account joins another one as well, long after the gateway was silent", async () => {
    for (const shown of [false, true]) {
      const f = await running();
      f.hide();
      f.silenceGateway();
      if (shown) f.show();
      f.reopenGateway([BOB]);
      await vi.advanceTimersByTimeAsync(shown ? 10_000 : 60 * 60_000);

      f.emitSig({
        op: "sig",
        t: "r",
        s: "other",
        snap: [{ u: "u-self", c: "stage" }],
      } as SigEvent);

      expect(useVoice.getState(), `shown: ${shown}`).toMatchObject({
        status: "joined",
        connection: "connected",
        channelId: "voice",
      });
      expect(messages(), `shown: ${shown}`).toEqual([]);
      resetVoiceForTests();
      resetVoiceRoster();
    }
  });

  it("ends the call when another server's roster names the account just after its own", async () => {
    for (const lost of [false, true]) {
      const f = await running();
      f.hide();
      f.silenceGateway();
      if (lost) f.closeMedia();
      f.show();
      f.reopenGateway([BOB]);
      // Also when the call is connected again by then.
      if (lost) await until(() => expect(messages()).toEqual([BACK]));
      else await vi.advanceTimersByTimeAsync(2_000);
      f.emitSig({
        op: "sig",
        t: "r",
        s: "other",
        snap: [{ u: "u-self", c: "stage" }],
      } as SigEvent);
      expect(useVoice.getState().status, `lost: ${lost}`).toBe("idle");
      expect(messages().at(-1), `lost: ${lost}`).toBe(MOVED);
      resetVoiceForTests();
      resetVoiceRoster();
      useToasts.setState({ toasts: [] });
    }
  });

  /** The system pauses the hidden page, then the user comes back to it.
   * `taken`: the account sits in a call on another device by then. Returns
   * what the app says and the joins it sends. */
  async function pauseAndReturn(
    f: ReturnType<typeof joining>,
    taken: boolean,
  ): Promise<{ said: string[]; again: ClientFrame[] }> {
    useToasts.setState({ toasts: [] });
    f.silenceGateway();
    f.closeMedia();
    const sent = f.sent.length;
    const peers = f.peers.length;
    f.show();
    await vi.advanceTimersByTimeAsync(5_000);
    // Nothing before it is known where the account sits.
    expect(joins(f.sent.slice(sent))).toEqual([]);
    expect(f.peers).toHaveLength(peers);
    f.reopenGateway(taken ? [{ u: "u-self", c: "elsewhere" }] : [BOB]);
    await until(() => expect(messages()).not.toEqual([]));
    const said = messages();
    await vi.advanceTimersByTimeAsync(60_000);
    return { said, again: joins(f.sent.slice(sent)) };
  }

  it("follows a call that connects only after the page was hidden", async () => {
    for (const taken of [true, false]) {
      const f = joining();
      f.hide();
      await until(() => expect(f.peers[0]?.audio).toBeTruthy());

      const { said, again } = await pauseAndReturn(f, taken);

      expect(said).toEqual([taken ? MOVED : BACK]);
      expect(again).toHaveLength(taken ? 0 : 1);
      expect(useVoice.getState().status).toBe(taken ? "idle" : "joined");
      resetVoiceForTests();
      resetVoiceRoster();
      useToasts.setState({ toasts: [] });
    }
  });

  it("follows a call that a moderator moves while the page is hidden", async () => {
    for (const taken of [true, false]) {
      const f = await running();
      f.hide();
      f.emitAccount({ op: "vr", s: "srv", c: "voice", to: "stage" });
      f.emitSig({ op: "sig", t: "j", s: "srv", c: "stage", u: "u-self" });
      await until(() => expect(f.peers[1]?.audio).toBeTruthy());

      const { said, again } = await pauseAndReturn(f, taken);

      expect(said).toEqual([taken ? MOVED : BACK]);
      expect(again).toEqual(
        taken ? [] : [{ op: "sig", t: "j", s: "srv", c: "stage" }],
      );
      expect(useVoice.getState().status).toBe(taken ? "idle" : "joined");
      resetVoiceForTests();
      resetVoiceRoster();
      useToasts.setState({ toasts: [] });
    }
  });

  it("follows a call that a hidden page joins", async () => {
    // As after a reload in the background.
    const f = joining(undefined, "hidden");
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    expect(await pauseAndReturn(f, true)).toEqual({ said: [MOVED], again: [] });
  });

  it("joins again after a second pause too when the call had connected in between", async () => {
    let refused = false;
    const f = await running({ refuseMedia: () => refused });
    const giveUp = async () => {
      refused = true;
      f.closeMedia();
      await until(
        () => expect(useVoice.getState().lostCall).not.toBeNull(),
        10 * 60_000,
      );
      refused = false;
    };
    f.hide();
    await giveUp();
    f.show();
    // The phone is locked again before the new seat connects.
    expect(useVoice.getState().connection).toBe("connecting");
    f.hide();
    await until(() => expect(useVoice.getState().connection).toBe("connected"));
    await giveUp();
    const sent = f.sent.length;
    f.show();
    expect(joins(f.sent.slice(sent))).toHaveLength(1);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("leaves a call alone that was lost before the page was hidden", async () => {
    let refused = false;
    const f = await running({ refuseMedia: () => refused });
    refused = true;
    f.closeMedia();
    await until(
      () => expect(useVoice.getState().lostCall).not.toBeNull(),
      10 * 60_000,
    );
    refused = false;
    const sent = f.sent.length;
    f.hide();
    f.show();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(joins(f.sent.slice(sent))).toEqual([]);
    expect(useVoice.getState().status).toBe("idle");
  });

  it("does not take the seat back from another tab", async () => {
    const f = await running();
    f.hide();
    useVoice.setState({
      ...IDLE_VOICE,
      connection: "failed",
      lostCall: { ...LOUNGE, cause: "seatConflict" },
    });
    const sent = f.sent.length;
    f.show();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(joins(f.sent.slice(sent))).toEqual([]);
    expect(useVoice.getState().status).toBe("idle");
  });

  it("tells its own old seat in the channel from another device's by whether it goes", async () => {
    for (const goes of [true, false]) {
      const f = await running();
      f.hide();
      f.silenceGateway();
      f.closeMedia();
      f.show();
      f.reopenGateway([ME, BOB]);
      const sent = f.sent.length;
      await vi.advanceTimersByTimeAsync(14_000);
      expect(joins(f.sent.slice(sent))).toEqual([]);
      if (goes) f.emitSig({ op: "sig", t: "l", s: "srv", ...ME });
      await until(() => expect(messages()).toHaveLength(1), 10_000);
      expect(messages()).toEqual([goes ? BACK : MOVED]);
      expect(joins(f.sent.slice(sent))).toHaveLength(goes ? 1 : 0);
      expect(useVoice.getState().status).toBe(goes ? "joined" : "idle");
      resetVoiceForTests();
      resetVoiceRoster();
      useToasts.setState({ toasts: [] });
    }
  });

  it("goes on when the server does not say where the account sits", async () => {
    const f = await running();
    f.hide();
    f.silenceGateway();
    f.closeMedia();
    f.show();
    f.emitReady();
    await until(() => expect(f.peers[1]?.audio).toBeTruthy(), 20_000);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("stays out of a call the user left before the answer came", async () => {
    const f = await running();
    f.hide();
    f.silenceGateway();
    f.closeMedia();
    f.show();
    leaveVoice();
    const sent = f.sent.length;
    f.reopenGateway([{ u: "u-self", c: "elsewhere" }]);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(useVoice.getState().status).toBe("idle");
    expect(joins(f.sent.slice(sent))).toEqual([]);
    expect(messages()).toEqual([]);
  });
});

describe("GEL-145: a moderator in the call", () => {
  /** What the server holds for the user, read when a ticket is minted. */
  let held = { muted: false, deafened: false };
  const install = () =>
    installCall({ grants: () => ({ a: !held.muted, v: true }) });
  const self = (sig: Partial<SigEvent>): SigEvent => ({
    op: "sig",
    t: "j",
    s: "srv",
    c: "voice",
    u: "u-self",
    ...sig,
  });
  /** A moderator changes the stored state: the gateway says so, the media
   * server drops the seat. */
  const moderate = (
    f: ReturnType<typeof install>,
    kind: "sm" | "sd",
    on: boolean,
  ) => {
    held = { ...held, [kind === "sm" ? "muted" : "deafened"]: on };
    f.emitSig(self({ t: kind, on }));
    f.emitMedia({ op: "err", e: "unauthorized" });
  };
  const flags = (sent: ClientFrame[]) =>
    sent.flatMap((frame) =>
      frame.op === "sig" && frame.t !== "j" && frame.t !== "l"
        ? [
            `${frame.t}${"k" in frame ? ` ${frame.k}` : ""}${"on" in frame ? ` ${frame.on}` : ""}`,
          ]
        : [],
    );
  const toasts = () =>
    useToasts.getState().toasts.map((toast) => toast.message);

  beforeEach(() => setQueryScope("u-self", scopeGeneration()));
  afterEach(() => {
    held = { muted: false, deafened: false };
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    useToasts.setState({ toasts: [] });
    queryClient.clear();
    setQueryScope(null, 0);
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("muted: the microphone goes and stays off and locked; lifted, the user's own choice returns", async () => {
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(self({}));
    await until(() => expect(f.peers[0]?.sender("a")).toBeTruthy());
    await until(() => expect(flags(f.sent)).toEqual(["p a"]));
    const mic = f.streams[0]!;

    moderate(f, "sm", true);
    expect(useVoice.getState()).toMatchObject({ muted: false, modMuted: true });
    expect(streamStopped(mic)).toBe(true);
    expect(flags(f.sent)).toEqual(["p a", "u a"]);
    // The rebuilt seat captures and publishes nothing.
    await until(() => expect(f.ticketCalls()).toBe(2));
    await until(() => expect(useVoice.getState().connection).toBe("connected"));
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(1);
    expect(f.peers.at(-1)?.sender("a")).toBeUndefined();
    // Locked: neither the button nor a shortcut opens it, and no flag of the
    // user's own changes.
    toggleMute();
    expect(useVoice.getState()).toMatchObject({ muted: false, modMuted: true });
    expect(flags(f.sent)).toEqual(["p a", "u a"]);

    moderate(f, "sm", false);
    expect(useVoice.getState().modMuted).toBe(false);
    await until(() =>
      expect(flags(f.sent).filter((flag) => flag === "p a")).toHaveLength(2),
    );
    expect(f.getUserMediaCalls()).toBe(2);
    // Open, as the user left it.
    expect(useVoice.getState().muted).toBe(false);
    expect(f.peers.at(-1)?.audio?.enabled).toBe(true);
  });

  it("keeps a microphone the user had muted muted when the moderator lifts theirs", async () => {
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(self({}));
    await until(() => expect(f.peers[0]?.sender("a")).toBeTruthy());
    toggleMute();
    moderate(f, "sm", true);
    moderate(f, "sm", false);
    await until(() => expect(f.peers.at(-1)?.sender("a")).toBeTruthy());
    expect(useVoice.getState()).toMatchObject({ muted: true, modMuted: false });
    expect(f.peers.at(-1)?.audio?.enabled).toBe(false);
  });

  it("stays in the call through a moderator's quick changes, each of which ends the media seat", async () => {
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(self({}));
    await until(() => expect(f.peers[0]?.sender("a")).toBeTruthy());
    // Six changes within a minute, each ending the media seat, each
    // announced by the gateway: none is a disagreement between the servers.
    for (const [kind, on] of [
      ["sm", true],
      ["sm", false],
      ["sm", true],
      ["sm", false],
      ["sd", true],
      ["sd", false],
    ] as const) {
      moderate(f, kind, on);
      expect(useVoice.getState().status).toBe("joined");
      await until(
        () => expect(useVoice.getState().connection).toBe("connected"),
        10_000,
      );
    }
    expect(useVoice.getState().lostCall).toBeNull();
  });

  it("joins locked when the join says a moderator's mute holds, and captures nothing", async () => {
    held = { muted: true, deafened: false };
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(self({ sm: true }));
    expect(useVoice.getState().modMuted).toBe(true);
    await until(() => expect(useVoice.getState().connection).toBe("connected"));
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(0);
    expect(flags(f.sent)).toEqual([]);
    expect(f.errors).toEqual([]);
  });

  it("deafened: the call goes silent and the headset locks; lifted, it plays again", async () => {
    const elements = playback();
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(self({}));
    await until(() => expect(f.peers[0]?.sender("a")).toBeTruthy());
    const bob = f.peers[0]!.receive("u-bob", "a", fakeStream("bob"));
    const el = () => elements.find((item) => item.srcObject === bob.stream)!;
    expect(el().muted).toBe(false);

    f.emitSig(self({ t: "sd", on: true }));
    expect(useVoice.getState()).toMatchObject({
      deafened: false,
      modDeafened: true,
    });
    expect(el()).toMatchObject({ muted: true, volume: 0 });
    toggleDeafen();
    expect(useVoice.getState().deafened).toBe(false);
    expect(flags(f.sent)).toEqual(["p a"]);

    f.emitSig(self({ t: "sd", on: false }));
    expect(el().muted).toBe(false);
    expect(el().volume).toBeGreaterThan(0);
  });

  it("disconnected: the call ends here without a leave and says from where; joining again works", async () => {
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(self({}));
    await until(() => expect(f.peers[0]?.sender("a")).toBeTruthy());
    const before = f.sent.length;

    f.emitAccount({ op: "vr", s: "srv", c: "voice" });

    expect(useVoice.getState().status).toBe("idle");
    expect(f.sent.slice(before)).toEqual([]);
    expect(f.peers.every((peer) => peer.closed)).toBe(true);
    expect(toasts()).toEqual(["Ein Moderator hat dich von Lounge getrennt."]);
    joinVoice(LOUNGE);
    expect(useVoice.getState().status).toBe("joined");
    expect(joins(f.sent).slice(-1)).toEqual([
      { op: "sig", t: "j", s: "srv", c: "voice" },
    ]);
  });

  it("moved: joins the new channel at once, with the user's own microphone and headset, and says where", async () => {
    queryClient.setQueryData(
      serverKeys.detail("u-self", scopeGeneration(), "srv"),
      {
        id: "srv",
        role: "member",
        permissions: ["join_voice", "speak", "camera", "voice_activity"],
        channels: [{ id: "stage", name: "Bühne" }],
      } as unknown as ServerDetail,
    );
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(self({}));
    await until(() => expect(f.peers[0]?.sender("a")).toBeTruthy());
    toggleDeafen();
    const before = f.sent.length;

    f.emitAccount({ op: "vr", s: "srv", c: "voice", to: "stage" });

    expect(useVoice.getState()).toMatchObject({
      status: "joined",
      serverId: "srv",
      channelId: "stage",
      channelName: "Bühne",
      muted: true,
      deafened: true,
    });
    // No leave of the old channel: the server took that seat already.
    expect(
      f.sent
        .slice(before)
        .filter(
          (frame) => frame.op === "sig" && (frame.t === "j" || frame.t === "l"),
        ),
    ).toEqual([{ op: "sig", t: "j", s: "srv", c: "stage" }]);
    expect(toasts()).toEqual(["Ein Moderator hat dich nach Bühne verschoben."]);
    toggleDeafen();
    expect(useVoice.getState()).toMatchObject({
      muted: false,
      deafened: false,
    });
  });

  it("idle: joins the AFK channel muted and says why; leaving it ends the mute (GEL-198)", async () => {
    queryClient.setQueryData(
      serverKeys.detail("u-self", scopeGeneration(), "srv"),
      {
        id: "srv",
        role: "owner",
        permissions: [],
        afk_channel_id: "pause",
        channels: [{ id: "pause", name: "Pause" }],
      } as unknown as ServerDetail,
    );
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(self({}));
    await until(() => expect(f.peers[0]?.sender("a")).toBeTruthy());

    f.emitAccount({ op: "vr", s: "srv", c: "voice", to: "pause", r: "afk" });

    expect(toasts()).toEqual([
      "Du wurdest wegen Inaktivität in Pause verschoben.",
    ]);
    const { muted, channelId } = useVoice.getState();
    expect({ muted, channelId }).toEqual({ muted: true, channelId: "pause" });
    toggleMute();
    expect(useVoice.getState().muted).toBe(true);

    // Beside "Hierher wechseln" the choice for the next channel changes.
    const start = () => useMediaSettings.getState().joinMuted;
    expect(start()).toBe(false);
    toggleStartMute();
    expect(start()).toBe(true);
    toggleStartMute();
    expect([start(), useVoice.getState().muted]).toEqual([false, true]);

    joinVoice(LOUNGE);
    expect(useVoice.getState().muted).toBe(false);
  });

  it("leaves a call elsewhere alone", () => {
    const f = install();
    joinVoice(LOUNGE);
    f.emitAccount({ op: "vr", s: "srv", c: "other", to: "stage" });
    expect(useVoice.getState().channelId).toBe("voice");
    expect(toasts()).toEqual([]);
  });
});

/** The fake call, outside the block below that wraps it. */
describe("GEL-322: the call of a direct message or a group", () => {
  const ANNA = { serverId: "dm-1", channelId: "dm-1", channelName: "Anna" };
  const joined = { op: "sig", t: "j", s: "dm-1", c: "dm-1" };
  const toasts = () =>
    useToasts.getState().toasts.map((toast) => toast.message);

  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    useToasts.setState({ toasts: [] });
    vi.unstubAllGlobals();
  });

  it("rings on the join that calls only, not when it is sent again", () => {
    const f = install();
    joinVoice({ ...ANNA, ring: true });
    f.emitReady();
    expect(joins(f.sent)).toStrictEqual([{ ...joined, ring: true }, joined]);
  });

  it("joins again after a reload without a ring, and says whose call it is", () => {
    const tab = page();
    install();
    joinVoice({ ...ANNA, ring: true });
    tab.reload();
    const f = install();
    resumeCall("u-self");
    expect(joins(f.sent)).toStrictEqual([joined]);
    expect(toasts()).toEqual(["Wieder im Anruf: Anna"]);
  });

  it.each([
    ["call_over", "Der Anruf ist schon vorbei."],
    ["call_unavailable", "Der Anruf ist gerade nicht möglich."],
    ["blocked", "Du hast diese Person blockiert."],
    ["peer_deleted", "Dieses Konto wurde gelöscht."],
  ])(
    "ends a call refused with %s and says why, on the gateway and at the ticket",
    async (reason, text) => {
      const refused = install();
      joinVoice(ANNA);
      refused.emitErr({
        op: "err",
        e: "forbidden",
        r: reason,
        s: "dm-1",
        c: "dm-1",
      });
      expect(useVoice.getState()).toMatchObject({
        status: "idle",
        lostCall: null,
      });
      expect(messages(refused.errors)).toEqual([text]);
      resetVoiceForTests();

      let tickets = 0;
      const ticket = install({
        ticketError: () => {
          tickets += 1;
          return new ApiError(
            reason as ApiErrorCode,
            403,
            errorMessage(reason as ApiErrorCode),
          );
        },
      });
      joinVoice(ANNA);
      await until(() => expect(useVoice.getState().status).toBe("idle"));
      expect(messages(ticket.errors)).toEqual([text]);
      expect(useVoice.getState().lostCall).toBeNull();
      expect(tickets).toBe(1);
    },
  );

  it("ends the call the user may no longer be in, naming no moderator", () => {
    const f = install();
    joinVoice(ANNA);
    f.emitAccount({ op: "vr", s: "dm-1", c: "dm-1", r: "call_closed" });
    expect(useVoice.getState().status).toBe("idle");
    expect(toasts()).toEqual(["Du bist nicht mehr im Anruf."]);
  });
});

const installCall = install;

describe("what the call's server allows (GEL-84)", () => {
  /** The server "srv" as the cache holds it, with these flags. */
  let held: Permission[] = [];
  const allow = (...permissions: Permission[]) => {
    held = permissions;
    queryClient.setQueryData(
      serverKeys.detail("u-self", scopeGeneration(), "srv"),
      { id: "srv", role: "member", permissions } as unknown as ServerDetail,
    );
  };
  /** The ticket carries what the server allows when it is minted. */
  const install = () =>
    installCall({
      grants: () => ({ a: held.includes("speak"), v: held.includes("camera") }),
    });
  const ALL: Permission[] = ["join_voice", "speak", "camera", "voice_activity"];
  const produced = (frames: { op: string; k?: string }[]) =>
    frames.filter((frame) => frame.op === "produce").map((frame) => frame.k);
  const flags = (sent: ClientFrame[]) =>
    sent.flatMap((frame) =>
      frame.op === "sig" && frame.t !== "j" && frame.t !== "l"
        ? [
            `${frame.t}${"k" in frame ? ` ${frame.k}` : ""}${"on" in frame ? ` ${frame.on}` : ""}`,
          ]
        : [],
    );

  beforeEach(() => setQueryScope("u-self", scopeGeneration()));
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    queryClient.clear();
    setQueryScope(null, 0);
    trackSeq = 0;
    vi.restoreAllMocks();
  });

  it("without speak: joins muted, captures and publishes no microphone, and stays muted", async () => {
    allow("join_voice", "camera", "voice_activity");
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    // The others see the member muted from the join on.
    expect(useVoice.getState().muted).toBe(true);
    expect(flags(f.sent)).toEqual(["m true"]);
    await until(() => expect(useVoice.getState().connection).toBe("connected"));
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(0);
    expect(produced(f.mediaSent)).toEqual([]);
    // Neither the button nor a shortcut opens it.
    toggleMute();
    expect(useVoice.getState().muted).toBe(true);
    // Deafening and back keeps it shut.
    toggleDeafen();
    toggleDeafen();
    expect(useVoice.getState().muted).toBe(true);
    expect(flags(f.sent)).toEqual(["m true", "d true", "d false"]);
    // The choice for the next join stays the user's.
    expect(useMediaSettings.getState().joinMuted).toBe(false);
    expect(f.getUserMediaCalls()).toBe(0);
  });

  it("asks for a way to send along with the join, only for someone who may speak", async () => {
    allow("join_voice", "camera", "voice_activity");
    const listener = install();
    joinVoice(LOUNGE);
    await until(() => expect(listener.peers[0]?.started).toBe(true));
    expect(listener.peers[0]!.startedToSend).toBe(false);
    resetVoiceForTests();

    allow(...ALL);
    const speaker = install();
    joinVoice(LOUNGE);
    await until(() => expect(speaker.peers[0]?.started).toBe(true));
    expect(speaker.peers[0]!.startedToSend).toBe(true);
  });

  it("drops the microphone when speak is taken mid-call, and captures it again muted", async () => {
    allow(...ALL);
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    await until(() => expect(flags(f.sent)).toEqual(["p a"]));
    const mic = f.streams[0]!;

    allow("join_voice", "camera", "voice_activity");
    expect(useVoice.getState().muted).toBe(true);
    expect(streamStopped(mic)).toBe(true);
    expect(flags(f.sent)).toEqual(["p a", "u a", "m true"]);
    expect(f.peers[0]?.sender("a")).toBeUndefined();
    expect(useMediaSettings.getState().joinMuted).toBe(false);

    // Given back: the seat's ticket still refuses a microphone, so a new
    // seat with a new ticket carries it, muted until the user opens it.
    allow(...ALL);
    await until(() => expect(f.ticketCalls()).toBe(2));
    await until(() => expect(f.peers[1]?.sender("a")).toBeTruthy());
    await until(() =>
      expect(flags(f.sent).filter((flag) => flag === "p a")).toHaveLength(2),
    );
    expect(useVoice.getState().connection).toBe("connected");
    expect(f.getUserMediaCalls()).toBe(2);
    expect(useVoice.getState().muted).toBe(true);
    toggleMute();
    expect(useVoice.getState().muted).toBe(false);
  });

  it("without voice_activity: push-to-talk holds, the user's choice stays", async () => {
    allow("join_voice", "speak", "camera");
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    expect(usePushToTalk.getState().active).toBe(true);
    expect(useVoice.getState().mic).toBe("ptt-idle");
    expect(f.peers[0]?.audio?.enabled).toBe(false);
    expect(useMediaSettings.getState().voiceInput).toBe("activity");

    // The role gives voice activity: the user's choice applies again.
    allow(...ALL);
    expect(usePushToTalk.getState().active).toBe(false);
    expect(f.peers[0]?.audio?.enabled).toBe(true);
  });

  it("without speak, push-to-talk opens nothing", async () => {
    useMediaSettings.getState().patch({
      voiceInput: "ptt",
      shortcuts: { pushToTalk: { key: "F13", label: "" } },
    });
    allow("join_voice");
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(useVoice.getState().connection).toBe("connected"));
    expect(usePushToTalk.getState().active).toBe(false);
    expect(f.getUserMediaCalls()).toBe(0);
  });

  it("without camera: the camera does not turn on, and goes when taken", async () => {
    allow(...ALL);
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    toggleCamera();
    await until(() => expect(f.peers[0]?.sender("v")).toBeTruthy());

    allow("join_voice", "speak", "voice_activity");
    expect(useVoice.getState().camera).toBe(false);
    expect(useVoice.getState().localCamera).toBeNull();
    expect(flags(f.sent)).toContain("u v");

    toggleCamera();
    expect(useVoice.getState().camera).toBe(false);
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(2);

    // Given back: a new seat, whose ticket allows the camera, carries it.
    allow(...ALL);
    await until(() => expect(f.ticketCalls()).toBe(2));
    await until(() => expect(useVoice.getState().connection).toBe("connected"));
    toggleCamera();
    await until(() =>
      expect(flags(f.sent).filter((flag) => flag === "p v")).toHaveLength(2),
    );
    expect(f.peers.at(-1)?.sender("v")).toBeTruthy();
    expect(useVoice.getState().camera).toBe(true);
  });

  // GEL-158: the channel's audio quality, also when it changes in the call.
  it("sends the microphone at the channel's audio quality", async () => {
    const quality = (audio_quality: ChannelAudioQuality) =>
      queryClient.setQueryData(
        serverKeys.detail("u-self", scopeGeneration(), "srv"),
        {
          id: "srv",
          role: "member",
          permissions: ALL,
          channels: [{ id: "voice", audio_quality }],
        } as unknown as ServerDetail,
      );
    held = ALL;
    quality("high");
    const f = install();
    const codec = () =>
      f.mediaSent.filter((frame) => frame.op === "produce").length;
    const cap = () =>
      f.peers[0]?.sender("a")?.getParameters?.().encodings[0]?.maxBitrate;
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await until(() => expect(cap()).toBe(192_000));

    quality("music");
    await until(() => expect(cap()).toBe(256_000));
    await until(() => expect(codec()).toBe(2));

    // Economy mode caps lower, whatever the channel allows.
    useMediaSettings.getState().patch({ economyMode: true });
    await until(() => expect(cap()).toBe(64_000));
    quality("high");
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(cap()).toBe(64_000);
  });

  // GEL-92: the voice channel lets only some roles speak; the ticket allows
  // the microphone only to them, as the server mints it.
  it("follows the channel's speakers as it follows speak: muted without the role, a new seat when it comes", async () => {
    const speakIn = (own: string[]) => {
      const speaks = own.includes("r-mod");
      held = speaks ? ALL : ALL.filter((flag) => flag !== "speak");
      queryClient.setQueryData(
        serverKeys.detail("u-self", scopeGeneration(), "srv"),
        {
          id: "srv",
          role: "member",
          permissions: ALL,
          roles: [{ id: "r-mod", name: "Moderation", position: 0 }],
          members: [{ user_id: "u-self", role_ids: own }],
          channels: [
            { id: "voice", send_limited: true, send_role_ids: ["r-mod"] },
          ],
        } as unknown as ServerDetail,
      );
    };
    speakIn([]);
    const f = install();
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    expect(useVoice.getState().muted).toBe(true);
    await until(() => expect(useVoice.getState().connection).toBe("connected"));
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.getUserMediaCalls()).toBe(0);
    toggleMute();
    expect(useVoice.getState().muted).toBe(true);

    // Given the role mid-call: a new seat carries the microphone, muted.
    speakIn(["r-mod"]);
    await until(() => expect(f.ticketCalls()).toBe(2));
    await until(() => expect(f.peers[1]?.sender("a")).toBeTruthy());
    expect(useVoice.getState().muted).toBe(true);
    toggleMute();
    expect(useVoice.getState().muted).toBe(false);

    // Taken again: the microphone goes and the member is muted.
    speakIn([]);
    expect(useVoice.getState().muted).toBe(true);
    expect(f.peers[1]?.sender("a")).toBeUndefined();
  });
});

describe("the right to go live (GEL-234)", () => {
  const allow = (...permissions: Permission[]) =>
    queryClient.setQueryData(
      serverKeys.detail("u-self", scopeGeneration(), "srv"),
      { id: "srv", role: "member", permissions } as unknown as ServerDetail,
    );
  const MEMBER: Permission[] = ["join_voice", "speak", "voice_activity"];
  const connected = () =>
    until(() => expect(useVoice.getState().connection).toBe("connected"));
  const texts = (errors: unknown[]) =>
    errors.map((error) => (error as Error).message);

  beforeEach(() => setQueryScope("u-self", scopeGeneration()));
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    queryClient.clear();
    setQueryScope(null, 0);
    trackSeq = 0;
    vi.restoreAllMocks();
  });

  it("opens no picker on a seat older than the right; after rejoining it does, with mute and the watched Lives as they were", async () => {
    allow(...MEMBER);
    const f = installCall({});
    joinVoice({
      serverId: "srv",
      channelId: "voice",
      channelName: "Lounge",
      watch: ["u-bob"],
    });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    await connected();
    toggleMute();
    toggleShare();
    expect(useVoice.getState().sharing).toBe(false);

    allow(...MEMBER, "go_live");
    await vi.advanceTimersByTimeAsync(QUIET_MS);
    expect(f.ticketCalls()).toBe(1);
    expect(useVoice.getState().liveSeat).toBe("outdated");
    toggleShare();
    expect(useVoice.getState().sharing).toBe(false);

    renewLiveSeat();
    expect(useVoice.getState().liveSeat).toBe("renewing");
    toggleShare();
    renewLiveSeat();
    expect(useVoice.getState().sharing).toBe(false);
    await until(() => expect(useVoice.getState().liveSeat).toBe("ready"));
    expect(f.ticketCalls()).toBe(2);
    expect(f.getDisplayMediaCalls()).toBe(0);
    expect(useVoice.getState().muted).toBe(true);
    expect(useVoice.getState().sourceSubscriptions).toEqual({
      "u-bob": { s: true },
    });
    await until(() => expect(f.peers[1]?.sender("a")).toBeTruthy());
    expect(f.getUserMediaCalls()).toBe(1);

    toggleShare();
    await until(() => expect(useVoice.getState().localScreen).not.toBeNull());
    expect(f.getDisplayMediaCalls()).toBe(1);
    expect(f.errors).toEqual([]);
  });

  it("says once when rejoining fails, keeps trying and opens no picker", async () => {
    allow(...MEMBER);
    const f = installCall({
      ticketError: (index) =>
        index === 1 || index === 2 ? new Error("offline") : undefined,
    });
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await connected();
    allow(...MEMBER, "go_live");
    renewLiveSeat();
    await until(() =>
      expect(texts(f.errors)).toEqual([
        "Kanal nicht erreicht. Gelabber versucht es weiter.",
      ]),
    );
    toggleShare();
    expect(useVoice.getState().sharing).toBe(false);
    await connected();
    expect(f.ticketCalls()).toBe(4);
    expect(useVoice.getState().liveSeat).toBe("ready");
    expect(f.errors).toHaveLength(1);
    expect(f.getDisplayMediaCalls()).toBe(0);
  });

  it("needs a new seat for a right that was taken and given back", async () => {
    allow(...MEMBER, "go_live");
    installCall({});
    joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
    await connected();
    expect(useVoice.getState().liveSeat).toBe("ready");
    allow(...MEMBER);
    allow(...MEMBER, "go_live");
    expect(useVoice.getState().liveSeat).toBe("outdated");
  });
});

describe("GEL-170: checking the microphone and the camera before others do", () => {
  const VOICE = { serverId: "srv", channelId: "voice", channelName: "Lounge" };
  const self = (sig: Partial<SigEvent>): SigEvent => ({
    op: "sig",
    t: "j",
    s: "srv",
    c: "voice",
    u: "u-self",
    ...sig,
  });
  /** The mute flags the gateway was told, in order. */
  const mutes = (sent: ClientFrame[]) =>
    sent.flatMap((frame) =>
      frame.op === "sig" && frame.t === "m" && "on" in frame ? [frame.on] : [],
    );
  const published = (sent: ClientFrame[]) =>
    sent.flatMap((frame) =>
      frame.op === "sig" && frame.t === "p" && "k" in frame ? [frame.k] : [],
    );
  const heard = () =>
    voiceOf(useVoiceRoster.getState().byServer, "srv", "u-self")?.muted;

  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  async function call(opts?: Parameters<typeof install>[0]) {
    const f = install(opts);
    joinVoice(VOICE);
    f.emitSig(self({}));
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    return f;
  }

  it("a microphone test mutes the user for the others, and its end opens the microphone again", async () => {
    const f = await call();
    const end = muteForMicrophoneTest();
    expect(mutes(f.sent)).toEqual([true]);
    expect(heard()).toBe(true);
    expect(f.peers[0]?.audio?.enabled).toBe(false);
    // The mute button and shortcut do not open it; the choice is untouched.
    toggleMute();
    expect(useVoice.getState()).toMatchObject({
      muted: false,
      testMuted: true,
    });
    expect(useMediaSettings.getState().joinMuted).toBe(false);

    end();
    end();
    expect(mutes(f.sent)).toEqual([true, false]);
    expect(heard()).toBe(false);
    expect(f.peers[0]?.audio?.enabled).toBe(true);
  });

  it("a test over a closed microphone tells the others nothing and leaves it closed", async () => {
    const f = await call();
    toggleMute();
    muteForMicrophoneTest()();
    expect(mutes(f.sent)).toEqual([true]);
    expect(useVoice.getState()).toMatchObject({
      muted: true,
      testMuted: false,
    });
    expect(f.peers[0]?.audio?.enabled).toBe(false);
  });

  it("a moderator's mute that comes during the test outlasts it", async () => {
    const f = await call();
    const end = muteForMicrophoneTest();
    f.emitSig(self({ t: "sm", on: true }));
    end();
    expect(useVoice.getState()).toMatchObject({
      modMuted: true,
      testMuted: false,
    });
    expect(f.peers.at(-1)?.sender("a")).toBeUndefined();
  });

  it("push-to-talk sends nothing while the test runs", async () => {
    useMediaSettings.getState().patch({
      voiceInput: "ptt",
      shortcuts: { pushToTalk: { key: "F13", label: "" } },
    });
    const f = await call();
    const end = muteForMicrophoneTest();
    usePushToTalk.setState({ open: true });
    applyLocalAudio();
    expect(f.peers[0]?.audio?.enabled).toBe(false);
    end();
    expect(f.peers[0]?.audio?.enabled).toBe(true);
  });

  it("a call joined during a test starts closed and opens with its end", async () => {
    const end = muteForMicrophoneTest();
    const f = await call();
    expect(mutes(f.sent)).toEqual([true]);
    expect(f.peers[0]?.audio?.enabled).toBe(false);
    end();
    expect(mutes(f.sent)).toEqual([true, false]);
    expect(f.peers[0]?.audio?.enabled).toBe(true);
  });

  it("the camera button asks first; the confirmed picture goes on air without a second capture", async () => {
    const f = await call();
    pressCamera();
    expect(useVoice.getState()).toMatchObject({
      cameraPreview: true,
      camera: false,
    });
    expect(published(f.sent)).not.toContain("v");
    expect(f.getUserMediaCalls()).toBe(1);

    const previewed = fakeVideoStream("previewed");
    turnCameraOn(previewed);
    expect(useVoice.getState()).toMatchObject({
      cameraPreview: false,
      camera: true,
    });
    await until(() => expect(published(f.sent)).toContain("v"));
    expect(f.peers[0]?.sender("v")?.track).toBe(previewed.getVideoTracks()[0]);
    expect(f.getUserMediaCalls()).toBe(1);

    // Off needs no question.
    pressCamera();
    expect(useVoice.getState()).toMatchObject({
      cameraPreview: false,
      camera: false,
    });
    expect(streamStopped(previewed)).toBe(true);
  });

  it("with the preview switched off the camera button turns the camera on", async () => {
    useMediaSettings.getState().patch({ cameraPreview: false });
    const f = await call();
    pressCamera();
    expect(useVoice.getState().cameraPreview).toBe(false);
    await until(() => expect(published(f.sent)).toContain("v"));
  });

  it("a call that ends closes the question, and a late answer releases the camera", async () => {
    await call();
    pressCamera();
    leaveVoice();
    expect(useVoice.getState().cameraPreview).toBe(false);
    const late = fakeVideoStream("late");
    turnCameraOn(late);
    expect(streamStopped(late)).toBe(true);
    expect(useVoice.getState().camera).toBe(false);
  });
});

describe("the Lives of a call (GEL-222)", () => {
  const ROOM = { op: "sig" as const, s: "srv", c: "voice" };

  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  /** In the lounge with the media up; every frame reaches the roster too,
   * as in the app. */
  async function inLounge(options: Parameters<typeof install>[0] = {}) {
    const f = install(options);
    const emit = (event: SigEvent) => {
      applyVoiceSig(event);
      f.emitSig(event);
    };
    const join = async (channelId = "voice", watch?: string[]) => {
      joinVoice({ serverId: "srv", channelId, channelName: "Lounge", watch });
      emit({ ...ROOM, c: channelId, t: "j", u: "u-self" });
      await until(() =>
        expect(useVoice.getState().sourceWatchSupported).toBe(true),
      );
    };
    const starts = (owner: string, replay = false) => {
      emit({ ...ROOM, t: "j", u: owner, replay });
      emit({ ...ROOM, t: "p", u: owner, k: "s", replay });
    };
    const ends = (owner: string) => emit({ ...ROOM, t: "u", u: owner, k: "s" });
    const leaves = (owner: string) => emit({ ...ROOM, t: "l", u: owner });
    /** The server's roster: who is live in the lounge, since when. */
    const lives = (since: Record<string, number>) =>
      emit({
        op: "sig",
        t: "r",
        s: "srv",
        snap: Object.entries(since).map(([u, ls]) => ({
          u,
          c: "voice",
          s: true,
          ls,
        })),
      });
    return { ...f, emit, join, starts, ends, leaves, lives };
  }

  const watched = () =>
    Object.entries(useVoice.getState().sourceSubscriptions)
      .filter(([, kinds]) => kinds.s)
      .map(([owner]) => owner);

  describe("watched automatically", () => {
    const choose = (autoWatchLives: boolean) =>
      useMediaSettings.getState().patch({ autoWatchLives });

    it("a Live that starts in the call is watched as after a click", async () => {
      choose(true);
      const f = await inLounge();
      await f.join();
      f.sent.length = 0;
      f.mediaSent.length = 0;
      f.starts("ada");
      expect(watched()).toEqual(["ada"]);
      expect(f.sent).toEqual([{ ...ROOM, t: "w", o: "ada", k: "s", on: true }]);
      expect(f.mediaSent).toMatchObject([
        { op: "w", u: "ada", k: "s", on: true },
      ]);
    });

    it("not without the setting", async () => {
      const f = await inLounge();
      await f.join();
      f.starts("ada");
      expect(watched()).toEqual([]);
    });

    it("not one that ran before, at the join or after a reconnect", async () => {
      choose(true);
      const f = await inLounge();
      f.lives({ ada: 1 });
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      f.starts("ada", true);
      f.emit({ ...ROOM, t: "j", u: "u-self" });
      f.emitReady();
      // The room again, as a server tells it that marks no replay.
      f.starts("ada");
      f.emit({ ...ROOM, t: "j", u: "u-self" });
      f.emit({ ...ROOM, t: "p", u: "ada", k: "s" });
      expect(watched()).toEqual([]);
    });

    it("not the own one", async () => {
      choose(true);
      const f = await inLounge();
      await f.join();
      f.emit({ ...ROOM, t: "p", u: "u-self", k: "s" });
      expect(watched()).toEqual([]);
    });

    it("stays stopped until that Live ends", async () => {
      choose(true);
      const f = await inLounge();
      await f.join();
      f.starts("ada");
      toggleSourceWatch("ada");
      f.emit({ ...ROOM, t: "p", u: "ada", k: "s" });
      expect(watched()).toEqual([]);
      // Ada's connection drops and comes back: the same Live.
      f.leaves("ada");
      await vi.advanceTimersByTimeAsync(9_000);
      f.starts("ada");
      expect(watched()).toEqual([]);
      f.ends("ada");
      f.starts("ada");
      expect(watched()).toEqual(["ada"]);
      toggleSourceWatch("ada");
      f.leaves("ada");
      await vi.advanceTimersByTimeAsync(10_000);
      f.starts("ada");
      expect(watched()).toEqual(["ada"]);
    });

    it("at most four at once; one stopped or ended makes room", async () => {
      choose(true);
      const f = await inLounge();
      await f.join();
      for (const owner of ["a", "b", "c", "d", "e"]) f.starts(owner);
      expect(watched()).toEqual(["a", "b", "c", "d"]);
      // Chosen by hand: beside the four.
      toggleSourceWatch("e");
      toggleSourceWatch("a");
      f.starts("f");
      expect(watched()).toEqual(["b", "c", "d", "e", "f"]);
      f.starts("g");
      f.ends("b");
      f.starts("h");
      expect(watched()).toEqual(["c", "d", "e", "f", "h"]);
    });
  });

  describe("after joining again", () => {
    it("the same Lives are watched, beside the ones the join asks for", async () => {
      const f = await inLounge();
      await f.join();
      for (const owner of ["ada", "bob", "cem"]) f.starts(owner);
      f.lives({ ada: 1_000, bob: 2_000, cem: 3_000 });
      toggleSourceWatch("ada");
      toggleSourceWatch("bob");
      leaveVoice();
      // Bob ended and started another one meanwhile.
      f.lives({ ada: 1_000, bob: 2_500, cem: 3_000 });
      joinVoice({
        serverId: "srv",
        channelId: "voice",
        channelName: "Lounge",
        watch: ["cem"],
      });
      expect(watched().sort()).toEqual(["ada", "cem"]);
    });

    it("a Live whose start is not known asks again", async () => {
      const f = await inLounge();
      await f.join();
      f.starts("ada");
      toggleSourceWatch("ada");
      leaveVoice();
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      expect(watched()).toEqual([]);
      f.lives({ ada: 1_000 });
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      expect(watched()).toEqual([]);
    });

    it("a call in another channel in between takes its place", async () => {
      const f = await inLounge();
      await f.join();
      f.starts("ada");
      f.lives({ ada: 1_000 });
      toggleSourceWatch("ada");
      await f.join("other");
      expect(watched()).toEqual([]);
      await f.join();
      expect(watched()).toEqual([]);
    });

    it("also after a moderator, another device or a failure ended the call", async () => {
      const f = await inLounge();
      f.lives({ ada: 1_000 });
      const watchAda = async () => {
        await f.join();
        f.starts("ada", true);
        f.lives({ ada: 1_000 });
        if (!watched().includes("ada")) toggleSourceWatch("ada");
      };
      const back = () => {
        joinVoice({
          serverId: "srv",
          channelId: "voice",
          channelName: "Lounge",
        });
        expect(watched()).toEqual(["ada"]);
      };
      await watchAda();
      f.emitAccount({ op: "vr", s: "srv", c: "voice" });
      expect(useVoice.getState().status).toBe("idle");
      back();
      await watchAda();
      f.emitAccount({ op: "vm", s: "srv", c: "voice" });
      expect(useVoice.getState().status).toBe("idle");
      back();
      await watchAda();
      f.emitMedia({ op: "err", e: "update_required" } as MediaServerFrame);
      expect(useVoice.getState().status).toBe("idle");
      back();
    });

    it("they take none of the four places", async () => {
      useMediaSettings.getState().patch({ autoWatchLives: true });
      const f = await inLounge();
      await f.join();
      f.starts("ada");
      f.lives({ ada: 1_000 });
      leaveVoice();
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      f.starts("ada", true);
      f.emit({ ...ROOM, t: "j", u: "u-self" });
      for (const owner of ["a", "b", "c", "d", "e"]) f.starts(owner);
      expect(watched()).toEqual(["ada", "a", "b", "c", "d"]);
    });

    it("none after signing out", async () => {
      const f = await inLounge();
      await f.join();
      f.starts("ada");
      f.lives({ ada: 1_000 });
      toggleSourceWatch("ada");
      releaseUserScope(null);
      f.lives({ ada: 1_000 });
      joinVoice({ serverId: "srv", channelId: "voice", channelName: "Lounge" });
      expect(watched()).toEqual([]);
    });
  });

  describe("the preview image of the own one", () => {
    /** What reached the server, over the gateway and the API, in order. */
    async function live() {
      const order: string[] = [];
      vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
        order.push(`${init.method} ${url}`);
        return new Response(null, { status: 204 });
      });
      useMediaSettings.getState().patch({ livePreview: true });
      const f = await inLounge();
      await f.join();
      f.sent.push = (...frames) => {
        for (const frame of frames)
          if (frame.op === "sig" && frame.k === "s")
            order.push(`${frame.t} ${frame.k}`);
        return frames.length;
      };
      toggleShare();
      await until(() => expect(order).toHaveLength(2));
      return { ...f, order };
    }
    const PUT = "PUT /api/channels/voice/live-preview";

    it("goes out again once the gateway was told again after a reconnect", async () => {
      const { order, emitReady, emit } = await live();
      emitReady();
      await vi.advanceTimersByTimeAsync(1_000);
      expect(order).toEqual(["p s", PUT]);
      emit({ ...ROOM, t: "j", u: "u-self" });
      await until(() => expect(order).toHaveLength(4));
      expect(order).toEqual(["p s", PUT, "p s", PUT]);
    });

    it("ends with the call", async () => {
      const { order } = await live();
      leaveVoice();
      const before = order.length;
      await vi.advanceTimersByTimeAsync(130_000);
      expect(order).toHaveLength(before);
    });
  });
});

describe("GEL-1105: the server lost its Redis, and every seat with it", () => {
  /** The server failed on a frame: it does not say on which. */
  const LOST: ErrFrame = { op: "err", e: "internal" };
  const SELF: SigEvent = {
    op: "sig",
    t: "j",
    s: "srv",
    c: "voice",
    u: "u-self",
  };

  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    useToasts.setState({ toasts: [] });
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  /** In a call whose join after the reconnect got lost. `sentSince` holds
   * what the call sent the gateway after that. */
  async function joinLost() {
    const f = install();
    joinVoice(LOUNGE);
    f.emitSig(SELF);
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    f.emitReady();
    f.emitErr(LOST);
    const from = f.sent.length;
    return { ...f, sentSince: () => f.sent.slice(from) };
  }

  it("joins again within a second once the server has it back, and says what it sends", async () => {
    const f = await joinLost();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(f.sentSince()).toEqual([]);
    f.emitResync();
    // Spread: not at the same moment as everyone else (half of it here).
    expect(f.sentSince()).toEqual([]);
    await vi.advanceTimersByTimeAsync(500);
    expect(joins(f.sentSince())).toHaveLength(1);
    f.emitSig(SELF);
    expect(f.sentSince()).toContainEqual({
      op: "sig",
      t: "p",
      s: "srv",
      c: "voice",
      k: "a",
    });
    await vi.advanceTimersByTimeAsync(5_000);
    expect(joins(f.sentSince())).toHaveLength(1);
    expect(useVoice.getState().status).toBe("joined");
  });

  it("joins once more when the server lost that join too", async () => {
    const f = await joinLost();
    f.emitResync();
    await vi.advanceTimersByTimeAsync(500);
    f.emitErr(LOST);
    f.emitResync();
    await vi.advanceTimersByTimeAsync(500);
    expect(joins(f.sentSince())).toHaveLength(2);
  });

  it("leaves a call alone whose join was answered", async () => {
    const f = await joinLost();
    f.emitSig(SELF);
    f.emitResync();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(joins(f.sentSince())).toEqual([]);
  });

  it("sends the join ahead of the first frame that needs the seat", async () => {
    const f = await joinLost();
    f.emitResync();
    toggleMute();
    expect(
      f.sentSince().map((frame) => (frame.op === "sig" ? frame.t : frame.op)),
    ).toEqual(["j", "m", "m"]);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(joins(f.sentSince())).toHaveLength(1);
  });

  it.each<
    [
      string,
      (f: {
        emitAccount: (f: AccountFrame) => void;
        emitErr: (e: ErrFrame) => void;
      }) => void,
    ]
  >([
    ["left", () => leaveVoice()],
    [
      "was disconnected by a moderator",
      (f) => f.emitAccount({ op: "vr", s: "srv", c: "voice" }),
    ],
    [
      "took the call over on another device",
      (f) => f.emitAccount({ op: "vm", s: "srv", c: "elsewhere" }),
    ],
    [
      "may not join any more",
      (f) => f.emitErr({ op: "err", e: "forbidden", s: "srv", c: "voice" }),
    ],
    ["closed the page", () => resetVoiceForTests()],
  ])("does not bring back someone who %s meanwhile", async (_, act) => {
    const f = await joinLost();
    f.emitResync();
    act(f);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(joins(f.sentSince())).toEqual([]);
    expect(useVoice.getState().status).toBe("idle");
  });

  it.each<[string, (f: { emitAccount: (f: AccountFrame) => void }) => void]>([
    ["changed the channel", () => joinVoice({ ...LOUNGE, channelId: "other" })],
    [
      "was moved",
      (f) => f.emitAccount({ op: "vr", s: "srv", c: "voice", to: "other" }),
    ],
  ])("does not pull back someone who %s meanwhile", async (_, act) => {
    const f = await joinLost();
    f.emitResync();
    act(f);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(joins(f.sentSince())).toEqual([
      { op: "sig", t: "j", s: "srv", c: "other" },
    ]);
  });

  it("ends here when the account sits in a call on another device by then", async () => {
    const f = await joinLost();
    f.emitResync();
    applyVoiceSig({
      op: "sig",
      t: "r",
      s: "srv",
      snap: [{ u: "u-self", c: "elsewhere" }],
    } as SigEvent);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(f.sentSince()).toEqual([]);
    expect(useVoice.getState().status).toBe("idle");
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
      "Der Anruf läuft jetzt auf einem anderen Gerät.",
    ]);
  });
});

describe("GEL-1107: the network changes during a call", () => {
  afterEach(() => {
    resetVoiceForTests();
    resetVoiceRoster();
    resetMediaSettingsForTests();
    useToasts.setState({ toasts: [] });
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  async function running(opts?: Parameters<typeof install>[0]) {
    const f = install(opts);
    joinVoice(LOUNGE);
    f.emitSig({ op: "sig", t: "j", s: "srv", c: "voice", u: "u-self" });
    await until(() => expect(f.peers[0]?.audio).toBeTruthy());
    f.peers[0]!.setTransportState("send", "connected");
    f.peers[0]!.setTransportState("recv", "connected");
    return f;
  }

  it("builds the connection again within three and a half seconds when the old one is dead", async () => {
    let dead = false;
    const f = await running({ deadLine: () => dead });
    dead = true;
    f.emitPathDoubt();
    // ICE notices the loss by itself, later.
    await vi.advanceTimersByTimeAsync(2_000);
    f.peers[0]!.setTransportState("recv", "disconnected");
    expect(f.peers).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1_000);
    dead = false;
    await vi.advanceTimersByTimeAsync(500);
    expect(f.peers).toHaveLength(2);
    expect(f.peers[1]!.audio).toBeTruthy();
    expect(f.gatewayChecks()).toBe(1);
    expect(useVoice.getState()).toMatchObject({
      status: "joined",
      connection: "connected",
    });
    expect(f.errors).toEqual([]);
  });

  it("does the same when only ICE tells of the loss", async () => {
    let dead = false;
    const f = await running({ deadLine: () => dead });
    dead = true;
    f.peers[0]!.setTransportState("recv", "disconnected");
    await vi.advanceTimersByTimeAsync(3_100);
    dead = false;
    await vi.advanceTimersByTimeAsync(400);
    expect(f.peers).toHaveLength(2);
  });

  it("keeps a connection that answers, and tells the user nothing", async () => {
    const f = await running();
    for (let i = 0; i < 20; i++) {
      f.emitPathDoubt();
      await vi.advanceTimersByTimeAsync(1_000);
    }
    expect(f.peers).toHaveLength(1);
    expect(f.gatewayChecks()).toBe(0);
    expect(useVoice.getState().connection).toBe("connected");
    expect(f.errors).toEqual([]);
  });

  it("asks nothing outside a call", async () => {
    const f = await running();
    leaveVoice();
    f.emitPathDoubt();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(f.mediaSent.filter((frame) => frame.op === "?")).toEqual([]);
  });
});
