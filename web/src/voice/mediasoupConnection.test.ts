import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Device } from "mediasoup-client";
import type {
  ConsumerOptions,
  ProducerCodecOptions,
  ProducerOptions,
  RtpCapabilities,
  RtpParameters,
  TransportOptions,
} from "mediasoup-client/types";
import {
  MediasoupConnection,
  preloadMediaSdk,
  setBrowserSdkImportForTests,
  type MediaConnectionOptions,
  type MediaPublication,
  type ReceivedSource,
  type RtpSenderParameters,
} from "./mediasoupConnection.ts";
import { SMALL_AFTER_MS } from "./cameraSizes.ts";
import {
  MediaError,
  type ConsumerAnnouncement,
  type MediaMethod,
  type MediaRequest,
  type MediaRequests,
} from "./media.ts";
import { usePopout } from "./popout.ts";
import { UNSEEN_AFTER_MS } from "./unseenPage.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";

const GENERATION = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const EPOCH = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const NEXT_EPOCH = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const OWNER = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const capabilities: RtpCapabilities = {
  codecs: [
    {
      kind: "audio",
      mimeType: "audio/opus",
      preferredPayloadType: 111,
      clockRate: 48000,
      channels: 2,
    },
    {
      kind: "video",
      mimeType: "video/VP8",
      preferredPayloadType: 96,
      clockRate: 90000,
    },
  ],
};
const rtp: RtpParameters = {
  codecs: [
    { mimeType: "audio/opus", payloadType: 111, clockRate: 48000, channels: 2 },
  ],
  encodings: [{ ssrc: 17 }],
};
const tick = async () => {
  for (let count = 0; count < 15; count += 1) await Promise.resolve();
};
async function foreignNativeOperationError(): Promise<unknown> {
  // Tests use the genuine Node VM without adding Node types to the browser tsconfig.
  const modulePath: string = "node:vm";
  const vm: { runInNewContext: (source: string) => unknown } = await import(
    modulePath
  );
  return vm.runInNewContext(
    "Object.assign(new Error('setRemoteDescription rejected'), {name: 'OperationError'})",
  );
}

class Capture {
  enabled = true;
  readyState = "live";
  stop = vi.fn(() => {
    this.readyState = "ended";
  });
  constructor(
    readonly id: string,
    readonly kind: "audio" | "video",
  ) {}
  getSettings() {
    return { height: this.kind === "video" ? 720 : undefined };
  }
  native() {
    return this as unknown as MediaStreamTrack;
  }
}
class NativeProducer {
  closed = false;
  paused = false;
  private parameters: RtpSenderParameters = {
    transactionId: "native-transaction",
    encodings: [{ maxBitrate: 72000, maxFramerate: 30 }],
  };
  rtpParameters = rtp;
  getStats = vi.fn(async () => new Map());
  rtpSender = {
    getParameters: () => structuredClone(this.parameters),
    setParameters: vi.fn(async (next: RtpSenderParameters) => {
      this.parameters = structuredClone(next);
    }),
  };
  constructor(
    readonly id: string,
    public track: MediaStreamTrack | null,
    private readonly stopTracks: boolean,
  ) {}
  close = vi.fn(() => {
    this.closed = true;
    if (this.stopTracks) this.track?.stop();
  });
  pause = vi.fn(() => {
    this.paused = true;
  });
  resume = vi.fn(() => {
    this.paused = false;
  });
  replaceTrack = vi.fn(
    async ({ track }: { track: MediaStreamTrack | null }) => {
      this.track = track;
    },
  );
  on = vi.fn();
}
class NativeConsumer {
  closed = false;
  paused = false;
  readonly track = new Capture("received", "audio").native();
  rtpReceiver = { getStats: vi.fn(async () => new Map()) };
  constructor(readonly id: string) {}
  close = vi.fn(() => {
    this.closed = true;
  });
  pause = vi.fn(() => {
    this.paused = true;
  });
  resume = vi.fn(() => {
    this.paused = false;
  });
  getStats = vi.fn(async () => new Map());
}
type Handler = (...args: unknown[]) => void;
class PublicTransport {
  connectionState = "connected";
  closed = false;
  handlers = new Map<string, Handler>();
  producers: NativeProducer[] = [];
  consumers: NativeConsumer[] = [];
  productionErrors: Error[] = [];
  failNativeSendOnce = false;
  nativeSendTainted = false;
  consumeGate: PromiseWithResolvers<NativeConsumer> | null = null;
  constructor(
    readonly id: string,
    private readonly trace: string[],
  ) {}
  on(name: string, handler: Handler) {
    this.handlers.set(name, handler);
  }
  close = vi.fn(() => {
    this.trace.push("transport-close:" + this.id);
    this.closed = true;
    for (const producer of this.producers) producer.close();
    for (const consumer of this.consumers) consumer.close();
  });
  produce = vi.fn(async (options: ProducerOptions) => {
    // A genuine failed SDK send leaves its shared SDP handler unusable. The
    // public transport must be replaced; repeating produce cannot repair it.
    if (this.failNativeSendOnce || this.nativeSendTainted) {
      this.failNativeSendOnce = false;
      this.nativeSendTainted = true;
      throw new DOMException("setRemoteDescription rejected", "OperationError");
    }
    const error = this.productionErrors.shift();
    if (error) throw error;
    const id = await new Promise<string>((resolve, reject) => {
      this.handlers.get("produce")?.(
        { rtpParameters: rtp, appData: options.appData },
        ({ id }: { id: string }) => resolve(id),
        reject,
      );
    });
    const producer = new NativeProducer(
      id,
      options.track ?? null,
      options.stopTracks ?? true,
    );
    this.producers.push(producer);
    return producer;
  });
  consume = vi.fn(async (options: ConsumerOptions) => {
    this.trace.push("consume:" + options.id);
    const consumer = this.consumeGate
      ? await this.consumeGate.promise
      : new NativeConsumer(options.id);
    this.consumers.push(consumer);
    return consumer;
  });
  restartIce = vi.fn(async () => {});
  getStats = vi.fn(async () => new Map());
}
class PublicDevice {
  handlerName = "Chrome111";
  recvRtpCapabilities = capabilities;
  sendRtpCapabilities = capabilities;
  transports: PublicTransport[] = [];
  configureSend: ((transport: PublicTransport) => void) | null = null;
  load = vi.fn(async () => {});
  canProduce = vi.fn(() => true);
  constructor(readonly trace: string[]) {}
  createSendTransport(options: TransportOptions) {
    const transport = this.create(options);
    this.configureSend?.(transport);
    return transport;
  }
  createRecvTransport(options: TransportOptions) {
    return this.create(options);
  }
  private create(options: TransportOptions) {
    const transport = new PublicTransport(options.id, this.trace);
    this.transports.push(transport);
    return transport;
  }
}
type Rpc = { method: MediaMethod; data: unknown; deadlineEpochMs?: number };
function fixture(
  sdkTimeoutMs?: number,
  extra: Partial<MediaConnectionOptions> = {},
) {
  const trace: string[] = [],
    requests: Rpc[] = [],
    attached: ReceivedSource[] = [];
  const device = new PublicDevice(trace);
  let transportNumber = 0,
    producerNumber = 0;
  let codecOptions: ProducerCodecOptions = { opusDtx: false, opusStereo: true };
  let intercept:
    | ((method: MediaMethod, data: unknown) => Promise<unknown> | undefined)
    | undefined;
  const request = vi.fn(
    async (method: MediaMethod, data: unknown, deadlineEpochMs?: number) => {
      requests.push({ method, data, deadlineEpochMs });
      trace.push("rpc:" + method);
      const overridden = intercept?.(method, data);
      if (overridden) return overridden;
      if (method === "transport")
        return {
          id: `voice-${++transportNumber}`,
          iceParameters: { usernameFragment: "u", password: "p" },
          iceCandidates: [],
          dtlsParameters: { fingerprints: [] },
        };
      if (method === "capabilities")
        return { codecs: { video: ["video/vp8"], revision: 0 } };
      if (method === "produce")
        return { producerId: "producer-" + ++producerNumber };
      if (method === "restartIce")
        return {
          iceParameters: { usernameFragment: "next", password: "next" },
        };
      return {};
    },
  );
  const onConsumer = vi.fn((source: ReceivedSource) => {
    trace.push("attach:" + source.consumerId);
    attached.push(source);
  });
  const onError = vi.fn(),
    onConsumerClosed = vi.fn(),
    onTransportState = vi.fn();
  const connection = new MediasoupConnection({
    sdkTimeoutMs,
    generation: GENERATION,
    iceServers: [],
    request: request as MediaRequest,
    deviceFactory: async () => device as unknown as Device,
    codecOptions: () => codecOptions,
    onConsumer,
    onConsumerClosed,
    onError,
    onTransportState,
    ...extra,
  });
  active.add(connection);
  return {
    connection,
    device,
    requests,
    trace,
    attached,
    onConsumer,
    onConsumerClosed,
    onError,
    onTransportState,
    setCodec: (options: ProducerCodecOptions) => {
      codecOptions = options;
    },
    intercept: (handler: typeof intercept) => {
      intercept = handler;
    },
    calls: <K extends MediaMethod>(method: K) =>
      requests
        .filter((rpc) => rpc.method === method)
        .map((rpc) => rpc.data as MediaRequests[K]),
    start: (sends?: boolean) => connection.start(capabilities, sends),
  };
}
const active = new Set<MediasoupConnection>();
function publication(
  kind: MediaPublication["kind"],
  capture: Capture,
  extras: Partial<MediaPublication> = {},
): MediaPublication {
  return {
    kind,
    track: capture.native(),
    streamId: "capture-stream",
    epoch: EPOCH,
    ...extras,
  };
}
function announcement(
  extras: Partial<ConsumerAnnouncement> = {},
): ConsumerAnnouncement {
  return {
    op: "consumer",
    consumerId: "consumer-1",
    producerId: "remote-producer",
    owner: OWNER,
    k: "a",
    epoch: EPOCH,
    generation: GENERATION,
    kind: "audio",
    rtpParameters: rtp,
    paused: true,
    ...extras,
  };
}

beforeEach(() => {
  vi.stubGlobal(
    "MediaStream",
    class {
      constructor(readonly tracks: MediaStreamTrack[]) {}
      getTracks() {
        return this.tracks;
      }
    },
  );
});

