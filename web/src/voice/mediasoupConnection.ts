import type { Device } from "mediasoup-client";
import type {
  Consumer,
  Producer,
  ProducerCodecOptions,
  ProducerOptions,
  RtpCapabilities,
  Transport,
  TransportOptions,
} from "mediasoup-client/types";
import type { TrackKind } from "../ws/protocol.ts";
import {
  MediaError,
  createStream,
  isVideoCodecs,
  type ConsumerAnnouncement,
  type MediaEvent,
  type MediaRequest,
  type VideoCodecs,
} from "./media.ts";
import { statsEntriesFromReport, type StatsEntry } from "./diagnostics.ts";
import type { MediaPriority } from "./mediaPriority.ts";
import { followCameraSize } from "./cameraSizes.ts";
import { useMediaSettings } from "./settings.ts";
import { followUnseenPage } from "./unseenPage.ts";
import {
  chooseVideoCodec,
  decodesAv1,
  hardwareVideo,
  receivableCapabilities,
  SOFTWARE_VIDEO,
  VP9_SVC_MODE,
  type HardwareVideo,
} from "./videoCodec.ts";

/** The libwebrtc start estimate in kbit/s, so a high resolution is not held
 * at the low layers while the estimate climbs from the default 300. */
const VIDEO_START_BITRATE_KBPS = 5000;

/** `consumerReady` and `consumerFailed` requests open at once. `MediaPeer`
 * refuses more than 64 of all kinds. */
const CONSUMER_REQUESTS = 32;

/** How long "no viewer takes the full layer" holds. The server repeats it
 * every 20 s (sfu/spare.rs); without word from it the layer is sent again. */
const SPARED_MS = 60_000;

export type RtpSenderParameters = {
  encodings: Array<{
    active?: boolean;
    maxBitrate?: number;
    maxFramerate?: number;
    priority?: MediaPriority;
    scaleResolutionDownBy?: number;
    scalabilityMode?: string;
    networkPriority?: MediaPriority;
  }>;
  /** What the encoder gives up first; a Live sets it by its mode. */
  degradationPreference?: RTCDegradationPreference;
  transactionId?: string;
};
export type MediaSender = {
  readonly sourceKind: TrackKind;
  readonly producerId: string;
  readonly track: MediaStreamTrack | null;
  readonly rtpSender: RTCRtpSender | undefined;
  /** No viewer takes its full layer: it need not be sent now. */
  readonly sparesFullLayer?: boolean;
  replaceTrack(track: MediaStreamTrack | null): Promise<void>;
  getParameters(): RtpSenderParameters;
  setParameters(params: RtpSenderParameters): Promise<void>;
};
export type MediaPublication = {
  kind: TrackKind;
  track: MediaStreamTrack;
  streamId: string;
  epoch: string;
  parent?: string;
  paused?: boolean;
  /** Transient local operation controls; never part of the product wire. */
  deadlineEpochMs?: number;
  isCurrent?: () => boolean;
};
export type ReceivedSource = ConsumerAnnouncement & {
  consumer: Consumer;
  track: MediaStreamTrack;
  stream: MediaStream;
  rtpReceiver?: RTCRtpReceiver;
};
export type MediaConnectionOptions = {
  generation: string;
  iceServers: RTCIceServer[];
  request: MediaRequest;
  codecOptions(kind: TrackKind): ProducerCodecOptions;
  onConsumer(source: ReceivedSource): void;
  onConsumerClosed(source: ReceivedSource): void;
  onTransportState(direction: "send" | "recv", state: string): void;
  /** `fatal`: the connection closed itself over it and reports "failed"
   * next, which the owner answers by rebuilding. */
  onError(error: unknown, fatal?: boolean): void;
  /** Video sources went out again in another codec: their senders are new
   * and have none of the old ones' parameters. */
  onRepublished?(): void;
  /** A sender's `sparesFullLayer` changed. */
  onFullLayer?(): void;
  deviceFactory?: () => Promise<Device>;
  /** Test injection; production asks the browser. */
  hardwareVideo?: () => Promise<HardwareVideo>;
  /** Test injection; production asks the browser. */
  decodesAv1?: () => Promise<boolean>;
  /** Test injection; production SDK operations are bounded to ten seconds. */
  sdkTimeoutMs?: number;
  /** Test injection; production waits SDK_LOAD_TIMEOUT_MS for the chunk. */
  sdkLoadTimeoutMs?: number;
};
export interface MediaConnection {
  /** `sends`: something is published right after, so the send transport is
   * asked for together with the rest. */
  start(capabilities: RtpCapabilities, sends?: boolean): Promise<void>;
  publish(publication: MediaPublication): Promise<MediaSender>;
  /** Sends `track` in place of the running one of `kind`, under the same
   * producer and in the same codec: receivers notice only the new picture or
   * sound. `false` when nothing of `kind` is sent. */
  replaceTrack(kind: TrackKind, track: MediaStreamTrack): Promise<boolean>;
  closeSource(kind: TrackKind, expectedProducerId?: string): Promise<void>;
  setSourcePaused(kind: TrackKind, paused: boolean): Promise<void>;
  /** Whether the Live keeps text sharp (GEL-32): the server then holds its
   * viewers at full size on a weak download. Applies to later screen
   * producers too. Best-effort: a failed request is sent again with the
   * next call. */
  setScreenMode(sharp: boolean): Promise<void>;
  sender(kind: TrackKind): MediaSender | undefined;
  senders(): MediaSender[];
  consumers(): ReceivedSource[];
  /** What the last codec choice rested on, for diagnostics. */
  videoChoice(): {
    roomCodecs: string[] | null;
    encoders: HardwareVideo | null;
    decodesAv1: boolean | null;
  };
  transportState(direction: "send" | "recv"): string;
  restartIce(direction: "send" | "recv"): Promise<void>;
  getStats(): Promise<StatsEntry[]>;
  handleEvent(event: MediaEvent): void;
  close(): void;
}
// The browser SDK is a large part of the app; it loads with the first call.
type BrowserSdk = typeof import("mediasoup-client");
const importBrowserSdk = (): Promise<BrowserSdk> => import("mediasoup-client");
let importSdk = importBrowserSdk;
let browserSdk: Promise<BrowserSdk> | null = null;
/** A failed import is not kept: the next call asks again. It fails as
 * `sdk_load_failed`, e.g. when a deploy replaced the chunk this tab knows. */
