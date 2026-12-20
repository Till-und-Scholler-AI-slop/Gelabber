// Volume and local mute per participant, on top of the output volume, and
// whether their camera is hidden here (GEL-180).
// Persisted per browser and per own account, like a preference of that
// account; only users away from the default (100 %, not muted, camera shown)
// are stored. Affects only what this client plays and shows: nobody else
// hears, sees or is told a difference.

import { create } from "zustand";

import { accountLevels } from "./accountLevels.ts";
import { clampPlaybackVolume, MAX_PLAYBACK_VOLUME } from "./settings.ts";

export type UserVolume = {
  volume: number;
  muted: boolean;
  /** Their camera is neither shown nor received; absent while it is. */
  cameraHidden?: true;
};
export const DEFAULT_USER_VOLUME: UserVolume = { volume: 1, muted: false };

type UserVolumes = Record<string, UserVolume>;

type UserVolumeState = {
  users: UserVolumes;
  setVolume: (userId: string, volume: number) => void;
  setMuted: (userId: string, muted: boolean) => void;
  setCameraHidden: (userId: string, hidden: boolean) => void;
  reset: (userId: string) => void;
};

/** `level` as it is kept, or null where nothing differs from the default. */
function kept(level: UserVolume): UserVolume | null {
  const volume = clampPlaybackVolume(level.volume);
  if (volume === 1 && !level.muted && !level.cameraHidden) return null;
  return {
    volume,
    muted: level.muted,
    ...(level.cameraHidden ? { cameraHidden: true } : {}),
  };
}

const storage = accountLevels<UserVolume>(
  "gelabber.user-volumes:",
  (entry) =>
    kept({
      volume: typeof entry.volume === "number" ? entry.volume : 1,
      muted: entry.muted === true,
      cameraHidden: entry.cameraHidden === true || undefined,
    }),
  (users) => useUserVolumes.setState({ users }),
);

/** Called from `releaseUserScope` on every identity change, like the drafts
 * and themes, so this module needs no session import. */
export const bindUserVolumeAccount = storage.bind;
export const flushUserVolumes = storage.flush;
export const syncUserVolumesFromStorage = storage.sync;

function update(
  users: UserVolumes,
  userId: string,
  next: Partial<UserVolume>,
): UserVolumes {
  const level = kept({ ...(users[userId] ?? DEFAULT_USER_VOLUME), ...next });
  const rest = { ...users };
  delete rest[userId];
  return level ? { ...rest, [userId]: level } : rest;
}

export const useUserVolumes = create<UserVolumeState>((set) => {
  const write = (users: UserVolumes) => {
    storage.save(users);
    set({ users });
  };
  return {
    users: {},
    setVolume: (userId, volume) =>
      write(update(useUserVolumes.getState().users, userId, { volume })),
    setMuted: (userId, muted) =>
      write(update(useUserVolumes.getState().users, userId, { muted })),
    setCameraHidden: (userId, hidden) =>
      write(
        update(useUserVolumes.getState().users, userId, {
          cameraHidden: hidden || undefined,
        }),
      ),
    reset: (userId) =>
      write(
        update(useUserVolumes.getState().users, userId, {
          ...DEFAULT_USER_VOLUME,
          cameraHidden: undefined,
        }),
      ),
  };
});

export function userVolumeOf(
  userId: string | null | undefined,
  users: UserVolumes = useUserVolumes.getState().users,
): UserVolume {
  return (userId && users[userId]) || DEFAULT_USER_VOLUME;
}

/** Whose camera this client hides. */
export function hiddenCameras(
  users: UserVolumes = useUserVolumes.getState().users,
): string[] {
  return Object.keys(users).filter((id) => users[id]!.cameraHidden);
}

/**
 * What a participant's voice plays at: the output volume times their own
 * volume, up to the 400 % the boost and the native core allow. Deafen and a
 * local mute silence it; the per-user level comes back with them.
 */
export function effectiveVoiceVolume(input: {
  output: number;
  user: UserVolume;
  deafened: boolean;
}): number {
  if (input.deafened || input.user.muted) return 0;
  return Math.min(
    MAX_PLAYBACK_VOLUME,
    clampPlaybackVolume(input.output) * clampPlaybackVolume(input.user.volume),
  );
}

/** Tests: forget every participant's level and the account in memory;
 * storage stays. */
export function resetUserVolumesForTests(): void {
  storage.forget();
  useUserVolumes.setState({ users: {} });
}
