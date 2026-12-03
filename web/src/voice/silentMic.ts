// An open microphone that delivers nothing (the wrong device, a headset's
// mute switch): after 8 seconds of it the call bar says so, once per call
// and device. It reads the capture before Gelabber's own noise filter and
// input gate, so a closed gate is no silence here. What the browser does
// to a capture comes before it: echo cancellation and automatic gain as
// configured, and in the mode "Browserfilter" its noise suppression.

import { create } from "zustand";

/** The product rule (GEL-169): this long without a signal while it would
 * be missed, and the notice comes. */
export const SILENT_MIC_MS = 8_000;
/** RMS share of full scale below which a capture carries no signal:
 * -80 dBFS. A device that is switched off delivers zeros, at most its
 * converter's last bit or an echo canceller's comfort noise (-90 dBFS and
 * below); a microphone in a quiet room is expected above it. Not measured
 * on real devices: how far a browser's noise suppression ("Browserfilter")
 * or a headset's own gate push a quiet room down. */
export const SILENT_MIC_LEVEL = 1e-4;
/** Two samples further apart than this say nothing about the time between
 * them: a hidden tab is not polled. */
const MAX_STEP_MS = 1_000;

export type SilentMicSample = {
  /** Milliseconds on any clock that only moves forward. */
  now: number;
  /** The capture's level as RMS share of full scale, before Gelabber's
   * filter and gate; null where it cannot be measured right now. */
  level: number | null;
  /** The device the capture comes from; null while there is no capture
   * to ask, which changes nothing. */
  device: string | null;
  /** The microphone is meant to send: unmuted, captured, and not held
   * closed by push-to-talk. */
  open: boolean;
  /** Its silence would be missed: someone else speaks, or nobody else is
   * in the call. */
  missed: boolean;
};

/** Whether the notice shows, sample by sample. All time comes in with the
 * samples. */
export function createSilentMicDetector() {
  let device: string | null = null;
  let quietMs = 0;
  /** The last silent sample that counted, to measure the next one from. */
  let last: number | null = null;
  let raised = false;
  /** The notice came and went on this device: it stays away. */
  let done = false;

  function start(next: string | null) {
    device = next;
    quietMs = 0;
    last = null;
    raised = false;
    done = false;
  }

  return {
    note(sample: SilentMicSample): boolean {
      if (sample.device !== null && sample.device !== device)
        start(sample.device);
      if (!sample.open) {
        // Muted or push-to-talk: nothing to say, and the count starts over.
        quietMs = 0;
        last = null;
        raised = false;
        return false;
      }
      if (sample.level === null) {
        last = null;
        return raised;
      }
      if (sample.level >= SILENT_MIC_LEVEL) {
        quietMs = 0;
        last = null;
        if (raised) {
          raised = false;
          done = true;
        }
        return false;
      }
      if (done || raised) return raised;
      if (!sample.missed) {
        // Nobody speaks: the count waits.
        last = null;
        return false;
      }
      if (last !== null)
        quietMs += Math.min(Math.max(sample.now - last, 0), MAX_STEP_MS);
      last = sample.now;
      raised = quietMs >= SILENT_MIC_MS;
      return raised;
    },
    /** "Hinweis schließen": gone for this call and device. */
    dismiss(): void {
      if (!raised) return;
      raised = false;
      done = true;
    },
    /** A new call starts from nothing. */
    reset(): void {
      start(null);
    },
  };
}

/** Whether the joined call's microphone sends no sound (speaking.ts feeds
 * it while a call runs). */
export const useSilentMic = create<{ silent: boolean }>(() => ({
  silent: false,
}));

const detector = createSilentMicDetector();

function publish(silent: boolean): void {
  if (useSilentMic.getState().silent !== silent)
    useSilentMic.setState({ silent });
}

export function noteSilentMic(sample: SilentMicSample): void {
  publish(detector.note(sample));
}

export function dismissSilentMic(): void {
  detector.dismiss();
  publish(false);
}

export function resetSilentMic(): void {
  detector.reset();
  publish(false);
}

/** The microphone test: the same rule on the test's own capture, where
 * nobody else has to speak. */
export function createSilentTestDetector() {
  const inner = createSilentMicDetector();
  return (level: number, now: number): boolean =>
    inner.note({ now, level, device: "test", open: true, missed: true });
}

/** RMS of `samples` around their mean: a converter's constant offset is no
 * signal. */
export function signalLevel(samples: Float32Array): number {
  if (samples.length === 0) return 0;
  let sum = 0;
  let squares = 0;
  for (const sample of samples) {
    sum += sample;
    squares += sample * sample;
  }
  const mean = sum / samples.length;
  return Math.sqrt(Math.max(0, squares / samples.length - mean * mean));
}
