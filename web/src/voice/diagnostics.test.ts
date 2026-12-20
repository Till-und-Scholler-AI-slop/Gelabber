import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import packageJson from "../../package.json" with { type: "json" };

import { resetSessionForTests, useSession } from "../auth/session.ts";
import { useLocale } from "../i18n/locale.ts";
import { APP_VERSION } from "../version.ts";
import {
  FEEDBACK_DIAGNOSTICS_MAX_BYTES,
  feedbackDiagnostics,
  DIAGNOSTIC_LIMITS,
  applyStatsReport,
  callQuality,
  callQualitySummary,
  callQualityVerdict,
  attachDiagnostics,
  buildDiagnosticExport,
  detachDiagnostics,
  defaultCaps,
  diagnosticsPolling,
  diffCounter,
  formatBps,
  formatRatio,
  installDiagnosticsLogoutReset,
  noteDiagnosticEvent,
  reduceConnection,
  resetDiagnostics,
  sanitizeDetail,
  statsEntriesFromReport,
  useVoiceDiagnostics,
  watchPictures,
  type Caps,
  type ConnectionSnapshot,
  type FlowStats,
  type StatsEntry,
} from "./diagnostics.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";

const caps: Caps = {
  audioMaxBitrate: 64_000,
  videoSendBudget: 2_500_000,
  videoMaxFps: 30,
};

const CHROME_UA =
  "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";

function entry(partial: StatsEntry): StatsEntry {
  return partial;
}

