import { describe, expect, it } from "vitest";

import {
  decodeWaveform,
  encodeWaveform,
  voiceLength,
  waveformOf,
} from "./voiceMessage.ts";

describe("voice messages (GEL-309)", () => {
  it.each([
    [1, "0:01"],
    [41_500, "0:42"],
    [60_000, "1:00"],
    [600_000, "10:00"],
  ])("says %i ms as %s", (ms, length) => {
    expect(voiceLength(ms)).toBe(length);
  });

  it("draws each part against the loudest", () => {
    const samples = new Float32Array(1_000).fill(0.1, 0, 500).fill(0.4, 500);
    const levels = decodeWaveform(encodeWaveform(waveformOf(samples)));
    expect(levels).toHaveLength(100);
    expect(levels[0]).toBeCloseTo(0.25, 2);
    expect(levels[99]).toBe(1);
  });

  it("keeps a near silence small", () => {
    const samples = new Float32Array(1_000).fill(0.002);
    expect(Math.max(...waveformOf(samples))).toBeLessThan(30);
    expect(waveformOf(new Float32Array())).toEqual(new Uint8Array(100));
  });
});
