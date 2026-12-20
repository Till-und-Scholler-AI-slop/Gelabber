// Playback choices kept in this browser per own account: how loud each
// person is (userVolume.ts) and each person's Live (liveVolume.ts). Only
// entries away from the default are stored.

/** A slider drag writes once it rests, not on every step. */
const SAVE_DELAY_MS = 400;

export type AccountLevels<Level> = {
  /** Writes `levels` for the account once changes rest. */
  save: (levels: Record<string, Level>) => void;
  /** Writes a change still waiting for its delay. */
  flush: () => void;
  /** Switches to the levels of the account that now owns the tab (null:
   * nobody). */
  bind: (account: string | null) => void;
  /** Another tab of this browser saved levels (null key: storage cleared).
   * Takes them over, so this tab's next change does not write back an old
   * map; a change of our own still waiting to be saved wins instead. */
  sync: (key: string | null) => void;
  /** Tests: forgets the account and a waiting change; storage stays. */
  forget: () => void;
};

/**
 * `read` makes a stored entry a level, or null where nothing differs from
 * the default; `show` puts levels read from storage into the store.
 */
export function accountLevels<Level>(
  prefix: string,
  read: (entry: Record<string, unknown>) => Level | null,
  show: (levels: Record<string, Level>) => void,
): AccountLevels<Level> {
  /** Whose levels the store holds: the signed-in account, or nobody. */
  let owner: string | null = null;
  let pending: { owner: string; levels: Record<string, Level> } | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;

  const load = (account: string | null): Record<string, Level> => {
    const levels: Record<string, Level> = {};
    if (!account) return levels;
    try {
      const saved: unknown = JSON.parse(
        localStorage.getItem(prefix + account) ?? "null",
      );
      if (!saved || typeof saved !== "object") return levels;
      for (const [id, entry] of Object.entries(saved)) {
        if (!id || !entry || typeof entry !== "object") continue;
        const level = read(entry as Record<string, unknown>);
        if (level) levels[id] = level;
      }
    } catch {
      // No storage, or no JSON in it: everyone at the default.
    }
    return levels;
  };

  const flush = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
    const write = pending;
    pending = null;
    if (!write) return;
    try {
      const key = prefix + write.owner;
      if (Object.keys(write.levels).length === 0) localStorage.removeItem(key);
      else localStorage.setItem(key, JSON.stringify(write.levels));
    } catch {
      // Keep the controls usable when storage is disabled.
    }
  };

  const sync = (key: string | null) => {
    if (!owner || pending) return;
    if (key !== null && key !== prefix + owner) return;
    show(load(owner));
  };

  // A drag the page is closed in the middle of still lands.
  if (typeof window !== "undefined" && window.addEventListener) {
    window.addEventListener("pagehide", flush);
    window.addEventListener("storage", (event) => sync(event.key));
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") flush();
    });
  }

  return {
    save: (levels) => {
      // Signed out, levels last for the page only.
      if (!owner) return;
      pending = { owner, levels };
      if (timer !== null) clearTimeout(timer);
      timer = setTimeout(flush, SAVE_DELAY_MS);
    },
    flush,
    bind: (account) => {
      if (account === owner) return;
      flush();
      owner = account;
      show(load(account));
    },
    sync,
    forget: () => {
      if (timer !== null) clearTimeout(timer);
      timer = null;
      pending = null;
      owner = null;
    },
  };
}