describe("voice diagnostics", () => {
  beforeEach(() => {
    installDiagnosticsLogoutReset();
    resetDiagnostics();
    resetMediaSettingsForTests();
  });

  afterEach(() => {
    resetDiagnostics();
    resetMediaSettingsForTests();
    resetSessionForTests();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("computes bitrate and loss from counter deltas", () => {
    expect(diffCounter(undefined, 0)).toEqual({ delta: null, reset: false });
    expect(diffCounter(1_000, 5_000)).toEqual({ delta: 4_000, reset: false });
    expect(diffCounter(undefined, undefined)).toEqual({
      delta: null,
      reset: false,
    });

    const previous = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: new Map(),
      entries: [
        entry({
          id: "opus",
          type: "codec",
          mimeType: "audio/opus",
        }),
        entry({
          id: "out",
          type: "outbound-rtp",
          kind: "audio",
          codecId: "opus",
          timestamp: 1_000,
          bytesSent: 0,
          packetsSent: 0,
        }),
        entry({
          id: "remote",
          type: "remote-inbound-rtp",
          kind: "audio",
          localId: "out",
          timestamp: 1_000,
          packetsLost: 0,
          jitter: 0.01,
          roundTripTime: 0.04,
        }),
        entry({
          id: "in",
          type: "inbound-rtp",
          kind: "audio",
          codecId: "opus",
          timestamp: 1_000,
          bytesReceived: 0,
          packetsReceived: 0,
          packetsLost: 0,
          jitter: 0.012,
          concealedSamples: 0,
          totalSamplesReceived: 0,
        }),
      ],
    });
    const firstSend = previous.snapshot.flows.find(
      (flow) => flow.direction === "send",
    );
    expect(firstSend?.measuredBitrateBps).toBeNull();
    expect(firstSend?.codec).toBe("opus");
    expect(firstSend?.configuredMaxBitrateBps).toBe(64_000);

    const next = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: previous.next,
      entries: [
        entry({ id: "opus", type: "codec", mimeType: "audio/opus" }),
        entry({
          id: "out",
          type: "outbound-rtp",
          kind: "audio",
          codecId: "opus",
          timestamp: 3_000,
          bytesSent: 16_000,
          packetsSent: 100,
        }),
        entry({
          id: "remote",
          type: "remote-inbound-rtp",
          kind: "audio",
          localId: "out",
          timestamp: 3_000,
          packetsLost: 2,
          jitter: 0.01,
          roundTripTime: 0.04,
        }),
        entry({
          id: "in",
          type: "inbound-rtp",
          kind: "audio",
          codecId: "opus",
          timestamp: 3_000,
          bytesReceived: 8_000,
          packetsReceived: 98,
          packetsLost: 2,
          jitter: 0.02,
          concealedSamples: 50,
          totalSamplesReceived: 1_000,
        }),
      ],
    });
    const send = next.snapshot.flows.find((flow) => flow.direction === "send");
    const recv = next.snapshot.flows.find((flow) => flow.direction === "recv");
    expect(send?.measuredBitrateBps).toBe(64_000);
    expect(send?.configuredMaxBitrateBps).toBe(64_000);
    expect(send?.packetLoss).toBeCloseTo(2 / 100);
    expect(send?.packetsLost).toBe(2);
    expect(send?.jitterMs).toBeCloseTo(10);
    expect(send?.rttMs).toBeCloseTo(40);
    expect(recv?.measuredBitrateBps).toBe(32_000);
    expect(recv?.packetLoss).toBeCloseTo(2 / 100);
    expect(recv?.jitterMs).toBeCloseTo(20);
    expect(recv?.concealedSamples).toBe(50);
    expect(recv?.totalSamplesReceived).toBe(1_000);
    expect(recv?.concealedRatio).toBeCloseTo(0.05);
    expect(recv?.configuredMaxBitrateBps).toBeNull();
  });

  it("treats a decreasing counter as a reset and continues from the new baseline", () => {
    const first = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: new Map(),
      entries: [
        entry({
          id: "out",
          type: "outbound-rtp",
          kind: "audio",
          timestamp: 1_000,
          bytesSent: 5_000,
          packetsSent: 10,
        }),
      ],
    });
    const reset = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: first.next,
      entries: [
        entry({
          id: "out",
          type: "outbound-rtp",
          kind: "audio",
          timestamp: 2_000,
          bytesSent: 100,
          packetsSent: 1,
        }),
      ],
    });
    expect(diffCounter(5_000, 100)).toEqual({ delta: null, reset: true });
    expect(reset.snapshot.flows[0]?.measuredBitrateBps).toBeNull();
    expect(reset.snapshot.flows[0]?.packetsLost).toBeNull();

    const after = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: reset.next,
      entries: [
        entry({
          id: "out",
          type: "outbound-rtp",
          kind: "audio",
          timestamp: 3_000,
          bytesSent: 1_100,
          packetsSent: 4,
        }),
      ],
    });
    expect(after.snapshot.flows[0]?.measuredBitrateBps).toBe(8_000);
  });

  it("starts a new baseline when the stat id changes", () => {
    const first = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: new Map(),
      entries: [
        entry({
          id: "out-a",
          type: "outbound-rtp",
          kind: "audio",
          timestamp: 1_000,
          bytesSent: 8_000,
        }),
      ],
    });
    const replaced = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: first.next,
      entries: [
        entry({
          id: "out-b",
          type: "outbound-rtp",
          kind: "audio",
          timestamp: 2_000,
          bytesSent: 16_000,
        }),
      ],
    });
    expect(replaced.snapshot.flows[0]?.measuredBitrateBps).toBeNull();
    const settled = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: replaced.next,
      entries: [
        entry({
          id: "out-b",
          type: "outbound-rtp",
          kind: "audio",
          timestamp: 3_000,
          bytesSent: 32_000,
        }),
      ],
    });
    expect(settled.snapshot.flows[0]?.measuredBitrateBps).toBe(128_000);
    expect(settled.next.has("out-a")).toBe(false);
  });

  it("names the encoder of a sent video and whether it is in hardware", () => {
    const report = (
      encoderImplementation: string,
      powerEfficientEncoder?: boolean,
    ) =>
      reduceConnection({
        role: "voice",
        caps,
        videoSources: {},
        previous: new Map(),
        entries: statsEntriesFromReport([
          {
            id: "out",
            type: "outbound-rtp",
            kind: "video",
            timestamp: 1_000,
            encoderImplementation,
            powerEfficientEncoder,
          },
        ]),
      }).snapshot.flows[0];
    expect(
      report("SimulcastEncoderAdapter (libvpx, libvpx)", false),
    ).toMatchObject({
      encoder: "SimulcastEncoderAdapter (libvpx, libvpx)",
      encoderHardware: false,
    });
    expect(report("OpenH264")).toMatchObject({
      encoder: "OpenH264",
      encoderHardware: null,
    });
  });

  it("keeps missing browser fields unknown instead of zero", () => {
    const seeded = reduceConnection({
      role: "voice",
      caps,
      videoSources: { cam: "camera" },
      previous: new Map(),
      entries: [
        entry({
          id: "in",
          type: "inbound-rtp",
          kind: "audio",
          timestamp: 1_000,
          bytesReceived: 0,
          packetsReceived: 100,
        }),
        entry({
          id: "cam-out",
          type: "outbound-rtp",
          kind: "video",
          trackIdentifier: "cam",
          timestamp: 1_000,
          bytesSent: 0,
          framesDecoded: 0,
        }),
      ],
    });
    const reduced = reduceConnection({
      role: "voice",
      caps,
      videoSources: { cam: "camera" },
      previous: seeded.next,
      entries: [
        entry({
          id: "in",
          type: "inbound-rtp",
          kind: "audio",
          timestamp: 2_000,
          bytesReceived: 4_000,
          packetsReceived: 150,
        }),
        entry({
          id: "cam-out",
          type: "outbound-rtp",
          kind: "video",
          trackIdentifier: "cam",
          timestamp: 2_000,
          bytesSent: 100_000,
          framesDecoded: 30,
        }),
        entry({
          id: "pair",
          type: "candidate-pair",
          selected: true,
          state: "succeeded",
          localCandidateId: "local",
          remoteCandidateId: "remote",
        }),
        entry({ id: "local", type: "local-candidate", candidateType: "host" }),
      ],
    });
    const recv = reduced.snapshot.flows.find(
      (flow) => flow.direction === "recv",
    );
    expect(recv?.measuredBitrateBps).toBe(32_000);
    expect(recv?.packetLoss).toBeNull();
    expect(recv?.packetsLost).toBeNull();
    expect(recv?.jitterMs).toBeNull();
    expect(recv?.concealedSamples).toBeNull();
    expect(recv?.totalSamplesReceived).toBeNull();
    expect(recv?.concealedRatio).toBeNull();
    const video = reduced.snapshot.flows.find((flow) => flow.kind === "video");
    expect(video?.source).toBe("camera");
    expect(video?.width).toBeNull();
    expect(video?.height).toBeNull();
    expect(video?.fps).toBe(30);
    expect(video?.qualityLimitationReason).toBeNull();
    expect(video?.configuredMaxBitrateBps).toBe(2_500_000);
    expect(video?.configuredMaxFps).toBe(30);
    expect(reduced.snapshot.transport.path).toBeNull();
    expect(reduced.snapshot.transport.availableOutgoingBps).toBeNull();
    expect(reduced.snapshot.transport.availableIncomingBps).toBeNull();
    expect(reduced.snapshot.transport.rttMs).toBeNull();
  });

  it("labels direct and TURN paths only when both candidates are known", () => {
    const turn = reduceConnection({
      role: "watch",
      caps,
      videoSources: {},
      previous: new Map(),
      entries: [
        entry({
          id: "pair",
          type: "candidate-pair",
          selected: true,
          state: "succeeded",
          localCandidateId: "local",
          remoteCandidateId: "remote",
          currentRoundTripTime: 0.08,
          availableOutgoingBitrate: 1_200_000,
        }),
        entry({ id: "local", type: "local-candidate", candidateType: "relay" }),
        entry({
          id: "remote",
          type: "remote-candidate",
          candidateType: "host",
        }),
        entry({
          id: "vin",
          type: "inbound-rtp",
          kind: "video",
          timestamp: 5_000,
          frameWidth: 1280,
          frameHeight: 720,
          framesPerSecond: 24,
        }),
      ],
    });
    expect(turn.snapshot.transport.path).toBe("turn");
    expect(turn.snapshot.transport.rttMs).toBeCloseTo(80);
    expect(turn.snapshot.transport.availableOutgoingBps).toBe(1_200_000);
    expect(turn.snapshot.transport.availableIncomingBps).toBeNull();
    const inbound = turn.snapshot.flows[0];
    expect(inbound?.source).toBe("watch");
    expect(inbound?.width).toBe(1280);
    expect(inbound?.height).toBe(720);
    expect(inbound?.fps).toBe(24);
    expect(inbound?.measuredBitrateBps).toBeNull();

    const direct = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: new Map(),
      entries: [
        entry({
          id: "transport",
          type: "transport",
          selectedCandidatePairId: "pair",
        }),
        entry({
          id: "pair",
          type: "candidate-pair",
          state: "succeeded",
          localCandidateId: "local",
          remoteCandidateId: "remote",
        }),
        entry({ id: "local", type: "local-candidate", candidateType: "srflx" }),
        entry({
          id: "remote",
          type: "remote-candidate",
          candidateType: "host",
        }),
      ],
    });
    expect(direct.snapshot.transport.path).toBe("direct");
  });

  it("does not copy addresses, candidates, or SDP out of getStats", () => {
    const report = new Map<string, Record<string, unknown>>([
      [
        "local",
        {
          id: "local",
          type: "local-candidate",
          candidateType: "host",
          address: "203.0.113.9",
          ip: "203.0.113.9",
          port: 9,
          candidate: "candidate:1 1 UDP 1 203.0.113.9 9 typ host",
          url: "stun:203.0.113.9:3478",
          usernameFragment: "secretfrag",
          relatedAddress: "198.51.100.4",
          sdp: "v=0",
        },
      ],
    ]);
    const entries = statsEntriesFromReport(report);
    const json = JSON.stringify(entries);
    expect(entries[0]?.candidateType).toBe("host");
    expect(json).not.toContain("203.0.113.9");
    expect(json).not.toContain("198.51.100.4");
    expect(json).not.toContain("candidate:");
    expect(json).not.toContain("secretfrag");
    expect(json).not.toContain("v=0");
    expect(sanitizeDetail("failed 203.0.113.9 candidate:abc")).not.toContain(
      "203.0.113",
    );
    expect(
      sanitizeDetail("v=0\r\na=candidate:1 1 UDP 1 203.0.113.9 9 typ host"),
    ).toBe("redacted");
    expect(sanitizeDetail("Bearer session.token")).toBe("unbekannt");
  });

  it("keeps a 36-character track id linked through mediaSourceId", () => {
    const track = "a1111111-b222-c333-d444-e55555555555";
    const report = new Map<string, Record<string, unknown>>([
      [
        "out-cam",
        {
          id: "out-cam",
          type: "outbound-rtp",
          kind: "video",
          mediaSourceId: track,
          timestamp: 2_000,
          bytesSent: 80_000,
        },
      ],
      [
        track,
        {
          id: track,
          type: "media-source",
          kind: "video",
          trackIdentifier: track,
          timestamp: 2_000,
        },
      ],
    ]);
    const entries = statsEntriesFromReport(report);
    const outbound = entries.find((item) => item.id === "out-cam");
    const source = entries.find((item) => item.id === track);
    expect(outbound?.mediaSourceId).toBe(track);
    expect(source?.trackIdentifier).toBe(track);
    const reduced = reduceConnection({
      role: "voice",
      caps,
      videoSources: { [track]: "camera" },
      previous: new Map(),
      entries,
    });
    expect(
      reduced.snapshot.flows.find((flow) => flow.kind === "video")?.source,
    ).toBe("camera");
  });

  it("keeps libwebrtc's codec ids, which carry the fmtp line", () => {
    // RTCCodecStatsIDFromTransportAndCodecParameters: C, direction,
    // transport, payload type, then the codec's fmtp parameters.
    const av1 = "COT01_45_level-idx=5;profile=0;tier=0";
    const opus = "CIT01_111_minptime=10;useinbandfec=1";
    const report = new Map<string, Record<string, unknown>>([
      [av1, { id: av1, type: "codec", mimeType: "video/AV1" }],
      [opus, { id: opus, type: "codec", mimeType: "audio/opus" }],
      [
        "OT01V1",
        {
          id: "OT01V1",
          type: "outbound-rtp",
          kind: "video",
          codecId: av1,
          timestamp: 2_000,
          bytesSent: 80_000,
        },
      ],
      [
        "IT01A2",
        {
          id: "IT01A2",
          type: "inbound-rtp",
          kind: "audio",
          codecId: opus,
          timestamp: 2_000,
          bytesReceived: 8_000,
        },
      ],
    ]);
    const { flows } = reduceConnection({
      role: "voice",
      caps,
      videoSources: {},
      previous: new Map(),
      entries: statsEntriesFromReport(report),
    }).snapshot;
    expect(flows.map((flow) => [flow.direction, flow.codec])).toEqual([
      ["send", "AV1"],
      ["recv", "opus"],
    ]);
  });

  it("exports context without secrets and keeps history bounded", () => {
    // Chromium's reduced user agent carries a dotted version like an address.
    vi.stubGlobal("navigator", {
      userAgent: CHROME_UA,
      platform: "Linux x86_64",
      language: "de-DE",
    });
    useMediaSettings.getState().patch({
      audioInputId: "secret-device-id-xyz",
      quality: "high",
    });
    noteDiagnosticEvent({
      kind: "sdp-error",
      connection: "voice",
      detail: "v=0\r\no=- 1 IN IP4 203.0.113.8\r\n",
      at: 1_700_000_000_000,
    });
    noteDiagnosticEvent({
      kind: "recovery",
      connection: "voice",
      detail: "connected",
      at: 1_700_000_001_000,
    });
    noteDiagnosticEvent({
      kind: "ice-error",
      connection: "watch",
      detail: "disconnected at 198.51.100.8",
      at: 1_700_000_002_000,
    });
    expect(useVoiceDiagnostics.getState().events[0]?.detail).toBe("redacted");
    expect(
      useVoiceDiagnostics
        .getState()
        .events.some((event) => event.kind === "recovery"),
    ).toBe(true);
    expect(
      useVoiceDiagnostics
        .getState()
        .events.some((event) => event.detail.includes("198.51.100")),
    ).toBe(false);
    for (let index = 0; index < DIAGNOSTIC_LIMITS.samples + 12; index += 1) {
      applyStatsReport(
        "voice",
        [
          entry({
            id: "out",
            type: "outbound-rtp",
            kind: "audio",
            timestamp: index * 1_000,
            bytesSent: index * 1_000,
          }),
        ],
        {
          streaming: false,
          caps,
          videoSources: {},
          now: 1_700_000_010_000 + index,
        },
      );
    }
    for (let index = 0; index < DIAGNOSTIC_LIMITS.events; index += 1) {
      noteDiagnosticEvent({
        kind: index % 2 === 0 ? "stream-start" : "stream-stop",
        connection: "voice",
        detail: "camera",
        streaming: index % 2 === 0,
        at: 1_700_000_100_000 + index,
      });
    }
    noteDiagnosticEvent({
      kind: "sdp-error",
      connection: "voice",
      detail:
        "v=0\r\nc=IN IP4 203.0.113.8\r\na=candidate:9 1 UDP 1 203.0.113.8 9 typ host",
      at: 1_700_000_200_000,
    });
    noteDiagnosticEvent({
      kind: "ice-error",
      connection: "voice",
      detail: "disconnected at 198.51.100.8",
      at: 1_700_000_200_001,
    });
    const state = useVoiceDiagnostics.getState();
    expect(state.samples).toHaveLength(DIAGNOSTIC_LIMITS.samples);
    expect(state.events).toHaveLength(DIAGNOSTIC_LIMITS.events);
    expect(state.phases.length).toBeLessThanOrEqual(DIAGNOSTIC_LIMITS.phases);
    expect(state.events.at(-2)?.detail).toBe("redacted");
    expect(state.events.at(-1)?.detail).not.toContain("198.51.100");

    const exported = buildDiagnosticExport(
      new Date("2026-09-22T08:00:00.000Z"),
    );
    const json = JSON.stringify(exported);
    expect(exported.appVersion).toBe(APP_VERSION);
    expect(exported.appVersion).toBe(packageJson.version);
    expect(exported.exportedAt).toBe("2026-09-22T08:00:00.000Z");
    expect(exported.browser.userAgent).toBe(CHROME_UA);
    expect(exported.settings.audioQuality).toBe("high");
    expect(exported.settings.audioMaxBitrate).toBeNull();
    expect(exported.settings.customAudioInput).toBe(true);
    expect(exported.settings.videoMaxFps).toBe(30);
    expect(json).not.toContain("secret-device-id-xyz");
    expect(json).not.toContain("audioInputId");
    expect(json).not.toContain("203.0.113.8");
    expect(json).not.toContain("198.51.100");
    expect(json).not.toContain("v=0");
    expect(json).not.toContain("candidate:");
    expect(json).not.toMatch(/cookie|bearer|password/i);
    expect(exported.note).toContain("keine bewiesene");
  });

  it("gives feedback the export, without the oldest samples once it is too large", () => {
    expect(feedbackDiagnostics()).toBeNull();
    const sample = (at: string, rooms: number) => ({
      at,
      phase: "voice-only" as const,
      caps: {
        ...caps,
        video: {
          roomCodecs: Array.from({ length: rooms }, () => "video/vp8"),
          encoders: null,
          decodesAv1: null,
        },
      },
      voice: null,
      watch: null,
    });
    const times = (samples: { at: string }[] | undefined) =>
      samples?.map(({ at }) => at);
    useVoiceDiagnostics.setState({ samples: [sample("a", 1), sample("b", 1)] });
    expect(feedbackDiagnostics()).toEqual({
      ...buildDiagnosticExport(),
      exportedAt: expect.any(String),
    });

    useVoiceDiagnostics.setState({
      samples: ["a", "b", "c", "d"].map((at) => sample(at, 8_500)),
    });
    const cut = feedbackDiagnostics();
    expect(times(cut?.samples)).toEqual(["c", "d"]);
    expect(JSON.stringify(cut).length).toBeLessThanOrEqual(
      FEEDBACK_DIAGNOSTICS_MAX_BYTES,
    );
  });

  it("exports the codec decision the latest sample carried", () => {
    expect(buildDiagnosticExport().video).toBeNull();
    const video = {
      roomCodecs: ["video/av1", "video/vp8"],
      encoders: { av1: true, h264: false, vp9Svc: true },
      decodesAv1: true,
      desktopApp: "0.7.0",
    };
    applyStatsReport("voice", [], {
      streaming: false,
      caps: { ...caps, video },
      videoSources: {},
    });
    expect(buildDiagnosticExport().video).toEqual(video);
  });

  it("records voice-only, stream on, and stream off in order", () => {
    attachDiagnostics({
      role: "voice",
      getReport: async () => null,
      streaming: () => false,
    });
    noteDiagnosticEvent({
      kind: "stream-start",
      connection: "voice",
      detail: "screen",
      streaming: true,
      at: 2_000,
    });
    noteDiagnosticEvent({
      kind: "stream-stop",
      connection: "voice",
      detail: "screen",
      streaming: false,
      at: 3_000,
    });
    expect(
      useVoiceDiagnostics.getState().phases.map((phase) => phase.phase),
    ).toEqual(["voice-only", "stream-on", "stream-off"]);
  });

  it("keeps an active camera when a watch sample arrives", () => {
    let streaming = true;
    attachDiagnostics({
      role: "voice",
      streaming: () => streaming,
      getReport: async () => null,
    });
    attachDiagnostics({
      role: "watch",
      streaming: () => false,
      getReport: async () => null,
    });
    const on = applyStatsReport("watch", [], {
      streaming: false,
      caps,
      videoSources: {},
      now: 4_000,
    });
    expect(on.phase).toBe("stream-on");
    expect(
      useVoiceDiagnostics.getState().phases.map((phase) => phase.phase),
    ).toEqual(["stream-on"]);

    streaming = false;
    const off = applyStatsReport("watch", [], {
      streaming: false,
      caps,
      videoSources: {},
      now: 5_000,
    });
    expect(off.phase).toBe("stream-off");
    expect(
      useVoiceDiagnostics.getState().phases.map((phase) => phase.phase),
    ).toEqual(["stream-on", "stream-off"]);
  });

  describe("the figures of a picture (GEL-209)", () => {
    const MIA = "{3f1c8c0e-1111-4222-8333-abcdefabcdef}";
    const OWN = "own-screen";
    const report = (seconds: number) =>
      statsEntriesFromReport([
        { id: "vp9", type: "codec", mimeType: "video/VP9" },
        { id: "src", type: "media-source", trackIdentifier: OWN },
        ...[
          { id: "large", width: 1920, height: 1080, rate: 0 },
          { id: "small", width: 1280, height: 720, rate: 1_000_000 },
          { id: "tiny", width: 640, height: 360, rate: 200_000 },
        ].map(({ id, width, height, rate }) => ({
          id,
          type: "outbound-rtp",
          kind: "video",
          codecId: "vp9",
          mediaSourceId: "src",
          timestamp: seconds * 1_000,
          bytesSent: 50_000 + (seconds * rate) / 8,
          frameWidth: width,
          frameHeight: height,
          framesPerSecond: 30,
        })),
        {
          id: "mia",
          type: "inbound-rtp",
          kind: "video",
          codecId: "vp9",
          trackIdentifier: MIA,
          timestamp: seconds * 1_000,
          bytesReceived: (seconds * 800_000) / 8,
          frameWidth: 640,
          frameHeight: 480,
        },
      ]);
    const pictures = () => useVoiceDiagnostics.getState().pictures;
    const call = () => {
      vi.useFakeTimers();
      const start = Date.now();
      const getReport = vi.fn(async () =>
        report(10 + (Date.now() - start) / 1_000),
      );
      attachDiagnostics({
        role: "voice",
        caps: () => caps,
        videoSources: () => ({ [OWN]: "screen" }),
        getReport,
      });
      return () => getReport.mock.calls.length;
    };

    it("names the largest layer really sent, and each received track", async () => {
      call();
      const release = watchPictures();
      await vi.advanceTimersByTimeAsync(0);
      expect(pictures()[MIA]).toEqual({
        width: 640,
        height: 480,
        fps: null,
        codec: "VP9",
        bitrateBps: null,
      });
      await vi.advanceTimersByTimeAsync(DIAGNOSTIC_LIMITS.picturesMs);
      expect(pictures()).toEqual({
        screen: {
          width: 1280,
          height: 720,
          fps: 30,
          codec: "VP9",
          bitrateBps: 1_200_000,
        },
        [MIA]: {
          width: 640,
          height: 480,
          fps: null,
          codec: "VP9",
          bitrateBps: 800_000,
        },
      });
      release();
    });

    it("reads what holds a picture back (GEL-226)", () => {
      const at = (seconds: number, captured = {}) =>
        statsEntriesFromReport([
          {
            id: "src",
            type: "media-source",
            trackIdentifier: OWN,
            width: 1920,
            height: 1080,
            ...captured,
          },
          ...[
            { id: "large", width: 1920, rate: 0, hardware: true },
            { id: "small", width: 960, rate: 1_000, hardware: false },
          ].map(({ id, width, rate, hardware }) => ({
            id,
            type: "outbound-rtp",
            kind: "video",
            mediaSourceId: "src",
            timestamp: seconds * 1_000,
            bytesSent: 9 + seconds * rate,
            frameWidth: width,
            frameHeight: (width * 9) / 16,
            qualityLimitationReason: "bandwidth",
            powerEfficientEncoder: hardware,
          })),
          // Mia's freezes end and cost packets; Ben's does neither.
          ...[
            { id: "mia", track: MIA, bad: seconds },
            { id: "ben", track: "ben-live", bad: 0 },
          ].map(({ id, track, bad }) => ({
            id,
            type: "inbound-rtp",
            kind: "video",
            trackIdentifier: track,
            timestamp: seconds * 1_000,
            bytesReceived: seconds * 1_000,
            packetsReceived: seconds * 90,
            packetsLost: bad * 10,
            framesDecoded: seconds * 30,
            freezeCount: bad,
          })),
        ]);
      const read = (seconds: number, previous = new Map(), captured = {}) =>
        reduceConnection({
          role: "voice",
          entries: at(seconds, captured),
          previous,
          caps,
          videoSources: { [OWN]: "screen" },
        });
      const { strains } = read(12, read(10).next);
      expect(strains.screen).toEqual({
        limitation: "bandwidth",
        sourcePixels: 1920 * 1080,
        maxFps: 30,
        hardware: false,
        froze: false,
        loss: null,
      });
      expect(strains[MIA]).toMatchObject({ froze: true, loss: 0.1 });
      expect(strains["ben-live"]).toMatchObject({ froze: false, loss: 0 });
      // A window where little moves has fewer frames to send.
      const still = { framesPerSecond: 4 };
      expect(read(12, read(10).next, still).strains.screen?.maxFps).toBe(4);
    });

    it("reads once a second while watched, and the samples keep their pace", async () => {
      const reads = call();
      await vi.advanceTimersByTimeAsync(4_000);
      expect(reads()).toBe(3);
      const releases = [watchPictures(), watchPictures()];
      await vi.advanceTimersByTimeAsync(4_000);
      expect(reads()).toBe(7);
      const { samples } = useVoiceDiagnostics.getState();
      expect(samples).toHaveLength(5);
      expect(samples.at(-1)?.voice?.flows[1]?.measuredBitrateBps).toBe(
        1_000_000,
      );
      for (const release of releases) release();
      await vi.advanceTimersByTimeAsync(4_000);
      expect(reads()).toBe(9);
    });

    it("forgets them with the call and leaves the track's id out of the export", async () => {
      call();
      await vi.advanceTimersByTimeAsync(2_000);
      expect(Object.keys(pictures())).toContain(MIA);
      expect(JSON.stringify(buildDiagnosticExport())).not.toContain("3f1c8c0e");
      detachDiagnostics("voice");
      expect(pictures()).toEqual({});
    });
  });

  it("stops the old interval on leave, rejoin, and logout", async () => {
    vi.useFakeTimers();
    let calls = 0;
    let releaseFirst: (value: StatsEntry[] | null) => void = () => undefined;
    const first = new Promise<StatsEntry[] | null>((resolve) => {
      releaseFirst = resolve;
    });
    attachDiagnostics({
      role: "voice",
      getReport: () => {
        calls += 1;
        return calls === 1 ? first : Promise.resolve([]);
      },
    });
    expect(diagnosticsPolling().voice).toBe(true);
    detachDiagnostics("voice");
    releaseFirst([
      entry({
        id: "out",
        type: "outbound-rtp",
        kind: "audio",
        timestamp: 1,
        bytesSent: 50_000,
      }),
    ]);
    await first;
    await vi.advanceTimersByTimeAsync(0);
    expect(useVoiceDiagnostics.getState().samples).toHaveLength(0);

    calls = 0;
    attachDiagnostics({
      role: "voice",
      getReport: async () => {
        calls += 1;
        return [];
      },
    });
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toBe(1);
    await vi.advanceTimersByTimeAsync(DIAGNOSTIC_LIMITS.intervalMs);
    expect(calls).toBe(2);
    detachDiagnostics("voice");
    attachDiagnostics({
      role: "voice",
      getReport: async () => {
        calls += 1;
        return [];
      },
    });
    await vi.advanceTimersByTimeAsync(DIAGNOSTIC_LIMITS.intervalMs * 4);
    await Promise.resolve();
    expect(diagnosticsPolling().voice).toBe(true);
    const afterRejoin = calls;
    await vi.advanceTimersByTimeAsync(DIAGNOSTIC_LIMITS.intervalMs);
    expect(calls).toBeGreaterThan(afterRejoin);
    expect(calls - afterRejoin).toBe(1);

    useSession.setState({
      status: "authenticated",
      user: {
        id: "u1",
        email: "ada@example.com",
        name: "Ada",
        username: "ada",
        username_chosen: true,
        avatar_url: null,
        created_at: "2026-01-01T00:00:00.000Z",
        locale: "de",
      },
    });
    useSession.setState({ status: "anonymous", user: null });
    expect(diagnosticsPolling().voice).toBe(false);
    expect(diagnosticsPolling().watch).toBe(false);
    expect(useVoiceDiagnostics.getState().samples).toHaveLength(0);
    expect(JSON.stringify(buildDiagnosticExport())).not.toContain(
      "ada@example.com",
    );
    await vi.advanceTimersByTimeAsync(DIAGNOSTIC_LIMITS.intervalMs * 3);
    expect(calls).toBeGreaterThan(0);
    const stopped = calls;
    await vi.advanceTimersByTimeAsync(DIAGNOSTIC_LIMITS.intervalMs * 3);
    expect(calls).toBe(stopped);
  });
});

