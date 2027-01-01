import { api } from "../api/client.ts";
import { translate } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import type { TrackKind } from "../ws/protocol.ts";
import type { LostCause } from "./voiceStore.ts";
import type {
  DtlsParameters,
  IceParameters,
  RtpCapabilities,
  RtpParameters,
  TransportOptions,
} from "mediasoup-client/types";

export const MEDIA_VERSION = 4 as const;
export type MediaTicket = {
  ticket: string;
  expires_in?: number;
  media_path: string;
  ice_servers: RTCIceServer[];
};
export type MediaRequests = {
  j: { tk: string; v: typeof MEDIA_VERSION };
  capabilities: { rtp: RtpCapabilities };
  transport: { direction: "send" | "recv" };
  connect: { transportId: string; dtls: DtlsParameters };
  restartIce: { transportId: string };
  closeTransport: { transportId: string };
  produce: {
    k: TrackKind;
    rtp: RtpParameters;
    epoch: string;
    parent?: string;
    expectedOldProducerId?: string;
    height?: number;
    paused?: boolean;
  };
  pauseProducer: { producerId: string };
  resumeProducer: { producerId: string };
  closeProducer: { producerId: string };
  screenMode: { producerId: string; sharp: boolean };
  consumerReady: { consumerId: string; generation: string };
  /** A camera stops arriving until its next `consumerReady`. */
  pauseConsumer: { consumerId: string; generation: string };
  consumerFailed: { consumerId: string; generation: string };
  /** `s` watches `u`'s Live, `v` shows or hides `u`'s camera (GEL-180). */
  w: { u: string; k: "s" | "v"; on: boolean };
  /** GEL-32: this viewer's sharp or smooth choice for `u`'s Live; null
   * follows the sender. */
  viewMode: { u: string; sharp: boolean | null };
  /** The highest layer this viewer has use for; null for the full picture. */
  preferLayer: { consumerId: string; generation: string; layer: number | null };
  l: Record<string, never>;
};
export type MediaResults = {
  j: {
    c: string;
    u: string;
    v: typeof MEDIA_VERSION;
    generation: string;
    routerRtpCapabilities: RtpCapabilities;
  };
  /** `pausesConsumers` and `prefersLayers`: the server knows `pauseConsumer`
   * and `preferLayer`; one of v0.33 does not say so (remove in v0.35). */
  capabilities: {
    codecs: VideoCodecs;
    pausesConsumers?: boolean;
    prefersLayers?: boolean;
  };
  transport: TransportOptions;
  connect: Record<string, never>;
  restartIce: { iceParameters: IceParameters };
  closeTransport: Record<string, never>;
  produce: { producerId: string };
  pauseProducer: Record<string, never>;
  screenMode: Record<string, never>;
  resumeProducer: Record<string, never>;
  closeProducer: Record<string, never>;
  consumerReady: Record<string, never>;
  pauseConsumer: Record<string, never>;
  consumerFailed: Record<string, never>;
  w: Record<string, never>;
  viewMode: Record<string, never>;
  preferLayer: Record<string, never>;
  l: Record<string, never>;
};
export type MediaMethod = keyof MediaRequests;
export type MediaClientFrame =
  | {
      [K in MediaMethod]: K extends "l"
        ? { op: K; id: number }
        : MediaRequests[K] & { op: K; id: number };
    }[MediaMethod]
  /** Unknown to every server, which refuses it by its `id` and does nothing
   * else: a sign of life (`MediaPeer.probe`). */
  | { op: "?"; id: number };
export type ConsumerAnnouncement = {
  op: "consumer";
  consumerId: string;
  producerId: string;
  owner: string;
  k: TrackKind;
  epoch: string;
  generation: string;
  parent?: string;
  kind: "audio" | "video";
  rtpParameters: RtpParameters;
  paused: boolean;
};
/** The video codecs every receiver in the room decodes, as mime types in
 * lower case. A higher revision is newer. */
export type VideoCodecs = { video: string[]; revision: number };
export type MediaEvent =
  | ConsumerAnnouncement
  | ({ op: "codecs" } & VideoCodecs)
  | { op: "consumerClosed"; consumerId: string; generation: string }
  | {
      op: "consumerState";
      consumerId: string;
      generation: string;
      paused: boolean;
    }
  | { op: "producerClosed"; producerId: string; epoch: string }
  /** Whether a viewer takes the full layer of the own camera. A server of
   * v0.33 never says so. */
  | { op: "fullLayer"; producerId: string; wanted: boolean }
  | {
      op: "layers";
      consumerId: string;
      generation: string;
      spatialLayer: number | null;
      temporalLayer: number | null;
    };
export type MediaServerFrame =
  | { op: "result"; id: number; data: unknown }
  | { op: "err"; id?: number; e: string }
  | MediaEvent;
