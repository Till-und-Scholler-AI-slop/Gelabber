import { describe, expect, it } from "vitest";

import {
  SILENT_MIC_LEVEL,
  SILENT_MIC_MS,
  createSilentMicDetector,
  createSilentTestDetector,
  signalLevel,
  type SilentMicSample,
} from "./silentMic.ts";

const STEP = 120;
const SIGNAL = SILENT_MIC_LEVEL * 10;

/** A detector on a clock the test moves: `run` feeds one sample every
 * 120 ms for `ms` and returns what the last one said. */
function setup() {
  const detector = createSilentMicDetector();
  let now = 1_000;
  const sample: SilentMicSample = {
    now,
    level: 0,
    device: "headset",
    open: true,
    missed: true,
  };
  function run(ms: number, patch: Partial<SilentMicSample> = {}): boolean {
    Object.assign(sample, patch);
    let raised = false;
    for (let passed = 0; passed < ms; passed += STEP) {
      now += STEP;
      raised = detector.note({ ...sample, now });
    }
    return raised;
  }
  return { detector, run };
}

describe("the silent microphone's notice", () => {
  it("comes after 8 seconds without a signal, not before", () => {
    const { run } = setup();
    // The product rule itself, not the constant.
    expect(run(8_000 - STEP)).toBe(false);
    expect(run(2 * STEP)).toBe(true);
  });

  it("takes a converter's last bit (-90 dBFS) for no signal", () => {
    const { run } = setup();
    expect(run(SILENT_MIC_MS + STEP, { level: 3e-5 })).toBe(true);
  });

  it("goes with the first signal and stays away for the call", () => {
    const { run } = setup();
    expect(run(SILENT_MIC_MS + STEP)).toBe(true);
    expect(run(STEP, { level: SIGNAL })).toBe(false);
    expect(run(3 * SILENT_MIC_MS, { level: 0 })).toBe(false);
  });

  it("comes again on another device", () => {
    const { run } = setup();
    run(SILENT_MIC_MS + STEP);
    run(STEP, { level: SIGNAL });
    expect(run(SILENT_MIC_MS - STEP, { level: 0, device: "webcam" })).toBe(
      false,
    );
    expect(run(2 * STEP)).toBe(true);
  });

  it("keeps away after a capture that could not be asked for its device", () => {
    const { run } = setup();
    run(SILENT_MIC_MS + STEP);
    run(STEP, { level: SIGNAL });
    run(STEP, { level: null, device: null, open: false });
    expect(
      run(2 * SILENT_MIC_MS, { level: 0, device: "headset", open: true }),
    ).toBe(false);
  });

  it("counts from the last signal: a quiet room is no silence", () => {
    const { run } = setup();
    for (let i = 0; i < 4; i++) {
      expect(run(SILENT_MIC_MS - 2 * STEP, { level: 0 })).toBe(false);
      // Room noise at -70 dBFS, far below speech.
      expect(run(STEP, { level: 3e-4 })).toBe(false);
    }
  });

  it("counts only while someone else speaks or nobody else is there", () => {
    const { run } = setup();
    expect(run(SILENT_MIC_MS / 2)).toBe(false);
    // Others are there and nobody speaks: the count waits, however long.
    expect(run(10 * SILENT_MIC_MS, { missed: false })).toBe(false);
    expect(run(SILENT_MIC_MS / 2 - 2 * STEP, { missed: true })).toBe(false);
    expect(run(4 * STEP)).toBe(true);
  });

  it("says nothing while muted or on push-to-talk, and starts over after", () => {
    const { run } = setup();
    expect(run(3 * SILENT_MIC_MS, { open: false })).toBe(false);
    expect(run(SILENT_MIC_MS - STEP, { open: true })).toBe(false);
    expect(run(2 * STEP)).toBe(true);
    // Muting takes the notice away; the microphone is still dead after.
    expect(run(STEP, { open: false })).toBe(false);
    expect(run(SILENT_MIC_MS - STEP, { open: true })).toBe(false);
    expect(run(2 * STEP)).toBe(true);
  });

  it("does not count time nobody measured", () => {
    const { detector } = setup();
    const at = (now: number, level: number | null) =>
      detector.note({ now, level, device: "d", open: true, missed: true });
    at(0, 0);
    // A hidden tab: the next sample comes a minute later.
    expect(at(60_000, 0)).toBe(false);
    // A level that cannot be read is no silence either.
    for (let now = 60_000; now < 80_000; now += STEP)
      expect(at(now, null)).toBe(false);
  });

  it("stays away once dismissed, until the device changes", () => {
    const { detector, run } = setup();
    expect(run(SILENT_MIC_MS + STEP)).toBe(true);
    detector.dismiss();
    expect(run(2 * SILENT_MIC_MS)).toBe(false);
    expect(run(SILENT_MIC_MS + STEP, { device: "webcam" })).toBe(true);
  });

  it("starts from nothing in the next call", () => {
    const { detector, run } = setup();
    run(SILENT_MIC_MS + STEP);
    run(STEP, { level: SIGNAL });
    detector.reset();
    expect(run(SILENT_MIC_MS + STEP, { level: 0 })).toBe(true);
  });
});

describe("the microphone test's silence", () => {
  it("is said after 8 seconds and taken back with a signal", () => {
    const silent = createSilentTestDetector();
    let now = 0;
    let said = false;
    for (; now < 8_000; now += 80) said = silent(0, now);
    expect(said).toBe(false);
    expect(silent(0, (now += 80))).toBe(true);
    expect(silent(SIGNAL, now + 80)).toBe(false);
  });
});

describe("signalLevel", () => {
  it("is the RMS of a signal", () => {
    const samples = Float32Array.from({ length: 1024 }, (_, i) =>
      i % 2 ? 0.01 : -0.01,
    );
    expect(signalLevel(samples)).toBeCloseTo(0.01, 6);
  });

  it("ignores a constant offset, which a muted converter may deliver", () => {
    expect(signalLevel(new Float32Array(1024).fill(0.02))).toBeLessThan(
      SILENT_MIC_LEVEL,
    );
    expect(signalLevel(new Float32Array(1024))).toBe(0);
  });
});
