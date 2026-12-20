// Server-wide voice occupancy for the member list (issue 12).
// Join/leave/mute/deafen live on `op: "sig"` — not chat events, no SDK.
// Who is live (`live`): several people per voice channel, each with a
// screen (`s`).

import { create } from "zustand";

import { serverNow } from "../api/client.ts";
import type {
  CallEntry,
  SigEvent,
  VoiceEntry,
  VoiceStatusFrame,
} from "../ws/protocol.ts";

export type VoiceFlags = {
  channelId: string;
  muted: boolean;
  deafened: boolean;
  /** A moderator muted, deafened them for everyone (GEL-145); their own
   * choice is `muted` and `deafened`. Absent: no. */
  modMuted?: boolean;
  modDeafened?: boolean;
  /** Their camera is on (GEL-165). Absent: no. */
  camera?: boolean;
  /** Their seat in the room view, from 0 (GEL-205). Absent: none. */
  seat?: number;
};

type FlagPatch = Partial<Omit<VoiceFlags, "channelId">>;

const sameFlags = (a: VoiceFlags, b: VoiceFlags) =>
  a.channelId === b.channelId &&
  a.muted === b.muted &&
  a.deafened === b.deafened &&
  (a.modMuted ?? false) === (b.modMuted ?? false) &&
  (a.modDeafened ?? false) === (b.modDeafened ?? false) &&
  (a.camera ?? false) === (b.camera ?? false) &&
  a.seat === b.seat;

export type LiveKind = "s";
/** What one person is live with, and since when (`ls`, ms): a start event
 * does not say, the next snapshot does. */
export type LiveKinds = Partial<Record<LiveKind, true>> & { since?: number };
/** userId → what they are live with, in the order they went live. */
export type LivePeople = Record<string, LiveKinds>;
/** channelId → who is live there. */
export type LiveMap = Record<string, LivePeople>;

/** Stable empties for Zustand selectors. A fresh `{}` each call is React 19 #185. */
export const EMPTY_OCCUPANCY: Record<string, VoiceFlags> = Object.freeze({});
export const EMPTY_LIVE: LiveMap = Object.freeze({});
export const EMPTY_LIVE_PEOPLE: LivePeople = Object.freeze({});
/** watcherId → the owners whose Live they watch, for one channel. */
export const EMPTY_WATCHES: Record<string, readonly string[]> = Object.freeze(
  {},
);

export const VOICE_ICON_SLOT_PX = 32;

/** channelId → watcherId → the owners whose Live they watch there. */
export type ChannelWatches = Record<string, Record<string, readonly string[]>>;

/** The call in an occupied voice channel (GEL-162). */
export type VoiceCall = {
  /** When it began, on the server's clock; `null` when the server does not
   * know. */
  since: number | null;
  /** The same moment on this device's clock, fixed when the call was first
   * heard of, so the duration runs evenly. */
  startedAt: number | null;
  status: string | null;
};

/** channelId → its call, of the occupied channels. */
export type ServerCalls = Readonly<Record<string, VoiceCall>>;

type RosterState = {
  byServer: Record<string, Record<string, VoiceFlags>>;
  live: Record<string, LiveMap>;
  /** serverId → channelId → watcherId → the owners whose Live they watch
   * there (`sig t:"w"`). Per channel: the gateway sends each room's set,
   * and one person's seats can sit in two rooms. */
  watches: Record<string, ChannelWatches>;
  /** serverId → its calls. A v0.24 server sends none and has no entry here
   * (remove in v0.26). */
  calls: Record<string, ServerCalls>;
};

export const useVoiceRoster = create<RosterState>(() => ({
  byServer: {},
  live: {},
  watches: {},
  calls: {},
}));

/** `calls` of `serverId` without those of channels nobody is in: a call ends
 * with its last person. */
function ongoing(
  calls: Record<string, ServerCalls>,
  serverId: string,
  occupancy: Record<string, VoiceFlags>,
): Record<string, ServerCalls> {
  const current = calls[serverId];
  if (!current) return calls;
  const occupied = new Set(
    Object.values(occupancy).map((flags) => flags.channelId),
  );
  const kept = Object.entries(current).filter(([id]) => occupied.has(id));
  return kept.length === Object.keys(current).length
    ? calls
    : { ...calls, [serverId]: Object.fromEntries(kept) };
}

function callOf(entry: CallEntry, before: VoiceCall | undefined): VoiceCall {
  const since = entry.since ?? null;
  return {
    since,
    startedAt:
      since === null
        ? null
        : before?.since === since
          ? before.startedAt
          : since + Date.now() - serverNow(),
    status: entry.status ?? null,
  };
}

