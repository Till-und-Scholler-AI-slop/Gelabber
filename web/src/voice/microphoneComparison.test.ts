import { afterEach, expect, it, vi } from "vitest";
import { createMicrophoneComparison } from "./microphoneComparison.ts";
import { DEFAULT_MEDIA_SETTINGS } from "./settings.ts";
import { SILENT_MIC_LEVEL } from "./silentMic.ts";

afterEach(() => vi.unstubAllGlobals());

it("ignores an old recorder error after another recording starts or the test closes", async () => {
  const recorders: Recorder[] = [];
  class Recorder {
    state = "inactive";
    onerror: (() => void) | null = null;
    ondataavailable = null;
    onstop = null;
    static isTypeSupported() {
      return true;
    }
    constructor() {
      recorders.push(this);
    }
    start() {
      this.state = "recording";
    }
    stop() {
      this.state = "inactive";
    }
  }
  const track = {
    readyState: "live",
    stop: vi.fn(),
    addEventListener() {},
    removeEventListener() {},
    getSettings: () => ({ sampleRate: 48_000, channelCount: 1 }),
  };
  const raw = { getAudioTracks: () => [track], getTracks: () => [track] };
  vi.stubGlobal("navigator", {
    mediaDevices: { getUserMedia: async () => raw },
  });
  vi.stubGlobal("MediaRecorder", Recorder);
  vi.stubGlobal("requestAnimationFrame", () => 1);
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  vi.stubGlobal(
    "AudioContext",
    class {
      state = "running";
      resume = async () => {};
      close = async () => {};
      createMediaStreamSource() {
        return { connect() {}, disconnect() {} };
      }
      createAnalyser() {
        return { fftSize: 1024, disconnect() {} };
      }
    },
  );
  const callbacks = {
    state: vi.fn(),
    levels: vi.fn(),
    clips: vi.fn(),
    recording: vi.fn(),
  };
  const comparison = createMicrophoneComparison(
    { ...DEFAULT_MEDIA_SETTINGS, processingMode: "browser" },
    callbacks,
  );
  await comparison.start();
  comparison.record();
  const old = recorders[0]!;
  comparison.endRecording();
  comparison.record();
  const clipCalls = callbacks.clips.mock.calls.length;
  old.onerror?.();
  expect(recorders.slice(2).map((recorder) => recorder.state)).toEqual([
    "recording",
    "recording",
  ]);
  expect(callbacks.recording.mock.lastCall).toEqual([true]);
  expect(callbacks.clips).toHaveBeenCalledTimes(clipCalls);
  comparison.stop();
  const stateCalls = callbacks.state.mock.calls.length;
  old.onerror?.();
  expect(callbacks.state).toHaveBeenCalledTimes(stateCalls);
});

// GEL-169: the test says when its microphone delivers nothing.
it("reports a microphone without a signal after 8 seconds, until one comes", async () => {
  const track = {
    readyState: "live",
    stop: vi.fn(),
    addEventListener() {},
    removeEventListener() {},
    getSettings: () => ({ sampleRate: 48_000, channelCount: 1 }),
  };
  const raw = { getAudioTracks: () => [track], getTracks: () => [track] };
  vi.stubGlobal("navigator", {
    mediaDevices: { getUserMedia: async () => raw },
  });
  // The page's frames, run by the test at the times it names.
  let frame: ((time: number) => void) | null = null;
  vi.stubGlobal("requestAnimationFrame", (callback: (time: number) => void) => {
    frame = callback;
    return 1;
  });
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  let captured = 0;
  vi.stubGlobal(
    "AudioContext",
    class {
      state = "running";
      resume = async () => {};
      close = async () => {};
      createMediaStreamSource() {
        return { connect() {}, disconnect() {} };
      }
      createAnalyser() {
        return {
          fftSize: 1024,
          disconnect() {},
          getFloatTimeDomainData: (samples: Float32Array) =>
            samples.forEach((_, i) => {
              samples[i] = i % 2 ? captured : -captured;
            }),
        };
      }
    },
  );
  const levels = vi.fn();
  const comparison = createMicrophoneComparison(
    { ...DEFAULT_MEDIA_SETTINGS, processingMode: "browser" },
    { state: vi.fn(), levels, clips: vi.fn(), recording: vi.fn() },
  );
  await comparison.start();
  const silentAt = (time: number) => {
    frame!(time);
    return levels.mock.lastCall![0].silent as boolean;
  };
  let time = 100;
  for (; time < 8_100; time += 100) expect(silentAt(time)).toBe(false);
  expect(silentAt(time + 100)).toBe(true);
  captured = SILENT_MIC_LEVEL * 10;
  expect(silentAt(time + 200)).toBe(false);
  // The bars share the microphone test's scale.
  captured = 0.1;
  frame!(time + 300);
  expect(levels.mock.lastCall![0]).toMatchObject({ before: 35, after: 35 });
  captured = 1;
  frame!(time + 400);
  expect(levels.mock.lastCall![0]).toMatchObject({ before: 100, after: 100 });
  comparison.stop();
});
