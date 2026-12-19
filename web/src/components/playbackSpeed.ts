// How fast videos play: one choice for all of them, remembered per browser
// (GEL-128).

import { create } from "zustand";

export const PLAYBACK_SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2] as const;
export type PlaybackSpeed = (typeof PLAYBACK_SPEEDS)[number];

const KEY = "gelabber.video.speed";

export function isPlaybackSpeed(rate: number): rate is PlaybackSpeed {
  return (PLAYBACK_SPEEDS as readonly number[]).includes(rate);
}

function load(): PlaybackSpeed {
  try {
    const rate = Number(localStorage.getItem(KEY));
    return isPlaybackSpeed(rate) ? rate : 1;
  } catch {
    return 1;
  }
}

export const usePlaybackSpeed = create<PlaybackSpeed>(load);

/** Both rates: `load()` goes back to the default one (mediaReload.ts). */
export function playAt(player: HTMLMediaElement, speed: PlaybackSpeed): void {
  player.defaultPlaybackRate = speed;
  player.playbackRate = speed;
}

export function setPlaybackSpeed(speed: PlaybackSpeed): void {
  if (usePlaybackSpeed.getState() === speed) return;
  usePlaybackSpeed.setState(speed, true);
  try {
    localStorage.setItem(KEY, String(speed));
  } catch {
    /* Storage can be blocked; the choice still holds for this tab. */
  }
}