describe("source-audio diagnostics", () => {
  it("reports actual sender priority without substituting the requested high policy", () => {
    const result = reduceConnection({
      role: "voice",
      previous: new Map(),
      caps: {
        ...caps,
        senderPriorities: {
          voice: { priority: "low", networkPriority: null },
          camera: { priority: "low", networkPriority: "low" },
        },
      },
      videoSources: { camera: "camera" },
      entries: [
        { id: "audio", type: "outbound-rtp", kind: "audio" },
        {
          id: "video",
          type: "outbound-rtp",
          kind: "video",
          trackIdentifier: "camera",
        },
      ],
    });
    expect(
      result.snapshot.flows.map((flow) => [
        flow.senderPriority,
        flow.senderNetworkPriority,
      ]),
    ).toEqual([
      ["low", null],
      ["low", "low"],
    ]);
  });
  it("separates microphone and music send caps and reports received Live audio", () => {
    const result = reduceConnection({
      role: "voice",
      previous: new Map(),
      caps: defaultCaps(),
      videoSources: {},
      audioSources: { "native-capture": "screen-audio" },
      entries: [
        {
          id: "mic",
          type: "outbound-rtp",
          kind: "audio",
          trackIdentifier: "microphone",
          bytesSent: 100,
        },
        {
          id: "music",
          type: "outbound-rtp",
          kind: "audio",
          trackIdentifier: "native-capture",
          bytesSent: 200,
        },
        {
          id: "screen",
          type: "inbound-rtp",
          kind: "audio",
          trackIdentifier: "u-bob:sa-123",
          packetsReceived: 30,
        },
      ],
    });
    expect(result.snapshot.flows.map((flow) => flow.source)).toEqual([
      "voice",
      "screen-audio",
      "screen-audio",
    ]);
    expect(result.snapshot.flows[0]?.configuredMaxBitrateBps).toBeNull();
    expect(result.snapshot.flows[1]?.configuredMaxBitrateBps).toBeNull();
    expect(
      result.snapshot.flows
        .slice(2)
        .every((flow) => flow.configuredMaxBitrateBps === null),
    ).toBe(true);
  });
});

