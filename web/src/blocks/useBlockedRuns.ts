import { useMemo } from "react";

import { useBlockedIds } from "./queries.ts";
import { blockedRuns, type BlockedRuns } from "./runs.ts";

/** Blocked runs to fold, in server channels only (#565). */
export function useBlockedRuns(
  items: readonly { author: { id: string } }[],
  fold: boolean,
): BlockedRuns | null {
  const blocked = useBlockedIds();
  return useMemo(
    () => (fold ? blockedRuns(items, blocked) : null),
    [blocked, fold, items],
  );
}
