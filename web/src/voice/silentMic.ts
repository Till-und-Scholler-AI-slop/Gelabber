// An open microphone that delivers nothing (the wrong device, a headset's
// mute switch): after 8 seconds of it, counted on the clock, the call bar
// says so until a signal comes, and then briefly that it sends again. A
// new silent stretch brings the notice back. It reads the capture before
// Gelabber's own noise filter and input gate, so a closed gate is no
// silence here. What the browser does to a capture comes before it: echo
// cancellation and automatic gain as configured, and in the mode
// "Browserfilter" its noise suppression.

import { create } from "zustand";

/** The product rule (GEL-169, GEL-515): this long without a signal while
 * the microphone is open, whoever else speaks, and the notice comes. */
export const SILENT_MIC_MS = 8_000;
/** How long "Mikrofon sendet wieder" shows once a signal ended the
 * notice. */
export const SILENT_MIC_BACK_MS = 4_000;
/** RMS share of full scale below which a capture carries no signal:
 * -80 dBFS. A device that is switched off delivers zeros, at most its
 * converter's last bit or an echo canceller's comfort noise (-90 dBFS and
 * below); a microphone in a quiet room is expected above it. Not measured
 * on real devices: how far a browser's noise suppression ("Browserfilter")
 * or a headset's own gate push a quiet room down. */
export const SILENT_MIC_LEVEL = 1e-4;
/** Two samples further apart than this say nothing about the time between
 * them: a hidden tab is not polled, and its time is not counted. */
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
  /** The microphone is meant to send: unmuted and captured. */
  open: boolean;
  /** Push-to-talk holds it closed right now (its key is up): the count
   * waits, as it does for the time the key holds it open. */
  held: boolean;
};

/** What the detector says after a sample: `silent` while the microphone
 * is known to send nothing (the mark on the call bar's microphone),
 * `notice` while the bar also says so in words (not after "Hinweis
 * schließen"), `back` for a few seconds after a signal ended it. */
export type SilentMicState = {
  silent: boolean;
  notice: boolean;
  back: boolean;
};

const QUIET: SilentMicState = { silent: false, notice: false, back: false };

/** Whether the notice shows, sample by sample. All time comes in with the
 * samples. */
export function createSilentMicDetector() {
  let device: string | null = null;
  let quietMs = 0;
  /** The last silent sample that counted, to measure the next one from. */
  let last: number | null = null;
  let raised = false;
  /** "Hinweis schließen" for this silent stretch: the words stay away
   * until a signal comes or the device changes. */
  let dismissed = false;
  /** Until when "Mikrofon sendet wieder" shows. */
  let backUntil: number | null = null;

  function state(now: number): SilentMicState {
    if (raised) return { silent: true, notice: !dismissed, back: false };
    if (backUntil !== null && now < backUntil)
      return { silent: false, notice: false, back: true };
    backUntil = null;
    return QUIET;
  }

  function start(next: string | null) {
    // Another device chosen while the notice shows: it stays until that
    // one delivers a signal, unless it was put away.
    raised = raised && !dismissed;
    device = next;
    quietMs = 0;
    last = null;
    dismissed = false;
    backUntil = null;
  }

  return {
    note(sample: SilentMicSample): SilentMicState {
      if (sample.device !== null && sample.device !== device)
        start(sample.device);
      if (!sample.open) {
        // Muted: nothing to say, and the count starts over.
        quietMs = 0;
        last = null;
        raised = false;
        dismissed = false;
        backUntil = null;
        return QUIET;
      }
      if (sample.level === null || sample.held) {
        last = null;
        return state(sample.now);
      }
      if (sample.level >= SILENT_MIC_LEVEL) {
        quietMs = 0;
        last = null;
        if (raised) {
          // It sends again: said briefly, and a new silent stretch may
          // bring the notice back.
          raised = false;
          dismissed = false;
          backUntil = sample.now + SILENT_MIC_BACK_MS;
        }
        return state(sample.now);
      }
      if (raised) return state(sample.now);
      if (last !== null)
        quietMs += Math.min(Math.max(sample.now - last, 0), MAX_STEP_MS);
      last = sample.now;
      if (quietMs >= SILENT_MIC_MS) {
        raised = true;
        backUntil = null;
      }
      return state(sample.now);
    },
    /** "Hinweis schließen": the words go until a signal comes or the
     * device changes; the mark on the microphone stays until a signal. */
    dismiss(): void {
      if (raised) dismissed = true;
    },
    /** A new call starts from nothing. */
    reset(): void {
      raised = false;
      start(null);
    },
  };
}

/** The joined call's microphone (speaking.ts feeds it while a call runs):
 * `silent` it sends no sound, `dismissed` the notice of it was put away,
 * `back` it sends again after the notice (said for a few seconds). */
export const useSilentMic = create<{
  silent: boolean;
  dismissed: boolean;
  back: boolean;
}>(() => ({ silent: false, dismissed: false, back: false }));

const detector = createSilentMicDetector();

function publish({ silent, notice, back }: SilentMicState): void {
  const dismissed = silent && !notice;
  const current = useSilentMic.getState();
  if (
    current.silent !== silent ||
    current.dismissed !== dismissed ||
    current.back !== back
  )
    useSilentMic.setState({ silent, dismissed, back });
}

export function noteSilentMic(sample: SilentMicSample): void {
  publish(detector.note(sample));
}

export function dismissSilentMic(): void {
  detector.dismiss();
  const { silent } = useSilentMic.getState();
  if (silent) useSilentMic.setState({ dismissed: true });
}

export function resetSilentMic(): void {
  detector.reset();
  publish(QUIET);
}

/** The microphone test: the same rule on the test's own capture. */
export function createSilentTestDetector() {
  const inner = createSilentMicDetector();
  return (level: number, now: number): boolean =>
    inner.note({
      now,
      level,
      device: "test",
      open: true,
      held: false,
    }).silent;
}

/** Speech is far below full scale: this much louder fills a level meter. */
export const METER_GAIN = 3.5;

/** What a level meter shows, 0 to 100, for a capture's RMS share of full
 * scale. */
export const meterPercent = (rms: number): number =>
  Math.min(100, Math.round(rms * (100 * METER_GAIN)));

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
