// What a server's rail tile tells of its voice channels (GEL-173): a marker
// for a call or a Live, and in its tooltip the channel with up to three
// people ("Lounge: Ada, Bo +2"). The native app derives the same
// (desktop/client/src/store.rs `rail_calls`, desktop/ui `screens/shell/rail.rs`).

import { compareNames } from "../i18n/format.ts";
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
    .map(([channelId, userIds]) => ({
      channelId,
      userIds,
      live: userIds.some((userId) => Boolean(live?.[channelId]?.[userId])),
    }))
    .sort(
      (a, b) =>
        Number(b.live) - Number(a.live) ||
        b.userIds.length - a.userIds.length ||
        (a.channelId < b.channelId ? -1 : 1),
    );
}

/** The tile's marker: a Live outranks a call without one. */
export function railMarker(
  calls: readonly RailCall[],
): "live" | "voice" | null {
  if (calls.length === 0) return null;
  return calls.some((call) => call.live) ? "live" : "voice";
}

/** One tooltip line: a voice channel and who is in it. */
export type RailCallLine = {
  channel: string;
  /** At most `RAIL_CALL_NAMES_MAX`, sorted as the channel list sorts them. */
  names: string[];
  /** People in the channel beyond `names`. */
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
): { lines: RailCallLine[]; more: number } {
  if (!detail) return { lines: [], more: 0 };
  const names = new Map(detail.members.map((m) => [m.user_id, m.name]));
  const named = calls.flatMap((call) => {
    const channel = detail.channels.find((c) => c.id === call.channelId);
    if (!channel) return [];
    const known = call.userIds
      .flatMap((userId) => names.get(userId) ?? [])
      .sort(compareNames)
      .slice(0, RAIL_CALL_NAMES_MAX);
    return [
      {
        channel: channel.name,
        names: known,
        more: call.userIds.length - known.length,
        live: call.live,
      },
    ];
  });
  return {
    lines: named.slice(0, RAIL_CALLS_MAX),
    more: Math.max(0, named.length - RAIL_CALLS_MAX),
  };
}
