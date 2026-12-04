// What a server's rail tile tells of its voice channels (GEL-173): a marker
// for a call, the own call or a Live, and in its tooltip the channel with up
// to three people ("Lounge: Ada, Bo +2"), who is live named first. The
// native app derives the same
// (desktop/client/src/store.rs `rail_calls`, desktop/ui `screens/shell/rail.rs`).

import { compareNames } from "../i18n/format.ts";
import { youName as translateYou } from "./roomSummary.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { LiveMap, VoiceFlags } from "./roster.ts";

/** Names in one tooltip line; the others are counted ("+2"). */
export const RAIL_CALL_NAMES_MAX = 3;
/** Voice channels one tooltip lists; the others are counted. */
export const RAIL_CALLS_MAX = 2;

/** One occupied voice channel of a server. */
export type RailCall = {
  channelId: string;
  userIds: string[];
  /** Those of `userIds` who are live. */
  liveUserIds: string[];
  /** Someone there is live. */
  live: boolean;
};

/**
 * A server's occupied voice channels: those with a Live first, then the
 * fuller ones, so the tooltip's few lines name what matters most.
 */
export function railCalls(
  seats: Readonly<Record<string, VoiceFlags>> | undefined,
  live: LiveMap | undefined,
): RailCall[] {
  const byChannel = new Map<string, string[]>();
  for (const [userId, seat] of Object.entries(seats ?? {})) {
    const people = byChannel.get(seat.channelId);
    if (people) people.push(userId);
    else byChannel.set(seat.channelId, [userId]);
  }
  return [...byChannel]
    .map(([channelId, userIds]) => {
      const liveUserIds = userIds.filter((userId) =>
        Boolean(live?.[channelId]?.[userId]),
      );
      return {
        channelId,
        userIds,
        liveUserIds,
        live: liveUserIds.length > 0,
      };
    })
    .sort(
      (a, b) =>
        Number(b.live) - Number(a.live) ||
        b.userIds.length - a.userIds.length ||
        (a.channelId < b.channelId ? -1 : 1),
    );
}

export type RailMarker = "live" | "own" | "voice";

/** The tile's marker: a Live outranks the own call (`own`: this device
 * sits in a voice channel of the server, as the channel list marks it),
 * which outranks others' calls. */
export function railMarker(
  calls: readonly RailCall[],
  own = false,
): RailMarker | null {
  if (calls.some((call) => call.live)) return "live";
  if (own) return "own";
  return calls.length > 0 ? "voice" : null;
}

/** One tooltip line: a voice channel and who is in it. */
export type RailCallLine = {
  channel: string;
  /** Those who are live there, named first; with `self` the first is the
   * viewer, and goes by "Du" / "You". */
  liveNames: string[];
  self: boolean;
  /** The others, sorted as the channel list sorts them; with `liveNames`
   * at most `RAIL_CALL_NAMES_MAX`. */
  names: string[];
  /** People in the channel beyond `liveNames` and `names`. */
  more: number;
  live: boolean;
};

/**
 * The tooltip's lines for `calls`, named from the server's `detail`: none
 * until it is loaded. A channel the detail does not list (one the user may
 * not see) has no line; a person it does not list is only counted.
 */
export function railCallLines(
  calls: readonly RailCall[],
  detail: Pick<ServerDetail, "channels" | "members"> | undefined,
  me: string | null = null,
): { lines: RailCallLine[]; more: number } {
  if (!detail) return { lines: [], more: 0 };
  const names = new Map(detail.members.map((m) => [m.user_id, m.name]));
  const known = (userIds: readonly string[]) =>
    userIds.flatMap((userId) => names.get(userId) ?? []).sort(compareNames);
  const named = calls.flatMap((call) => {
    const channel = detail.channels.find((c) => c.id === call.channelId);
    if (!channel) return [];
    const self = me !== null && call.liveUserIds.includes(me);
    const liveNames = known(
      call.liveUserIds.filter((userId) => userId !== me),
    ).slice(0, RAIL_CALL_NAMES_MAX - Number(self));
    const others = known(
      call.userIds.filter((userId) => !call.liveUserIds.includes(userId)),
    ).slice(0, RAIL_CALL_NAMES_MAX - Number(self) - liveNames.length);
    return [
      {
        channel: channel.name,
        liveNames: self ? [translateYou(), ...liveNames] : liveNames,
        self,
        names: others,
        more:
          call.userIds.length - Number(self) - liveNames.length - others.length,
        live: call.live,
      },
    ];
  });
  return {
    lines: named.slice(0, RAIL_CALLS_MAX),
    more: Math.max(0, named.length - RAIL_CALLS_MAX),
  };
}