export function applyVoiceJoin(
  serverId: string,
  userId: string,
  channelId: string,
  flags?: FlagPatch,
): void {
  useVoiceRoster.setState((state) => {
    const current = state.byServer[serverId] ?? {};
    const prev = current[userId];
    const next: VoiceFlags = {
      channelId,
      muted: flags?.muted ?? prev?.muted ?? false,
      deafened: flags?.deafened ?? prev?.deafened ?? false,
      modMuted: flags?.modMuted ?? prev?.modMuted ?? false,
      modDeafened: flags?.modDeafened ?? prev?.modDeafened ?? false,
      // A camera belongs to the channel it was published in.
      camera: prev?.channelId === channelId && prev.camera === true,
      // And so does a seat.
      seat:
        flags?.seat ?? (prev?.channelId === channelId ? prev.seat : undefined),
    };
    if (prev && sameFlags(prev, next)) {
      return state;
    }
    const occupancy = { ...current, [userId]: next };
    return {
      ...state,
      byServer: { ...state.byServer, [serverId]: occupancy },
      calls: ongoing(state.calls, serverId, occupancy),
    };
  });
}

export function applyVoiceLeave(
  serverId: string,
  userId: string,
  channelId?: string,
): void {
  useVoiceRoster.setState((state) => {
    const current = state.byServer[serverId];
    const lives = state.live[serverId] ?? EMPTY_LIVE;
    const flags = current?.[userId];
    // The leave of a channel they are no longer shown in (another device's
    // seat, or a move that got here first) ends only what was there.
    const elsewhere =
      channelId !== undefined &&
      flags !== undefined &&
      flags.channelId !== channelId;
    // Nobody is live in a channel they left.
    let nextLive = lives;
    for (const channel of new Set([
      channelId,
      elsewhere ? undefined : flags?.channelId,
    ])) {
      if (channel && nextLive[channel]?.[userId])
        nextLive = withoutLive(nextLive, channel, userId);
    }
    // Nobody watches from a channel they left; the watches of a seat in
    // another channel stay, as that room's own `w` frames set them.
    const watches = state.watches[serverId] ?? EMPTY_CHANNEL_WATCHES;
    const nextWatches = withoutWatcher(watches, userId, channelId);
    const watchesChanged = nextWatches !== watches;
    if (elsewhere)
      return nextLive === lives && !watchesChanged
        ? state
        : {
            live: { ...state.live, [serverId]: nextLive },
            watches: { ...state.watches, [serverId]: nextWatches },
          };
    if (
      (!current || !(userId in current)) &&
      nextLive === lives &&
      !watchesChanged
    ) {
      return state;
    }
    const nextOccupancy = current ? { ...current } : {};
    delete nextOccupancy[userId];
    return {
      byServer: { ...state.byServer, [serverId]: nextOccupancy },
      live: { ...state.live, [serverId]: nextLive },
      watches: watchesChanged
        ? { ...state.watches, [serverId]: nextWatches }
        : state.watches,
      calls: ongoing(state.calls, serverId, nextOccupancy),
    };
  });
}

const EMPTY_CHANNEL_WATCHES: ChannelWatches = Object.freeze({});

/** `watches` without what `userId` watches in `channelId`, or anywhere when
 * no channel is named. */
function withoutWatcher(
  watches: ChannelWatches,
  userId: string,
  channelId: string | undefined,
): ChannelWatches {
  let next = watches;
  for (const channel of channelId === undefined
    ? Object.keys(watches)
    : [channelId]) {
    const people = next[channel];
    if (!people || !(userId in people)) continue;
    const rest = { ...people };
    delete rest[userId];
    next = { ...next };
    if (Object.keys(rest).length === 0) delete next[channel];
    else next[channel] = rest;
  }
  return next;
}

/** `live` without `userId` in `channelId`, or only without its `kind`. */
function withoutLive(
  live: LiveMap,
  channelId: string,
  userId: string,
  kind?: LiveKind,
): LiveMap {
  const people = live[channelId];
  const kinds = people?.[userId];
  if (!kinds || (kind && !kinds[kind])) return live;
  const rest: LiveKinds = { ...kinds };
  if (kind) delete rest[kind];
  const nextPeople = { ...people };
  if (!kind || !rest.s) delete nextPeople[userId];
  else nextPeople[userId] = rest;
  const next = { ...live };
  if (Object.keys(nextPeople).length === 0) delete next[channelId];
  else next[channelId] = nextPeople;
  return next;
}

