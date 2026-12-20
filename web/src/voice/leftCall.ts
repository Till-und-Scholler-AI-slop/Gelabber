// The Lives watched in the call left last (GEL-222): joining its channel
// again watches those that still run. A person's next Live asks again
// (GEL-454), so each is told by when it began.

import { EMPTY_LIVE_PEOPLE, useVoiceRoster } from "./roster.ts";
import type { VoiceState } from "./voiceStore.ts";

export type LeftCall = {
  serverId: string;
  channelId: string;
  /** Owner → when the Live began (`ls`). */
  lives: ReadonlyMap<string, number>;
};

const livesIn = (serverId: string, channelId: string) =>
  useVoiceRoster.getState().live[serverId]?.[channelId] ?? EMPTY_LIVE_PEOPLE;

/** What to remember of the call `state` shows as it is left. */
export function leftCall(
  state: Pick<
    VoiceState,
    "status" | "serverId" | "channelId" | "sourceSubscriptions"
  >,
): LeftCall | null {
  const { status, serverId, channelId, sourceSubscriptions } = state;
  if (status !== "joined" || !serverId || !channelId) return null;
  const lives = new Map<string, number>();
  for (const [owner, live] of Object.entries(livesIn(serverId, channelId)))
    if (sourceSubscriptions[owner]?.s && live.since !== undefined)
      lives.set(owner, live.since);
  return { serverId, channelId, lives };
}

/** Whose Lives to watch again on joining `channelId`. */
export function watchedBefore(
  left: LeftCall | null,
  serverId: string,
  channelId: string,
): string[] {
  if (left?.serverId !== serverId || left.channelId !== channelId) return [];
  const now = livesIn(serverId, channelId);
  return [...left.lives]
    .filter(([owner, since]) => now[owner]?.since === since)
    .map(([owner]) => owner);
}