describe("bounded live publication recovery through the public SDK", () => {
  it("bounds repeated publish failures without losing current captures, epochs, or audio parents", async () => {
    vi.useFakeTimers();
    const f = fixture();
    await f.start();
    let originalCurrent = true;
    const originalDeadline = Date.now() + 10_000;
    const captures = {
      a: new Capture("mic", "audio"),
      s: new Capture("screen", "video"),
      sa: new Capture("screen-audio", "audio"),
    };
    for (const kind of ["a", "s", "sa"] as const) {
      await f.connection.publish(
        publication(kind, captures[kind], {
          ...(kind === "sa"
            ? { parent: f.connection.sender("s")!.producerId }
            : {}),
          deadlineEpochMs: originalDeadline,
          isCurrent: () => originalCurrent,
        }),
      );
    }
    const recv = f.device.transports[0];
    originalCurrent = false;
    vi.setSystemTime(originalDeadline + 1);
    const deadline = Date.now() + 10_000;
    const camera = new Capture("camera", "video");
    f.intercept((method, data) =>
      method === "produce" && (data as MediaRequests["produce"]).k === "v"
        ? Promise.reject(
            Object.assign(new Error("forbidden"), { code: "forbidden" }),
          )
        : undefined,
    );
    for (let attempt = 0; attempt < 8; attempt += 1) {
      await expect(
        f.connection.publish(
          publication("v", camera, {
            deadlineEpochMs: deadline,
            isCurrent: () => true,
          }),
        ),
      ).rejects.toMatchObject({ code: "forbidden" });
      expect(f.connection.sender("v")).toBeUndefined();
      expect(
        f
          .calls("produce")
          .findLast((data) => (data as { k: string }).k === "sa"),
      ).toMatchObject({ epoch: EPOCH });
      expect(
        f.device.transports
          .flatMap((t) => t.producers)
          .filter((p) => p.track === camera.native()),
      ).toEqual([]);
    }
    expect(recv.closed).toBe(false);
    expect(f.calls("closeTransport")).toHaveLength(0);
    for (const transport of f.device.transports.slice(1)) {
      const parent = transport.producers.find(
        (p) => p.track === captures.s.native(),
      );
      const child = transport.produce.mock.calls.find(
        ([options]) =>
          (options.appData?.publication as MediaPublication).kind === "sa",
      );
      if (child)
        expect((child[0].appData?.publication as MediaPublication).parent).toBe(
          parent?.id,
        );
      for (const [options] of transport.produce.mock.calls)
        expect(options.stopTracks).toBe(false);
    }
    for (const [kind, capture] of Object.entries(captures)) {
      expect(
        f.connection.senders().find((s) => s.sourceKind === kind)?.track,
      ).toBe(capture.native());
      expect(capture.stop).not.toHaveBeenCalled();
    }
    expect(
      f.requests.filter(
        (r) =>
          r.method === "produce" &&
          (r.data as MediaRequests["produce"]).k === "v",
      ),
    ).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          deadlineEpochMs: deadline,
          data: expect.objectContaining({ epoch: EPOCH }),
        }),
      ]),
    );
    expect(f.onError).not.toHaveBeenCalled();
    f.intercept(undefined);
    await f.connection.publish(
      publication("v", camera, { deadlineEpochMs: deadline }),
    );
    expect(f.connection.sender("v")!.track).toBe(camera.native());
    expect(camera.stop).not.toHaveBeenCalled();
  });

  it("passes one absolute deadline through fresh transport, native connect, and producer RPCs", async () => {
    const f = fixture();
    await f.start();
    f.device.configureSend = (transport) => {
      const original = transport.produce.getMockImplementation()!;
      transport.produce.mockImplementationOnce(async (options) => {
        await new Promise<void>((resolve, reject) =>
          transport.handlers.get("connect")?.(
            { dtlsParameters: { fingerprints: [] } },
            resolve,
            reject,
          ),
        );
        return original(options);
      });
    };
    const deadline = Date.now() + 10_000;
    await f.connection.publish(
      publication("s", new Capture("live", "video"), {
        deadlineEpochMs: deadline,
      }),
    );
    for (const method of ["transport", "connect", "produce"] as const) {
      const call = f.requests.findLast((r) => r.method === method);
      expect(call?.deadlineEpochMs).toBe(deadline);
      expect(call?.data).not.toHaveProperty("deadlineEpochMs");
    }
  });

  it("rejects an already expired publication before creating native resources", async () => {
    const f = fixture();
    await f.start();
    const capture = new Capture("live", "video");
    await expect(
      f.connection.publish(
        publication("s", capture, {
          deadlineEpochMs: Date.now() - 1,
        }),
      ),
    ).rejects.toMatchObject({ code: "live_recovery_timeout" });
    expect(f.device.transports).toHaveLength(1);
    expect(f.calls("produce")).toEqual([]);
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("uses the remaining absolute budget for a hung SDK send and retires its late producer", async () => {
    vi.useFakeTimers();
    const f = fixture();
    await f.start();
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    const send = f.device.transports[1],
      pending = Promise.withResolvers<NativeProducer>();
    send.produce.mockImplementationOnce(() => pending.promise);
    const capture = new Capture("live", "video");
    const publishing = f.connection.publish(
      publication("s", capture, { deadlineEpochMs: Date.now() + 25 }),
    );
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "sdk_timeout",
    });
    await tick();
    await vi.advanceTimersByTimeAsync(26);
    await rejected;
    expect(send.closed).toBe(true);
    expect(f.calls("closeTransport")).toContainEqual({ transportId: send.id });
    const late = new NativeProducer("late-sdk-live", capture.native(), false);
    pending.resolve(late);
    await tick();
    expect(late.closed).toBe(true);
    expect(f.connection.sender("s")).toBeUndefined();
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("closes a stale actual producer ID without retiring a newer publication of the same kind", async () => {
    const f = fixture();
    await f.start();
    const capture = new Capture("live", "video");
    const old = await f.connection.publish(publication("s", capture));
    const pending = Promise.withResolvers<{ producerId: string }>();
    f.intercept((method) =>
      method === "produce" ? pending.promise : undefined,
    );
    let current = true;
    const publishing = f.connection.publish(
      publication("s", capture, {
        epoch: NEXT_EPOCH,
        isCurrent: () => current,
      }),
    );
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "connection_closed",
    });
    await tick();
    current = false;
    pending.resolve({ producerId: "stale-server-live" });
    await rejected;
    expect(f.calls("closeProducer")).toContainEqual({
      producerId: "stale-server-live",
    });
    expect(f.connection.sender("s")).toBe(old);
    f.intercept(undefined);
    const next = await f.connection.publish(
      publication("s", capture, { epoch: NEXT_EPOCH }),
    );
    await f.connection.closeSource("s", old.producerId);
    await f.connection.closeSource("s", "stale-server-live");
    expect(f.connection.sender("s")).toBe(next);
    expect(f.calls("closeProducer")).not.toContainEqual({
      producerId: next.producerId,
    });
    await f.connection.closeSource("s", next.producerId);
    expect(f.connection.sender("s")).toBeUndefined();
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("retires an SDK producer resolving after publication ownership changes", async () => {
    const f = fixture();
    await f.start();
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    const pending = Promise.withResolvers<NativeProducer>();
    f.device.transports[1].produce.mockImplementationOnce(
      () => pending.promise,
    );
    const capture = new Capture("live", "video");
    let current = true;
    const publishing = f.connection.publish(
      publication("s", capture, { isCurrent: () => current }),
    );
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "publication_cancelled",
    });
    await tick();
    current = false;
    const late = new NativeProducer(
      "late-owned-sdk-live",
      capture.native(),
      false,
    );
    pending.resolve(late);
    await rejected;
    expect(late.closed).toBe(true);
    expect(f.calls("closeProducer")).toContainEqual({ producerId: late.id });
    expect(f.connection.sender("s")).toBeUndefined();
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("closes a freshly created send transport if its reply exhausts the publication budget", async () => {
    vi.useFakeTimers();
    const f = fixture();
    await f.start();
    const pending = Promise.withResolvers<TransportOptions>();
    f.intercept((method, data) =>
      method === "transport" &&
      (data as MediaRequests["transport"]).direction === "send"
        ? pending.promise
        : undefined,
    );
    const capture = new Capture("live", "video"),
      deadline = Date.now() + 100;
    const publishing = f.connection.publish(
      publication("s", capture, { deadlineEpochMs: deadline }),
    );
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "live_recovery_timeout",
    });
    await tick();
    vi.setSystemTime(deadline + 1);
    pending.resolve({
      id: "late-send",
      iceParameters: { usernameFragment: "u", password: "p" },
      iceCandidates: [],
      dtlsParameters: { fingerprints: [] },
    });
    await rejected;
    expect(f.device.transports.find((t) => t.id === "late-send")?.closed).toBe(
      true,
    );
    expect(f.calls("closeTransport")).toContainEqual({
      transportId: "late-send",
    });
    expect(f.calls("produce")).toEqual([]);
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("does not reset the deadline when a compaction close reply exhausts the budget", async () => {
    vi.useFakeTimers();
    const f = fixture();
    f.device.handlerName = "Firefox120";
    await f.start();
    const capture = new Capture("screen", "video");
    for (let i = 0; i < 16; i += 1) {
      await f.connection.publish(publication("s", capture));
      await f.connection.closeSource("s");
    }
    const old = f.device.transports[1],
      pending = Promise.withResolvers<Record<string, never>>();
    f.intercept((method) =>
      method === "closeTransport" ? pending.promise : undefined,
    );
    const deadline = Date.now() + 100;
    const publishing = f.connection.publish(
      publication("s", capture, { deadlineEpochMs: deadline }),
    );
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "live_recovery_timeout",
    });
    await tick();
    vi.setSystemTime(deadline + 1);
    pending.resolve({});
    await rejected;
    expect(old.closed).toBe(true);
    expect(
      // Failure cleanup has its own bounded RPC; the operation's first close
      // must retain the shared deadline rather than start another budget.
      f.requests.find((r) => r.method === "closeTransport")?.deadlineEpochMs,
    ).toBe(deadline);
    // The fake RPC accepts an expired budget, unlike MediaPeer.request. Any
    // native resource it still returns must be retired by failure cleanup.
    expect(f.device.transports.every((transport) => transport.closed)).toBe(
      true,
    );
    expect(f.calls("produce")).toHaveLength(16);
    expect(f.connection.sender("s")).toBeUndefined();
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("inherits the same remaining budget when compaction republishes current mic before video children", async () => {
    vi.useFakeTimers();
    const f = fixture();
    f.device.handlerName = "Firefox120";
    await f.start();
    const mic = new Capture("mic", "audio"),
      screen = new Capture("screen", "video"),
      audio = new Capture("screen-audio", "audio");
    await f.connection.publish(publication("a", mic));
    const parent = await f.connection.publish(publication("s", screen));
    await f.connection.publish(
      publication("sa", audio, { parent: parent.producerId }),
    );
    f.intercept((method) =>
      method === "produce"
        ? Promise.reject(
            Object.assign(new Error("forbidden"), { code: "forbidden" }),
          )
        : undefined,
    );
    const camera = new Capture("camera", "video");
    await expect(
      f.connection.publish(publication("v", camera)),
    ).rejects.toMatchObject({ code: "forbidden" });
    f.intercept(undefined);
    for (let count = 0; count < 15; count++) {
      await f.connection.publish(
        publication("v", new Capture("camera-" + count, "video")),
      );
      await f.connection.closeSource("v");
    }
    const pending = Promise.withResolvers<NativeProducer>();
    f.device.configureSend = (transport) =>
      transport.produce.mockImplementationOnce(() => pending.promise);
    const publishing = f.connection.publish(
      publication("v", camera, { deadlineEpochMs: Date.now() + 25 }),
    );
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "sdk_timeout",
    });
    await tick();
    const newSend = f.device.transports[2];
    expect(newSend.produce).toHaveBeenCalledOnce();
    expect(
      (
        newSend.produce.mock.calls[0][0].appData
          ?.publication as MediaPublication
      ).kind,
    ).toBe("a");
    await vi.advanceTimersByTimeAsync(26);
    await rejected;
    expect(newSend.closed).toBe(true);
    expect(f.calls("closeTransport")).toContainEqual({
      transportId: newSend.id,
    });
    expect(newSend.produce).toHaveBeenCalledOnce();
    const late = new NativeProducer("late-reproduced-mic", mic.native(), false);
    pending.resolve(late);
    await tick();
    expect(late.closed).toBe(true);
    expect(f.connection.senders()).toEqual([]);
    for (const capture of [mic, screen, audio, camera])
      expect(capture.stop).not.toHaveBeenCalled();
  });
});
afterEach(() => {
  for (const connection of active) connection.close();
  active.clear();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("public mediasoup connection lifecycle", () => {
  it("announces consumerReady only after actual SDK consume and local paused attachment", async () => {
    const f = fixture();
    await f.start();
    const recv = f.device.transports[0],
      pending = Promise.withResolvers<NativeConsumer>();
    recv.consumeGate = pending;
    f.connection.handleEvent(announcement());
    await tick();
    expect(f.attached).toEqual([]);
    expect(f.calls("consumerReady")).toEqual([]);
    const consumer = new NativeConsumer("consumer-1");
    pending.resolve(consumer);
    await tick();
    expect(consumer.paused).toBe(true);
    expect(f.trace.indexOf("consume:consumer-1")).toBeLessThan(
      f.trace.indexOf("attach:consumer-1"),
    );
    expect(f.trace.indexOf("attach:consumer-1")).toBeLessThan(
      f.trace.indexOf("rpc:consumerReady"),
    );
    expect(f.calls("consumerReady")).toEqual([
      { consumerId: "consumer-1", generation: GENERATION },
    ]);
    f.connection.handleEvent({
      op: "consumerState",
      consumerId: "consumer-1",
      generation: GENERATION,
      paused: false,
    });
    expect(consumer.paused).toBe(false);
  });

  it("uses the server subscription generation and ignores stale state/closed tombstones", async () => {
    const f = fixture();
    await f.start();
    f.connection.handleEvent({
      op: "consumerClosed",
      consumerId: "consumer-1",
      generation: GENERATION,
    });
    f.connection.handleEvent({
      op: "consumerState",
      consumerId: "consumer-1",
      generation: GENERATION,
      paused: false,
    });
    f.connection.handleEvent(announcement({ generation: NEXT_EPOCH }));
    await tick();
    expect(f.attached).toHaveLength(1);
    expect(f.calls("consumerReady")).toEqual([
      { consumerId: "consumer-1", generation: NEXT_EPOCH },
    ]);
    const consumer = f.device.transports[0].consumers[0];
    expect(consumer.paused).toBe(true);
    f.connection.handleEvent({
      op: "consumerClosed",
      consumerId: "consumer-1",
      generation: GENERATION,
    });
    expect(consumer.closed).toBe(false);
    f.connection.handleEvent({
      op: "consumerState",
      consumerId: "consumer-1",
      generation: NEXT_EPOCH,
      paused: false,
    });
    expect(consumer.paused).toBe(false);
    f.connection.handleEvent({
      op: "consumerClosed",
      consumerId: "consumer-1",
      generation: NEXT_EPOCH,
    });
    expect(consumer.closed).toBe(true);
    expect(f.connection.consumers()).toEqual([]);
  });

  it("rejects removed or closed consumers before Ready/attachment", async () => {
    for (const closing of ["connection", "consumer"] as const) {
      const f = fixture();
      await f.start();
      const pending = Promise.withResolvers<NativeConsumer>();
      f.device.transports[0].consumeGate = pending;
      f.connection.handleEvent(announcement());
      await tick();
      if (closing === "connection") f.connection.close();
      else
        f.connection.handleEvent({
          op: "consumerClosed",
          consumerId: "consumer-1",
          generation: GENERATION,
        });
      const consumer = new NativeConsumer("consumer-1");
      pending.resolve(consumer);
      await tick();
      expect(consumer.closed).toBe(true);
      expect(f.attached).toEqual([]);
      expect(f.calls("consumerReady")).toEqual([]);
    }
  });

  it("does not send consumerReady if the attachment callback closes the connection", async () => {
    const f = fixture();
    await f.start();
    f.onConsumer.mockImplementation(() => f.connection.close());
    f.connection.handleEvent(announcement());
    await tick();
    expect(f.connection.consumers()).toEqual([]);
    expect(f.calls("consumerReady")).toEqual([]);
  });

  it("reports genuine consume failure and cleans the held receiver without Ready", async () => {
    const f = fixture();
    await f.start();
    f.device.transports[0].consume.mockRejectedValueOnce(
      new Error("native receive failed"),
    );
    f.connection.handleEvent(announcement());
    await tick();
    expect(f.attached).toEqual([]);
    expect(f.calls("consumerReady")).toEqual([]);
    expect(f.calls("consumerFailed")).toEqual([
      { consumerId: "consumer-1", generation: GENERATION },
    ]);
    expect(f.onError).toHaveBeenCalledOnce();
  });

  it("closes and detaches a consumed receiver when consumerReady is rejected", async () => {
    const f = fixture();
    await f.start();
    f.intercept((method) =>
      method === "consumerReady"
        ? Promise.reject(new Error("subscription revoked"))
        : undefined,
    );
    f.connection.handleEvent(announcement());
    await tick();
    expect(f.device.transports[0].consumers[0].closed).toBe(true);
    expect(f.connection.consumers()).toEqual([]);
    expect(f.onConsumerClosed).toHaveBeenCalledOnce();
    expect(f.calls("consumerFailed")).toEqual([
      { consumerId: "consumer-1", generation: GENERATION },
    ]);
    expect(f.onError).toHaveBeenCalledOnce();
  });

  describe("the start's requests", () => {
    /** Holds every answer until `answer` lets the oldest one through. */
    function held(sends?: boolean) {
      const f = fixture();
      const gates: PromiseWithResolvers<void>[] = [];
      f.intercept((method, data) => {
        const gate = Promise.withResolvers<void>();
        gates.push(gate);
        return gate.promise.then(() =>
          method === "transport"
            ? {
                id: (data as { direction: string }).direction,
                iceParameters: {},
                iceCandidates: [],
                dtlsParameters: {},
              }
            : { codecs: { video: [], revision: 0 }, producerId: "mic" },
        );
      });
      return { ...f, started: f.start(sends), gates };
    }
    const asked = (f: { requests: Rpc[] }) =>
      f.requests.map(({ method, data }) =>
        method === "transport"
          ? (data as { direction: string }).direction
          : method,
      );

    it("go out together, before the first answer, and send nothing yet", async () => {
      const f = held(true);
      await vi.waitFor(() =>
        expect(asked(f)).toEqual(["capabilities", "recv", "send"]),
      );
      // The receive side is enough to start; the publication then waits for
      // the send transport on its way instead of asking for another.
      f.gates[0]!.resolve();
      f.gates[1]!.resolve();
      await f.started;
      const published = f.connection.publish(
        publication("a", new Capture("mic", "audio")),
      );
      f.gates[2]!.resolve();
      await vi.waitFor(() => expect(asked(f)).toHaveLength(4));
      expect(asked(f)).toEqual(["capabilities", "recv", "send", "produce"]);
      f.gates[3]!.resolve();
      await expect(published).resolves.toBeTruthy();
    });

    it("leave the send transport out for someone who only listens", async () => {
      const f = held();
      await vi.waitFor(() => expect(f.gates).toHaveLength(2));
      f.gates.forEach((gate) => gate.resolve());
      await f.started;
      expect(asked(f)).toEqual(["capabilities", "recv"]);
    });

    it("keep hearing others when the send transport fails, and the publication asks again", async () => {
      const f = held(true);
      await vi.waitFor(() => expect(f.gates).toHaveLength(3));
      f.gates[2]!.reject(new Error("no send transport"));
      f.gates[0]!.resolve();
      f.gates[1]!.resolve();
      await f.started;
      f.intercept(undefined);
      await f.connection.publish(publication("a", new Capture("mic", "audio")));
      expect(asked(f).slice(3)).toEqual(["send", "produce"]);
      expect(f.onError).not.toHaveBeenCalled();
    });

    it("create no transport when the call ended before the answers", async () => {
      const f = held(true);
      await vi.waitFor(() => expect(f.gates).toHaveLength(3));
      f.connection.close();
      f.gates.forEach((gate) => gate.resolve());
      await expect(f.started).rejects.toMatchObject({
        code: "connection_closed",
      });
      expect(f.device.transports).toEqual([]);
    });
  });

  it("never constructs an SDK transport from a server response delivered after close", async () => {
    const f = fixture(),
      pending = Promise.withResolvers<TransportOptions>();
    f.intercept((method) =>
      method === "transport" ? pending.promise : undefined,
    );
    const starting = f.start(),
      rejected = expect(starting).rejects.toThrow("connection_closed");
    await tick();
    f.connection.close();
    pending.resolve({
      id: "late-transport",
      iceParameters: { usernameFragment: "u", password: "p" },
      iceCandidates: [],
      dtlsParameters: { fingerprints: [] },
    });
    await rejected;
    expect(f.device.transports).toEqual([]);
    expect(f.attached).toEqual([]);
  });

  it("does not acknowledge a native connect callback after its connection closes", async () => {
    const f = fixture();
    await f.start();
    const pending = Promise.withResolvers<Record<string, never>>();
    f.intercept((method) =>
      method === "connect" ? pending.promise : undefined,
    );
    const connected = vi.fn(),
      failed = vi.fn();
    f.device.transports[0].handlers.get("connect")?.(
      { dtlsParameters: { fingerprints: [] } },
      connected,
      failed,
    );
    expect(f.calls("connect")[0]).toMatchObject({
      transportId: f.device.transports[0].id,
    });
    f.connection.close();
    pending.resolve({});
    await tick();
    expect(connected).not.toHaveBeenCalled();
    expect(failed).toHaveBeenCalledOnce();
    expect(failed.mock.calls[0][0]).toMatchObject({
      code: "connection_closed",
    });
  });

  it("compacts receive transports and accepts only fresh server consumer announcements", async () => {
    const f = fixture();
    f.device.handlerName = "Firefox120";
    await f.start();
    const old = f.device.transports[0];
    for (let count = 0; count < 16; count += 1) {
      const consumerId = "consumer-" + count;
      f.connection.handleEvent(announcement({ consumerId }));
      await tick();
      f.connection.handleEvent({
        op: "consumerClosed",
        consumerId,
        generation: GENERATION,
      });
    }
    f.connection.handleEvent(announcement({ consumerId: "obsolete-fifth" }));
    await tick();
    expect(old.closed).toBe(true);
    expect(f.device.transports).toHaveLength(2);
    expect(f.calls("closeTransport")).toEqual([{ transportId: old.id }]);
    expect(f.trace.indexOf("transport-close:" + old.id)).toBeLessThan(
      f.trace.indexOf("rpc:closeTransport"),
    );
    expect(
      f
        .calls("consumerReady")
        .some((call) => call.consumerId === "obsolete-fifth"),
    ).toBe(false);
    expect(f.connection.consumers()).toEqual([]);
    f.connection.handleEvent(
      announcement({ consumerId: "fresh-server-consumer" }),
    );
    await tick();
    expect(f.device.transports[1].consume).toHaveBeenCalledOnce();
    expect(f.connection.consumers()[0].consumerId).toBe(
      "fresh-server-consumer",
    );
    expect(f.calls("consumerReady").at(-1)).toEqual({
      consumerId: "fresh-server-consumer",
      generation: GENERATION,
    });
    f.connection.handleEvent({
      op: "consumerState",
      consumerId: "fresh-server-consumer",
      generation: NEXT_EPOCH,
      paused: false,
    });
    expect(f.device.transports[1].consumers[0].paused).toBe(true);
  });

  it("keeps same-capture ownership with stopTracks:false through close and replacement", async () => {
    const f = fixture();
    await f.start();
    const capture = new Capture("mic", "audio");
    const original = await f.connection.publish(publication("a", capture));
    const originalId = original.producerId;
    f.setCodec({ opusDtx: true, opusStereo: false });
    const changed = await f.connection.publish(publication("a", capture));
    expect(changed.producerId).not.toBe(originalId);
    const send = f.device.transports[1];
    for (const [options] of send.produce.mock.calls)
      expect(options).toMatchObject({
        track: capture.native(),
        stopTracks: false,
        disableTrackOnPause: false,
      });
    expect(send.producers[0].closed).toBe(true);
    await f.connection.closeSource("a");
    expect(capture.stop).not.toHaveBeenCalled();
    expect(capture.readyState).toBe("live");
    expect(f.connection.senders()).toEqual([]);
  });

  it("replaces Opus codec options transactionally with expected producer and same source epoch", async () => {
    const f = fixture();
    await f.start();
    const capture = new Capture("mic", "audio");
    const original = await f.connection.publish(publication("a", capture));
    const originalId = original.producerId;
    f.setCodec({ opusDtx: true, opusStereo: false });
    const changed = await f.connection.publish(publication("a", capture));
    expect(f.calls("produce")).toMatchObject([
      { k: "a", epoch: EPOCH },
      { k: "a", epoch: EPOCH, expectedOldProducerId: originalId },
    ]);
    f.connection.handleEvent({
      op: "producerClosed",
      producerId: originalId,
      epoch: EPOCH,
    });
    expect(f.connection.sender("a")).toBe(changed);
    f.connection.handleEvent({
      op: "producerClosed",
      producerId: changed.producerId,
      epoch: NEXT_EPOCH,
    });
    expect(f.connection.sender("a")).toBe(changed);
  });

  it("puts another source under the running producer, whatever codec is preferred by now", async () => {
    const f = fixture();
    await f.start();
    const [old, next] = [
      new Capture("old", "video"),
      new Capture("next", "video"),
    ];
    expect(await f.connection.replaceTrack("s", next.native())).toBe(false);
    const sender = await f.connection.publish(publication("s", old));
    f.setCodec({ opusDtx: true, opusStereo: false });
    expect(await f.connection.replaceTrack("s", next.native())).toBe(true);
    expect(f.connection.sender("s")).toBe(sender);
    expect(sender.track).toBe(next.native());
    expect(f.calls("produce")).toHaveLength(1);
    expect(f.calls("closeProducer")).toEqual([]);
    expect(old.stop).not.toHaveBeenCalled();
  });

  it("retains the previous producer when replacement RPC fails", async () => {
    const f = fixture();
    await f.start();
    const capture = new Capture("mic", "audio");
    const original = await f.connection.publish(publication("a", capture));
    f.setCodec({ opusDtx: true });
    f.intercept((method) =>
      method === "produce"
        ? Promise.reject(new Error("replacement denied"))
        : undefined,
    );
    await expect(
      f.connection.publish(publication("a", capture)),
    ).rejects.toThrow("replacement denied");
    expect(f.connection.sender("a")).toBe(original);
    expect(f.device.transports[1].producers[0].closed).toBe(false);
    expect(f.device.transports[1].closed).toBe(false);
    expect(f.device.transports).toHaveLength(2);
    expect(f.calls("closeTransport")).toEqual([]);
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("rebuilds one tainted native send transport preserving current captures, epochs, privacy and audio parent IDs", async () => {
    const f = fixture();
    await f.start();
    f.connection.handleEvent(announcement());
    await tick();
    const recv = f.device.transports[0],
      receiver = f.connection.consumers()[0];
    const mic = new Capture("mic", "audio"),
      camera = new Capture("camera", "video"),
      screen = new Capture("screen-initial", "video"),
      currentScreen = new Capture("screen-current", "video"),
      screenAudio = new Capture("screen-audio", "audio"),
      live = new Capture("live", "video");
    const micSender = await f.connection.publish(
      publication("a", mic, { paused: true }),
    );
    await f.connection.publish(publication("v", camera, { epoch: NEXT_EPOCH }));
    const screenSender = await f.connection.publish(publication("s", screen));
    await f.connection.publish(
      publication("sa", screenAudio, { parent: screenSender.producerId }),
    );
    await screenSender.replaceTrack(currentScreen.native());
    const old = f.device.transports[1],
      oldMicId = micSender.producerId,
      oldScreenId = screenSender.producerId;
    old.failNativeSendOnce = true;
    await expect(
      f.connection.publish(publication("s", live, { epoch: NEXT_EPOCH })),
    ).rejects.toMatchObject({ name: "OperationError" });
    expect(old.nativeSendTainted).toBe(true);
    expect(old.closed).toBe(true);
    expect(f.device.transports).toHaveLength(3);
    expect(f.calls("transport")).toEqual([
      { direction: "recv" },
      { direction: "send" },
      { direction: "send" },
    ]);
    expect(f.calls("closeTransport")).toEqual([{ transportId: old.id }]);
    expect(f.trace.indexOf("transport-close:" + old.id)).toBeLessThan(
      f.trace.indexOf("rpc:closeTransport"),
    );
    const fresh = f.device.transports[2],
      inputs = fresh.produce.mock.calls.map(([options]) => options);
    expect(inputs.map((input) => input.track)).toEqual([
      mic.native(),
      camera.native(),
      currentScreen.native(),
      screenAudio.native(),
    ]);
    expect(inputs.map((input) => input.appData?.publication)).toMatchObject([
      { kind: "a", epoch: EPOCH, paused: true },
      { kind: "v", epoch: NEXT_EPOCH },
      { kind: "s", epoch: EPOCH },
      {
        kind: "sa",
        epoch: EPOCH,
        parent: f.connection.sender("s")!.producerId,
      },
    ]);
    for (const input of inputs)
      expect(input).toMatchObject({
        stopTracks: false,
        disableTrackOnPause: false,
      });
    expect(fresh.producers[0].paused).toBe(true);
    expect(f.connection.sender("a")!.producerId).not.toBe(oldMicId);
    expect(f.connection.sender("s")!.producerId).not.toBe(oldScreenId);
    expect(recv.closed).toBe(false);
    expect(recv.close).not.toHaveBeenCalled();
    expect(f.connection.consumers()).toEqual([receiver]);
    expect(recv.consumers[0].closed).toBe(false);
    f.connection.handleEvent({
      op: "producerClosed",
      producerId: oldMicId,
      epoch: EPOCH,
    });
    f.connection.handleEvent({
      op: "producerClosed",
      producerId: f.connection.sender("a")!.producerId,
      epoch: NEXT_EPOCH,
    });
    expect(f.connection.sender("a")).toBeDefined();
    const retry = await f.connection.publish(
      publication("s", live, { epoch: NEXT_EPOCH }),
    );
    expect(retry.track).toBe(live.native());
    expect(f.calls("produce").at(-1)).toMatchObject({
      k: "s",
      epoch: NEXT_EPOCH,
    });
    expect(f.device.transports).toHaveLength(3);
    expect(fresh.produce).toHaveBeenCalledTimes(5);
    for (const capture of [
      mic,
      camera,
      screen,
      currentScreen,
      screenAudio,
      live,
    ]) {
      expect(capture.stop).not.toHaveBeenCalled();
      expect(capture.readyState).toBe("live");
    }
  });

  it("reports a failed send rebuild after one fresh transport without recursive native OperationError retries", async () => {
    const f = fixture();
    await f.start();
    const mic = new Capture("mic", "audio");
    await f.connection.publish(publication("a", mic));
    const old = f.device.transports[1];
    old.failNativeSendOnce = true;
    f.device.configureSend = (transport) => {
      transport.failNativeSendOnce = true;
    };
    await expect(
      f.connection.publish(publication("s", new Capture("live", "video"))),
    ).rejects.toMatchObject({ name: "OperationError" });
    expect(old.closed).toBe(true);
    expect(f.device.transports).toHaveLength(3);
    expect(f.device.transports[2].produce).toHaveBeenCalledOnce();
    expect(f.calls("closeTransport")).toEqual([{ transportId: old.id }]);
    expect(f.onTransportState).toHaveBeenCalledWith("send", "failed");
    expect(mic.stop).not.toHaveBeenCalled();
  });

  it("retires a tainted native transport when single-layer SDK fallback rejects its SDP", async () => {
    const f = fixture();
    await f.start();
    const mic = new Capture("mic", "audio"),
      live = new Capture("live", "video");
    await f.connection.publish(publication("a", mic));
    const old = f.device.transports[1];
    old.produce.mockRejectedValueOnce(
      Object.assign(new Error("simulcast unavailable"), {
        name: "UnsupportedError",
      }),
    );
    old.failNativeSendOnce = true;
    await expect(
      f.connection.publish(publication("s", live)),
    ).rejects.toMatchObject({
      name: "OperationError",
    });
    expect(old.produce).toHaveBeenCalledTimes(3);
    expect(old.produce.mock.calls[1][0].encodings).toHaveLength(3);
    expect(old.produce.mock.calls[2][0]).not.toHaveProperty("encodings");
    expect(old.nativeSendTainted).toBe(true);
    expect(old.closed).toBe(true);
    expect(f.calls("closeTransport")).toEqual([{ transportId: old.id }]);
    expect(f.device.transports).toHaveLength(3);
    const retry = await f.connection.publish(publication("s", live));
    expect(retry.track).toBe(live.native());
    expect(f.device.transports).toHaveLength(3);
    expect(mic.stop).not.toHaveBeenCalled();
    expect(live.stop).not.toHaveBeenCalled();
  });

  for (const realm of ["native DOMException", "foreign realm Error"] as const)
    it(`rebuilds a tainted public transport after a genuine ${realm} OperationError`, async () => {
      const f = fixture();
      await f.start();
      const mic = new Capture("mic", "audio"),
        live = new Capture("live", "video");
      await f.connection.publish(publication("a", mic));
      const old = f.device.transports[1];
      const failure =
        realm === "native DOMException"
          ? new DOMException("setRemoteDescription rejected", "OperationError")
          : await foreignNativeOperationError();
      if (realm === "foreign realm Error")
        expect(failure instanceof Error).toBe(false);
      old.nativeSendTainted = true;
      old.produce.mockRejectedValueOnce(failure);
      await expect(
        f.connection.publish(publication("s", live)),
      ).rejects.toMatchObject({
        name: "OperationError",
      });
      expect(old.closed).toBe(true);
      expect(f.device.transports).toHaveLength(3);
      expect(f.calls("closeTransport")).toEqual([{ transportId: old.id }]);
      const retry = await f.connection.publish(publication("s", live));
      expect(retry.track).toBe(live.native());
      expect(f.device.transports).toHaveLength(3);
      expect(f.device.transports[0].closed).toBe(false);
      expect(mic.stop).not.toHaveBeenCalled();
      expect(live.stop).not.toHaveBeenCalled();
    });

  it("bounds a hung SDK producer during native send rebuilding", async () => {
    vi.useFakeTimers();
    const f = fixture(20);
    await f.start();
    const mic = new Capture("mic", "audio");
    await f.connection.publish(publication("a", mic));
    f.device.transports[1].failNativeSendOnce = true;
    f.device.configureSend = (transport) => {
      transport.produce.mockImplementationOnce(() => new Promise(() => {}));
    };
    const publishing = f.connection.publish(
      publication("s", new Capture("live", "video")),
    );
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "sdk_timeout",
    });
    for (let count = 0; count < 5; count += 1) await tick();
    expect(f.device.transports).toHaveLength(3);
    expect(f.device.transports[2].produce).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(21);
    await rejected;
    expect(f.onTransportState).toHaveBeenCalledWith("send", "failed");
    expect(f.device.transports.every((transport) => transport.closed)).toBe(
      true,
    );
    expect(f.connection.senders()).toEqual([]);
    expect(mic.stop).not.toHaveBeenCalled();
  });

  it("retires a late rebuilt SDK producer after close without reviving a stale connection", async () => {
    const f = fixture();
    await f.start();
    const mic = new Capture("mic", "audio"),
      pending = Promise.withResolvers<NativeProducer>();
    await f.connection.publish(publication("a", mic));
    f.device.transports[1].failNativeSendOnce = true;
    f.device.configureSend = (transport) => {
      transport.produce.mockImplementationOnce(() => pending.promise);
    };
    const publishing = f.connection.publish(
      publication("s", new Capture("live", "video")),
    );
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "connection_closed",
    });
    for (let count = 0; count < 5; count += 1) await tick();
    expect(f.device.transports).toHaveLength(3);
    expect(f.device.transports[2].produce).toHaveBeenCalledOnce();
    f.connection.close();
    await rejected;
    const late = new NativeProducer(
      "late-rebuilt-producer",
      mic.native(),
      false,
    );
    pending.resolve(late);
    await tick();
    expect(late.closed).toBe(true);
    expect(f.connection.senders()).toEqual([]);
    expect(f.calls("transport")).toHaveLength(3);
    expect(mic.stop).not.toHaveBeenCalled();
  });

  it("sets only a video startup hint for VP8 scale 4/2/1 and its single-layer fallback, preserving Opus options", async () => {
    const f = fixture();
    await f.start();
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    const send = f.device.transports[1];
    expect(send.produce.mock.calls[0][0].codecOptions).toEqual({
      opusDtx: false,
      opusStereo: true,
    });
    f.setCodec({});
    await f.connection.publish(
      publication("v", new Capture("camera", "video")),
    );
    send.productionErrors.push(
      Object.assign(new Error("simulcast unavailable"), {
        name: "UnsupportedError",
      }),
    );
    await f.connection.publish(
      publication("s", new Capture("screen", "video")),
    );
    const videoAttempts = send.produce.mock.calls
      .slice(1)
      .map(([options]) => options);
    expect(videoAttempts).toHaveLength(3);
    expect(videoAttempts[0].encodings).toEqual([
      { scaleResolutionDownBy: 4 },
      { scaleResolutionDownBy: 2 },
      { scaleResolutionDownBy: 1 },
    ]);
    expect(videoAttempts[1].encodings).toEqual(videoAttempts[0].encodings);
    expect(videoAttempts[2]).not.toHaveProperty("encodings");
    for (const attempt of videoAttempts) {
      expect(attempt.codecOptions).toEqual({ videoGoogleStartBitrate: 5000 });
      for (const encoding of attempt.encodings ?? []) {
        expect(encoding).not.toHaveProperty("maxBitrate");
        expect(encoding).not.toHaveProperty("minBitrate");
      }
      expect(attempt.stopTracks).toBe(false);
    }
  });

  it("uses one same-capture single-layer fallback only for supported SDK error classes", async () => {
    const f = fixture();
    await f.start();
    const capture = new Capture("video", "video");
    // Create the send transport through another independently held source.
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    const send = f.device.transports[1];
    send.productionErrors.push(
      Object.assign(new Error("simulcast unavailable"), {
        name: "UnsupportedError",
      }),
    );
    await f.connection.publish(publication("s", capture));
    const attempts = send.produce.mock.calls
      .slice(-2)
      .map(([options]) => options);
    expect(attempts[0].encodings).toHaveLength(3);
    expect(attempts[1]).not.toHaveProperty("encodings");
    for (const attempt of attempts)
      expect(attempt).toMatchObject({
        track: capture.native(),
        stopTracks: false,
      });
    expect(f.calls("produce")).toHaveLength(2);
    expect(capture.stop).not.toHaveBeenCalled();
    send.productionErrors.push(new Error("network disconnected"));
    await expect(
      f.connection.publish(publication("v", capture)),
    ).rejects.toThrow("network disconnected");
    expect(f.connection.sender("v")).toBeUndefined();
    expect(f.calls("produce")).toHaveLength(2);
  });

  it("closes a producer acknowledged after connection close instead of publishing it", async () => {
    const f = fixture();
    await f.start();
    const pending = Promise.withResolvers<{ producerId: string }>();
    f.intercept((method) =>
      method === "produce" ? pending.promise : undefined,
    );
    const capture = new Capture("mic", "audio"),
      publishing = f.connection.publish(publication("a", capture));
    const rejected = expect(publishing).rejects.toThrow("connection_closed");
    await tick();
    f.connection.close();
    pending.resolve({ producerId: "late-producer" });
    await rejected;
    expect(f.calls("closeProducer")).toEqual([{ producerId: "late-producer" }]);
    expect(f.connection.sender("a")).toBeUndefined();
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("tells the server a sharp Live's mode after its producer exists, and every switch", async () => {
    const f = fixture();
    await f.start();
    void f.connection.setScreenMode(true);
    const sender = await f.connection.publish(
      publication("s", new Capture("live", "video")),
    );
    const methods = f.requests.map((r) => r.method as string);
    expect(methods.indexOf("screenMode")).toBeGreaterThan(
      methods.indexOf("produce"),
    );
    expect(f.calls("screenMode")).toEqual([
      { producerId: sender.producerId, sharp: true },
    ]);
    await f.connection.setScreenMode(true);
    await f.connection.setScreenMode(false);
    expect(f.calls("screenMode")).toEqual([
      { producerId: sender.producerId, sharp: true },
      { producerId: sender.producerId, sharp: false },
    ]);
  });

  it("says nothing for a smooth Live", async () => {
    const f = fixture();
    await f.start();
    await f.connection.setScreenMode(false);
    await f.connection.publish(publication("s", new Capture("live", "video")));
    expect(f.calls("screenMode")).toEqual([]);
  });

  it.each(["request_timeout", "connection_closed", "bad_request"])(
    "tells a sharp Live's mode again after a %s",
    async (code) => {
      const f = fixture();
      await f.start();
      const sender = await f.connection.publish(
        publication("s", new Capture("live", "video")),
      );
      f.intercept((method) =>
        method === "screenMode"
          ? Promise.reject(new MediaError(code))
          : undefined,
      );
      await expect(f.connection.setScreenMode(true)).resolves.toBeUndefined();
      // The Live goes on as it was; the refusal is no error of the call.
      expect(f.connection.sender("s")).toBeDefined();
      expect(f.onError).not.toHaveBeenCalled();
      f.intercept(undefined);
      await f.connection.setScreenMode(true);
      await f.connection.setScreenMode(true);
      expect(f.calls("screenMode")).toEqual([
        { producerId: sender.producerId, sharp: true },
        { producerId: sender.producerId, sharp: true },
      ]);
    },
  );

  it("pauses native publication and sends exact source ownership without stopping capture", async () => {
    const f = fixture();
    await f.start();
    const capture = new Capture("mic", "audio");
    const sender = await f.connection.publish(
      publication("a", capture, { paused: true }),
    );
    const producer = f.device.transports[1].producers[0];
    expect(f.calls("produce")[0]).toMatchObject({ k: "a", paused: true });
    expect(producer.paused).toBe(true);
    expect(f.calls("pauseProducer")).toEqual([]);
    await f.connection.setSourcePaused("a", false);
    await f.connection.setSourcePaused("a", true);
    expect(f.calls("resumeProducer")).toEqual([
      { producerId: sender.producerId },
    ]);
    expect(f.calls("pauseProducer")).toEqual([
      { producerId: sender.producerId },
    ]);
    expect(producer.paused).toBe(true);
    expect(capture.enabled).toBe(true);
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("compacts through public transports with current capture and fresh child parent IDs", async () => {
    const f = fixture();
    f.device.handlerName = "Firefox120";
    await f.start();
    const screen = new Capture("screen-old", "video"),
      current = new Capture("screen-current", "video");
    const video = await f.connection.publish(publication("s", screen));
    const audio = new Capture("screen-audio", "audio");
    await f.connection.publish(
      publication("sa", audio, { parent: video.producerId }),
    );
    await video.replaceTrack(current.native());
    for (let count = 0; count < 16; count += 1) {
      await f.connection.publish(
        publication("v", new Capture("camera-" + count, "video")),
      );
      await f.connection.closeSource("v");
    }
    const old = f.device.transports[1];
    await f.connection.publish(
      publication("v", new Capture("camera-final", "video")),
    );
    expect(old.closed).toBe(true);
    expect(f.device.transports).toHaveLength(3);
    expect(f.calls("closeTransport")).toEqual([{ transportId: old.id }]);
    expect(f.trace.indexOf("transport-close:" + old.id)).toBeLessThan(
      f.trace.indexOf("rpc:closeTransport"),
    );
    const fresh = f.device.transports[2],
      newVideo = f.connection.sender("s")!;
    const republished = fresh.produce.mock.calls.map(([options]) => options);
    expect(republished[0].track).toBe(current.native());
    expect(republished[1].track).toBe(audio.native());
    const produced = f.calls("produce").slice(-3);
    expect(produced[0]).toMatchObject({ k: "s", epoch: EPOCH });
    expect(produced[1]).toMatchObject({
      k: "sa",
      epoch: EPOCH,
      parent: newVideo.producerId,
    });
    expect(produced[1].parent).not.toBe(video.producerId);
    expect(screen.stop).not.toHaveBeenCalled();
    expect(current.stop).not.toHaveBeenCalled();
    expect(audio.stop).not.toHaveBeenCalled();
  });

  it("passes fresh native sender parameters so clearing maxBitrate reaches the SDK sender", async () => {
    const f = fixture();
    await f.start();
    const sender = await f.connection.publish(
      publication("a", new Capture("mic", "audio")),
    );
    const native = f.device.transports[1].producers[0].rtpSender;
    expect(sender.rtpSender).toBe(native);
    const parameters = sender.getParameters();
    delete parameters.encodings[0].maxBitrate;
    await sender.setParameters(parameters);
    expect(native.getParameters()).toEqual({
      transactionId: "native-transaction",
      encodings: [{ maxFramerate: 30 }],
    });
    expect(native.setParameters).toHaveBeenCalledOnce();
  });

  it("never revives a detached microphone capture during send transport compaction", async () => {
    const f = fixture();
    f.device.handlerName = "Firefox120";
    await f.start();
    const capture = new Capture("detached-mic", "audio");
    const mic = await f.connection.publish(publication("a", capture));
    await mic.replaceTrack(null);
    for (let count = 0; count < 16; count += 1) {
      await f.connection.publish(
        publication("v", new Capture("camera-" + count, "video")),
      );
      await f.connection.closeSource("v");
    }
    // An explicit unavailable-capture error is acceptable; reviving the old
    // microphone to complete a transport replacement is not.
    await f.connection
      .publish(publication("v", new Capture("camera-final", "video")))
      .catch(() => {});
    expect(f.device.transports[1].closed).toBe(true);
    const republished = f.device.transports
      .slice(2)
      .flatMap((transport) =>
        transport.produce.mock.calls.map(([options]) => options.track),
      );
    expect(republished).not.toContain(capture.native());
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("keeps separate connections' RPC ownership", async () => {
    const voice = fixture(),
      other = fixture();
    await voice.start();
    await other.start();
    const capture = new Capture("mic", "audio"),
      sender = await voice.connection.publish(publication("a", capture));
    await voice.connection.closeSource("a");
    expect(voice.calls("closeProducer")).toEqual([
      { producerId: sender.producerId },
    ]);
    expect(other.calls("closeProducer")).toEqual([]);
    expect(other.calls("produce")).toEqual([]);
  });

  it("bounds a never-resolving SDK consume and retires a consumer delivered after timeout", async () => {
    vi.useFakeTimers();
    const f = fixture(20);
    await f.start();
    const pending = Promise.withResolvers<NativeConsumer>();
    f.device.transports[0].consumeGate = pending;
    f.connection.handleEvent(announcement());
    await tick();
    await vi.advanceTimersByTimeAsync(21);
    expect(f.onError).toHaveBeenCalledWith(
      expect.objectContaining({ code: "sdk_timeout" }),
      true,
    );
    expect(f.device.transports[0].closed).toBe(true);
    expect(f.attached).toEqual([]);
    expect(f.calls("consumerReady")).toEqual([]);
    const late = new NativeConsumer("consumer-1");
    pending.resolve(late);
    await tick();
    expect(late.closed).toBe(true);
    expect(f.connection.consumers()).toEqual([]);
  });

  it("cancels a hung SDK consume immediately on close and retires its late receiver", async () => {
    const f = fixture();
    await f.start();
    const pending = Promise.withResolvers<NativeConsumer>();
    f.device.transports[0].consumeGate = pending;
    f.connection.handleEvent(announcement());
    await tick();
    f.connection.close();
    await tick();
    expect(f.onError).not.toHaveBeenCalled();
    const late = new NativeConsumer("consumer-1");
    pending.resolve(late);
    await tick();
    expect(late.closed).toBe(true);
    expect(f.attached).toEqual([]);
    expect(f.calls("consumerReady")).toEqual([]);
  });

  it("bounds never-resolving SDK production and closes a late producer without stopping capture", async () => {
    vi.useFakeTimers();
    const f = fixture(20);
    await f.start();
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    const capture = new Capture("screen", "video"),
      pending = Promise.withResolvers<NativeProducer>();
    f.device.transports[1].produce.mockImplementationOnce(
      () => pending.promise,
    );
    const publishing = f.connection.publish(publication("s", capture));
    const rejected = expect(publishing).rejects.toMatchObject({
      code: "sdk_timeout",
    });
    await tick();
    await vi.advanceTimersByTimeAsync(21);
    await rejected;
    const late = new NativeProducer(
      "late-native-producer",
      capture.native(),
      false,
    );
    pending.resolve(late);
    await tick();
    expect(late.closed).toBe(true);
    expect(f.connection.senders()).toEqual([]);
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("rejects a late SDK resolution by elapsed time even before its timer executes", async () => {
    // The test's clock from the start: on real time, a loaded machine ran
    // out the 20 ms SDK budget while the connection was still starting.
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    let elapsed = 0;
    vi.spyOn(performance, "now").mockImplementation(() => elapsed);
    const f = fixture(20);
    await f.start();
    const consumer = new NativeConsumer("consumer-1");
    f.device.transports[0].consume.mockImplementationOnce(async () => {
      elapsed = 21;
      return consumer;
    });
    f.connection.handleEvent(announcement());
    await tick();
    expect(consumer.closed).toBe(true);
    expect(f.onError).toHaveBeenCalledWith(
      expect.objectContaining({ code: "sdk_timeout" }),
      true,
    );
    expect(f.attached).toEqual([]);
    expect(f.calls("consumerReady")).toEqual([]);
  });

  it("keeps a stats timeout unavailable without closing a working connection", async () => {
    vi.useFakeTimers();
    const f = fixture(20);
    await f.start();
    f.device.transports[0].getStats.mockImplementationOnce(
      () => new Promise(() => {}),
    );
    const stats = f.connection.getStats(),
      rejected = expect(stats).rejects.toMatchObject({ code: "sdk_timeout" });
    await tick();
    await vi.advanceTimersByTimeAsync(21);
    await rejected;
    expect(f.device.transports[0].closed).toBe(false);
    expect(f.onError).not.toHaveBeenCalled();
    await expect(f.connection.getStats()).resolves.toEqual([]);
  });

  it("collects the transports' stats, which carry every producer and consumer row, without summing counters", async () => {
    const f = fixture();
    await f.start();
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    f.connection.handleEvent(announcement());
    await tick();
    const [recv, send] = f.device.transports;
    const outbound = {
      id: "rtp-row",
      type: "outbound-rtp",
      timestamp: 100,
      kind: "audio",
      ssrc: 17,
      packetsSent: 50,
      bytesSent: 500,
      codecId: "opus-codec",
    };
    const inbound = {
      id: "rtp-row",
      type: "inbound-rtp",
      timestamp: 100,
      kind: "audio",
      ssrc: 23,
      packetsReceived: 40,
      bytesReceived: 400,
    };
    send.getStats.mockResolvedValue(new Map([[outbound.id, outbound]]));
    send.producers[0].getStats.mockResolvedValue(
      new Map([[outbound.id, outbound]]),
    );
    recv.getStats.mockResolvedValue(new Map([[inbound.id, inbound]]));
    recv.consumers[0].getStats.mockResolvedValue(
      new Map([[inbound.id, inbound]]),
    );
    const rows = await f.connection.getStats();
    expect(rows).toHaveLength(2);
    expect(rows).toContainEqual(
      expect.objectContaining({
        id: `${send.id}:rtp-row`,
        packetsSent: 50,
        bytesSent: 500,
        codecId: `${send.id}:opus-codec`,
      }),
    );
    expect(rows).toContainEqual(
      expect.objectContaining({
        id: `${recv.id}:rtp-row`,
        packetsReceived: 40,
        bytesReceived: 400,
      }),
    );
    // The per-source reports are subsets of these: not asked again.
    expect(send.producers[0].getStats).not.toHaveBeenCalled();
    expect(recv.consumers[0].getStats).not.toHaveBeenCalled();
  });

  it("rejects send queue overflow and settles every queued publication on close", async () => {
    const f = fixture();
    await f.start();
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    const pending = Promise.withResolvers<NativeProducer>();
    f.device.transports[1].produce.mockImplementationOnce(
      () => pending.promise,
    );
    const capture = new Capture("screen", "video");
    const queued = Array.from({ length: 64 }, () =>
      f.connection.publish(publication("s", capture)),
    );
    const settled = Promise.allSettled(queued);
    await tick();
    await expect(
      f.connection.publish(publication("s", capture)),
    ).rejects.toMatchObject({ code: "request_overflow" });
    f.connection.close();
    const results = await settled;
    expect(results.every((result) => result.status === "rejected")).toBe(true);
    expect(capture.stop).not.toHaveBeenCalled();
  });

  it("accepts more than 64 announced consumers without interrupting existing media", async () => {
    const f = fixture();
    await f.start();
    // Waits for the last consumer's ready report, not a time limit.
    let ready = 0;
    const allReady = new Promise<void>((resolve) =>
      f.intercept((method) => {
        if (method === "consumerReady" && ++ready === 100) resolve();
        return undefined;
      }),
    );
    for (let count = 0; count < 100; count++) {
      f.connection.handleEvent(announcement({ consumerId: "many-" + count }));
    }
    await allReady;
    expect(f.connection.consumers()).toHaveLength(100);
    expect(f.calls("consumerReady")).toHaveLength(100);
    expect(f.onError).not.toHaveBeenCalled();
    expect(f.device.transports).toHaveLength(1);
    expect(f.device.transports[0].closed).toBe(false);
  });

  it.each(["Chrome111", "Firefox120"])(
    "keeps mic and receive transport stable for ordinary camera toggles in %s",
    async (handler) => {
      const f = fixture();
      f.device.handlerName = handler;
      await f.start();
      const mic = await f.connection.publish(
        publication("a", new Capture("mic", "audio")),
      );
      const recv = f.device.transports[0];
      for (let count = 0; count < 10; count++) {
        await f.connection.publish(
          publication("v", new Capture("camera", "video")),
        );
        await f.connection.closeSource("v");
        f.connection.handleEvent(
          announcement({ consumerId: "camera-" + count }),
        );
        await tick();
        f.connection.handleEvent({
          op: "consumerClosed",
          consumerId: "camera-" + count,
          generation: GENERATION,
        });
      }
      expect(f.connection.sender("a")?.producerId).toBe(mic.producerId);
      expect(f.calls("closeTransport")).toEqual([]);
      expect(recv.closed).toBe(false);
    },
  );

  it("fails closed on receive backlog overflow with no fabricated Ready or attachments", async () => {
    const f = fixture();
    await f.start();
    const pending = Promise.withResolvers<NativeConsumer>();
    f.device.transports[0].consumeGate = pending;
    f.connection.handleEvent(announcement({ consumerId: "consumer-0" }));
    await tick();
    for (let count = 1; count <= 1024; count += 1)
      f.connection.handleEvent(
        announcement({ consumerId: "consumer-" + count }),
      );
    await tick();
    expect(f.onError).toHaveBeenCalledWith(
      expect.objectContaining({ code: "event_overflow" }),
      true,
    );
    expect(f.device.transports[0].closed).toBe(true);
    expect(f.attached).toEqual([]);
    expect(f.calls("consumerReady")).toEqual([]);
    const late = new NativeConsumer("consumer-0");
    pending.resolve(late);
    await tick();
    expect(late.closed).toBe(true);
  });

  it("fails closed on pre-start event overflow before loading any public SDK transport", async () => {
    const f = fixture();
    for (let count = 0; count <= 3 * 1024; count += 1)
      f.connection.handleEvent(
        announcement({ consumerId: "consumer-" + count }),
      );
    await expect(f.start()).rejects.toMatchObject({
      code: "connection_closed",
    });
    expect(f.onError).toHaveBeenCalledWith(
      expect.objectContaining({ code: "event_overflow" }),
      true,
    );
    expect(f.device.load).not.toHaveBeenCalled();
    expect(f.device.transports).toEqual([]);
  });
});

describe("many consumers at once", () => {
  /** A started connection whose `consumerReady` answers wait for the test. */
  async function held() {
    const f = fixture();
    await f.start();
    const answers = new Map<
      string,
      PromiseWithResolvers<Record<string, never>>
    >();
    let open = 0;
    let most = 0;
    f.intercept((method, data) => {
      if (method !== "consumerReady") return undefined;
      const answer = Promise.withResolvers<Record<string, never>>();
      answers.set((data as MediaRequests["consumerReady"]).consumerId, answer);
      most = Math.max(most, ++open);
      const done = () => {
        open -= 1;
      };
      answer.promise.then(done, done);
      return answer.promise;
    });
    const announce = async (
      count: number,
      extras?: Partial<ConsumerAnnouncement>,
    ) => {
      for (let index = 0; index < count; index += 1)
        f.connection.handleEvent(
          announcement({ consumerId: `c${index}`, ...extras }),
        );
      for (let index = 0; index < count; index += 1) await tick();
    };
    const state = (consumerId: string, paused: boolean) =>
      f.connection.handleEvent({
        op: "consumerState",
        consumerId,
        generation: GENERATION,
        paused,
      });
    return { ...f, answers, announce, state, most: () => most };
  }
  const ids = (count: number) =>
    Array.from({ length: count }, (_, index) => `c${index}`);

  it.each([
    { k: "a", kind: "audio" },
    { k: "v", kind: "video" },
    { k: "s", kind: "video" },
  ] as const)(
    "asks for all $k consumers without waiting for the first answer",
    async (source) => {
      const f = await held();
      await f.announce(24, source);
      expect(f.calls("consumerReady").map((c) => c.consumerId)).toEqual(
        ids(24),
      );
      // The SDK still takes them one by one, each attached before its request.
      expect(f.trace.slice(-72)).toEqual(
        ids(24).flatMap((id) => [
          `consume:${id}`,
          `attach:${id}`,
          "rpc:consumerReady",
        ]),
      );
    },
  );

  it("keeps the SDK step of one consumer apart from the next", async () => {
    const f = await held();
    const gate = Promise.withResolvers<NativeConsumer>();
    f.device.transports[0].consumeGate = gate;
    await f.announce(2);
    expect(f.device.transports[0].consume).toHaveBeenCalledOnce();
    f.device.transports[0].consumeGate = null;
    gate.resolve(new NativeConsumer("c0"));
    await tick();
    await tick();
    expect(f.attached.map((s) => s.consumerId)).toEqual(ids(2));
  });

  it("leaves room for other requests: 32 open at most, the rest as answers come", async () => {
    const f = await held();
    await f.announce(100);
    expect(f.calls("consumerReady")).toHaveLength(32);
    f.answers.get("c7")!.resolve({});
    await tick();
    expect(f.calls("consumerReady")).toHaveLength(33);
    for (const id of ids(100)) {
      f.answers.get(id)!.resolve({});
      await tick();
    }
    expect(f.calls("consumerReady").map((c) => c.consumerId)).toEqual(ids(100));
    expect(f.most()).toBe(32);
    expect(f.connection.consumers()).toHaveLength(100);
  });

  it("counts failure reports in the same limit", async () => {
    const f = await held();
    f.device.transports[0].consume.mockRejectedValue(new Error("no decoder"));
    f.intercept((method) =>
      method === "consumerFailed" ? new Promise(() => {}) : undefined,
    );
    await f.announce(40);
    expect(f.calls("consumerFailed")).toHaveLength(32);
  });

  it("lets a failed or silent consumer hold up nobody", async () => {
    const f = await held();
    f.device.transports[0].consume.mockRejectedValueOnce(
      new Error("no decoder"),
    );
    await f.announce(4);
    f.answers.get("c1")!.reject(new MediaError("forbidden"));
    f.answers.get("c3")!.resolve({});
    await tick();
    expect(f.calls("consumerFailed").map((c) => c.consumerId)).toEqual([
      "c0",
      "c1",
    ]);
    expect(f.connection.consumers().map((s) => s.consumerId)).toEqual([
      "c2",
      "c3",
    ]);
    expect(f.onError).toHaveBeenCalledTimes(2);
  });

  it("applies a state that comes before the ready answer, over an older queued one", async () => {
    const f = await held();
    const gate = Promise.withResolvers<NativeConsumer>();
    f.device.transports[0].consumeGate = gate;
    await f.announce(1);
    f.state("c0", true);
    const consumer = new NativeConsumer("c0");
    gate.resolve(consumer);
    await tick();
    f.state("c0", false);
    expect(consumer.paused).toBe(false);
    f.answers.get("c0")!.resolve({});
    await tick();
    expect(consumer.paused).toBe(false);
  });

  it.each(["answered", "refused"] as const)(
    "drops a consumer closed before its request is %s, and only that one",
    async (outcome) => {
      const f = await held();
      await f.announce(1);
      const late = f.answers.get("c0")!;
      f.connection.handleEvent({
        op: "consumerClosed",
        consumerId: "c0",
        generation: GENERATION,
      });
      expect(f.connection.consumers()).toEqual([]);
      await f.announce(1, { generation: NEXT_EPOCH });
      if (outcome === "answered") late.resolve({});
      else late.reject(new MediaError("forbidden"));
      await tick();
      expect(f.connection.consumers().map((s) => s.generation)).toEqual([
        NEXT_EPOCH,
      ]);
      expect(f.calls("consumerFailed")).toEqual([]);
      expect(f.onError).not.toHaveBeenCalled();
    },
  );

  it("never asks for a consumer closed while it waits for its turn", async () => {
    const f = await held();
    await f.announce(33);
    f.connection.handleEvent({
      op: "consumerClosed",
      consumerId: "c32",
      generation: GENERATION,
    });
    f.answers.get("c0")!.resolve({});
    await tick();
    expect(f.calls("consumerReady")).toHaveLength(32);
  });

  it("leaves no consumer and sends nothing more once closed halfway", async () => {
    const f = await held();
    await f.announce(40);
    f.connection.close();
    const sent = f.requests.length;
    ids(32).forEach((id, index) =>
      index % 2
        ? f.answers.get(id)!.resolve({})
        : f.answers.get(id)!.reject(new MediaError("connection_closed")),
    );
    await tick();
    expect(f.connection.consumers()).toEqual([]);
    expect(f.device.transports[0].consumers.every((c) => c.closed)).toBe(true);
    expect(f.onConsumerClosed).toHaveBeenCalledTimes(40);
    expect(f.requests).toHaveLength(sent);
    expect(f.onError).not.toHaveBeenCalled();
  });
});

describe("the browser SDK's chunk", () => {
  type Sdk = typeof import("mediasoup-client");
  /** The SDK as its chunk would export it, with the fixture's device. */
  const sdkWith = (device: unknown) =>
    ({ Device: { factory: async () => device } }) as unknown as Sdk;
  /** A connection on the browser SDK, not on an injected device. */
  const browser = (extra: Partial<MediaConnectionOptions> = {}) => {
    const f = fixture(extra.sdkTimeoutMs, {
      deviceFactory: undefined,
      ...extra,
    });
    return { ...f, sdk: sdkWith(f.device) };
  };
  afterEach(() => {
    setBrowserSdkImportForTests(undefined);
  });

  it("waits for a slow download outside the SDK operations' budget", async () => {
    // The test's clock: on real time, a loaded machine could run out the
    // 20 ms SDK budget after the download, while the device loads.
    vi.useFakeTimers();
    const f = browser({ sdkTimeoutMs: 20 });
    const chunk = Promise.withResolvers<Sdk>();
    setBrowserSdkImportForTests(() => chunk.promise);
    const started = f.start();
    // Longer than the SDK budget; the chunk then arrives.
    await vi.advanceTimersByTimeAsync(60);
    chunk.resolve(f.sdk);
    await expect(started).resolves.toBeUndefined();
    expect(f.device.load).toHaveBeenCalledOnce();
  });

  it("gives up after its own budget; the download carries on for the next call", async () => {
    const chunk = Promise.withResolvers<Sdk>();
    const load = vi.fn(() => chunk.promise);
    setBrowserSdkImportForTests(load);
    vi.useFakeTimers();
    const slow = browser({ sdkLoadTimeoutMs: 10 });
    const gaveUp = expect(slow.start()).rejects.toMatchObject({
      code: "sdk_load_timeout",
    });
    await vi.advanceTimersByTimeAsync(10);
    await gaveUp;
    const next = browser();
    chunk.resolve(next.sdk);
    await expect(next.start()).resolves.toBeUndefined();
    expect(load).toHaveBeenCalledOnce();
  });

  it("forgets a failed import, so the next call loads it again", async () => {
    const first = browser();
    const missing = new TypeError(
      "Failed to fetch dynamically imported module",
    );
    const load = vi
      .fn<() => Promise<Sdk>>()
      .mockRejectedValueOnce(missing)
      .mockResolvedValue(first.sdk);
    setBrowserSdkImportForTests(load);
    await expect(first.start()).rejects.toMatchObject({
      code: "sdk_load_failed",
      cause: missing,
    });
    await expect(browser().start()).resolves.toBeUndefined();
    expect(load).toHaveBeenCalledTimes(2);
  });

  it("stops waiting when the connection closes", async () => {
    const f = browser();
    setBrowserSdkImportForTests(() => new Promise<Sdk>(() => {}));
    const started = f.start();
    await tick();
    f.connection.close();
    await expect(started).rejects.toMatchObject({ code: "connection_closed" });
  });

  it("is preloaded once", () => {
    const load = vi.fn(() => new Promise<Sdk>(() => {}));
    setBrowserSdkImportForTests(load);
    preloadMediaSdk();
    preloadMediaSdk();
    expect(load).toHaveBeenCalledOnce();
  });
});

describe("cameras in the size they are shown in (GEL-1035)", () => {
  async function call(prefersLayers: boolean) {
    vi.useFakeTimers();
    const f = fixture();
    f.intercept((method) =>
      method === "capabilities"
        ? Promise.resolve({
            codecs: { video: ["video/vp8"], revision: 0 },
            ...(prefersLayers ? { prefersLayers } : {}),
          })
        : undefined,
    );
    await f.start();
    for (const event of [
      announcement({ consumerId: "mic" }),
      announcement({ consumerId: "live", k: "s", kind: "video" }),
      announcement({ consumerId: "camera", k: "v", kind: "video" }),
    ]) {
      f.connection.handleEvent(event);
      await vi.advanceTimersByTimeAsync(0);
    }
    const asked = () =>
      f.requests
        .filter(({ method }) => method === "preferLayer")
        .map(({ data }) => data);
    return { ...f, asked };
  }
  // No tile shows anything here.
  it("asks for half of a camera that nothing shows large, never of a Live", async () => {
    const f = await call(true);
    await vi.advanceTimersByTimeAsync(SMALL_AFTER_MS - 1);
    expect(f.asked()).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(f.asked()).toEqual([
      { consumerId: "camera", generation: GENERATION, layer: 1 },
    ]);
  });

  it("asks a server for nothing that it does not know", async () => {
    const f = await call(false);
    await vi.advanceTimersByTimeAsync(SMALL_AFTER_MS);
    expect(f.asked()).toEqual([]);
  });

  it("stops with the connection", async () => {
    const f = await call(true);
    f.connection.close();
    await vi.advanceTimersByTimeAsync(SMALL_AFTER_MS);
    expect(f.asked()).toEqual([]);
  });
});

describe("video codec negotiation", () => {
  const h264 = (profile: string) => ({
    kind: "video" as const,
    mimeType: "video/H264",
    preferredPayloadType: 102,
    clockRate: 90000,
    parameters: { "packetization-mode": 1, "profile-level-id": profile },
  });
  const av1 = {
    kind: "video" as const,
    mimeType: "video/AV1",
    preferredPayloadType: 45,
    clockRate: 90000,
  };
  const withH264: RtpCapabilities = {
    codecs: [...capabilities.codecs!, h264("42001f"), h264("42e01f"), av1],
  };
  function negotiating(
    hardware: boolean | { av1: boolean; h264: boolean; vp9Svc: boolean },
    video: string[],
  ) {
    const onRepublished = vi.fn();
    const f = fixture(undefined, {
      hardwareVideo: async () =>
        typeof hardware === "boolean"
          ? { av1: false, h264: hardware, vp9Svc: false }
          : hardware,
      onRepublished,
    });
    f.device.sendRtpCapabilities = withH264;
    f.intercept((method) =>
      method === "capabilities"
        ? Promise.resolve({ codecs: { video, revision: 1 } })
        : undefined,
    );
    return { ...f, onRepublished };
  }
  const sent = (f: ReturnType<typeof fixture>) =>
    f.device.transports
      .flatMap((transport) => transport.produce.mock.calls)
      .map(([options]) => options);

  it("fails to start when the server names no codecs", async () => {
    const f = fixture();
    f.intercept((method) =>
      method === "capabilities" ? Promise.resolve({}) : undefined,
    );
    await expect(f.start()).rejects.toMatchObject({
      code: "negotiation_failed",
    });
    // Nothing is received or sent, and no transport outlives the call.
    f.connection.handleEvent(announcement());
    f.connection.close();
    expect(f.device.transports.every((transport) => transport.closed)).toBe(
      true,
    );
    expect(f.attached).toEqual([]);
    expect(f.calls("produce")).toEqual([]);
  });

  it("sends Constrained Baseline H.264 in three layers with hardware, else VP8", async () => {
    const hw = negotiating(true, ["video/vp8", "video/h264"]);
    await hw.start();
    await hw.connection.publish(publication("v", new Capture("cam", "video")));
    expect(sent(hw)[0].codec).toEqual(h264("42e01f"));
    expect(sent(hw)[0].encodings).toEqual([
      { scaleResolutionDownBy: 4 },
      { scaleResolutionDownBy: 2 },
      { scaleResolutionDownBy: 1 },
    ]);
    const sw = negotiating(false, ["video/vp8", "video/h264"]);
    await sw.start();
    await sw.connection.publish(publication("v", new Capture("cam", "video")));
    expect(sent(sw)[0].codec?.mimeType).toBe("video/VP8");
  });

  it("leaves hardware encoders out in software mode and takes the preferred codec", async () => {
    const codecSent = async () => {
      const f = negotiating(true, ["video/vp8", "video/h264", "video/av1"]);
      await f.start();
      await f.connection.publish(publication("v", new Capture("cam", "video")));
      return [
        sent(f)[0].codec?.mimeType,
        f.connection.videoChoice().encoders?.h264,
      ];
    };
    try {
      expect(await codecSent()).toEqual(["video/H264", true]);
      useMediaSettings.getState().patch({ videoEncoder: "software" });
      expect(await codecSent()).toEqual(["video/VP8", false]);
      useMediaSettings.getState().patch({ preferredCodec: "av1" });
      expect(await codecSent()).toEqual(["video/AV1", false]);
    } finally {
      resetMediaSettingsForTests();
    }
  });

  const vp9 = {
    kind: "video" as const,
    mimeType: "video/VP9",
    preferredPayloadType: 98,
    clockRate: 90000,
    parameters: { "profile-id": 0 },
  };
  const vp9Room = (handlerName: string) => {
    // VP8 comes first (libwebrtc caps VP9 SVC layers), so only a room
    // without VP8 and H.264 sends VP9.
    const f = negotiating({ av1: false, h264: false, vp9Svc: true }, [
      "video/vp9",
    ]);
    f.device.sendRtpCapabilities = {
      codecs: [...capabilities.codecs!, vp9],
    };
    f.device.handlerName = handlerName;
    return f;
  };
  it("sends VP9 as one stream in L3T3_KEY on a Chromium handler", async () => {
    const chrome = vp9Room("Chrome111");
    await chrome.start();
    await chrome.connection.publish(
      publication("v", new Capture("cam", "video")),
    );
    expect(sent(chrome)[0].codec?.mimeType).toBe("video/VP9");
    expect(sent(chrome)[0].encodings).toEqual([
      { scalabilityMode: "L3T3_KEY" },
    ]);
    // Firefox accepts the mode and sends one layer, so VP9 goes out plain.
    const firefox = vp9Room("Firefox120");
    await firefox.start();
    await firefox.connection.publish(
      publication("v", new Capture("cam", "video")),
    );
    expect(sent(firefox)[0].codec?.mimeType).toBe("video/VP9");
    expect(sent(firefox)[0].encodings).toBeUndefined();
  });

  it("falls back to plain VP9 for good when the SDK refuses VP9 SVC", async () => {
    const f = vp9Room("Chrome111");
    await f.start();
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    f.device.transports[1].productionErrors.push(
      Object.assign(new Error("no svc"), { name: "UnsupportedError" }),
    );
    await f.connection.publish(publication("v", new Capture("cam", "video")));
    const video = sent(f).slice(1);
    expect(video).toHaveLength(2);
    expect(video[0].codec?.mimeType).toBe("video/VP9");
    // The room has no VP8 or H.264: VP9 again, without the SVC mode.
    expect(video[1].codec?.mimeType).toBe("video/VP9");
    expect(video[1].encodings).toBeUndefined();
    await f.connection.publish(
      publication("s", new Capture("screen", "video")),
    );
    const next = sent(f).at(-1)!;
    expect(next.codec?.mimeType).toBe("video/VP9");
    expect(next.encodings).toBeUndefined();
    expect(f.onError).not.toHaveBeenCalled();
  });

  it("falls back to plain VP9 when the SDK refuses VP9 SVC with OperationError", async () => {
    const f = vp9Room("Chrome111");
    await f.start();
    await f.connection.publish(publication("a", new Capture("mic", "audio")));
    f.device.transports[1].productionErrors.push(
      Object.assign(new Error("unsupported mode"), { name: "OperationError" }),
    );
    await f.connection.publish(publication("v", new Capture("cam", "video")));
    const video = sent(f).slice(1);
    expect(video.at(-1)?.codec?.mimeType).toBe("video/VP9");
    expect(video.at(-1)?.encodings).toBeUndefined();
    expect(f.onError).not.toHaveBeenCalled();
  });

  it("sends AV1 as one stream where it is encoded in hardware", async () => {
    const all = ["video/vp8", "video/h264", "video/av1"];
    const hw = negotiating({ av1: true, h264: true, vp9Svc: false }, all);
    await hw.start();
    await hw.connection.publish(publication("v", new Capture("cam", "video")));
    expect(sent(hw)[0].codec).toEqual(av1);
    // mediasoup forwards AV1 as one stream or SVC, never simulcast.
    expect(sent(hw)[0].encodings).toBeUndefined();
    // AV1 on the CPU: H.264 in hardware, else VP8.
    const h264Only = negotiating(
      { av1: false, h264: true, vp9Svc: false },
      all,
    );
    await h264Only.start();
    await h264Only.connection.publish(
      publication("v", new Capture("cam", "video")),
    );
    expect(sent(h264Only)[0].codec).toEqual(h264("42e01f"));
    const sw = negotiating({ av1: false, h264: false, vp9Svc: false }, all);
    await sw.start();
    await sw.connection.publish(publication("v", new Capture("cam", "video")));
    expect(sent(sw)[0].codec?.mimeType).toBe("video/VP8");
  });

  it("leaves AV1 when someone joins who cannot decode it", async () => {
    const f = negotiating({ av1: true, h264: true, vp9Svc: false }, [
      "video/vp8",
      "video/h264",
      "video/av1",
    ]);
    await f.start();
    await f.connection.publish(publication("v", new Capture("cam", "video")));
    expect(sent(f)[0].codec?.mimeType).toBe("video/AV1");
    const republished = new Promise<void>((resolve) =>
      f.onRepublished.mockImplementation(() => resolve()),
    );
    f.connection.handleEvent({
      op: "codecs",
      video: ["video/vp8", "video/h264"],
      revision: 2,
    });
    await republished;
    expect(f.onRepublished).toHaveBeenCalledTimes(1);
    expect(sent(f).at(-1)!.codec).toEqual(h264("42e01f"));
    expect(sent(f).at(-1)!.encodings).toHaveLength(3);
    expect(f.onError).not.toHaveBeenCalled();
  });

  it("offers to receive AV1 only where it is decoded in hardware", async () => {
    const av1Rtx = {
      kind: "video" as const,
      mimeType: "video/rtx",
      preferredPayloadType: 46,
      clockRate: 90000,
      parameters: { apt: 45 },
    };
    const receivable: RtpCapabilities = {
      codecs: [...withH264.codecs!, av1Rtx],
    };
    const announced = async (decoding: boolean) => {
      const f = fixture(undefined, {
        decodesAv1: async () => decoding,
      });
      f.device.recvRtpCapabilities = receivable;
      await f.start();
      const call = f.requests.find((r) => r.method === "capabilities");
      return (call?.data as { rtp: RtpCapabilities }).rtp.codecs!.map(
        (c) => c.mimeType,
      );
    };
    expect(await announced(true)).toContain("video/AV1");
    const software = await announced(false);
    expect(software).not.toContain("video/AV1");
    expect(software).toContain("video/H264");
    expect(software.filter((m) => m === "video/rtx")).toHaveLength(
      receivable.codecs!.filter((c) => c.mimeType === "video/rtx").length - 1,
    );
  });

  it("sends a screen and its sound again when the room's codecs change", async () => {
    const f = negotiating(true, ["video/vp8", "video/h264"]);
    await f.start();
    const mic = await f.connection.publish(
      publication("a", new Capture("mic", "audio")),
    );
    const screen = new Capture("screen", "video"),
      sound = new Capture("screen-sound", "audio");
    const video = await f.connection.publish(publication("s", screen));
    const audio = await f.connection.publish(
      publication("sa", sound, { parent: video.producerId }),
    );
    expect(sent(f)[1].codec?.mimeType).toBe("video/H264");
    const republished = new Promise<void>((resolve) =>
      f.onRepublished.mockImplementation(() => resolve()),
    );
    // Someone joins who decodes VP8 only.
    f.connection.handleEvent({
      op: "codecs",
      video: ["video/vp8"],
      revision: 2,
    });
    await republished;
    expect(f.onRepublished).toHaveBeenCalledTimes(1);
    const again = sent(f).slice(3);
    expect(again.map((options) => options.track)).toEqual([
      screen.native(),
      sound.native(),
    ]);
    expect(again[0].codec?.mimeType).toBe("video/VP8");
    const produced = f.calls("produce").slice(3);
    expect(produced[0]).toMatchObject({
      k: "s",
      epoch: EPOCH,
      expectedOldProducerId: video.producerId,
    });
    const newVideo = f.connection.sender("s")!;
    expect(produced[1]).toMatchObject({ k: "sa", parent: newVideo.producerId });
    expect(produced[1]).not.toHaveProperty("expectedOldProducerId");
    expect(f.connection.sender("sa")!.producerId).not.toBe(audio.producerId);
    expect(f.connection.sender("a")).toBe(mic);
    expect(screen.stop).not.toHaveBeenCalled();
    expect(sound.stop).not.toHaveBeenCalled();
    // An older set, and the same set again, change nothing.
    f.connection.handleEvent({
      op: "codecs",
      video: ["video/vp8", "video/h264"],
      revision: 1,
    });
    f.connection.handleEvent({
      op: "codecs",
      video: ["video/vp8"],
      revision: 3,
    });
    await f.connection.publish(publication("v", new Capture("cam", "video")));
    expect(f.onRepublished).toHaveBeenCalledTimes(1);
    expect(sent(f).at(-1)!.codec?.mimeType).toBe("video/VP8");
    expect(f.onError).not.toHaveBeenCalled();
  });

  it("keeps a newer event over an older capabilities result", async () => {
    const f = negotiating(true, ["video/vp8", "video/h264"]);
    f.intercept((method) => {
      if (method !== "capabilities") return undefined;
      f.connection.handleEvent({
        op: "codecs",
        video: ["video/vp8"],
        revision: 2,
      });
      return Promise.resolve({
        codecs: { video: ["video/vp8", "video/h264"], revision: 1 },
      });
    });
    await f.start();
    await f.connection.publish(publication("v", new Capture("cam", "video")));
    expect(sent(f)[0].codec?.mimeType).toBe("video/VP8");
  });
});

describe("cameras of a page that nobody sees (GEL-1033)", () => {
  class Page extends EventTarget {
    visibilityState = "visible";
    pictureInPictureElement: unknown = null;
    hide(hidden: boolean) {
      this.visibilityState = hidden ? "hidden" : "visible";
      this.dispatchEvent(new Event("visibilitychange"));
    }
  }
  const camera = (n: number) =>
    announcement({ consumerId: `camera-${n}`, k: "v", kind: "video" });
  async function call(pausesConsumers: boolean) {
    vi.useFakeTimers();
    const page = new Page();
    vi.stubGlobal("document", page);
    const f = fixture();
    f.intercept((method) =>
      method === "capabilities"
        ? Promise.resolve({
            codecs: { video: ["video/vp8"], revision: 0 },
            ...(pausesConsumers ? { pausesConsumers } : {}),
          })
        : undefined,
    );
    await f.start();
    const announce = async (event: ConsumerAnnouncement) => {
      f.connection.handleEvent(event);
      await vi.advanceTimersByTimeAsync(0);
    };
    await announce(announcement({ consumerId: "mic" }));
    await announce(announcement({ consumerId: "live", k: "s", kind: "video" }));
    await announce(camera(1));
    await announce(camera(2));
    f.requests.length = 0;
    const asked = () =>
      f.requests.map(
        ({ method, data }) =>
          `${method} ${(data as { consumerId: string }).consumerId}`,
      );
    return { ...f, page, announce, asked };
  }
  afterEach(() => usePopout.setState({ open: null }));

  it("pauses the cameras only, and asks for them the moment it is back", async () => {
    const f = await call(true);
    f.page.hide(true);
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS - 1);
    expect(f.asked()).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(f.asked()).toEqual([
      "pauseConsumer camera-1",
      "pauseConsumer camera-2",
    ]);
    // The pictures stay on the page: no track is closed or switched off.
    for (const { consumer } of f.attached)
      expect(consumer).toMatchObject({ closed: false, paused: true });
    f.requests.length = 0;
    f.page.hide(false);
    expect(f.asked()).toEqual([
      "consumerReady camera-1",
      "consumerReady camera-2",
    ]);
    await vi.advanceTimersByTimeAsync(0);
    f.requests.length = 0;
    f.page.hide(true);
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS);
    expect(f.asked()).toEqual([
      "pauseConsumer camera-1",
      "pauseConsumer camera-2",
    ]);
  });

  // More cameras than the client has requests open at once, so that some of
  // the pauses have not even left when the page is back.
  it("asks for every camera after its pause when it is back as the pause goes out", async () => {
    const cameras = 40;
    const f = await call(true);
    for (let n = 3; n <= cameras; n += 1) await f.announce(camera(n));
    f.requests.length = 0;
    const answers: (() => void)[] = [];
    f.intercept((method) =>
      method === "pauseConsumer"
        ? new Promise((resolve) => answers.push(() => resolve({})))
        : undefined,
    );
    f.page.hide(true);
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS);
    expect(answers.length).toBeLessThan(cameras);
    f.page.hide(false);
    while (answers.length > 0) {
      answers.splice(0).forEach((answer) => answer());
      await vi.advanceTimersByTimeAsync(0);
    }
    for (let n = 1; n <= cameras; n += 1)
      expect(f.asked().filter((line) => line.endsWith(` camera-${n}`))).toEqual(
        [`pauseConsumer camera-${n}`, `consumerReady camera-${n}`],
      );
  });

  it("changes nothing for a short look at another tab", async () => {
    const f = await call(true);
    for (let look = 0; look < 5; look += 1) {
      f.page.hide(true);
      await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS / 2);
      f.page.hide(false);
    }
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS);
    expect(f.asked()).toEqual([]);
  });

  it("pauses a camera that comes while the page is hidden, once", async () => {
    const f = await call(true);
    f.page.hide(true);
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS);
    f.requests.length = 0;
    await f.announce(camera(3));
    expect(f.asked()).toEqual([
      "consumerReady camera-3",
      "pauseConsumer camera-3",
    ]);
  });

  it("leaves them on while a picture is in a window of its own", async () => {
    const f = await call(true);
    f.page.pictureInPictureElement = {};
    f.page.hide(true);
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS);
    expect(f.asked()).toEqual([]);
    // That window closes while the page is still hidden.
    f.page.pictureInPictureElement = null;
    f.page.dispatchEvent(new Event("leavepictureinpicture"));
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS);
    expect(f.asked()).toHaveLength(2);
    // The app's own window opens.
    usePopout.setState({
      open: {
        userId: OWNER,
        kind: "v",
        channelId: "call",
        surface: { page: null, show: () => {}, close: () => {} },
      },
    });
    expect(f.asked().slice(2)).toEqual([
      "consumerReady camera-1",
      "consumerReady camera-2",
    ]);
  });

  it("asks a server for nothing that it does not know", async () => {
    const f = await call(false);
    f.page.hide(true);
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS);
    expect(f.asked()).toEqual([]);
  });

  it("stops with the connection", async () => {
    const f = await call(true);
    f.page.hide(true);
    f.connection.close();
    await vi.advanceTimersByTimeAsync(UNSEEN_AFTER_MS);
    expect(f.asked()).toEqual([]);
  });
});

