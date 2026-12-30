import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ReceivedSource } from "./mediasoupConnection.ts";

const fixture = vi.hoisted(() => ({
  microphones: {
    self: "self" as string | null,
    sender: undefined as unknown,
    received: [] as unknown[],
    capture: null as unknown,
  },
}));
vi.mock("./session.ts", async () => {
  const { create } = await import("zustand");
  return {
    useVoice: create(() => ({
      status: "idle",
      serverId: null as string | null,
      channelId: null as string | null,
      muted: false,
      deafened: false,
      mic: "live",
      participants: {} as Record<string, unknown>,
      sourceSubscriptions: {} as Record<string, { s?: boolean }>,
    })),
    voiceMicrophones: () => fixture.microphones,
  };
});

import { useVoice } from "./session.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import {
  SILENT_MIC_BACK_MS,
  SILENT_MIC_LEVEL,
  SILENT_MIC_MS,
  dismissSilentMic,
  useSilentMic,
} from "./silentMic.ts";
import {
  SPEAKING_HOLD_MS,
  receiverLevel,
  senderLevel,
  useOwnLevel,
  useSpeakingStore,
  watchSpeaking,
} from "./speaking.ts";

function receiver(
  sources: Partial<RTCRtpSynchronizationSource>[],
  stats: Record<string, unknown>[] = [],
) {
  return {
    getSynchronizationSources: () => sources as RTCRtpSynchronizationSource[],
    getStats: vi.fn(async () => new Map(stats.map((s, i) => [String(i), s]))),
  } as unknown as RTCRtpReceiver;
}

function remote(owner: string, level: () => number): ReceivedSource {
  return {
    owner,
    kind: "audio",
    k: "a",
    consumer: { closed: false, paused: false },
    rtpReceiver: {
      getSynchronizationSources: () => [
        {
          audioLevel: level(),
          timestamp: performance.timeOrigin + performance.now(),
        },
      ],
      getStats: async () => new Map(),
    },
  } as unknown as ReceivedSource;
}

const join = (patch: Record<string, unknown> = {}) =>
  useVoice.setState({
    status: "joined",
    serverId: "s",
    channelId: "c",
    ...patch,
  } as never);

describe("receiverLevel", () => {
  const now = () => ({ epoch: 1_000_000, page: 5_000 });

  it("reads the newest RTP audio level", async () => {
    const level = await receiverLevel(
      receiver([
        { audioLevel: 0.01, timestamp: 999_800 },
        { audioLevel: 0.2, timestamp: 999_900 },
      ]),
      now,
    );
    expect(level).toBe(0.2);
  });

  it("accepts timestamps on the page clock as well", async () => {
    expect(
      await receiverLevel(
        receiver([{ audioLevel: 0.3, timestamp: 4_950 }]),
        now,
      ),
    ).toBe(0.3);
  });

  it("treats a level from a source gone quiet as silence", async () => {
    expect(
      await receiverLevel(
        receiver([{ audioLevel: 0.3, timestamp: 990_000 }]),
        now,
      ),
    ).toBe(0);
  });

  it("falls back to the decoder's peak level, on the RMS scale", async () => {
    const r = receiver(
      [],
      [
        { type: "transport" },
        { type: "inbound-rtp", kind: "audio", audioLevel: 0.12 },
      ],
    );
    expect(await receiverLevel(r, now)).toBeCloseTo(0.04);
  });

  it("reports nothing where the browser knows no level", async () => {
    expect(
      await receiverLevel(receiver([], [{ type: "inbound-rtp" }]), now),
    ).toBe(null);
  });
});

describe("senderLevel", () => {
  it("reads the audio media-source's peak on the RMS scale", async () => {
    const sender = {
      getStats: async () =>
        new Map([
          ["v", { type: "media-source", kind: "video" }],
          ["a", { type: "media-source", kind: "audio", audioLevel: 0.4 }],
        ]),
    } as unknown as RTCRtpSender;
    expect(await senderLevel(sender)).toBeCloseTo(0.4 / 3);
  });
});

