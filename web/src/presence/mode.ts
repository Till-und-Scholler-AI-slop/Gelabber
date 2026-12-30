// Manual presence (#590): Automatic, Away, Do not disturb or Invisible, for
// the whole account. The server shows others the mode on top of what the
// sockets report (`d` for Do not disturb, offline for Invisible) and tells
// the account's own sockets the mode itself (`pm`), which this store holds.
//
// While Do not disturb lasts this page plays no message sounds and shows no
// toasts or system notifications; unread badges stay. While Invisible it
// sends no typing (the server drops it anyway).

import { useEffect } from "react";
import { create } from "zustand";

import { api } from "../api/client.ts";
import { formatDate, formatTime } from "../i18n/format.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { getGateway } from "../ws/client.ts";
import type { PresenceStatus } from "../ws/protocol.ts";

export type PresenceMode = "auto" | "idle" | "dnd" | "invisible";
export const PRESENCE_MODES: readonly PresenceMode[] = [
  "auto",
  "idle",
  "dnd",
  "invisible",
];

/** How long a mode lasts, as the API names it, with its minutes; the same
 * lengths a mute offers (GEL-199). */
const DURATION_MINUTES = {
  "15m": 15,
  "1h": 60,
  "3h": 3 * 60,
  "8h": 8 * 60,
  "24h": 24 * 60,
  "3d": 3 * 24 * 60,
  forever: null,
} as const;

export type ModeDuration = keyof typeof DURATION_MINUTES;

/** The minutes a duration lasts; none until it is changed. */
export const minutesOf = (duration: ModeDuration): number | null =>
  DURATION_MINUTES[duration];

export type ModeState = { mode: PresenceMode; until: string | null };

/** What your own avatar shows: the presence others see, or `v` while you
 * are invisible (they see you offline, you see that you are hidden). */
export type OwnPresence = PresenceStatus | "v";

type Store = ModeState & { userId: string | null };

const AUTO: ModeState = { mode: "auto", until: null };

export const usePresenceMode = create<Store>(() => ({
  ...AUTO,
  userId: null,
}));

export function parseMode(raw: unknown): PresenceMode {
  return typeof raw === "string" &&
    (PRESENCE_MODES as readonly string[]).includes(raw)
    ? (raw as PresenceMode)
    : "auto";
}

/** A mode from the server, as stored here. An end that passed already is
 * automatic. */
export function normalizeMode(
  raw: { mode?: unknown; m?: unknown; until?: unknown; u?: unknown },
  now = Date.now(),
): ModeState {
  const mode = parseMode(raw.mode ?? raw.m);
  const until = raw.until ?? raw.u;
  if (mode === "auto") return AUTO;
  if (typeof until !== "string") return { mode, until: null };
  const end = Date.parse(until);
  if (Number.isNaN(end)) return { mode, until: null };
  return end <= now ? AUTO : { mode, until };
}

/** The mode in effect at `now`, an end that passed counting as automatic. */
export function modeAt(state: ModeState, now = Date.now()): PresenceMode {
  if (state.until !== null && Date.parse(state.until) <= now) return "auto";
  return state.mode;
}

export function isDoNotDisturb(now = Date.now()): boolean {
  return modeAt(usePresenceMode.getState(), now) === "dnd";
}

export function isInvisible(now = Date.now()): boolean {
  return modeAt(usePresenceMode.getState(), now) === "invisible";
}

/** Your own presence dot: the mode wins over what a server reports, which
 * is offline while you are invisible. */
export function ownShown(
  mode: PresenceMode,
  reported: PresenceStatus,
): OwnPresence {
  switch (mode) {
    case "idle":
      return "i";
    case "dnd":
      return "d";
    case "invisible":
      return "v";
    default:
      return reported === "x" ? "o" : reported;
  }
}

/** "18:30" on the day of `now`, "Di., 09:00" on another one. */
export function endTime(end: Date, now: Date): string {
  const time = formatTime(end);
  return end.toDateString() === now.toDateString()
    ? time
    : `${formatDate(end, { weekday: "short" })}, ${time}`;
}

/** "Nicht stören bis 18:30", or "bis Di., 09:00" for an end on another
 * day; just the mode's name without an end. */