describe("the full layer of the own camera (GEL-1078)", () => {
  afterEach(() => vi.useRealTimers());

  async function sending(codec = "video/vp8", handler = "Chrome111") {
    vi.useFakeTimers({ toFake: ["performance"] });
    const onFullLayer = vi.fn();
    const f = fixture(undefined, {
      onFullLayer,
      hardwareVideo: async () => ({ av1: false, h264: true, vp9Svc: false }),
    });
    f.device.handlerName = handler;
    f.device.sendRtpCapabilities = {
      codecs: [
        ...capabilities.codecs!,
        {
          kind: "video",
          mimeType: "video/H264",
          preferredPayloadType: 102,
          clockRate: 90000,
          parameters: {
            "packetization-mode": 1,
            "profile-level-id": "42e01f",
          },
        },
      ],
    };
    f.intercept((method) =>
      method === "capabilities"
        ? Promise.resolve({ codecs: { video: [codec], revision: 1 } })
        : undefined,
    );
    await f.start();
    const camera = await f.connection.publish(
      publication("v", new Capture("camera", "video")),
    );
    const native = f.device.transports
      .flatMap((transport) => transport.producers)
      .find((producer) => producer.id === camera.producerId)!;
    const frames = { r0: 0, r1: 0, r2: 0 };
    let bytes = 0;
    Object.assign(native.rtpSender, {
      getParameters: () => ({
        encodings: [
          { rid: "r0", scaleResolutionDownBy: 4 },
          { rid: "r1", scaleResolutionDownBy: 2 },
          { rid: "r2", scaleResolutionDownBy: 1, maxBitrate: 2_000_000 },
        ],
      }),
      getStats: async () =>
        new Map(
          Object.entries(frames).map(([rid, framesEncoded]) => [
            rid,
            { type: "outbound-rtp", rid, framesEncoded, bytesSent: bytes },
          ]),
        ),
    });
    return {
      camera,
      onFullLayer,
      say: async (wanted: boolean, producerId = camera.producerId) => {
        f.connection.handleEvent({ op: "fullLayer", producerId, wanted });
        await tick();
      },
      /** 20 s in which the full layer has `share` of the frames, at `rate`. */
      run: (share: number, rate = 1_000_000) => {
        bytes += (rate / 8) * 20;
        vi.advanceTimersByTime(20_000);
        frames.r0 += 600;
        frames.r1 += 600;
        frames.r2 += 600 * share;
      },
    };
  }

  it("is left out once it was not wanted for a while, until it is wanted", async () => {
    const { camera, say, run, onFullLayer } = await sending();
    await say(false);
    expect(camera.sparesFullLayer).toBe(false);
    run(1);
    await say(false, "an-older-camera");
    expect(camera.sparesFullLayer).toBe(false);
    await say(false);
    expect(camera.sparesFullLayer).toBe(true);
    // Said again and again, it holds.
    for (let round = 0; round < 5; round += 1) {
      run(0);
      await say(false);
      expect(camera.sparesFullLayer).toBe(true);
    }
    expect(onFullLayer).toHaveBeenCalledTimes(1);
    await say(true);
    expect(camera.sparesFullLayer).toBe(false);
    expect(onFullLayer).toHaveBeenCalledTimes(2);
    // The count starts over.
    await say(false);
    expect(camera.sparesFullLayer).toBe(false);
  });

  it("is sent again when the server says no more", async () => {
    const { camera, say, run } = await sending();
    await say(false);
    run(1);
    await say(false);
    expect(camera.sparesFullLayer).toBe(true);
    vi.advanceTimersByTime(60_000);
    expect(camera.sparesFullLayer).toBe(false);
  });

  it("is sent when it is wanted while the frames are being counted", async () => {
    const { camera, say, run } = await sending();
    await say(false);
    run(1);
    const counting = say(false);
    await say(true);
    await counting;
    expect(camera.sparesFullLayer).toBe(false);
  });

  it.each([
    ["in H.264", "video/h264", "Chrome111"],
    ["from Safari", "video/vp8", "Safari12"],
  ])("is always sent %s", async (_, codec, handler) => {
    const { camera, say, run, onFullLayer } = await sending(codec, handler);
    await say(false);
    run(1);
    await say(false);
    expect(camera.sparesFullLayer).toBe(false);
    expect(onFullLayer).not.toHaveBeenCalled();
  });

  it("is left alone on a line that does not carry it", async () => {
    const { camera, say, run, onFullLayer } = await sending();
    await say(false);
    for (const [share, rate] of [
      [0, 0],
      [0.5, 1_000_000],
      // It only just fits.
      [1, 600_000],
    ]) {
      run(share!, rate);
      await say(false);
      expect(camera.sparesFullLayer).toBe(false);
    }
    expect(onFullLayer).not.toHaveBeenCalled();
    // The line got better.
    run(1);
    await say(false);
    expect(camera.sparesFullLayer).toBe(true);
  });
});
