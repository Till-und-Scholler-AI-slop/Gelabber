// Volume and local mute per participant, on top of the output volume, and
// whether their camera is hidden here (GEL-180).
// Persisted per browser and per own account, like a preference of that
// account; only users away from the default (100 %, not muted, camera shown)
// are stored. Affects only what this client plays and shows: nobody else
// hears, sees or is told a difference.

import { create } from "zustand";
import { clampPlaybackVolume, MAX_PLAYBACK_VOLUME } from "./settings.ts";

const STORAGE_PREFIX = "gelabber.user-volumes:";
/** A slider drag writes once it rests, not on every step. */
const SAVE_DELAY_MS = 400;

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

function sanitize(saved: unknown): UserVolumes {
  if (!saved || typeof saved !== "object") return {};
  const users: UserVolumes = {};
  for (const [id, value] of Object.entries(saved)) {
    if (!id || !value || typeof value !== "object") continue;
    const entry = value as Record<keyof UserVolume, unknown>;
    const level = kept({
      volume: typeof entry.volume === "number" ? entry.volume : 1,
      muted: entry.muted === true,
      cameraHidden: entry.cameraHidden === true || undefined,
    });
    if (level) users[id] = level;
  }
  return users;
}

/** Whose levels the store holds: the signed-in account, or nobody. */
let owner: string | null = null;
let pending: { owner: string; users: UserVolumes } | null = null;
let saveTimer: ReturnType<typeof setTimeout> | null = null;

function load(account: string | null): UserVolumes {
  if (!account) return {};
  try {
    return sanitize(
      JSON.parse(localStorage.getItem(STORAGE_PREFIX + account) ?? "null"),
    );
  } catch {
    return {};
  }
}

/** Writes a change still waiting for its delay. */
export function flushUserVolumes(): void {
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = null;
  const write = pending;
  pending = null;
  if (!write) return;
  try {
    const key = STORAGE_PREFIX + write.owner;
    if (Object.keys(write.users).length === 0) localStorage.removeItem(key);
    else localStorage.setItem(key, JSON.stringify(write.users));
  } catch {
    // Keep the controls usable when storage is disabled.
  }
}

function scheduleSave(users: UserVolumes): void {
  // Signed out, levels last for the page only.
  if (!owner) return;
  pending = { owner, users };
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = setTimeout(flushUserVolumes, SAVE_DELAY_MS);
}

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
    scheduleSave(users);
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

/**
 * Switches to the levels of the account that now owns the tab (null:
 * nobody). Called from `releaseUserScope` on every identity change, like
 * the drafts and themes, so this module needs no session import.
 */
export function bindUserVolumeAccount(account: string | null): void {
  if (account === owner) return;
  flushUserVolumes();
  owner = account;
  useUserVolumes.setState({ users: load(account) });
}

/**
 * Another tab of this browser saved levels (null key: storage cleared).
 * Takes them over, so this tab's next change does not write back an old
 * map; a change of our own still waiting to be saved wins instead.
 */
export function syncUserVolumesFromStorage(key: string | null): void {
  if (!owner || pending) return;
  if (key !== null && key !== STORAGE_PREFIX + owner) return;
  useUserVolumes.setState({ users: load(owner) });
}

// A drag the page is closed in the middle of still lands.
if (typeof window !== "undefined" && window.addEventListener) {
  window.addEventListener("pagehide", flushUserVolumes);
  window.addEventListener("storage", (event) =>
    syncUserVolumesFromStorage(event.key),
  );
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") flushUserVolumes();
  });
}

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
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = null;
  pending = null;
  owner = null;
  useUserVolumes.setState({ users: {} });
}
