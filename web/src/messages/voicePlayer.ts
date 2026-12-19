// Plays voice messages (GEL-309), one at a time. The sound belongs to the
// page and not to its row, so it goes on while the row is scrolled out of
// the list; leaving the conversation or the account stops it
// (`stopVoicePlayback`).

import { create } from "zustand";

import { reloadMedia } from "../components/mediaReload.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { attachmentUrl } from "./api.ts";

type VoicePlayerState = {
  /** The attachment that plays. */
  playing: string | null;
  /** Where each started one stands, in milliseconds. */
  positions: Readonly<Record<string, number>>;
  /** The browser could not play it after all. */
  failed: Readonly<Record<string, true>>;
};

const STOPPED: VoicePlayerState = { playing: null, positions: {}, failed: {} };

export const useVoicePlayer = create<VoicePlayerState>(() => STOPPED);

let loaded: { id: string; audio: HTMLAudioElement } | null = null;

function place(id: string, ms: number): void {
  useVoicePlayer.setState(({ positions }) => ({
    positions: { ...positions, [id]: ms },
  }));
}

/** `id` does not play (any more). */
function silent(id: string): void {
  if (useVoicePlayer.getState().playing === id)
    useVoicePlayer.setState({ playing: null });
}

function unload(): void {
  const audio = loaded?.audio;
  loaded = null;
  if (!audio) return;
  audio.pause();
  audio.removeAttribute("src");
  audio.load();
}

function load(id: string): HTMLAudioElement {
  unload();
  const audio = new Audio();
  loaded = { id, audio };
  let lastReload = -Infinity;
  const on = (type: keyof HTMLMediaElementEventMap, listener: () => void) =>
    audio.addEventListener(type, () => {
      if (loaded?.audio === audio) listener();
    });
  on("timeupdate", () => place(id, audio.currentTime * 1000));
  // Also by the system's media keys.
  on("pause", () => {
    if (audio.paused) silent(id);
  });
  on("play", () => useVoicePlayer.setState({ playing: id }));
  on("ended", () => {
    audio.currentTime = 0;
    place(id, 0);
  });
  on("error", () => {
    const now = Date.now();
    if (reloadMedia(audio, lastReload, now)) {
      lastReload = now;
      return;
    }
    unload();
    silent(id);
    useVoicePlayer.setState(({ failed }) => ({
      failed: { ...failed, [id]: true },
    }));
  });
  audio.src = attachmentUrl(id);
  audio.currentTime = (useVoicePlayer.getState().positions[id] ?? 0) / 1000;
  return audio;
}

/** Leads the sound to the output device of the calls, where the browser lets
 *  a page choose one. Undefined where it goes there already: a wait would
 *  cost Safari the click that allows to play. */
function route(audio: HTMLAudioElement): Promise<void> | undefined {
  const { audioOutputId } = useMediaSettings.getState();
  if (!("setSinkId" in audio) || audio.sinkId === audioOutputId) return;
  // Unplugged or refused: it plays where it is.
  return audio.setSinkId(audioOutputId).catch(() => {});
}
useMediaSettings.subscribe(() => {
  if (loaded) void route(loaded.audio);
});

export async function playVoice(id: string): Promise<void> {
  pauseVoice();
  const audio = loaded?.id === id ? loaded.audio : load(id);
  useVoicePlayer.setState({ playing: id });
  const routed = route(audio);
  if (routed) await routed;
  if (loaded?.audio !== audio || useVoicePlayer.getState().playing !== id)
    return;
  // Refused by the autoplay rules: it stays paused.
  await audio.play().catch(() => {
    if (audio.paused) silent(id);
  });
}

export function pauseVoice(): void {
  const { playing } = useVoicePlayer.getState();
  if (playing === null) return;
  silent(playing);
  loaded?.audio.pause();
}

/** Moves to `ms`; what plays goes on from there. */
export function seekVoice(id: string, ms: number): void {
  if (loaded?.id === id) loaded.audio.currentTime = ms / 1000;
  place(id, ms);
}

/** The conversation or the account was left. */
export function stopVoicePlayback(): void {
  unload();
  useVoicePlayer.setState(STOPPED, true);
}