export type MediaSocket = {
  send(frame: MediaClientFrame): void;
  close(): void;
  onFrame(handler: (frame: MediaServerFrame) => void): () => void;
  onClose(handler: () => void): () => void;
};
export type OpenMedia = (url: string) => MediaSocket;
export type MediaRequest = <K extends MediaMethod>(
  method: K,
  data: MediaRequests[K],
  /** Local absolute operation budget; never serialized onto the wire. */
  deadlineEpochMs?: number,
) => Promise<MediaResults[K]>;
export class MediaError extends Error {
  constructor(readonly code: string) {
    super(code);
    this.name = "MediaError";
  }
}

type VoiceKey = keyof typeof voice.de;

const MEDIA_FAILED = "error.failed";
const MEDIA_SLOW = "error.slow";
const MEDIA_BUSY = "error.busy";
const MEDIA_UPDATE = "error.update";
/** Codes the media server sends as an `err` frame's `detail` to narrow
 * its `e` (GEL-542). Clients before v0.17 read only `e`. */
const ERROR_DETAILS = {
  room_full: "error.roomFull",
  too_many_devices: "error.tooManyDevices",
} as const satisfies Record<string, VoiceKey>;

/** What a media error code means for the user, as a `voice` catalog key.
 * `null`: a newer operation took over, nothing to say. A code missing here
 * reads as MEDIA_FAILED. */
const MEDIA_MESSAGES: Record<string, VoiceKey | null> = {
  // The media server's codes.
  bad_request: MEDIA_FAILED,
  forbidden: "error.forbidden",
  unsupported_media_version: MEDIA_UPDATE,
  update_required: MEDIA_UPDATE,
  unsupported_codec: "error.unsupportedCodec",
  unavailable: "error.unavailable",
  ...ERROR_DETAILS,
  unauthorized: "error.unauthorized",
  negotiation_failed: MEDIA_FAILED,
  ice_failed: MEDIA_FAILED,
  gone: "error.gone",
  // The client's own.
  connection_closed: "error.connectionClosed",
  request_timeout: MEDIA_SLOW,
  sdk_timeout: MEDIA_SLOW,
  live_recovery_timeout: MEDIA_SLOW,
  request_overflow: MEDIA_BUSY,
  request_id_exhausted: MEDIA_BUSY,
  event_overflow: MEDIA_BUSY,
  // The browser SDK's chunk did not arrive. It loads when joining, so the
  // way back is joining again; a tab whose chunk a deploy replaced reloads.
  sdk_load_failed: "error.sdkLoadFailed",
  sdk_load_timeout: "error.sdkLoadTimeout",
  publication_cancelled: null,
  publication_replaced: null,
};

export function mediaErrorMessage(code: string): string | null {
  const key = Object.hasOwn(MEDIA_MESSAGES, code)
    ? MEDIA_MESSAGES[code]
    : MEDIA_FAILED;
  return key === null ? null : translate(voice, key);
}

/** What one join learned about its way to the media server (GEL-237).
 * `signalling`: how the latest seat attempt's join (`j`) went: answered, or
 * no answer at all; null before either, after a refusal, and when the
 * attempt did not reach the media server. `connected`: a media transport
 * reached "connected" at some point of this join. */
export type MediaPath = {
  signalling: "answered" | "silent" | null;
  connected: boolean;
};
export function newMediaPath(): MediaPath {
  return { signalling: null, connected: false };
}

/** The media server did not answer: the request ran out of time, or the
 * socket closed or never opened. */
export function signallingSilent(code: string): boolean {
  return code === "request_timeout" || code === "connection_closed";
}

/** Why the call ends once its seat cannot be built again. "Blocked" only
 * when no transport connected during the whole join: a relay that works
 * or a short drop is no blocked path. */
export function lostCause(path: MediaPath): LostCause {
  if (path.signalling === "silent") return "serverDown";
  if (path.signalling === "answered" && !path.connected)
    return "networkBlocked";
  return "connectionLost";
}

const LOST_MESSAGES: Record<LostCause, VoiceKey> = {
  serverDown: "error.serverDown",
  networkBlocked: "error.networkBlocked",
  seatConflict: "error.seatConflict",
  connectionLost: "error.reconnectFailed",
};

export function lostCallMessage(cause: LostCause): string {
  return translate(voice, LOST_MESSAGES[cause]);
}

/** The causes the voice diagnostics can tell more about ("Alle Details"). */
export function lostCallDiagnosable(cause: LostCause): boolean {
  return cause === "serverDown" || cause === "networkBlocked";
}
const UUID = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const trackKinds = new Set(["a", "v", "s", "sa"]);
const record = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === "object" && !Array.isArray(v);
const id = (v: unknown): v is string =>
  typeof v === "string" && v.length > 0 && v.length <= 256;
export const uuid = (v: unknown): v is string =>
  typeof v === "string" && UUID.test(v);
const requestId = (v: unknown): v is number =>
  Number.isInteger(v) && Number(v) > 0 && Number(v) <= 0xffffffff;
const layer = (v: unknown) =>
  v === null || (Number.isInteger(v) && Number(v) >= 0 && Number(v) <= 255);

