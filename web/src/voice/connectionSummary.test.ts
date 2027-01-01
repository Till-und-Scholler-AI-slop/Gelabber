import { describe, expect, it } from "vitest";

import {
  connectionVerdict,
  directionTotal,
  flowGroups,
  lossTone,
} from "./connectionSummary.ts";
import type {
  CallQuality,
  ConnectionSnapshot,
  FlowStats,
} from "./diagnostics.ts";
import { fakeFlow } from "./diagnostics.testing.ts";

function snapshot(
  flows: FlowStats[],
  rttMs: number | null = 20,
  role: "voice" | "watch" = "voice",
): ConnectionSnapshot {
  return {
    role,
    transport: {
      path: "direct",
      rttMs,
      availableIncomingBps: null,
      availableOutgoingBps: null,
    },
    flows,
  };
}

describe("the verdict on the connection", () => {
  const quality = (
    level: CallQuality["level"],
    loss: number | null,
    rttMs: number | null = 40,
  ): CallQuality => ({ level, loss, rttMs, path: "direct" });

  it("is good down to three bars", () => {
    expect(connectionVerdict(quality(4, 0))).toBe("good");
    expect(connectionVerdict(quality(3, 0.03))).toBe("good");
  });

  it("names the loss before the delay", () => {
    expect(connectionVerdict(quality(2, 0.06, 400))).toBe("loss");
    expect(connectionVerdict(quality(1, 0, 612))).toBe("delay");
    expect(connectionVerdict(quality(1, null, 612))).toBe("delay");
  });

  it("claims nothing before the first figures", () => {
    expect(connectionVerdict(null)).toBe("measuring");
  });

  it("colours a loss where the call bar drops to two and one bar", () => {
    expect(lossTone(0.03)).toBe("good");
    expect(lossTone(0.05)).toBe("weak");
    expect(lossTone(0.1)).toBe("bad");
  });
});

describe("flow groups", () => {
  it("puts everyone's voice in one row with the worst loss", () => {
    const groups = flowGroups(
      snapshot([
        fakeFlow({ measuredBitrateBps: 40_000, packetLoss: 0.01, jitterMs: 2 }),
        fakeFlow({ measuredBitrateBps: 30_000, packetLoss: 0.03, jitterMs: 9 }),
        fakeFlow({ measuredBitrateBps: null, packetLoss: null }),
        fakeFlow({ direction: "send", measuredBitrateBps: 38_000 }),
      ]),
      "voice",
    );
    expect(groups.map((group) => [group.direction, group.name])).toEqual([
      ["send", "Sprache"],
      ["recv", "Sprache"],
    ]);
    const received = groups[1]!;
    expect(received.count).toBe(3);
    expect(received.bitrateBps).toBe(70_000);
    expect(received.loss).toBe(0.03);
    expect(received.jitterMs).toBe(9);
    expect(received.codec).toBe("opus");
  });

  it("draws a camera's layers as one row with its largest picture", () => {
    const [camera] = flowGroups(
      snapshot([
        fakeFlow({
          direction: "send",
          kind: "video",
          source: "camera",
          codec: "VP8",
          measuredBitrateBps: 150_000,
          width: 320,
          height: 180,
        }),
        fakeFlow({
          direction: "send",
          kind: "video",
          source: "camera",
          codec: "VP8",
          measuredBitrateBps: 2_000_000,
          width: 1280,
          height: 720,
          fps: 30,
          qualityLimitationReason: "bandwidth",
        }),
      ]),
      "voice",
    );
    expect(camera).toMatchObject({
      name: "Kamera",
      count: 2,
      bitrateBps: 2_150_000,
      width: 1280,
      height: 720,
      fps: 30,
      limitedBy: "bandwidth",
    });
  });

  it("names received video, Watch media and mixed codecs plainly", () => {
    const voice = flowGroups(
      snapshot([
        fakeFlow({ kind: "video", codec: "AV1" }),
        fakeFlow({ kind: "video", codec: "VP9" }),
      ]),
      "voice",
    );
    expect(voice).toHaveLength(1);
    expect(voice[0]).toMatchObject({ name: "Video", codec: null, count: 2 });
    const watch = flowGroups(
      snapshot(
        [
          fakeFlow({ kind: "video", source: "watch" }),
          fakeFlow({ kind: "audio", source: "watch" }),
        ],
        20,
        "watch",
      ),
      "watch",
    );
    expect(watch.map((group) => group.name)).toEqual(["Live-Ton", "Live"]);
    expect(flowGroups(null, "voice")).toEqual([]);
  });

  it("adds up what goes out and comes in over both connections", () => {
    const voice = snapshot([
      fakeFlow({ direction: "send", measuredBitrateBps: 38_000 }),
      fakeFlow({ measuredBitrateBps: 40_000 }),
    ]);
    const watch = snapshot(
      [fakeFlow({ kind: "video", measuredBitrateBps: 8_000_000 })],
      20,
      "watch",
    );
    expect(directionTotal([voice, watch], "send")).toBe(38_000);
    expect(directionTotal([voice, watch], "recv")).toBe(8_040_000);
    expect(directionTotal([null], "recv")).toBeNull();
  });
});