export function applyVoiceMute(
  serverId: string,
  userId: string,
  muted: boolean,
): void {
  patchFlags(serverId, userId, { muted });
}

export function applyVoiceDeafen(
  serverId: string,
  userId: string,
  deafened: boolean,
): void {
  patchFlags(serverId, userId, {
    deafened,
    ...(deafened ? { muted: true } : {}),
  });
}

/** What belongs to `channelId`, a camera or a seat, changed; in a channel
 * they are not shown in it changes nothing. */
function patchInChannel(
  serverId: string,
  channelId: string,
  userId: string,
  patch: Pick<FlagPatch, "camera" | "seat">,
): void {
  const flags = voiceOf(useVoiceRoster.getState().byServer, serverId, userId);
  if (flags?.channelId === channelId) patchFlags(serverId, userId, patch);
}

export function applyLiveStart(
  serverId: string,
  channelId: string,
  userId: string,
  kind: LiveKind,
): void {
  useVoiceRoster.setState((state) => {
    const current = state.live[serverId] ?? EMPTY_LIVE;
    const people = current[channelId] ?? EMPTY_LIVE_PEOPLE;
    if (people[userId]?.[kind]) return state;
    return {
      ...state,
      live: {
        ...state.live,
        [serverId]: {
          ...current,
          [channelId]: {
            ...people,
            [userId]: { ...people[userId], [kind]: true },
          },
        },
      },
    };
  });
}

/** `userId` stops being live in `channelId`: with `kind`, or at all. */
export function applyLiveEnd(
  serverId: string,
  channelId: string,
  userId: string,
  kind?: LiveKind,
): void {
  useVoiceRoster.setState((state) => {
    const current = state.live[serverId];
    if (!current) return state;
    const next = withoutLive(current, channelId, userId, kind);
    if (next === current) return state;
    return { ...state, live: { ...state.live, [serverId]: next } };
  });
}

function patchFlags(serverId: string, userId: string, patch: FlagPatch): void {
  useVoiceRoster.setState((state) => {
    const current = state.byServer[serverId] ?? {};
    const prev = current[userId];
    if (!prev) return state;
    const next = { ...prev, ...patch };
    if (sameFlags(prev, next)) {
      return state;
    }
    return {
      ...state,
      byServer: {
        ...state.byServer,
        [serverId]: { ...current, [userId]: next },
      },
    };
  });
}

/** `userId` now watches exactly the Lives of `owners` in `channelId`: the
 * gateway's full set for that room. */
export function applyVoiceWatches(
  serverId: string,
  channelId: string,
  userId: string,
  owners: readonly string[],
): void {
  useVoiceRoster.setState((state) => {
    const server = state.watches[serverId] ?? EMPTY_CHANNEL_WATCHES;
    const current = server[channelId] ?? EMPTY_WATCHES;
    const prev = current[userId];
    if (
      prev &&
      prev.length === owners.length &&
      prev.every((owner, i) => owner === owners[i])
    ) {
      return state;
    }
    return {
      ...state,
      watches: {
        ...state.watches,
        [serverId]: {
          ...server,
          [channelId]: { ...current, [userId]: [...owners] },
        },
      },
    };
  });
}

/** Lives by when they began; ties by user id. */
function byLiveStart(a: VoiceEntry, b: VoiceEntry): number {
  if (a.ls !== b.ls) return (a.ls ?? 0) - (b.ls ?? 0);
  return a.u < b.u ? -1 : a.u > b.u ? 1 : 0;
}

