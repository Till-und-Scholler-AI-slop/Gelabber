// What "Leute holen" and the people beside a lone caller share: the key of
// who can be rung into a channel, when to ask again, and the call whose
// "Leute holen" is open.

import { create } from "zustand";

export const ringKey = (
  me: string | null | undefined,
  generation: number,
  channelId: string,
) => ["user", me, generation, "ring", channelId] as const;

export const useRinging = create<{ channelId: string | null }>(() => ({
  channelId: null,
}));

/** Milliseconds until the first "Angefragt" is over, for a query's
 * `refetchInterval`. */
export function untilRingable(
  rows: readonly { retry_after?: number }[] | undefined,
): number | false {
  const waits = (rows ?? []).flatMap((row) => row.retry_after ?? []);
  return waits.length > 0 ? Math.min(...waits) * 1000 : false;
}
