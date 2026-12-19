import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { VOICE_MAX_MS, voiceOf } from "./voiceMessage.ts";
import { createVoiceRecorder, type Capture } from "./voiceRecorder.ts";

/** Writes one chunk, when it is stopped, as browsers do without a slice. */
class FakeMediaRecorder {
  static isTypeSupported = (type: string) => type.startsWith("audio/webm");
  state: RecordingState = "inactive";
  ondataavailable: ((event: { data: Blob }) => void) | null = null;
  onstop: (() => void) | null = null;
  start() {
    this.state = "recording";
  }
  stop() {
    this.state = "inactive";
    this.ondataavailable?.({ data: new Blob(["sound"]) });
    this.onstop?.();
  }
}

/** What the browser reads back: three seconds, loud at the end. */
class FakeOfflineAudioContext {
  decodeAudioData = async () => ({
    duration: 3,
    getChannelData: () => new Float32Array(300).fill(0.5, 200),
  });
}

/** A microphone that opens when the test says so. */
function microphone() {
  const release = vi.fn();
  const opened = Promise.withResolvers<Capture>();
  let lost = () => {};
  return {
    release,
    open: (_signal: AbortSignal, onLost: () => void) => {
      lost = onLost;
      return opened.promise;
    },
    allow: () =>
      opened.resolve({ stream: {} as MediaStream, level: () => 0, release }),
    refuse: (error: unknown) => opened.reject(error),
    unplug: () => lost(),
  };
}

function recorderOn(mic: ReturnType<typeof microphone>) {
  const onError = vi.fn();
  return { recorder: createVoiceRecorder(onError, mic.open), onError };
}

async function recording() {
  const mic = microphone();
  const { recorder } = recorderOn(mic);
  const started = recorder.start();
  mic.allow();
  await started;
  expect(recorder.getState().phase).toBe("recording");
  return { mic, recorder };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
  vi.stubGlobal("MediaRecorder", FakeMediaRecorder);
  vi.stubGlobal("OfflineAudioContext", FakeOfflineAudioContext);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("the voice message recorder (GEL-309)", () => {
  it("hands over one file with its length and waveform", async () => {
    const { mic, recorder } = await recording();
    const taken = recorder.take();
    // "Senden" twice is one message.
    expect(recorder.take()).toBeNull();
    expect(recorder.getState().phase).toBe("idle");
    expect(mic.release).toHaveBeenCalledOnce();
    const file = (await taken)!;
    expect(file.name).toBe("Sprachnachricht.webm");
    expect(file.type).toBe("audio/webm");
    const { duration_ms, waveform } = voiceOf(file)!;
    expect(duration_ms).toBe(3_000);
    const bytes = atob(waveform);
    expect(bytes).toHaveLength(100);
    expect([bytes.charCodeAt(0), bytes.charCodeAt(99)]).toEqual([0, 255]);
  });

  it("still sends what it cannot read back, with the time it ran", async () => {
    vi.stubGlobal("OfflineAudioContext", undefined);
    const { recorder } = await recording();
    vi.advanceTimersByTime(7_000);
    expect(voiceOf((await recorder.take())!)?.duration_ms).toBe(7_000);
  });

  it("stops at ten minutes and waits to be sent or dropped", async () => {
    const { mic, recorder } = await recording();
    vi.advanceTimersByTime(VOICE_MAX_MS);
    expect(recorder.getState()).toEqual({
      phase: "stopped",
      why: "limit",
      ms: VOICE_MAX_MS,
    });
    expect(mic.release).toHaveBeenCalledOnce();
    expect(await recorder.take()).toBeInstanceOf(File);
  });

  it("keeps what was said when the microphone is unplugged", async () => {
    const { mic, recorder } = await recording();
    mic.unplug();
    expect(recorder.getState()).toMatchObject({
      phase: "stopped",
      why: "lost",
    });
    expect(await recorder.take()).toBeInstanceOf(File);
  });

  it("releases a microphone that opens after the recording was dropped", async () => {
    const mic = microphone();
    const { recorder, onError } = recorderOn(mic);
    const started = recorder.start();
    recorder.discard();
    mic.allow();
    await started;
    expect(mic.release).toHaveBeenCalledOnce();
    expect(recorder.getState().phase).toBe("idle");
    expect(onError).not.toHaveBeenCalled();
  });

  it("says why the microphone did not open, and can try again", async () => {
    const mic = microphone();
    const { recorder, onError } = recorderOn(mic);
    const started = recorder.start();
    const refused = new DOMException("no", "NotAllowedError");
    mic.refuse(refused);
    await started;
    expect(onError).toHaveBeenCalledExactlyOnceWith(refused);
    expect(recorder.getState().phase).toBe("idle");
  });
});
