// The running calls of all the user's servers (GEL-241): the rows of
// "Gerade aktiv" on the friends page, and where one person is for a profile
// outside a server. The native app derives the same
// (desktop/client/src/store/active_calls.rs).

import { compareNames } from "../i18n/format.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { railCalls } from "./railCalls.ts";
import type { LiveMap, VoiceFlags } from "./roster.ts";

/** Rows "Gerade aktiv" shows before "Alle anzeigen". */
export const ACTIVE_CALLS_MAX = 5;
/** Avatars in one row; the count beside them says how many are there. */
export const ACTIVE_AVATARS_MAX = 5;

/** A server with a call, its detail loaded. */
export type CallServer = {
  detail: ServerDetail;
  seats: Readonly<Record<string, VoiceFlags>>;
  live: LiveMap;
};

export type ActiveCall = {
  /** As `currentCall` names a call. */
  key: string;
  server: ServerDetail;
  channel: { id: string; name: string };
  /** Who is live first, then friends, then by name; without people the
   * user blocks and people the detail does not list. */
  people: Member[];
  /** Everyone there. */
  count: number;
  live: boolean;
  withFriend: boolean;
  /** Whose Lives "Zuschauen" watches: not the own, nor a blocked person's. */
  watch: string[];
};

const voiceChannel = ({ channels }: ServerDetail, id: string) =>
  channels.find((channel) => channel.id === id && channel.kind === "voice");

/**
 * The calls in `servers`: with a Live first, then with a friend, then the
 * fuller ones. `call` is the one this device is in (`currentCall`): the own
 * seat counts there before the gateway's echo of it.
 */
export function activeCalls(
  servers: readonly CallServer[],
  user: {
    id: string;
    friends: ReadonlySet<string>;
    blocked: ReadonlySet<string>;
    call: string | null;
  },
): ActiveCall[] {
  const { id: me, friends, blocked } = user;
  return servers
    .flatMap(({ detail, seats, live }) => {
      const own = voiceChannelOfCall(user.call, detail.id);
      const occupied =
        own && seats[me]?.channelId !== own
          ? {
              ...seats,
              [me]: { channelId: own, muted: false, deafened: false },
            }
          : seats;
      const members = new Map(detail.members.map((m) => [m.user_id, m]));
      return railCalls(occupied, live).flatMap((call) => {
        const channel = voiceChannel(detail, call.channelId);
        if (!channel) return [];
        const liveHere = new Set(call.liveUserIds);
        const people = call.userIds
          .flatMap((id) => (blocked.has(id) ? [] : (members.get(id) ?? [])))
          .sort(
            (a, b) =>
              Number(liveHere.has(b.user_id)) -
                Number(liveHere.has(a.user_id)) ||
              Number(friends.has(b.user_id)) - Number(friends.has(a.user_id)) ||
              compareNames(a.name, b.name),
          );
        return [
          {
            key: `${detail.id}/${channel.id}`,
            server: detail,
            channel: { id: channel.id, name: channel.name },
            people,
            count: call.userIds.length,
            live: call.live,
            watch: call.liveUserIds.filter(
              (id) => id !== me && !blocked.has(id),
            ),
            withFriend: call.userIds.some((id) => friends.has(id)),
          },
        ];
      });
    })
    .sort(
      (a, b) =>
        Number(b.live) - Number(a.live) ||
        Number(b.withFriend) - Number(a.withFriend) ||
        b.count - a.count,
    );
}

const voiceChannelOfCall = (call: string | null, serverId: string) =>
  call?.startsWith(`${serverId}/`) ? call.slice(serverId.length + 1) : null;

/** Where a person sits in a voice channel the user may see. */
export type PersonCall = {
  server: ServerDetail;
  channel: { id: string; name: string };
  live: boolean;
};

/** The channel `userId` is live in, otherwise the first one they are in. */
export function personCall(
  servers: readonly CallServer[],
  userId: string,
): PersonCall | null {
  const calls = servers.flatMap(({ detail, seats, live }) => {
    const channel = voiceChannel(detail, seats[userId]?.channelId ?? "");
    return channel
      ? [
          {
            server: detail,
            channel: { id: channel.id, name: channel.name },
            live: Boolean(live[channel.id]?.[userId]),
          },
        ]
      : [];
  });
  return calls.find((call) => call.live) ?? calls[0] ?? null;
}

/** A row on screen; `ended`: its call is over and only its place is kept. */
export type ActiveRow = ActiveCall & { ended: boolean };

/** `calls` in the places `before` gave them, so that no row moves under a
 * pointer: a call that ended keeps its place, new ones come last. */
export function heldRows(
  before: readonly ActiveRow[],
  calls: readonly ActiveCall[],
): ActiveRow[] {
  const now = new Map(calls.map((call) => [call.key, call]));
  const known = new Set(before.map((row) => row.key));
  return [
    ...before.map((row) => {
      const call = now.get(row.key);
      return call ? { ...call, ended: false } : { ...row, ended: true };
    }),
    ...freshRows(calls.filter((call) => !known.has(call.key))),
  ];
}

export const freshRows = (calls: readonly ActiveCall[]): ActiveRow[] =>
  calls.map((call) => ({ ...call, ended: false }));
