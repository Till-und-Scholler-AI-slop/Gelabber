// Records one voice message (GEL-309):
//
//   idle → opening → recording → stopped → idle
//
// `start` opens the microphone, `stop` ends a recording that stays to be
// sent or dropped (the limit, a call, a lost microphone). `take` hands the
// recording over and `discard` drops it, from any state: either way the
// recorder is idle at once, so a second "Senden" finds nothing to take, and
// what still comes from the recording before reaches nobody.

import { createStore } from "zustand/vanilla";

import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import {
  encodeWaveform,
  setVoice,
  VOICE_MAX_MS,
  waveformOf,
} from "./voiceMessage.ts";

export type Capture = {
  stream: MediaStream;
  /** The loudness right now, 0 to 1. */
  level: () => number;
  /** Lets go of the microphone. */
  release: () => void;
};
/** Opens the microphone. An abort lets go of it, also while it opens; `lost`
 *  says that an open one ended by itself. */
export type OpenCapture = (
  signal: AbortSignal,
  lost: () => void,
) => Promise<Capture>;

export type StopReason = "limit" | "call" | "lost";
export type RecorderState =
  | { phase: "idle" }
  | { phase: "opening" }
  /** `since` on the clock of `performance.now()`. */
  | { phase: "recording"; since: number; level: () => number }
  | { phase: "stopped"; why: StopReason; ms: number };

const IDLE: RecorderState = { phase: "idle" };

/** What the server takes, the widest played first: Firefox writes Ogg,
 *  Chromium WebM, and Safari before 18.4 MP4. */
const TYPES = [
  { record: "audio/ogg;codecs=opus", type: "audio/ogg", extension: "ogg" },
  { record: "audio/webm;codecs=opus", type: "audio/webm", extension: "webm" },
  { record: "audio/mp4", type: "audio/mp4", extension: "m4a" },
] as const;
const BITS_PER_SECOND = 48_000;

function recordingType() {
  return typeof MediaRecorder === "undefined"
    ? undefined
    : TYPES.find(({ record }) => MediaRecorder.isTypeSupported(record));
}

/** Whether this browser can record a voice message at all. */
export function canRecordVoice(): boolean {
  return (
    typeof navigator.mediaDevices?.getUserMedia === "function" &&
    recordingType() !== undefined
  );
}

/** The finished file with its length and waveform, read from the recording
 *  itself: every browser decodes what it recorded, and a hidden tab, whose
 *  timers and frames slow down, measures nothing while it records. */
async function voiceFile(
  sound: Blob,
  extension: string,
  recordedMs: number,
): Promise<File> {
  if (sound.size === 0) throw new Error("empty recording");
  let ms = recordedMs;
  let samples = new Float32Array();
  try {
    const decoded = await new OfflineAudioContext(1, 1, 16_000).decodeAudioData(
      await sound.arrayBuffer(),
    );
    ms = decoded.duration * 1000;
    samples = decoded.getChannelData(0);
  } catch {
    // What was said still goes out, with a flat waveform.
  }
  const file = new File(
    [sound],
    `${translate(chat, "voiceMessage.fileName")}.${extension}`,
    { type: sound.type },
  );
  setVoice(file, {
    duration_ms: Math.min(VOICE_MAX_MS, Math.max(1, Math.round(ms))),
    waveform: encodeWaveform(waveformOf(samples)),
  });
  return file;
}

/** A recording that runs, or ended and waits. */
type Tape = {
  since: number;
  /** Ends it and lets go of the microphone; again does nothing. */
  end: () => void;
  ms: () => number;
  file: () => Promise<File>;
};

function roll(capture: Capture, lost: () => void): Tape {
  const type = recordingType()!;
  // In one piece, without a time slice: Chromium then writes the length and
  // an index into the WebM, which players need to seek.
  const recorder = new MediaRecorder(capture.stream, {
    mimeType: type.record,
    audioBitsPerSecond: BITS_PER_SECOND,
  });
  const since = performance.now();
  let ended: number | null = null;
  const chunks: Blob[] = [];
  recorder.ondataavailable = (event) => chunks.push(event.data);
  recorder.onerror = lost;
  const sound = new Promise<Blob>((resolve) => {
    recorder.onstop = () => resolve(new Blob(chunks, { type: type.type }));
  });
  recorder.start();
  const ms = () => Math.min(VOICE_MAX_MS, (ended ?? performance.now()) - since);
  return {
    since,
    end: () => {
      if (ended !== null) return;
      ended = performance.now();
      if (recorder.state !== "inactive") recorder.stop();
      capture.release();
    },
    ms,
    file: async () => voiceFile(await sound, type.extension, ms()),
  };
}

const openMicrophone: OpenCapture = async (signal, lost) => {
  const { openCapture } = await import("../voice/voiceCapture.ts");
  signal.throwIfAborted();
  return openCapture(signal, lost);
};

export type VoiceRecorder = ReturnType<typeof createVoiceRecorder>;

export function createVoiceRecorder(
  onError: (error: unknown) => void,
  open: OpenCapture = openMicrophone,
) {
  const store = createStore<RecorderState>(() => IDLE);
  const set = (state: RecorderState) => store.setState(state, true);
  let opening: AbortController | null = null;
  let tape: Tape | null = null;
  let limit: ReturnType<typeof setTimeout> | undefined;

  const stop = (why: StopReason) => {
    if (store.getState().phase !== "recording" || !tape) return;
    clearTimeout(limit);
    tape.end();
    set({ phase: "stopped", why, ms: tape.ms() });
  };

  const discard = () => {
    clearTimeout(limit);
    opening?.abort();
    opening = null;
    tape?.end();
    tape = null;
    set(IDLE);
  };

  const start = async () => {
    if (store.getState().phase !== "idle") return;
    const mine = new AbortController();
    opening = mine;
    set({ phase: "opening" });
    let capture: Capture | undefined;
    let rolling: Tape;
    try {
      const lost = () => {
        if (tape === rolling) stop("lost");
      };
      capture = await open(mine.signal, lost);
      if (mine.signal.aborted) {
        capture.release();
        return;
      }
      rolling = roll(capture, lost);
    } catch (error) {
      capture?.release();
      if (mine.signal.aborted) return;
      discard();
      onError(error);
      return;
    }
    opening = null;
    tape = rolling;
    limit = setTimeout(() => stop("limit"), VOICE_MAX_MS);
    set({
      phase: "recording",
      since: rolling.since,
      level: capture.level,
    });
  };

  return {
    subscribe: store.subscribe,
    getState: store.getState,
    start,
    stop,
    discard,
    /** Ends the recording and hands it over, once; null without one. */
    take: (): Promise<File> | null => {
      const taken = tape;
      if (!taken) return null;
      const file = taken.file;
      discard();
      return file();
    },
  };
}
