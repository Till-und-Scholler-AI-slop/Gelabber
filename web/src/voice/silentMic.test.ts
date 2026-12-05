import { describe, expect, it } from "vitest";

import {
  SILENT_MIC_BACK_MS,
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
 * 120 ms for `ms` and returns whether the last one showed the notice;
 * `state` is what it said in full. */
function setup() {
  const detector = createSilentMicDetector();
  let now = 1_000;
  const sample: SilentMicSample = {
    now,
    level: 0,
    device: "headset",
    open: true,
    held: false,
  };
  let state = { silent: false, notice: false, back: false };
  function run(ms: number, patch: Partial<SilentMicSample> = {}): boolean {
    Object.assign(sample, patch);
    for (let passed = 0; passed < ms; passed += STEP) {
      now += STEP;
      state = detector.note({ ...sample, now });
    }
    return state.notice;
  }
  return { detector, run, state: () => state };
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

  // GEL-515 (F4): the notice may come again in the same call, after a
  // new silent stretch of its own.
  it("goes with the first signal and comes back after a new silent stretch", () => {
    const { run } = setup();
    expect(run(SILENT_MIC_MS + STEP)).toBe(true);
    expect(run(STEP, { level: SIGNAL })).toBe(false);
    expect(run(SILENT_MIC_MS - STEP, { level: 0 })).toBe(false);
    expect(run(2 * STEP)).toBe(true);
  });

  // GEL-515 (F4): "Mikrofon sendet wieder" for a few seconds.
  it("says briefly that the microphone sends again", () => {
    const { run, state } = setup();
    run(SILENT_MIC_MS + STEP);
    expect(state().back).toBe(false);
    run(STEP, { level: SIGNAL });
    expect(state()).toEqual({ silent: false, notice: false, back: true });
    run(SILENT_MIC_BACK_MS - 2 * STEP);
    expect(state().back).toBe(true);
    run(2 * STEP);
    expect(state().back).toBe(false);
  });

  it("counts a new silent stretch while it says the microphone sends again", () => {
    const { run, state } = setup();
    run(SILENT_MIC_MS + STEP);
    run(STEP, { level: SIGNAL });
    expect(run(STEP, { level: 0 })).toBe(false);
    expect(state().back).toBe(true);
    expect(run(SILENT_MIC_MS - 2 * STEP)).toBe(false);
    expect(state().back).toBe(false);
    expect(run(2 * STEP)).toBe(true);
  });

  it("says nothing of sending again without a notice before", () => {
    const { run, state } = setup();
    run(SILENT_MIC_MS - STEP);
    run(STEP, { level: SIGNAL });
    expect(state().back).toBe(false);
  });

  it("drops the confirmation when muted", () => {
    const { run, state } = setup();
    run(SILENT_MIC_MS + STEP);
    run(STEP, { level: SIGNAL });
    run(STEP, { open: false });
    run(STEP, { open: true });
    expect(state().back).toBe(false);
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

  // Design review F4: another device is no proof that it works.
  it("stays when another device is chosen, until that one sends", () => {
    const { run } = setup();
    expect(run(SILENT_MIC_MS + STEP)).toBe(true);
    expect(run(STEP, { device: "webcam" })).toBe(true);
    expect(run(3 * SILENT_MIC_MS)).toBe(true);
    expect(run(STEP, { level: SIGNAL })).toBe(false);
    // Then that one falls silent too: after its own 8 s.
    expect(run(SILENT_MIC_MS - STEP, { level: 0 })).toBe(false);
    expect(run(2 * STEP)).toBe(true);
  });

  it("counts from the last signal: a quiet room is no silence", () => {
    const { run } = setup();
    for (let i = 0; i < 4; i++) {
      expect(run(SILENT_MIC_MS - 2 * STEP, { level: 0 })).toBe(false);
      // Room noise at -70 dBFS, far below speech.
      expect(run(STEP, { level: 3e-4 })).toBe(false);
    }
  });

  it("says nothing while muted, and starts over after", () => {
    const { run } = setup();
    expect(run(3 * SILENT_MIC_MS, { open: false })).toBe(false);
    expect(run(SILENT_MIC_MS - STEP, { open: true })).toBe(false);
    expect(run(2 * STEP)).toBe(true);
    // Muting takes the notice away; the microphone is still dead after.
    expect(run(STEP, { open: false })).toBe(false);
    expect(run(SILENT_MIC_MS - STEP, { open: true })).toBe(false);
    expect(run(2 * STEP)).toBe(true);
  });

  // Design review F6: push-to-talk counts the time its key holds the
  // microphone open, across presses.
  it("counts with push-to-talk while the key is held, and waits between", () => {
    const { run } = setup();
    expect(run(3 * SILENT_MIC_MS, { held: true })).toBe(false);
    expect(run(SILENT_MIC_MS / 2, { held: false })).toBe(false);
    expect(run(3 * SILENT_MIC_MS, { held: true })).toBe(false);
    expect(run(SILENT_MIC_MS / 2 - STEP, { held: false })).toBe(false);
    expect(run(2 * STEP)).toBe(true);
    // Let go, it stays: nothing came yet.
    expect(run(SILENT_MIC_MS, { held: true })).toBe(true);
  });

  it("does not count time nobody measured", () => {
    const { detector } = setup();
    const at = (now: number, level: number | null) =>
      detector.note({
        now,
        level,
        device: "d",
        open: true,
        held: false,
      }).notice;
    at(0, 0);
    // A hidden tab: the next sample comes a minute later.
    expect(at(60_000, 0)).toBe(false);
    // A level that cannot be read is no silence either.
    for (let now = 60_000; now < 80_000; now += STEP)
      expect(at(now, null)).toBe(false);
  });

  it("stays away once dismissed, until the device changes or a signal comes", () => {
    const { detector, run, state } = setup();
    expect(run(SILENT_MIC_MS + STEP)).toBe(true);
    detector.dismiss();
    expect(run(2 * SILENT_MIC_MS)).toBe(false);
    // Design review F3: the microphone stays marked until a signal comes.
    expect(state()).toEqual({ silent: true, notice: false, back: false });
    // Another device starts over; the words come after its own 8 s.
    expect(run(SILENT_MIC_MS - STEP, { device: "webcam" })).toBe(false);
    expect(state().silent).toBe(false);
    expect(run(2 * STEP)).toBe(true);
    expect(run(STEP, { level: SIGNAL })).toBe(false);
    expect(state().silent).toBe(false);
    // Put away, then a signal: the next silent stretch says it again.
    expect(run(SILENT_MIC_MS + STEP, { level: 0 })).toBe(true);
    detector.dismiss();
    expect(run(STEP)).toBe(false);
    expect(run(STEP, { level: SIGNAL })).toBe(false);
    expect(state().back).toBe(true);
    expect(run(SILENT_MIC_MS + STEP, { level: 0 })).toBe(true);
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
