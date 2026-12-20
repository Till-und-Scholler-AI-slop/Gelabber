// Volume and mute of each person's Live, on top of "Live-Ton" (GEL-215),
// and how far all Lives are lowered right now while someone speaks
// (liveDucking.ts). Kept like the per-person volumes (userVolume.ts), and
// apart from them: a person's voice and their Live are set on their own.

import { create } from "zustand";

import { accountLevels } from "./accountLevels.ts";
import { clampPlaybackVolume, MAX_PLAYBACK_VOLUME } from "./settings.ts";

/** A single Live goes up to 200 %. */
export const MAX_LIVE_VOLUME = 2;

export type LiveVolume = { volume: number; muted: boolean };
const DEFAULT_LIVE_VOLUME: LiveVolume = { volume: 1, muted: false };

type LiveVolumes = Record<string, LiveVolume>;

type LiveVolumeState = {
  /** By the Live's owner; absent is 100 % and not muted. */
  lives: LiveVolumes;
  /** What every Live plays at on top: 1, or less while someone speaks. */
  ducking: number;
  setVolume: (owner: string, volume: number) => void;
  setMuted: (owner: string, muted: boolean) => void;
};

/** `level` as it is kept, or null where nothing differs from the default. */
function kept({ volume, muted }: LiveVolume): LiveVolume | null {
  const level = Number.isFinite(volume)
    ? Math.min(MAX_LIVE_VOLUME, Math.max(0, volume))
    : 1;
  return level === 1 && !muted ? null : { volume: level, muted };
}

const storage = accountLevels<LiveVolume>(
  "gelabber.live-volumes:",
  (entry) =>
    kept({
      volume: typeof entry.volume === "number" ? entry.volume : 1,
      muted: entry.muted === true,
    }),
  (lives) => useLiveVolumes.setState({ lives }),
);

export const bindLiveVolumeAccount = storage.bind;
export const flushLiveVolumes = storage.flush;

export const useLiveVolumes = create<LiveVolumeState>((set, get) => {
  const change = (owner: string, next: Partial<LiveVolume>) => {
    const { [owner]: before = DEFAULT_LIVE_VOLUME, ...lives } = get().lives;
    const level = kept({ ...before, ...next });
    if (level) lives[owner] = level;
    storage.save(lives);
    set({ lives });
  };
  return {
    lives: {},
    ducking: 1,
    setVolume: (owner, volume) => change(owner, { volume }),
    setMuted: (owner, muted) => change(owner, { muted }),
  };
});

export function liveVolumeOf(
  owner: string,
  lives: LiveVolumes = useLiveVolumes.getState().lives,
): LiveVolume {
  return lives[owner] ?? DEFAULT_LIVE_VOLUME;
}

/** What a Live plays at unless it is muted: "Live-Ton" times its own
 * volume, up to the 400 % the boost allows. */
export function effectiveLiveVolume(overall: number, live: LiveVolume): number {
  return Math.min(
    MAX_PLAYBACK_VOLUME,
    clampPlaybackVolume(overall) * live.volume,
  );
}

/** Tests: forget every Live's level and the account in memory; storage
 * stays. */
export function resetLiveVolumesForTests(): void {
  storage.forget();
  useLiveVolumes.setState({ lives: {}, ducking: 1 });
}