export function isVideoCodecs(v: unknown): v is VideoCodecs {
  return (
    record(v) &&
    Array.isArray(v.video) &&
    v.video.length <= 16 &&
    v.video.every((mime) => typeof mime === "string" && mime.length <= 64) &&
    Number.isSafeInteger(v.revision) &&
    Number(v.revision) >= 0
  );
}

/** Reject malformed identities before dispatch. RTP details also pass SDK validation. */
export function decodeMediaFrame(raw: unknown): MediaServerFrame | null {
  if (!record(raw)) return null;
  if (raw.op === "result")
    return requestId(raw.id) && "data" in raw
      ? (raw as MediaServerFrame)
      : null;
  if (raw.op === "err") {
    if (!id(raw.e) || (raw.id !== undefined && !requestId(raw.id))) return null;
    return typeof raw.detail === "string" &&
      Object.hasOwn(ERROR_DETAILS, raw.detail)
      ? ({ ...raw, e: raw.detail } as MediaServerFrame)
      : (raw as MediaServerFrame);
  }
  if (raw.op === "producerClosed")
    return id(raw.producerId) && uuid(raw.epoch) ? (raw as MediaEvent) : null;
  if (raw.op === "fullLayer")
    return id(raw.producerId) && typeof raw.wanted === "boolean"
      ? (raw as MediaEvent)
      : null;
  if (raw.op === "codecs")
    return isVideoCodecs(raw) ? (raw as MediaEvent) : null;
  if (!id(raw.consumerId) || !uuid(raw.generation)) return null;
  if (raw.op === "consumerClosed") return raw as MediaEvent;
  if (raw.op === "consumerState")
    return typeof raw.paused === "boolean" ? (raw as MediaEvent) : null;
  if (raw.op === "layers")
    return layer(raw.spatialLayer) && layer(raw.temporalLayer)
      ? (raw as MediaEvent)
      : null;
  if (
    raw.op !== "consumer" ||
    !id(raw.producerId) ||
    !uuid(raw.owner) ||
    !uuid(raw.epoch) ||
    !trackKinds.has(String(raw.k)) ||
    typeof raw.paused !== "boolean" ||
    !record(raw.rtpParameters)
  )
    return null;
  const audio = raw.k === "a" || raw.k === "sa";
  if (raw.kind !== (audio ? "audio" : "video")) return null;
  if (raw.k === "sa" && !id(raw.parent)) return null;
  if (raw.parent !== undefined && !id(raw.parent)) return null;
  return raw as ConsumerAnnouncement;
}
export function mediaWsUrl(path: string): string {
  if (typeof location === "undefined") return path;
  return `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}${path}`;
}
export function requestMediaTicket(channelId: string): Promise<MediaTicket> {
  return api<MediaTicket>(`/channels/${channelId}/media-ticket`, {
    method: "POST",
  });
}
export function openMediaSocket(url: string): MediaSocket {
  const socket = new WebSocket(url);
  const listeners = new Set<(frame: MediaServerFrame) => void>();
  const closers = new Set<() => void>();
  const pending: MediaClientFrame[] = [];
  let closed = false;
  const fail = () => {
    if (closed) return;
    closed = true;
    pending.length = 0;
    for (const handler of closers) handler();
    closers.clear();
  };
  socket.addEventListener("open", () => {
    if (closed) return;
    for (const frame of pending) socket.send(JSON.stringify(frame));
    pending.length = 0;
  });
  socket.addEventListener("close", fail);
  socket.addEventListener("error", () => {
    fail();
    socket.close();
  });
  socket.addEventListener("message", (event) => {
    if (typeof event.data !== "string" || event.data.length > 1_048_576) return;
    let value: unknown;
    try {
      value = JSON.parse(event.data) as unknown;
    } catch {
      return;
    }
    const frame = decodeMediaFrame(value);
    if (frame) for (const listener of listeners) listener(frame);
  });
  return {
    send(frame) {
      if (closed) throw new MediaError("connection_closed");
      if (socket.readyState === WebSocket.OPEN)
        socket.send(JSON.stringify(frame));
      else if (pending.length < 64) pending.push(frame);
      else throw new MediaError("request_overflow");
    },
    close() {
      fail();
      socket.close();
    },
    onFrame(handler) {
      listeners.add(handler);
      return () => {
        listeners.delete(handler);
      };
    },
    onClose(handler) {
      if (closed) {
        handler();
        return () => {};
      }
      closers.add(handler);
      return () => {
        closers.delete(handler);
      };
    },
  };
}

/** `new MediaStream(tracks)`; null where there is none (Node in tests). */
export function createStream(
  tracks: MediaStreamTrack[] = [],
): MediaStream | null {
  if (typeof MediaStream === "undefined") return null;
  return new MediaStream(tracks);
}

/** `new Audio()`; null where there is none (Node in tests). */
export function createAudioOutput(): HTMLAudioElement | null {
  if (typeof Audio === "undefined") return null;
  return new Audio();
}