const loadBrowserSdk = (): Promise<BrowserSdk> => {
  browserSdk ??= importSdk().catch((error: unknown) => {
    browserSdk = null;
    const failure = new MediaError("sdk_load_failed");
    failure.cause = error;
    throw failure;
  });
  return browserSdk;
};
/** How long a call waits for the SDK's chunk on a slow first download. It
 * has its own budget: the ten seconds of SDK operations start after it. */
export const SDK_LOAD_TIMEOUT_MS = 60_000;
/** Starts fetching the browser SDK, e.g. while a call's ticket is requested. */
export const preloadMediaSdk = (): void => {
  void loadBrowserSdk().catch(() => {});
};
/** Tests: replaces the SDK's import (`undefined` restores it) and forgets
 * what was loaded. */
export function setBrowserSdkImportForTests(
  load: (() => Promise<BrowserSdk>) | undefined,
): void {
  importSdk = load ?? importBrowserSdk;
  browserSdk = null;
}

export const createMediaConnection = (
  options: MediaConnectionOptions,
): MediaConnection => new MediasoupConnection(options);

const consumerKey = (source: { consumerId: string; generation: string }) =>
  `${source.consumerId}:${source.generation}`;

type Publication = {
  producer: Producer;
  sender: MediaSender;
  input: MediaPublication;
  codec: string;
  /** The mime type it is sent in. */
  mime: string;
  paused: boolean;
  /** The mode the server last heard for this screen producer. */
  sharp: boolean;
  /** Until when its full layer is left out, by `performance.now()`. */
  sparedUntil: number;
  /** What it had sent when no viewer took the full layer. */
  sentUnwanted: LayersSent | null;
};
/** What was sent so far of the full layer, and the frames of the smallest. */
type LayersSent = {
  at: number;
  frames: number;
  bytes: number;
  /** Bitrate cap of the full layer. */
  cap: number;
  leastFrames: number;
};
async function layersSent(
  sender: RTCRtpSender | undefined,
): Promise<LayersSent | null> {
  const layers = [...(sender?.getParameters().encodings ?? [])].sort(
    (a, b) => (a.scaleResolutionDownBy ?? 1) - (b.scaleResolutionDownBy ?? 1),
  );
  const [full, least] = [layers[0], layers.at(-1)];
  if (!sender || !full?.maxBitrate || full === least) return null;
  const sent = new Map<unknown, RTCOutboundRtpStreamStats>();
  for (const entry of (await sender.getStats()).values())
    if (entry.type === "outbound-rtp" && entry.rid) sent.set(entry.rid, entry);
  const frames = sent.get(full.rid)?.framesEncoded;
  const bytes = sent.get(full.rid)?.bytesSent;
  const leastFrames = sent.get(least?.rid)?.framesEncoded;
  return frames === undefined ||
    bytes === undefined ||
    leastFrames === undefined
    ? null
    : {
        at: performance.now(),
        frames,
        bytes,
        cap: full.maxBitrate,
        leastFrames,
      };
}
/** Whether the line carried the full layer between two looks and had room for
 * it: every frame, at a third of its bitrate cap or more. Where it only just
 * fits, or not at all, a layer that was left out does not come back cleanly:
 * the browser tries it, gives up, and the picture stands still for 1.6 s. */
function carried(before: LayersSent, now: LayersSent): boolean {
  const smallest = now.leastFrames - before.leastFrames;
  const rate = ((now.bytes - before.bytes) * 8_000) / (now.at - before.at);
  return (
    smallest > 0 &&
    now.frames - before.frames >= 0.9 * smallest &&
    rate >= now.cap / 3
  );
}
const VIDEO_KINDS: readonly TrackKind[] = ["v", "s"];
/** The sound sent with a video source; the server ends it with its parent. */
const CHILD: Partial<Record<TrackKind, TrackKind>> = { s: "sa" };
function emitMediaHook(name: string, detail: unknown): void {
  if (typeof window !== "undefined" && typeof CustomEvent !== "undefined")
    window.dispatchEvent(new CustomEvent(name, { detail }));
}
function sdkErrorName(error: unknown): string {
  if (typeof error !== "object" || error === null) return "";
  // Browser DOMException and errors from another realm need not inherit this
  // realm's Error. Keep their public name without inspecting SDK internals.
  try {
    const name = (error as { name?: unknown }).name;
    return typeof name === "string" ? name : "";
  } catch {
    return "";
  }
}

/** Public SDK surface only; capture and privacy remain owned by the session. */
export class MediasoupConnection implements MediaConnection {
  private device: Device | null = null;
  private send: Transport | null = null;
  private recv: Transport | null = null;
  private ownedTransports = new Set<Transport>();
  private sendCreating: Promise<Transport> | null = null;
  private closed = false;
  private publications = new Map<TrackKind, Publication>();
  private screenSharp = false;
  private received = new Map<string, ReceivedSource>();
  private removed = new Set<string>();
  private queued: MediaEvent[] = [];
  private sendChain: Promise<unknown> = Promise.resolve();
  private sendPending = 0;
  private consumePending = new Set<string>();
  private sendUses = 0;
  private recvUses = 0;
  private compactingSend = false;
  /** The SDK takes consumers one by one; the server is told beside it. */
  private consumeChain: Promise<void> = Promise.resolve();
  private consumerRequests: Array<() => Promise<void>> = [];
  private consumerRequestsOpen = 0;
  private sdkWaits = new Set<() => void>();
  private sendDeadlineEpochMs: number | undefined;
  /** What every receiver decodes; null until a server says. */
  private videoCodecs: VideoCodecs | null = null;
  /** The last probes that ran, for `videoChoice`. */
  private probedEncoders: HardwareVideo | null = null;
  /** The SDK refused VP9 SVC once; VP9 goes out without layers from then on. */
  private vp9SvcRefused = false;
  private probedDecodesAv1: boolean | null = null;
  /** Nobody can see the call's cameras now, and the server pauses them. */
  private unseen = false;
  private paused = new Set<ReceivedSource>();
  private stopFollowingPage = () => {};
  /** The server sends a camera in half its size on request. */
  private prefersLayers = false;
  /** Consumer ID -> stops following the size its camera is shown in. */
  private sizes = new Map<string, () => void>();
  constructor(private readonly options: MediaConnectionOptions) {}