export function modeLabel(state: ModeState, now = Date.now()): string {
  const name = translate(shell, `presenceMode.${state.mode}`);
  if (state.mode === "auto" || state.until === null) return name;
  return translate(shell, "presenceMode.until", {
    mode: name,
    when: endTime(new Date(state.until), new Date(now)),
  });
}

function apply(userId: string | null, state: ModeState): void {
  const current = usePresenceMode.getState();
  if (
    current.userId === userId &&
    current.mode === state.mode &&
    current.until === state.until
  )
    return;
  usePresenceMode.setState({ ...state, userId });
}

export const getPresenceMode = (signal?: AbortSignal) =>
  api<ModeState>("/me/presence", { signal });

// Only the newest choice speaks: an older answer arriving late must not
// undo a newer one.
let latest = 0;

/** The last mode the server confirmed, and the choice it answered: what a
 * failed choice goes back to. The store may show one still being saved. */
let confirmed: ModeState = AUTO;
let confirmedBy = 0;

function confirm(state: ModeState, call: number): void {
  if (call < confirmedBy) return;
  confirmed = state;
  confirmedBy = call;
}

/** Sets the mode for the whole account; the store follows at once and the
 * server's answer (or the account frame) confirms it. */
export async function setPresenceMode(
  mode: PresenceMode,
  duration: ModeDuration = "forever",
): Promise<ModeState> {
  const userId = usePresenceMode.getState().userId;
  const call = ++latest;
  const minutes = minutesOf(duration);
  const until =
    mode === "auto" || minutes === null
      ? null
      : new Date(Date.now() + minutes * 60_000).toISOString();
  apply(userId, { mode, until });
  try {
    const saved = await api<ModeState>("/me/presence", {
      method: "PUT",
      body: mode === "auto" ? { mode } : { mode, duration },
    });
    const state = normalizeMode(saved);
    confirm(state, call);
    if (call === latest) apply(userId, state);
    return state;
  } catch (error) {
    if (call === latest) apply(userId, normalizeMode(confirmed));
    throw error;
  }
}

export function resetPresenceMode(): void {
  latest += 1;
  confirm(AUTO, latest);
  usePresenceMode.setState({ ...AUTO, userId: null });
}

/** Loads the mode for the signed-in account, follows `pm` from the other
 * devices, reads it again after a reconnect (a frame may have gone by),
 * and turns automatic when the end passes. */
export function usePresenceModeBridge(userId: string | null): void {
  useEffect(() => {
    if (!userId) {
      resetPresenceMode();
      return undefined;
    }
    if (usePresenceMode.getState().userId !== userId) resetPresenceMode();
    usePresenceMode.setState({ userId });
    let alive = true;
    const load = () => {
      const call = latest;
      getPresenceMode()
        .then((saved) => {
          if (!alive || call !== latest) return;
          const state = normalizeMode(saved);
          confirm(state, call);
          apply(userId, state);
        })
        // Offline: automatic until the next load or frame says otherwise.
        .catch(() => {});
    };
    load();
    const gateway = getGateway();
    const offAccount = gateway.onAccount((frame) => {
      if (frame.op !== "pm") return;
      latest += 1;
      const state = normalizeMode(frame);
      confirm(state, latest);
      apply(userId, state);
    });
    const offCaughtUp = gateway.onCaughtUp(load);
    let timer: ReturnType<typeof setTimeout> | undefined;
    const schedule = (state: ModeState) => {
      if (timer) clearTimeout(timer);
      timer = undefined;
      if (state.until === null) return;
      // setTimeout holds at most ~24.8 days; a mode lasts 3 days at most.
      const wait = Math.max(0, Date.parse(state.until) - Date.now());
      timer = setTimeout(() => {
        if (alive && modeAt(usePresenceMode.getState()) === "auto")
          apply(userId, AUTO);
      }, wait + 50);
    };
    schedule(usePresenceMode.getState());
    const offStore = usePresenceMode.subscribe(schedule);
    return () => {
      alive = false;
      if (timer) clearTimeout(timer);
      offAccount();
      offCaughtUp();
      offStore();
    };
  }, [userId]);
}
