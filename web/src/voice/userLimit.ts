// How many people a voice channel takes (GEL-158). The server decides when
// a seat is taken; the client shows how full a channel is and says so
// before it leaves the running call for nothing.

import { can } from "../servers/permissions.ts";
import type { Channel, Server } from "../servers/types.ts";
import type { VoiceFlags } from "./roster.ts";
import { isAfkChannel } from "./voicePolicy.ts";

type Seats = Readonly<Record<string, Pick<VoiceFlags, "channelId">>>;

export type Occupancy = { people: number; limit: number; full: boolean };

/** How full `channel` is by the server's voice roster; `null` without a
 * limit. A lowered limit removes nobody: there may be more people in it. */
export function occupancyOf(
  channel: Pick<Channel, "id" | "user_limit">,
  seats: Seats,
): Occupancy | null {
  const limit = channel.user_limit;
  if (!limit) return null;
  const people = Object.values(seats).filter(
    (seat) => seat.channelId === channel.id,
  ).length;
  return { people, limit, full: people >= limit };
}

/** Whether the limit keeps `self` out of `channel`: not who is in it
 * already, on another device too, nor who may moderate members. The AFK
 * channel takes everybody (GEL-198). */
export function keptOut(
  server: Pick<Server, "role" | "permissions" | "afk_channel_id">,
  channel: Pick<Channel, "id" | "user_limit">,
  seats: Seats,
  self: string,
): boolean {
  return (
    occupancyOf(channel, seats)?.full === true &&
    seats[self]?.channelId !== channel.id &&
    !isAfkChannel(server, channel.id) &&
    !can(server, "moderate_members")
  );
}
