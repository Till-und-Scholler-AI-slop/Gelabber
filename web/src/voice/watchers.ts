// Who watches a Live (#521): the gateway's `sig t:"w"` sets from the roster,
// and the own watch from local state so it does not wait for the echo.

import type { VoiceFlags } from "./roster.ts";

export type Watchers = { watching: string[]; notWatching: string[] };

/**
 * The occupants of `channelId` other than `owner`, split by whether they
 * watch `owner`'s Live. In occupancy order; the caller sorts by name.
 */
export function watchersOf(args: {
  owner: string;
  channelId: string;
  /** `byServer[serverId]` of the voice roster. */
  occupancy: Record<string, VoiceFlags>;
  /** `watches[serverId][channelId]` of the voice roster. */
  watches: Record<string, readonly string[]>;
  me?: string;
  /** The own `sourceSubscriptions`. */
  myWatches?: Record<string, Partial<Record<"s", boolean>>>;
}): Watchers {
  const { owner, channelId, occupancy, watches, me, myWatches } = args;
  const watching: string[] = [];
  const notWatching: string[] = [];
  for (const [userId, flags] of Object.entries(occupancy)) {
    if (userId === owner || flags.channelId !== channelId) continue;
    const isWatching =
      userId === me
        ? myWatches?.[owner]?.s === true
        : (watches[userId]?.includes(owner) ?? false);
    (isWatching ? watching : notWatching).push(userId);
  }
  return { watching, notWatching };
}

export const VIEWER_SOUND_GAP_MS = 2000;

/**
 * Who watches the own Live, and the cue for someone who starts or stops:
 * at most one every `VIEWER_SOUND_GAP_MS`, the first of several. The desktop
 * app's is `LiveViewers` in desktop/call/src/logic.rs.
 */
export class LiveViewers {
  private readonly watching = new Set<string>();
  private soundedAt = -Infinity;

  /** `userId` watches the own Live now, or does not. `quiet`: no news, as
   * in a replay. */
  note(
    userId: string,
    watches: boolean,
    quiet: boolean,
  ): "viewerJoin" | "viewerLeave" | null {
    if (this.watching.has(userId) === watches) return null;
    if (watches) this.watching.add(userId);
    else this.watching.delete(userId);
    const now = performance.now();
    if (quiet || now - this.soundedAt < VIEWER_SOUND_GAP_MS) return null;
    this.soundedAt = now;
    return watches ? "viewerJoin" : "viewerLeave";
  }

  /** The Live or the call ended. */
  clear(): void {
    this.watching.clear();
  }
}