  private live(): void {
    if (this.closed) throw new MediaError("connection_closed");
  }
  private async sdk<T>(
    operation: () => Promise<T>,
    direction: "send" | "recv",
    fatal = true,
    retire?: (value: T) => void,
    deadlineEpochMs?: number,
  ): Promise<T> {
    this.live();
    if (this.sdkWaits.size >= 128) throw new MediaError("request_overflow");
    const budget = Math.max(
      0,
      Math.min(
        this.options.sdkTimeoutMs ?? 10_000,
        (deadlineEpochMs ?? Infinity) - Date.now(),
      ),
    );
    const deadline = performance.now() + budget;
    let finished = false;
    return new Promise<T>((resolve, reject) => {
      const settleError = (error: unknown) => {
        if (finished) return;
        finished = true;
        clearTimeout(timer);
        this.sdkWaits.delete(cancel);
        reject(error);
      };
      const timeout = () => {
        const error = new MediaError("sdk_timeout");
        settleError(error);
        if (fatal) this.fail(error, direction);
      };
      const cancel = () => settleError(new MediaError("connection_closed"));
      const timer = setTimeout(timeout, budget);
      this.sdkWaits.add(cancel);
      // Check elapsed time around the SDK call too: a blocked event loop must
      // not turn a late resolution into success before the timer can run.
      void Promise.resolve()
        .then(() => {
          if (finished || this.closed)
            throw new MediaError("connection_closed");
          if (performance.now() >= deadline)
            throw new MediaError("sdk_timeout");
          return operation();
        })
        .then(
          (value) => {
            if (finished || this.closed) {
              retire?.(value);
              return;
            }
            if (performance.now() >= deadline) {
              retire?.(value);
              timeout();
              return;
            }
            finished = true;
            clearTimeout(timer);
            this.sdkWaits.delete(cancel);
            resolve(value);
          },
          (error: unknown) => {
            if (finished) return;
            const failure = sdkErrorName(error)
              ? error
              : new MediaError("sdk_failed");
            if (failure instanceof MediaError && failure.code === "sdk_timeout")
              timeout();
            else settleError(failure);
          },
        );
    });
  }
  /** The browser SDK, outside the SDK operations' budget; a close stops
   * the wait, the download goes on for the next call. */
  private async browserSdk(): Promise<BrowserSdk> {
    this.live();
    let cancel = () => {};
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      return await Promise.race([
        loadBrowserSdk(),
        new Promise<never>((_, reject) => {
          cancel = () => reject(new MediaError("connection_closed"));
          this.sdkWaits.add(cancel);
          timer = setTimeout(
            () => reject(new MediaError("sdk_load_timeout")),
            this.options.sdkLoadTimeoutMs ?? SDK_LOAD_TIMEOUT_MS,
          );
        }),
      ]);
    } finally {
      clearTimeout(timer);
      this.sdkWaits.delete(cancel);
    }
  }
  async start(capabilities: RtpCapabilities, sends = false): Promise<void> {
    this.live();
    let factory = this.options.deviceFactory;
    if (!factory) {
      const { Device } = await this.browserSdk();
      factory = () => Device.factory();
    }
    const device = await this.sdk(factory, "recv");
    this.live();
    await this.sdk(
      () => device.load({ routerRtpCapabilities: capabilities }),
      "recv",
    );
    this.live();
    this.device = device;
    // AV1 comes as one stream: only a device that decodes it smoothly
    // offers to receive it (issue #318).
    const av1Decoding = await (this.options.decodesAv1 ?? decodesAv1)();
    this.probedDecodesAv1 = av1Decoding;
    this.live();
    // The server takes a socket's requests in order, so none of these waits
    // for the answer to the one before it.
    const answers = Promise.all([
      this.options.request("capabilities", {
        rtp: receivableCapabilities(device.recvRtpCapabilities, av1Decoding),
      }),
      this.makeTransport("recv"),
    ]);
    // A failure here is not the start's: the first publication asks again.
    if (sends) void this.sendTransport().catch(() => {});
    const [announced, recv] = await answers;
    this.live();
    if (!isVideoCodecs(announced?.codecs))
      throw new MediaError("negotiation_failed");
    this.noteVideoCodecs(announced.codecs);
    this.prefersLayers = announced.prefersLayers === true;
    this.recv = recv;
    if (announced.pausesConsumers === true)
      this.stopFollowingPage = followUnseenPage((unseen) => {
        this.unseen = unseen;
        if (unseen) this.received.forEach((source) => this.pauseCamera(source));
        else this.resumeCameras();
      });
    for (const event of this.queued.splice(0)) this.handleEvent(event);
  }

  private async makeTransport(direction: "send" | "recv"): Promise<Transport> {
    const params = await this.options.request(
      "transport",
      { direction },
      direction === "send" ? this.sendDeadlineEpochMs : undefined,
    );
    this.live();
    if (
      !this.device ||
      !params.id ||
      !params.iceParameters ||
      !Array.isArray(params.iceCandidates) ||
      !params.dtlsParameters
    )
      throw new MediaError("invalid_transport");
    const options: TransportOptions = {
      ...params,
      iceServers: this.options.iceServers,
    };
    const transport =
      direction === "send"
        ? this.device.createSendTransport(options)
        : this.device.createRecvTransport(options);
    this.ownedTransports.add(transport);
    transport.on("connect", ({ dtlsParameters }, done, fail) => {
      void this.options
        .request(
          "connect",
          { transportId: transport.id, dtls: dtlsParameters },
          direction === "send" ? this.sendDeadlineEpochMs : undefined,
        )
        .then(() => {
          this.live();
          done();
        }, fail)
        .catch(fail);
    });
    transport.on("connectionstatechange", (state) => {
      if (!this.closed) this.options.onTransportState(direction, state);
    });
    if (direction === "send")
      transport.on("produce", ({ rtpParameters, appData }, done, fail) => {
        const publication = appData.publication as MediaPublication;
        const old = appData.expectedOldProducerId as string | undefined;
        try {
          this.checkPublication(publication);
        } catch (error) {
          fail(error as Error);
          return;
        }
        void this.options
          .request(
            "produce",
            {
              k: publication.kind,
              rtp: rtpParameters,
              epoch: publication.epoch,
              ...(publication.parent ? { parent: publication.parent } : {}),
              ...(old ? { expectedOldProducerId: old } : {}),
              ...(publication.track.kind === "video"
                ? {
                    height: Math.min(
                      65535,
                      publication.track.getSettings().height ?? 0,
                    ),
                  }
                : {}),
              paused: publication.paused ?? false,
            },
            publication.deadlineEpochMs ?? this.sendDeadlineEpochMs,
          )
          .then(({ producerId }) => {
            if (!producerId) throw new MediaError("invalid_producer");
            if (
              this.closed ||
              publication.isCurrent?.() === false ||
              Date.now() >=
                (publication.deadlineEpochMs ??
                  this.sendDeadlineEpochMs ??
                  Infinity)
            ) {
              void this.options
                .request("closeProducer", { producerId })
                .catch(() => {});
              throw new MediaError("connection_closed");
            }
            done({ id: producerId });
          }, fail)
          .catch(fail);
      });
    return transport;
  }

  private async sendTransport(): Promise<Transport> {
    this.live();
    if (this.send) return this.send;
    this.sendCreating ??= this.makeTransport("send")
      .then((transport) => {
        this.live();
        this.send = transport;
        return transport;
      })
      .finally(() => {
        this.sendCreating = null;
      });
    return this.sendCreating;
  }
  private serialize<T>(job: () => Promise<T>): Promise<T> {
    if (this.closed) return Promise.reject(new MediaError("connection_closed"));
    if (this.sendPending >= 64)
      return Promise.reject(new MediaError("request_overflow"));
    this.sendPending += 1;
    const run = this.sendChain.then(job, job).finally(() => {
      this.sendPending -= 1;
    });
    this.sendChain = run.then(
      () => undefined,
      () => undefined,
    );
    return run;
  }
  publish(input: MediaPublication): Promise<MediaSender> {
    return this.serialize(async () => {
      const previousDeadline = this.sendDeadlineEpochMs;
      this.sendDeadlineEpochMs = input.deadlineEpochMs;
      try {
        return await this.publishNow(input);
      } catch (error) {
        if (
          input.deadlineEpochMs !== undefined &&
          !this.closed &&
          error instanceof MediaError &&
          ["sdk_timeout", "request_timeout", "live_recovery_timeout"].includes(
            error.code,
          )
        ) {
          // The common budget includes transport creation and compaction too.
          const transport = this.send;
          if (transport) {
            if (!transport.closed) transport.close();
            void this.options
              .request("closeTransport", { transportId: transport.id })
              .catch(() => {});
          }
          this.fail(error, "send");
        }
        throw error;
      } finally {
        this.sendDeadlineEpochMs = previousDeadline;
      }
    });
  }
  private checkPublication(input: MediaPublication): void {
    this.live();
    if (input.isCurrent?.() === false)
      throw new MediaError("publication_cancelled");
    if (
      Date.now() >=
      (input.deadlineEpochMs ?? this.sendDeadlineEpochMs ?? Infinity)
    )
      throw new MediaError("live_recovery_timeout");
  }
  private async replaceNow(
    held: Publication,
    input: MediaPublication,
  ): Promise<void> {
    if (held.producer.track !== input.track)
      await this.sdk(
        () => held.producer.replaceTrack({ track: input.track }),
        "send",
        true,
        undefined,
        input.deadlineEpochMs ?? this.sendDeadlineEpochMs,
      );
    this.checkPublication(input);
    held.input = {
      ...input,
      deadlineEpochMs: undefined,
      isCurrent: undefined,
    };
    emitMediaHook("gelabber:media-producer", {
      producerId: held.producer.id,
      k: input.kind,
      epoch: input.epoch,
      track: held.producer.track,
      sender: held.producer.rtpSender,
      encodings: held.producer.rtpParameters.encodings,
    });
  }
  private async publishNow(input: MediaPublication): Promise<MediaSender> {
    this.checkPublication(input);
    const device = this.device;
    if (!device || !device.canProduce(input.track.kind as "audio" | "video"))
      throw new MediaError("unsupported_codec");
    if (input.kind === "sa" && !input.parent)
      throw new MediaError("missing_parent");
    const chosen =
      input.track.kind === "video" ? await this.videoCodec(device) : null;
    const codec = chosen
      ? chosen.codec
      : device.sendRtpCapabilities.codecs?.find(
          (c) => c.mimeType.toLowerCase() === "audio/opus",
        );
    this.checkPublication(input);
    if (!codec) throw new MediaError("unsupported_codec");
    const mime = codec.mimeType.toLowerCase();
    const codecOptions = {
      ...this.options.codecOptions(input.kind),
      // Public SDK hint for the initial libwebrtc video bandwidth estimate.
      // It sets no minimum/maximum bitrate or per-encoding upload limit.
      ...(input.track.kind === "video"
        ? { videoGoogleStartBitrate: VIDEO_START_BITRATE_KBPS }
        : {}),
    };
    const signature = JSON.stringify([mime, codecOptions]);
    let previous = this.publications.get(input.kind);
    if (
      previous &&
      previous.codec === signature &&
      previous.input.epoch === input.epoch &&
      previous.input.parent === input.parent
    ) {
      await this.replaceNow(previous, input);
      await this.pauseNow(input.kind, input.paused ?? false);
      return previous.sender;
    }
    if (
      !this.compactingSend &&
      this.send &&
      this.needsCompaction(this.sendUses, this.publications.size)
    ) {
      await this.compactSend();
      previous = this.publications.get(input.kind);
    }
    if (input.kind === "sa") {
      const parent = this.publications.get("s");
      if (!parent || parent.input.epoch !== input.epoch)
        throw new MediaError("missing_parent");
      input = { ...input, parent: parent.producer.id };
    }
    const transport = await this.sendTransport();
    this.checkPublication(input);
    // Three simulcast layers where browsers encode them.
    // mediasoup takes VP9 and AV1 as one stream or SVC only, not simulcast:
    // VP9 carries its three layers inside one stream.
    const layered = mime === "video/vp8" || mime === "video/h264";
    const svc = mime === "video/vp9" && chosen?.vp9Svc === true;
    const base = {
      track: input.track,
      streamId: input.streamId,
      codec,
      codecOptions,
      stopTracks: false,
      disableTrackOnPause: false,
      appData: {
        publication: input,
        expectedOldProducerId: previous?.producer.id,
      },
    };
    const produce = async (options: ProducerOptions): Promise<Producer> => {
      const operationDeadline =
        input.deadlineEpochMs ?? this.sendDeadlineEpochMs;
      try {
        return await this.sdk(
          () => transport.produce(options),
          "send",
          true,
          (late) => late.close(),
          operationDeadline,
        );
      } catch (error) {
        if (
          operationDeadline !== undefined &&
          error instanceof MediaError &&
          ["sdk_timeout", "request_timeout", "live_recovery_timeout"].includes(
            error.code,
          )
        ) {
          // A timed-out RPC can hide a server-created producer ID. Stop the
          // known owned public transport and its server publications regardless
          // of whether the late produce callback ever returns that ID.
          if (!transport.closed) transport.close();
          void this.options
            .request("closeTransport", { transportId: transport.id })
            .catch(() => {});
          this.fail(error, "send");
        }
        // A native SDP rejection can leave the SDK handler between descriptions.
        // Retire its public send transport before a later UI retry, retaining
        // existing captures and the receive transport. Also covers VP8 fallback.
        if (
          sdkErrorName(error) === "OperationError" &&
          !this.compactingSend &&
          this.send === transport
        )
          await this.compactSend();
        throw error;
      }
    };
    let producer: Producer;
    this.sendUses += 1;
    try {
      producer = await produce({
        ...base,
        ...(layered
          ? {
              encodings: [
                { scaleResolutionDownBy: 4 },
                { scaleResolutionDownBy: 2 },
                { scaleResolutionDownBy: 1 },
              ],
            }
          : svc
            ? { encodings: [{ scalabilityMode: VP9_SVC_MODE }] }
            : {}),
      });
    } catch (error) {
      const name = sdkErrorName(error);
      // libwebrtc may report an unsupported scalability mode as an
      // OperationError; produce() has compacted the send transport by now.
      // Any OperationError then counts as a refusal: VP9 SVC is only tried
      // in a room without VP8 or H.264, where plain VP9 is the way out.
      const refused =
        name === "UnsupportedError" ||
        name === "NotSupportedError" ||
        (svc && name === "OperationError");
      if (!(layered || svc) || !refused) throw error;
      this.live();
      if (svc) {
        // The codec choice runs again without SVC: plain VP9 in a room
        // without VP8 or H.264.
        this.vp9SvcRefused = true;
        return this.publishNow(input);
      }
      this.sendUses += 1;
      producer = await produce(base);
    }
    if (
      this.closed ||
      input.isCurrent?.() === false ||
      Date.now() >=
        (input.deadlineEpochMs ?? this.sendDeadlineEpochMs ?? Infinity)
    ) {
      producer.close();
      void this.options
        .request("closeProducer", { producerId: producer.id })
        .catch(() => {});
      throw new MediaError(
        this.closed ? "connection_closed" : "publication_cancelled",
      );
    }
    const sender: MediaSender = {
      sourceKind: input.kind,
      get producerId() {
        return held.producer.id;
      },
      get track() {
        return held.producer.track;
      },
      get rtpSender() {
        return held.producer.rtpSender;
      },
      get sparesFullLayer() {
        return performance.now() < held.sparedUntil;
      },
      replaceTrack: async (track) => {
        this.live();
        if (this.publications.get(input.kind) !== held)
          throw new MediaError("publication_replaced");
        await this.sdk(() => held.producer.replaceTrack({ track }), "send");
        this.live();
        if (track) held.input = { ...held.input, track };
      },
      getParameters: () =>
        held.producer.rtpSender?.getParameters() ?? { encodings: [] },
      setParameters: async (params) => {
        this.live();
        const sender = held.producer.rtpSender;
        if (sender)
          await this.sdk(
            () => sender.setParameters(params as RTCRtpSendParameters),
            "send",
          );
        this.live();
      },
    };
    const held: Publication = {
      producer,
      sender,
      input: { ...input, deadlineEpochMs: undefined, isCurrent: undefined },
      codec: signature,
      mime,
      paused: input.paused ?? false,
      sharp: false,
      sparedUntil: 0,
      sentUnwanted: null,
    };
    this.publications.set(input.kind, held);
    emitMediaHook("gelabber:media-producer", {
      producerId: producer.id,
      k: input.kind,
      epoch: input.epoch,
      track: producer.track,
      sender: producer.rtpSender,
      encodings: producer.rtpParameters.encodings,
    });
    // The server transaction already replaced the old producer. The app owns tracks.
    previous?.producer.close();
    await this.pauseNow(input.kind, input.paused ?? false);
    if (input.kind === "s") await this.sendScreenMode();
    return sender;
  }

  private async videoCodec(device: Device) {
    const allowed = this.videoCodecs?.video ?? [];
    // Asked only where it can change the choice.
    const asked =
      allowed.includes("video/h264") ||
      allowed.includes("video/av1") ||
      allowed.includes("video/vp9");
    const hardware = asked
      ? await (this.options.hardwareVideo ?? hardwareVideo)()
      : SOFTWARE_VIDEO;
    // Firefox accepts the mode and silently sends one layer.
    const vp9Svc =
      hardware.vp9Svc &&
      !this.vp9SvcRefused &&
      device.handlerName.startsWith("Chrome") === true;
    const { videoEncoder, preferredCodec } = useMediaSettings.getState();
    const gated = {
      ...(videoEncoder === "software" ? SOFTWARE_VIDEO : hardware),
      vp9Svc,
    };
    if (asked) this.probedEncoders = gated;
    return {
      codec: chooseVideoCodec(
        device.sendRtpCapabilities.codecs ?? [],
        allowed,
        gated,
        preferredCodec,
      ),
      vp9Svc,
    };
  }
  private wantFullLayer(held: Publication): void {
    const spared = held.sender.sparesFullLayer;
    held.sparedUntil = 0;
    held.sentUnwanted = null;
    if (spared) this.options.onFullLayer?.();
  }
  /** No viewer takes the full layer. It is left out when the line carried it
   * since the server said so before. Only where viewers were seen to have it
   * again within about a second: from Safari it took up to 5 s and more, and
   * H.264, which comes from a hardware encoder, was not measured. */
  private async spareFullLayer(held: Publication): Promise<void> {
    if (
      held.mime !== "video/vp8" ||
      !/^(Chrome|Firefox)/.test(this.device?.handlerName ?? "")
    )
      return;
    if (held.sender.sparesFullLayer) {
      held.sparedUntil = performance.now() + SPARED_MS;
      return;
    }
    const before = held.sentUnwanted;
    const now = await layersSent(held.producer.rtpSender);
    // Wanted, or said again, while the browser counted.
    if (held.sentUnwanted !== before) return;
    held.sentUnwanted = now;
    if (!before || !now || !carried(before, now)) return;
    held.sparedUntil = performance.now() + SPARED_MS;
    this.options.onFullLayer?.();
  }
  private noteVideoCodecs(next: VideoCodecs): void {
    // The event can overtake the `capabilities` result, and the other way.
    if (this.videoCodecs && next.revision <= this.videoCodecs.revision) return;
    this.videoCodecs = { video: [...next.video], revision: next.revision };
    if (this.publications.size > 0)
      void this.serialize(() => this.recodeVideo()).catch((error: unknown) => {
        if (!this.closed) this.options.onError(error);
      });
  }
  /** Sends each video source again whose best codec changed, with its
   * sound after it. Viewers get it as a new source of the same capture. */
  private async recodeVideo(): Promise<void> {
    const device = this.device;
    if (!device || this.closed) return;
    const { codec } = await this.videoCodec(device);
    this.live();
    if (!codec) return;
    let republished = false;
    for (const kind of VIDEO_KINDS) {
      const held = this.publications.get(kind);
      const track = held?.producer.track;
      if (!held || !track || held.mime === codec.mimeType.toLowerCase())
        continue;
      const childKind = CHILD[kind];
      const child = childKind ? this.publications.get(childKind) : undefined;
      const childTrack = child?.producer.track;
      await this.publishNow({ ...held.input, track });
      republished = true;
      if (!childKind || !child) continue;
      // The server ended it with its parent; the event may still be on its way.
      if (this.publications.get(childKind) === child) {
        this.publications.delete(childKind);
        child.producer.close();
      }
      if (childTrack && childTrack.readyState !== "ended")
        await this.publishNow({ ...child.input, track: childTrack });
    }
    if (republished) this.options.onRepublished?.();
  }

  /** The pinned Firefox handler does not reuse stopped m-lines. Compact through
   * public transports, closing the old native PC before creating its replacement. */
  private needsCompaction(uses: number, active: number): boolean {
    const dead = uses - active;
    return (
      Boolean(this.device?.handlerName.startsWith("Firefox")) &&
      dead >= 16 &&
      dead > 2 * active
    );
  }
  private async compactSend(): Promise<void> {
    const old = this.send;
    if (!old) return;
    const inputs = [...this.publications.values()]
      .flatMap((p) =>
        p.producer.track ? [{ ...p.input, track: p.producer.track }] : [],
      )
      .sort((a, b) => Number(a.kind === "sa") - Number(b.kind === "sa"));
    this.compactingSend = true;
    this.publications.clear();
    this.send = null;
    old.close();
    this.ownedTransports.delete(old);
    this.sendUses = 0;
    try {
      await this.options.request(
        "closeTransport",
        { transportId: old.id },
        this.sendDeadlineEpochMs,
      );
      this.live();
      for (const input of inputs) await this.publishNow(input);
    } catch (error) {
      if (!this.closed) this.options.onTransportState("send", "failed");
      throw error;
    } finally {
      this.compactingSend = false;
    }
  }
  private async compactRecv(): Promise<void> {
    const old = this.recv;
    if (!old) return;
    this.recv = null;
    for (const [id, source] of [...this.received]) {
      this.rememberClosed(source);
      this.removeConsumer(id);
    }
    old.close();
    this.ownedTransports.delete(old);
    this.recvUses = 0;
    try {
      await this.options.request("closeTransport", { transportId: old.id });
      this.live();
      this.recv = await this.makeTransport("recv");
      this.live();
      // Server creates fresh authorized Consumers for the new receive transport.
      for (const event of this.queued.splice(0)) this.handleEvent(event);
    } catch (error) {
      if (!this.closed) this.options.onTransportState("recv", "failed");
      throw error;
    }
  }

  private async pauseNow(kind: TrackKind, paused: boolean): Promise<void> {
    this.live();
    const held = this.publications.get(kind);
    if (!held) return;
    if (paused) held.producer.pause();
    else held.producer.resume();
    if (held.paused === paused) return;
    await this.options.request(
      paused ? "pauseProducer" : "resumeProducer",
      {
        producerId: held.producer.id,
      },
      this.sendDeadlineEpochMs,
    );
    this.live();
    if (this.publications.get(kind) === held) {
      held.paused = paused;
      held.input = { ...held.input, paused };
    }
  }
  setSourcePaused(kind: TrackKind, paused: boolean): Promise<void> {
    return this.serialize(() => this.pauseNow(kind, paused));
  }
  setScreenMode(sharp: boolean): Promise<void> {
    // Set at once, so a screen published right after picks it up.
    this.screenSharp = sharp;
    return this.serialize(() => this.sendScreenMode());
  }
  private async sendScreenMode(): Promise<void> {
    this.live();
    const held = this.publications.get("s");
    const sharp = this.screenSharp;
    if (!held || held.sharp === sharp) return;
    try {
      await this.options.request(
        "screenMode",
        { producerId: held.producer.id, sharp },
        this.sendDeadlineEpochMs,
      );
    } catch {
      // A failed request (a timeout, a closed connection) leaves the mode
      // untold, and the next call sends it again.
      return;
    }
    if (this.publications.get("s") === held) held.sharp = sharp;
  }
  replaceTrack(kind: TrackKind, track: MediaStreamTrack): Promise<boolean> {
    return this.serialize(async () => {
      const held = this.publications.get(kind);
      if (!held) return false;
      await this.replaceNow(held, { ...held.input, track });
      return true;
    });
  }
  closeSource(kind: TrackKind, expectedProducerId?: string): Promise<void> {
    return this.serialize(async () => {
      const held = this.publications.get(kind);
      if (
        !held ||
        (expectedProducerId !== undefined &&
          held.producer.id !== expectedProducerId)
      )
        return;
      this.publications.delete(kind);
      held.producer.close();
      await this.options.request("closeProducer", {
        producerId: held.producer.id,
      });
    });
  }
  sender(kind: TrackKind): MediaSender | undefined {
    return this.publications.get(kind)?.sender;
  }
  senders(): MediaSender[] {
    return [...this.publications.values()].map((p) => p.sender);
  }
  consumers(): ReceivedSource[] {
    return [...this.received.values()];
  }
  videoChoice() {
    return {
      roomCodecs: this.videoCodecs ? [...this.videoCodecs.video] : null,
      encoders: this.probedEncoders,
      decodesAv1: this.probedDecodesAv1,
    };
  }
  transportState(direction: "send" | "recv"): string {
    return (
      (direction === "send" ? this.send : this.recv)?.connectionState ?? "new"
    );
  }
  async restartIce(direction: "send" | "recv"): Promise<void> {
    this.live();
    const transport = direction === "send" ? this.send : this.recv;
    if (!transport) throw new MediaError("transport_missing");
    const params = await this.options.request("restartIce", {
      transportId: transport.id,
    });
    this.live();
    await this.sdk(() => transport.restartIce(params), direction);
    this.live();
  }

  private fail(error: Error, direction: "send" | "recv"): void {
    if (this.closed) return;
    this.options.onError(error, true);
    this.close();
    this.options.onTransportState(direction, "failed");
  }
  private rememberClosed(source: {
    consumerId: string;
    generation: string;
  }): void {
    this.removed.add(consumerKey(source));
    while (this.removed.size > 256) {
      const candidate = [...this.removed].find(
        (key) => !this.consumePending.has(key),
      );
      if (!candidate) break;
      this.removed.delete(candidate);
    }
  }

  handleEvent(event: MediaEvent): void {
    if (this.closed) return;
    if (event.op === "producerClosed") {
      for (const [kind, held] of this.publications)
        if (
          held.producer.id === event.producerId &&
          held.input.epoch === event.epoch
        ) {
          this.publications.delete(kind);
          held.producer.close();
        }
      return;
    }
    if (event.op === "fullLayer") {
      for (const held of this.publications.values())
        if (held.producer.id === event.producerId)
          if (event.wanted) this.wantFullLayer(held);
          else void this.spareFullLayer(held).catch(() => {});
      return;
    }
    if (event.op === "codecs") {
      this.noteVideoCodecs(event);
      return;
    }
    if (event.op === "consumerClosed") {
      this.rememberClosed(event);
      this.queued = this.queued.filter(
        (queued) =>
          !("consumerId" in queued) ||
          consumerKey(queued) !== consumerKey(event),
      );
      const held = this.received.get(event.consumerId);
      if (held?.generation === event.generation)
        this.removeConsumer(event.consumerId);
      return;
    }
    if ("consumerId" in event && this.removed.has(consumerKey(event))) return;
    if (!this.recv) {
      if (!this.queueEvent(event))
        this.fail(new MediaError("event_overflow"), "recv");
      return;
    }
    if (event.op === "consumer") {
      const key = consumerKey(event);
      if (
        this.consumePending.has(key) ||
        this.received.has(event.consumerId) ||
        this.removed.has(key)
      )
        return;
      if (this.consumePending.size >= 1024) {
        this.fail(new MediaError("event_overflow"), "recv");
        return;
      }
      this.consumePending.add(key);
      const job = () => this.consume(event);
      this.consumeChain = this.consumeChain.then(job, job).finally(() => {
        this.consumePending.delete(key);
      });
      return;
    }
    const held = this.received.get(event.consumerId);
    if (!held) {
      if (!this.queueEvent(event))
        this.fail(new MediaError("event_overflow"), "recv");
      return;
    }
    if (held.generation !== event.generation) return;
    if (event.op === "consumerState") {
      held.paused = event.paused;
      if (event.paused) held.consumer.pause();
      else held.consumer.resume();
    }
    if (event.op === "layers") {
      emitMediaHook("gelabber:media-layers", {
        ...event,
        producerId: held.producerId,
        owner: held.owner,
        k: held.k,
        epoch: held.epoch,
      });
    }
  }
  private queueEvent(event: MediaEvent): boolean {
    if ("consumerId" in event) {
      const index = this.queued.findIndex(
        (queued) =>
          queued.op === event.op &&
          "consumerId" in queued &&
          consumerKey(queued) === consumerKey(event),
      );
      if (index >= 0) {
        this.queued[index] = event;
        return true;
      }
    }
    if (this.queued.length >= 3 * 1024) return false;
    this.queued.push(event);
    return true;
  }
  private async consume(event: ConsumerAnnouncement): Promise<void> {
    if (
      this.closed ||
      this.removed.has(consumerKey(event)) ||
      this.received.has(event.consumerId)
    )
      return;
    let consumer: Consumer | null = null;
    const transport = this.recv;
    if (!transport) return;
    try {
      if (this.needsCompaction(this.recvUses, this.received.size)) {
        this.rememberClosed(event);
        await this.compactRecv();
        return;
      }
      this.recvUses += 1;
      consumer = await this.sdk(
        () =>
          transport.consume({
            id: event.consumerId,
            producerId: event.producerId,
            kind: event.kind,
            rtpParameters: event.rtpParameters,
            appData: {
              owner: event.owner,
              sourceKind: event.k,
              epoch: event.epoch,
              generation: event.generation,
              parent: event.parent,
            },
          }),
        "recv",
        true,
        (late) => late.close(),
      );
      if (
        this.closed ||
        this.recv !== transport ||
        this.removed.has(consumerKey(event))
      ) {
        consumer.close();
        return;
      }
      const source: ReceivedSource = {
        ...event,
        consumer,
        track: consumer.track,
        stream: createStream([consumer.track]) as MediaStream,
        rtpReceiver: consumer.rtpReceiver,
      };
      this.received.set(event.consumerId, source);
      if (event.paused) consumer.pause();
      emitMediaHook("gelabber:media-consumer", {
        consumerId: source.consumerId,
        producerId: source.producerId,
        owner: source.owner,
        k: source.k,
        epoch: source.epoch,
        generation: source.generation,
        track: source.track,
        receiver: source.rtpReceiver,
        rtpParameters: consumer.rtpParameters,
      });
      this.options.onConsumer(source);
      if (
        this.closed ||
        this.recv !== transport ||
        this.removed.has(consumerKey(event)) ||
        this.received.get(event.consumerId) !== source
      ) {
        this.removeConsumer(event.consumerId);
        return;
      }
      // Everything queued while the SDK worked is older than what arrives
      // from here on, so it goes first.
      this.applyQueued(event);
      this.tell(() => this.ready(source));
    } catch (error) {
      consumer?.close();
      this.removeConsumer(event.consumerId);
      this.tell(() => this.consumerFailed(event, error));
    }
  }
  private applyQueued(source: ConsumerAnnouncement): void {
    const key = consumerKey(source);
    const mine = (event: MediaEvent) =>
      "consumerId" in event && consumerKey(event) === key;
    const queued = this.queued.filter(mine);
    this.queued = this.queued.filter((event) => !mine(event));
    for (const event of queued) this.handleEvent(event);
  }
  /** Runs a consumer's request to the server beside the others', at most
   * `CONSUMER_REQUESTS` at once. */
  private tell(request: () => Promise<void>): void {
    this.consumerRequests.push(request);
    this.sendConsumerRequests();
  }
  private sendConsumerRequests(): void {
    while (this.consumerRequestsOpen < CONSUMER_REQUESTS) {
      const request = this.consumerRequests.shift();
      if (!request) return;
      this.consumerRequestsOpen += 1;
      void request().finally(() => {
        this.consumerRequestsOpen -= 1;
        this.sendConsumerRequests();
      });
    }
  }
  private async ready(source: ReceivedSource): Promise<void> {
    // Closed or compacted away meanwhile; its ID may name a newer consumer.
    const gone = () => this.received.get(source.consumerId) !== source;
    if (gone()) return;
    try {
      await this.options.request("consumerReady", {
        consumerId: source.consumerId,
        generation: source.generation,
      });
      if (this.unseen) this.pauseCamera(source);
      if (!gone()) this.followSize(source);
    } catch (error) {
      if (gone()) return;
      this.removeConsumer(source.consumerId);
      await this.consumerFailed(source, error);
    }
  }
  /** The server stops sending this camera; its video keeps the last picture.
   * The microphones and the Lives, whose sound goes on, stay as they are. */
  private pauseCamera(source: ReceivedSource): void {
    if (source.k !== "v" || this.paused.has(source)) return;
    this.paused.add(source);
    this.tell(async () => {
      if (this.received.get(source.consumerId) !== source) return;
      await this.options
        .request("pauseConsumer", {
          consumerId: source.consumerId,
          generation: source.generation,
        })
        .catch(() => {});
    });
  }
  private resumeCameras(): void {
    for (const source of this.paused) this.tell(() => this.ready(source));
    this.paused.clear();
  }
  /** A camera shown small arrives in half its size; a Live never does. */
  private followSize(source: ReceivedSource): void {
    const { consumerId, generation, k, track } = source;
    if (!this.prefersLayers || k !== "v" || this.sizes.has(consumerId)) return;
    const stop = followCameraSize(track, (half) =>
      this.tell(async () => {
        if (this.received.get(consumerId) !== source) return;
        await this.options
          .request("preferLayer", {
            consumerId,
            generation,
            layer: half ? 1 : null,
          })
          .catch(() => {});
      }),
    );
    this.sizes.set(consumerId, stop);
  }
  private async consumerFailed(
    source: ConsumerAnnouncement,
    error: unknown,
  ): Promise<void> {
    if (this.closed) return;
    await this.options
      .request("consumerFailed", {
        consumerId: source.consumerId,
        generation: source.generation,
      })
      .catch(() => {});
    this.options.onError(error);
  }
  private removeConsumer(id: string): void {
    const source = this.received.get(id);
    if (!source) return;
    this.received.delete(id);
    this.paused.delete(source);
    this.sizes.get(id)?.();
    this.sizes.delete(id);
    source.consumer.close();
    this.options.onConsumerClosed(source);
  }
  async getStats(): Promise<StatsEntry[]> {
    this.live();
    // A transport's report holds every producer's and consumer's rows; their
    // own reports are subsets with the same ids.
    const report = async (
      transport: Transport,
      direction: "send" | "recv",
    ) => ({
      id: transport.id,
      // Diagnostic collection must not consume the SDK budget needed for control.
      rows: statsEntriesFromReport(
        await this.sdk(() => transport.getStats(), direction, false),
      ),
    });
    const reports = await Promise.all([
      ...(this.send ? [report(this.send, "send")] : []),
      ...(this.recv ? [report(this.recv, "recv")] : []),
    ]);
    this.live();
    const qualified = new Map<string, StatsEntry>();
    for (const { id, rows } of reports)
      for (const entry of rows) {
        const row: StatsEntry & Record<string, unknown> = {
          ...entry,
          id: `${id}:${entry.id}`,
        };
        for (const [key, value] of Object.entries(row))
          if (key !== "id" && key.endsWith("Id") && typeof value === "string")
            row[key] = `${id}:${value}`;
        qualified.set(row.id, row);
      }
    return [...qualified.values()];
  }
  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.stopFollowingPage();
    for (const cancel of [...this.sdkWaits]) cancel();
    this.sdkWaits.clear();
    for (const held of this.publications.values()) held.producer.close();
    this.publications.clear();
    for (const id of [...this.received.keys()]) this.removeConsumer(id);
    for (const transport of this.ownedTransports) transport.close();
    this.ownedTransports.clear();
    this.device = null;
    this.send = null;
    this.recv = null;
    this.queued = [];
    this.consumerRequests = [];
    this.sendChain = Promise.resolve();
  }
}
