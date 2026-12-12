// GEL-304: an account can sit in a voice channel from several devices. A
// join the user asks for first finds out whether it already sits somewhere
// else. The desktop app decides the same.

import type { VoiceFlags } from "./roster.ts";

export type Seat = { serverId: string; channelId: string };

/**
 * Where the account `self` sits in a voice channel on another device: its
 * own entry in the voice roster of any server, in a channel other than the
 * one this device sits in (`here`; `null` outside a call).
 */
export function seatElsewhere(
  rosters: Readonly<Record<string, Readonly<Record<string, VoiceFlags>>>>,
  self: string,
  here: Seat | null,
): Seat | null {
  for (const [serverId, seats] of Object.entries(rosters)) {
    const seat = seats[self];
    if (!seat) continue;
    if (here?.serverId === serverId && here.channelId === seat.channelId)
      continue;
    return { serverId, channelId: seat.channelId };
  }
  return null;
}