describe("watchSpeaking", () => {
  let stop: () => void = () => {};
  beforeEach(() => {
    vi.useFakeTimers();
    fixture.microphones = {
      self: "self",
      sender: undefined,
      received: [],
      capture: null,
    };
    useVoice.setState({
      status: "idle",
      serverId: null,
      channelId: null,
      muted: false,
      deafened: false,
      mic: "live",
      participants: { self: {} },
      sourceSubscriptions: {},
    } as never);
  });
  afterEach(() => {
    stop();
    vi.useRealTimers();
  });

  async function poll() {
    await vi.advanceTimersByTimeAsync(130);
  }

  it("marks a loud remote microphone and keeps it through short pauses", async () => {
    let level = 0.3;
    fixture.microphones.received = [remote("u1", () => level)];
    stop = watchSpeaking();
    join();
    await poll();
    expect(useSpeakingStore.getState()).toEqual({
      call: "s/c",
      users: { u1: true },
    });
    level = 0.001;
    await poll();
    expect(useSpeakingStore.getState().users).toEqual({ u1: true });
    await vi.advanceTimersByTimeAsync(SPEAKING_HOLD_MS + 100);
    expect(useSpeakingStore.getState().users).toEqual({});
  });

  it("listens on a hidden page only while a watched Live goes down for it (GEL-215)", async () => {
    vi.stubGlobal("document", { visibilityState: "hidden" });
    try {
      fixture.microphones.received = [remote("u1", () => 0.3)];
      stop = watchSpeaking();
      join();
      await poll();
      expect(useSpeakingStore.getState().users).toEqual({});
      useMediaSettings.getState().patch({ liveDucking: true });
      await poll();
      expect(useSpeakingStore.getState().users).toEqual({});
      join({ sourceSubscriptions: { u1: { s: true } } });
      await poll();
      expect(useSpeakingStore.getState().users).toEqual({ u1: true });
    } finally {
      vi.unstubAllGlobals();
      resetMediaSettingsForTests();
    }
  });

  it("ignores paused consumers and quiet rooms", async () => {
    const paused = remote("u1", () => 0.5);
    (paused.consumer as { paused: boolean }).paused = true;
    fixture.microphones.received = [paused, remote("u2", () => 0.005)];
    stop = watchSpeaking();
    join();
    await poll();
    expect(useSpeakingStore.getState().users).toEqual({});
  });

  it("clears everything on leave", async () => {
    fixture.microphones.received = [remote("u1", () => 0.3)];
    stop = watchSpeaking();
    join();
    await poll();
    useVoice.setState({
      status: "idle",
      serverId: null,
      channelId: null,
    } as never);
    expect(useSpeakingStore.getState()).toEqual({ call: null, users: {} });
  });

  it("keeps asking the browser for the send level after a single miss", async () => {
    const getStats = vi.fn(async () => {
      // No media-source stat yet right after producing, then levels.
      const level = getStats.mock.calls.length === 1 ? null : 0.3;
      return new Map(
        level === null
          ? []
          : [["a", { type: "media-source", kind: "audio", audioLevel: level }]],
      );
    });
    fixture.microphones.sender = {
      track: { readyState: "live" },
      rtpSender: { getStats },
    };
    stop = watchSpeaking();
    join();
    await poll();
    expect(useSpeakingStore.getState().users).toEqual({});
    await poll();
    expect(getStats).toHaveBeenCalledTimes(2);
    expect(useSpeakingStore.getState().users).toEqual({ self: true });
  });

  it("shows what the own microphone sends, and nothing while muted", async () => {
    let sent = 0.9;
    fixture.microphones.sender = {
      track: { readyState: "live" },
      rtpSender: {
        getStats: async () =>
          new Map([
            ["a", { type: "media-source", kind: "audio", audioLevel: sent }],
          ]),
      },
    };
    const level = () => useOwnLevel.getState().level;
    stop = watchSpeaking();
    join();
    await poll();
    const loud = level();
    sent = 0.03;
    await poll();
    expect(level()).toBeGreaterThan(0);
    expect(level()).toBeLessThan(loud);
    useVoice.setState({ muted: true } as never);
    await poll();
    expect(level()).toBe(0);
    useVoice.setState({ muted: false } as never);
    await poll();
    expect(level()).toBeGreaterThan(0);
    useVoice.setState({
      status: "idle",
      serverId: null,
      channelId: null,
    } as never);
    expect(level()).toBe(0);
  });

  it("reads a received microphone's decoder level at most every 360 ms", async () => {
    const getStats = vi.fn(
      async () => new Map([["a", { type: "inbound-rtp", audioLevel: 0.9 }]]),
    );
    fixture.microphones.received = [
      {
        ...remote("u1", () => 0),
        rtpReceiver: { getSynchronizationSources: () => [], getStats },
      },
    ];
    stop = watchSpeaking();
    join();
    for (let i = 0; i < 6; i++) await poll();
    // Polls every 120 ms; the stats are walked on the first and fourth.
    expect(getStats).toHaveBeenCalledTimes(2);
    expect(useSpeakingStore.getState().users).toEqual({ u1: true });
  });

  describe("the own level where the browser reports none (Firefox)", () => {
    type FakeContext = {
      state: AudioContextState;
      resume: ReturnType<typeof vi.fn>;
      close: ReturnType<typeof vi.fn>;
      sources: { track: unknown; disconnect: ReturnType<typeof vi.fn> }[];
    };
    let contexts: FakeContext[] = [];
    let startState: AudioContextState = "running";
    let rms = 0.1;
    let page: EventTarget;

    beforeEach(() => {
      contexts = [];
      startState = "running";
      rms = 0.1;
      page = new EventTarget();
      vi.stubGlobal("window", page);
      vi.stubGlobal(
        "MediaStream",
        class {
          constructor(readonly tracks: unknown[]) {}
        },
      );
      vi.stubGlobal(
        "AudioContext",
        class {
          state = startState;
          sources: FakeContext["sources"] = [];
          resume = vi.fn(async () => {
            if (resumable) this.state = "running";
          });
          close = vi.fn(async () => {
            this.state = "closed";
          });
          constructor() {
            contexts.push(this as unknown as FakeContext);
          }
          createAnalyser() {
            return {
              fftSize: 0,
              disconnect: vi.fn(),
              getFloatTimeDomainData: (samples: Float32Array) =>
                samples.fill(rms),
            };
          }
          createMediaStreamSource(stream: { tracks: unknown[] }) {
            const source = {
              track: stream.tracks[0],
              connect: vi.fn(),
              disconnect: vi.fn(),
            };
            this.sources.push(source);
            return source;
          }
        },
      );
    });
    afterEach(() => {
      vi.unstubAllGlobals();
      resumable = true;
    });
    let resumable = true;

    const noLevel = () => ({ getStats: vi.fn(async () => new Map()) });

    it("measures the send track and moves to a new device", async () => {
      const first = { readyState: "live" };
      const sender = { track: first as unknown, rtpSender: noLevel() };
      fixture.microphones.sender = sender;
      stop = watchSpeaking();
      join();
      await poll();
      expect(useSpeakingStore.getState().users).toEqual({ self: true });
      expect(contexts).toHaveLength(1);
      expect(contexts[0]!.sources.map((s) => s.track)).toEqual([first]);

      // Three misses in a row: the browser is not asked for this track again.
      await poll();
      await poll();
      await poll();
      expect(sender.rtpSender.getStats).toHaveBeenCalledTimes(3);

      const second = { readyState: "live" };
      sender.track = second;
      await poll();
      // A new device: the old source is let go, and the browser asked again.
      expect(contexts).toHaveLength(1);
      expect(contexts[0]!.sources[0]!.disconnect).toHaveBeenCalled();
      expect(contexts[0]!.sources.map((s) => s.track)).toEqual([first, second]);
      expect(sender.rtpSender.getStats).toHaveBeenCalledTimes(4);

      rms = 0.001;
      await vi.advanceTimersByTimeAsync(SPEAKING_HOLD_MS + 130);
      expect(useSpeakingStore.getState().users).toEqual({});
    });

    it("closes the context on leave", async () => {
      fixture.microphones.sender = {
        track: { readyState: "live" },
        rtpSender: noLevel(),
      };
      stop = watchSpeaking();
      join();
      await poll();
      useVoice.setState({
        status: "idle",
        serverId: null,
        channelId: null,
      } as never);
      expect(contexts[0]!.close).toHaveBeenCalledOnce();
      expect(contexts[0]!.sources[0]!.disconnect).toHaveBeenCalled();
    });

    it("waits for a click or key to start a held-back context", async () => {
      startState = "suspended";
      resumable = false;
      fixture.microphones.sender = {
        track: { readyState: "live" },
        rtpSender: noLevel(),
      };
      stop = watchSpeaking();
      join();
      for (let i = 0; i < 5; i++) await poll();
      const context = contexts[0]!;
      // Once on creation, not on every poll.
      expect(context.resume).toHaveBeenCalledOnce();
      expect(useSpeakingStore.getState().users).toEqual({});

      resumable = true;
      page.dispatchEvent(new Event("pointerdown"));
      expect(context.resume).toHaveBeenCalledTimes(2);
      await poll();
      expect(useSpeakingStore.getState().users).toEqual({ self: true });
      page.dispatchEvent(new Event("keydown"));
      expect(context.resume).toHaveBeenCalledTimes(2);
    });
  });

  describe("a microphone that sends no sound (GEL-169)", () => {
    /** What the capture delivers, as RMS of a signal around zero. */
    let captured = 0;
    let state: AudioContextState = "running";
    const microphone = (deviceId: string) => ({
      readyState: "live",
      getSettings: () => ({ deviceId, groupId: "g" }),
    });
    const silent = () => useSilentMic.getState().silent;
    /** The words at the call bar: silent and not put away. */
    const notice = () => silent() && !useSilentMic.getState().dismissed;
    /** "Mikrofon sendet wieder". */
    const back = () => useSilentMic.getState().back;
    const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);

    beforeEach(() => {
      captured = 0;
      state = "running";
      useMediaSettings.getState().patch({ voiceInput: "activity" });
      vi.stubGlobal(
        "MediaStream",
        class {
          constructor(readonly tracks: unknown[]) {}
        },
      );
      vi.stubGlobal(
        "AudioContext",
        class {
          state = state;
          resume = vi.fn(async () => {});
          close = vi.fn(async () => {});
          createAnalyser() {
            return {
              fftSize: 0,
              disconnect: vi.fn(),
              getFloatTimeDomainData: (samples: Float32Array) =>
                samples.forEach((_, i) => {
                  samples[i] = i % 2 ? captured : -captured;
                }),
            };
          }
          createMediaStreamSource() {
            return { connect: vi.fn(), disconnect: vi.fn() };
          }
        },
      );
      fixture.microphones.capture = microphone("headset");
    });
    afterEach(() => {
      vi.unstubAllGlobals();
      useMediaSettings.getState().patch({ voiceInput: "activity" });
    });

    it("is noticed after 8 seconds alone in a call, and until a signal comes", async () => {
      stop = watchSpeaking();
      join();
      await pass(7_500);
      expect(silent()).toBe(false);
      await pass(1_000);
      expect(silent()).toBe(true);

      captured = SILENT_MIC_LEVEL * 10;
      await poll();
      expect(silent()).toBe(false);
      // GEL-515: said briefly, then gone.
      expect(back()).toBe(true);
      await pass(SILENT_MIC_BACK_MS + 500);
      expect(back()).toBe(false);
      // A new silent stretch on the same microphone: said again.
      captured = 0;
      await pass(SILENT_MIC_MS - 1_000);
      expect(silent()).toBe(false);
      await pass(1_500);
      expect(silent()).toBe(true);
      captured = SILENT_MIC_LEVEL * 10;
      await poll();
      captured = 0;

      // Another microphone, also dead: said again.
      fixture.microphones.capture = microphone("webcam");
      await pass(SILENT_MIC_MS + 500);
      expect(silent()).toBe(true);
    });

    // Design review F4: choosing another microphone is no proof that it
    // works; the notice waits for its first signal.
    it("stays when another microphone is chosen, until that one sends", async () => {
      stop = watchSpeaking();
      join();
      await pass(SILENT_MIC_MS + 500);
      expect(notice()).toBe(true);
      fixture.microphones.capture = microphone("webcam");
      await poll();
      expect(notice()).toBe(true);
      await pass(SILENT_MIC_MS / 2);
      expect(notice()).toBe(true);
      captured = SILENT_MIC_LEVEL * 10;
      await poll();
      expect(notice()).toBe(false);
    });

    // GEL-515 (F5): 8 seconds on the clock, whether anyone else speaks.
    it("is noticed after 8 seconds with others in the call, though nobody speaks", async () => {
      fixture.microphones.received = [remote("u1", () => 0.001)];
      stop = watchSpeaking();
      join({ participants: { self: {}, u1: {} } });
      await pass(SILENT_MIC_MS - 500);
      expect(silent()).toBe(false);
      await pass(1_000);
      expect(silent()).toBe(true);
    });

    it("says nothing of a quiet room, whose capture still carries its noise", async () => {
      captured = SILENT_MIC_LEVEL * 2;
      stop = watchSpeaking();
      join();
      await pass(3 * SILENT_MIC_MS);
      expect(silent()).toBe(false);
    });

    it.each([
      ["muted", { muted: true }],
      ["deafened", { deafened: true }],
      ["without a microphone", { mic: "unavailable" }],
    ])("says nothing while %s", async (_, patch) => {
      stop = watchSpeaking();
      join(patch);
      await pass(3 * SILENT_MIC_MS);
      expect(silent()).toBe(false);
    });

    // Design review F6: a dead microphone on push-to-talk is noticed too,
    // from the time its key holds it open.
    it("counts with push-to-talk only while the key holds the microphone open", async () => {
      useMediaSettings.getState().patch({ voiceInput: "ptt" });
      stop = watchSpeaking();
      join({ mic: "ptt-idle" });
      // The key is up: the capture is meant to be silent.
      await pass(3 * SILENT_MIC_MS);
      expect(silent()).toBe(false);
      // Held for 4 s, let go for long, held again: the holds add up.
      useVoice.setState({ mic: "live" });
      await pass(SILENT_MIC_MS / 2);
      useVoice.setState({ mic: "ptt-idle" });
      await pass(3 * SILENT_MIC_MS);
      expect(silent()).toBe(false);
      useVoice.setState({ mic: "live" });
      await pass(SILENT_MIC_MS / 2 - 500);
      expect(silent()).toBe(false);
      await pass(1_000);
      expect(silent()).toBe(true);
      // Letting go does not take it away: nothing was said yet.
      useVoice.setState({ mic: "ptt-idle" });
      await pass(SILENT_MIC_MS);
      expect(notice()).toBe(true);
    });

    it("says nothing where the level cannot be read", async () => {
      state = "suspended";
      stop = watchSpeaking();
      join();
      await pass(3 * SILENT_MIC_MS);
      expect(silent()).toBe(false);
    });

    it("goes when put away or when the call ends, and the next call asks again", async () => {
      stop = watchSpeaking();
      join();
      await pass(SILENT_MIC_MS + 500);
      expect(notice()).toBe(true);
      dismissSilentMic();
      await pass(3 * SILENT_MIC_MS);
      expect(notice()).toBe(false);
      // The mark on the microphone stays until a signal comes (F3).
      expect(silent()).toBe(true);

      useVoice.setState({ status: "idle" } as never);
      join();
      await pass(SILENT_MIC_MS + 500);
      expect(silent()).toBe(true);
      useVoice.setState({ status: "idle" } as never);
      expect(silent()).toBe(false);
    });
  });

  it("drops a poll that outlived a leave, even into the same channel", async () => {
    let release: (value: unknown) => void = () => {};
    const pending = {
      ...remote("u1", () => 0.3),
      rtpReceiver: {
        getSynchronizationSources: () => [],
        getStats: () =>
          new Promise((resolve) => {
            release = () =>
              resolve(
                new Map([["a", { type: "inbound-rtp", audioLevel: 0.9 }]]),
              );
          }),
      } as unknown as RTCRtpReceiver,
    };
    fixture.microphones.received = [pending];
    stop = watchSpeaking();
    join();
    await vi.advanceTimersByTimeAsync(130);
    useVoice.setState({
      status: "idle",
      serverId: null,
      channelId: null,
    } as never);
    fixture.microphones.received = [];
    join();
    release(undefined);
    await vi.advanceTimersByTimeAsync(0);
    expect(useSpeakingStore.getState().users).toEqual({});
  });
});