describe("call quality", () => {
  function audioFlow(partial: Partial<FlowStats>): FlowStats {
    return {
      direction: "recv",
      kind: "audio",
      source: "voice",
      codec: "opus",
      measuredBitrateBps: null,
      configuredMaxBitrateBps: null,
      configuredMaxFps: null,
      senderPriority: null,
      senderNetworkPriority: null,
      packetLoss: null,
      packetsLost: null,
      jitterMs: null,
      rttMs: null,
      concealedSamples: null,
      totalSamplesReceived: null,
      concealedRatio: null,
      width: null,
      height: null,
      fps: null,
      qualityLimitationReason: null,
      encoder: null,
      encoderHardware: null,
      ...partial,
    };
  }
  function snapshot(
    rttMs: number | null,
    loss: (number | null)[],
    path: "direct" | "turn" | null = "direct",
  ): ConnectionSnapshot {
    return {
      role: "voice",
      transport: {
        path,
        rttMs,
        availableIncomingBps: null,
        availableOutgoingBps: null,
      },
      flows: [
        ...loss.map((packetLoss) => audioFlow({ packetLoss })),
        // Video loss is no call quality.
        audioFlow({ kind: "video", packetLoss: 0.5 }),
      ],
    };
  }

  it("grades round trip and audio loss, the worse of both deciding", () => {
    const level = (rtt: number | null, loss: number | null) =>
      callQuality(snapshot(rtt, [loss]))?.level;
    expect(level(38, 0)).toBe(4);
    expect(level(149, 0.019)).toBe(4);
    expect(level(150, 0)).toBe(3);
    expect(level(40, 0.02)).toBe(3);
    expect(level(300, 0)).toBe(2);
    expect(level(40, 0.05)).toBe(2);
    expect(level(500, 0)).toBe(1);
    expect(level(40, 0.1)).toBe(1);
    expect(level(400, 0.01)).toBe(2);
    // One known figure is enough; none is no grade.
    expect(level(null, 0)).toBe(4);
    expect(callQuality(snapshot(null, [null]))).toBeNull();
    expect(callQuality(null)).toBeNull();
    // The worst audio flow counts, in either direction.
    expect(callQuality(snapshot(20, [0, 0.06]))?.level).toBe(2);
  });

  it("falls back to the flows' round trip without a transport figure", () => {
    const sample = snapshot(null, [0]);
    sample.flows[0] = audioFlow({ packetLoss: 0, rttMs: 320 });
    expect(callQuality(sample)?.rttMs).toBe(320);
    expect(callQuality(sample)?.level).toBe(2);
  });

  it("says it in words for the tooltip and the diagnostics", () => {
    const good = callQuality(snapshot(38, [0]))!;
    expect(callQualitySummary(good)).toBe(
      "Verbindung: gut · 38 ms · 0 % Verlust",
    );
    expect(callQualityVerdict(good)).toBe(
      "Verbindung gut. Direkt verbunden, kaum Verlust.",
    );
    const lossy = callQuality(snapshot(120, [0.03], "turn"))!;
    expect(callQualityVerdict(lossy)).toBe(
      "Verbindung ordentlich. Über einen Relay-Server verbunden, etwas Verlust (3 %).",
    );
    const slow = callQuality(snapshot(612, [0.12], null))!;
    expect(callQualityVerdict(slow)).toBe(
      "Verbindung schlecht. Hoher Verlust (12 %), hohe Verzögerung (612 ms).",
    );
    expect(callQualitySummary(callQuality(snapshot(90, [null]))!)).toBe(
      "Verbindung: gut · 90 ms",
    );
  });

  it("says it in English, with English numbers", () => {
    useLocale.setState({ locale: "en" });
    try {
      const good = callQuality(snapshot(38, [0]))!;
      expect(callQualitySummary(good)).toBe(
        "Connection: good · 38 ms · 0% loss",
      );
      const lossy = callQuality(snapshot(120, [0.03], "turn"))!;
      expect(callQualityVerdict(lossy)).toBe(
        "Connection fair. Connected through a relay server, some loss (3%).",
      );
      expect(formatRatio(0.0125)).toBe("1.3%");
      expect(formatBps(1_500_000)).toBe("1.5 Mbit/s");
      expect(formatBps(null)).toBe("unknown");
    } finally {
      useLocale.setState({ locale: "de" });
    }
  });
});