export function applyVoiceSnap(
  serverId: string,
  entries: VoiceEntry[],
  calls?: CallEntry[],
): void {
  const before = useVoiceRoster.getState().byServer[serverId];
  const next: Record<string, VoiceFlags> = {};
  const live: Record<string, LivePeople> = {};
  for (const entry of entries) {
    const seat = before?.[entry.u];
    next[entry.u] = {
      channelId: entry.c,
      muted: entry.m === true,
      deafened: entry.d === true,
      modMuted: entry.sm === true,
      modDeafened: entry.sd === true,
      // A v0.24 server leaves `v` out: what its `p` and `u` frames said
      // stays (remove in v0.26).
      camera: entry.v ?? (seat?.channelId === entry.c && seat.camera === true),
      seat: entry.seat,
    };
  }
  // `live` keeps the order people went live in, not the snapshot's.
  for (const entry of entries.filter((e) => e.s).sort(byLiveStart)) {
    live[entry.c] = {
      ...live[entry.c],
      [entry.u]: {
        s: true,
        ...(entry.ls === undefined ? {} : { since: entry.ls }),
      },
    };
  }
  useVoiceRoster.setState((state) => {
    // The snapshot carries no watches: keep those of people still in a call.
    const watches: ChannelWatches = {};
    for (const [channel, people] of Object.entries(
      state.watches[serverId] ?? EMPTY_CHANNEL_WATCHES,
    )) {
      const kept: Record<string, readonly string[]> = {};
      for (const [userId, owners] of Object.entries(people)) {
        if (userId in next) kept[userId] = owners;
      }
      if (Object.keys(kept).length > 0) watches[channel] = kept;
    }
    const { [serverId]: before, ...otherCalls } = state.calls;
    return {
      byServer: { ...state.byServer, [serverId]: next },
      live: { ...state.live, [serverId]: live },
      watches: { ...state.watches, [serverId]: watches },
      calls: calls
        ? {
            ...otherCalls,
            [serverId]: Object.fromEntries(
              calls.map((entry) => [entry.c, callOf(entry, before?.[entry.c])]),
            ),
          }
        : otherCalls,
    };
  });
}

/** The status of a channel's call changed (GEL-162). */
export function applyVoiceStatus(frame: VoiceStatusFrame): void {
  useVoiceRoster.setState((state) => {
    const current = state.calls[frame.s];
    const call = current?.[frame.c] ?? { since: null, startedAt: null };
    return {
      calls: {
        ...state.calls,
        [frame.s]: {
          ...current,
          [frame.c]: { ...call, status: frame.text ?? null },
        },
      },
    };
  });
}

export function applyVoiceSig(event: SigEvent): void {
  if (event.t === "r") {
    applyVoiceSnap(event.s, event.snap ?? [], event.calls);
    return;
  }
  const userId = event.u;
  const channelId = event.c;
  if (!userId || !channelId) return;
  switch (event.t) {
    case "j":
      applyVoiceJoin(event.s, userId, channelId, {
        muted: event.m,
        deafened: event.d,
        modMuted: event.sm === true,
        modDeafened: event.sd === true,
        seat: event.seat,
      });
      return;
    case "l":
      applyVoiceLeave(event.s, userId, channelId);
      return;
    case "m":
      applyVoiceMute(event.s, userId, event.on === true);
      return;
    case "d":
      applyVoiceDeafen(event.s, userId, event.on === true);
      return;
    case "sm":
      patchFlags(event.s, userId, { modMuted: event.on === true });
      return;
    case "sd":
      patchFlags(event.s, userId, { modDeafened: event.on === true });
      return;
    case "p":
      if (event.k === "s") applyLiveStart(event.s, channelId, userId, event.k);
      if (event.k === "v")
        patchInChannel(event.s, channelId, userId, { camera: true });
      return;
    case "u":
      if (event.k === "s") applyLiveEnd(event.s, channelId, userId, event.k);
      if (event.k === "v")
        patchInChannel(event.s, channelId, userId, { camera: false });
      return;
    case "seat":
      patchInChannel(event.s, channelId, userId, { seat: event.seat });
      return;
    case "w":
      applyVoiceWatches(event.s, channelId, userId, event.w ?? []);
      return;
    default:
      return;
  }
}

export function voiceOf(
  byServer: Record<string, Record<string, VoiceFlags>>,
  serverId: string,
  userId: string,
): VoiceFlags | null {
  return byServer[serverId]?.[userId] ?? null;
}

/** Who is live in `channelId`, in the order they went live. */
export function liveIn(
  live: Record<string, LiveMap>,
  serverId: string,
  channelId: string,
): string[] {
  return Object.keys(live[serverId]?.[channelId] ?? EMPTY_LIVE_PEOPLE);
}

/** Whether `userId` is live anywhere in `serverId`. */
export function isLiveIn(live: LiveMap, userId: string): boolean {
  return Object.values(live).some((people) => Boolean(people[userId]));
}

/** A server this client hears no more (an operator blocked it): no frame
 * will end the calls it knew of there, so they go now. */
export function forgetVoiceServer(serverId: string): void {
  useVoiceRoster.setState((state) => {
    const without = <T>(map: Record<string, T>): Record<string, T> =>
      Object.fromEntries(Object.entries(map).filter(([id]) => id !== serverId));
    return {
      byServer: without(state.byServer),
      live: without(state.live),
      watches: without(state.watches),
      calls: without(state.calls),
    };
  });
}

export function resetVoiceRoster(): void {
  useVoiceRoster.setState({ byServer: {}, live: {}, watches: {}, calls: {} });
}
