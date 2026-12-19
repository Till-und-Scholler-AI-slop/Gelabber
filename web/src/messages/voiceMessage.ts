// Voice messages (GEL-309): what the sender's client says of one, its words,
// and which of the files not sent yet are one, by the very File as
// altText.ts.

import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { fileNameOf } from "./fileName.ts";
import type { Attachment, Voice } from "./types.ts";

/** Recordings stop at ten minutes; the server refuses a longer one. */
export const VOICE_MAX_MS = 10 * 60 * 1000;
/** Samples of a waveform, one byte each. */
const WAVEFORM_SAMPLES = 100;
/** A recording quieter than this share of full scale stays small instead of
 *  being drawn as loud as any other. */
const QUIET = 0.02;

const voices = new WeakMap<File, Voice>();

export function voiceOf(file: File): Voice | undefined {
  return voices.get(file);
}

export function setVoice(file: File, voice: Voice): void {
  voices.set(file, voice);
}

/** "0:42", "10:00": whole seconds as a clock. */
export function clock(seconds: number): string {
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** The length of a voice message: rounded, at least a second, as the
 *  server's push says it (`voice_message` in backend/api/src/i18n/push.rs). */
export function voiceLength(ms: number): string {
  return clock(Math.max(1, Math.round(ms / 1000)));
}

/** "Sprachnachricht (0:42)". */
export function voiceExcerpt(ms: number): string {
  return translate(chat, "voiceMessage.excerpt", { length: voiceLength(ms) });
}

/** What a list of files calls this one. */
export function attachmentLabel(
  attachment: Pick<Attachment, "filename" | "voice">,
): string {
  return attachment.voice
    ? voiceExcerpt(attachment.voice.duration_ms)
    : attachment.filename;
}

/** `attachmentLabel` of a file not sent yet. */
export function fileLabel(file: File): string {
  const voice = voiceOf(file);
  return voice ? voiceExcerpt(voice.duration_ms) : fileNameOf(file);
}

/** The loudness of a recording in equal parts, each against the loudest. */
export function waveformOf(samples: Float32Array): Uint8Array {
  const parts = Array.from({ length: WAVEFORM_SAMPLES }, (_, part) => {
    const from = Math.floor((part * samples.length) / WAVEFORM_SAMPLES);
    const to = Math.floor(((part + 1) * samples.length) / WAVEFORM_SAMPLES);
    let squares = 0;
    for (let i = from; i < to; i++) squares += samples[i]! ** 2;
    return Math.sqrt(squares / Math.max(1, to - from));
  });
  const loudest = Math.max(QUIET, ...parts);
  return Uint8Array.from(parts, (rms) => Math.round((rms / loudest) * 255));
}

export function encodeWaveform(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes));
}

/** Each part's loudness, 0 to 1. */
export function decodeWaveform(waveform: string): number[] {
  return Array.from(atob(waveform), (char) => char.charCodeAt(0) / 255);
}
