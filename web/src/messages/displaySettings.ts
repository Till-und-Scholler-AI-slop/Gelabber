// How the account wants messages shown (GEL-244), on every device: the server
// has the switches (`/api/me/display-settings`), and `ds` says that another
// device changed one. The last answer is kept per account in this browser, so
// that a page that opens does not first show what is switched off.

import { useEffect } from "react";
import { create } from "zustand";

import { api, ApiError } from "../api/client.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { getGateway } from "../ws/client.ts";

export type DisplaySettings = {
  /** GIFs and uploaded animated pictures play on their own. */
  autoplay_gifs: boolean;
  /** The cards under messages with links. */
  link_previews: boolean;
  /** The reactions under messages. */
  reactions: boolean;
};

const ALL_ON: DisplaySettings = {
  autoplay_gifs: true,
  link_previews: true,
  reactions: true,
};

export const DISPLAY_SETTINGS_PREFIX = "gelabber.display-settings:";

type Store = DisplaySettings & {
  /** The server keeps the switches. A v0.31 server does not (remove in
   * v0.33). */
  supported: boolean;
};

export const useDisplaySettings = create<Store>(() => ({
  ...ALL_ON,
  supported: false,
}));

/** Whose switches the store holds: the signed-in account, or nobody. */
let owner: string | null = null;
/** Only the newest request speaks: an older answer that arrives late must not
 * undo a newer choice. */
let latest = 0;

function saved(account: string): DisplaySettings | null {
  try {
    const raw: unknown = JSON.parse(
      localStorage.getItem(DISPLAY_SETTINGS_PREFIX + account) ?? "null",
    );
    if (!raw || typeof raw !== "object") return null;
    const on = (key: keyof DisplaySettings) =>
      !(key in raw && (raw as Record<string, unknown>)[key] === false);
    return {
      autoplay_gifs: on("autoplay_gifs"),
      link_previews: on("link_previews"),
      reactions: on("reactions"),
    };
  } catch {
    return null;
  }
}

function keep(settings: DisplaySettings): void {
  useDisplaySettings.setState({ ...settings, supported: true });
  if (!owner) return;
  try {
    localStorage.setItem(
      DISPLAY_SETTINGS_PREFIX + owner,
      JSON.stringify(settings),
    );
  } catch {
    // Storage disabled or full: the next page waits for the server.
  }
}

/** Switches to the account that now owns the tab (null: nobody). Called from
 * `releaseUserScope` on every identity change. */
export function bindDisplayAccount(account: string | null): void {
  if (account === owner) return;
  owner = account;
  latest += 1;
  const known = account ? saved(account) : null;
  useDisplaySettings.setState({
    ...(known ?? ALL_ON),
    supported: known !== null,
  });
}

/** Reads the switches again. Without an answer the last ones stay. */
export async function loadDisplaySettings(): Promise<void> {
  const call = ++latest;
  try {
    const answer = await api<DisplaySettings>("/me/display-settings");
    if (call === latest) keep(answer);
  } catch (error) {
    // A v0.31 server (remove in v0.33).
    if (call === latest && error instanceof ApiError && error.status === 404)
      useDisplaySettings.setState({ ...ALL_ON, supported: false });
  }
}

/** Changes switches at once and saves them with the account. A failed save
 * puts them back; resolves whether it was saved. */
export async function changeDisplaySettings(
  change: Partial<DisplaySettings>,
): Promise<boolean> {
  const { autoplay_gifs, link_previews, reactions } =
    useDisplaySettings.getState();
  const before = { autoplay_gifs, link_previews, reactions };
  const call = ++latest;
  keep({ ...before, ...change });
  try {
    const answer = await api<DisplaySettings>("/me/display-settings", {
      method: "PUT",
      body: change,
    });
    if (call === latest) keep(answer);
    return true;
  } catch {
    if (call === latest) {
      keep(before);
      void loadDisplaySettings();
    }
    return false;
  }
}

/** Mounted once in the app shell: reads the switches, again on `ds` and after
 * a reconnect, as a frame may have gone by. */
export function useDisplaySettingsBridge(userId: string | null): void {
  useEffect(() => {
    if (!userId) return;
    bindDisplayAccount(userId);
    const load = () => void loadDisplaySettings();
    load();
    const gateway = getGateway();
    const offAccount = gateway.onAccount((frame) => {
      if (frame.op === "ds") load();
    });
    const offReady = gateway.onReady(load);
    return () => {
      offAccount();
      offReady();
    };
  }, [userId]);
}

/** Whether GIFs and animated pictures play on their own: not with the switch
 * off, nor under reduced motion. */
export function useAutoplay(): boolean {
  const reduced = useReducedMotion();
  return useDisplaySettings((state) => state.autoplay_gifs) && !reduced;
}

/** Tests: everything on, as for an account that never changed anything. */
export function resetDisplaySettingsForTests(): void {
  owner = null;
  latest += 1;
  useDisplaySettings.setState({ ...ALL_ON, supported: false });
}
