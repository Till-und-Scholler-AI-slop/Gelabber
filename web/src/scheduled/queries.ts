// The scheduled messages in the query cache (GEL-96): read once per signed-in
// account, and again on the account frame `sc` and after a (re)connect or
// resync, which may have missed one.

import {
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { scopeGeneration, useUserId, type ScopeStamp } from "../auth/scope.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import { listScheduled, type Scheduled } from "./api.ts";

export const scheduledKey = (stamp: ScopeStamp) =>
  ["user", stamp.userId, stamp.generation, "scheduled"] as const;

/** `data` is `null` where the server has no scheduling: then, and until the
 * first answer, nothing of it shows. */
export function useScheduled() {
  const userId = useUserId();
  return useQuery({
    queryKey: scheduledKey({ userId, generation: scopeGeneration() }),
    queryFn: ({ signal }) => listScheduled(signal),
    enabled: userId.length > 0,
    staleTime: Infinity,
  });
}

/** An own change: in the list at once, and read again from the server. */
export function changeScheduled(
  client: QueryClient,
  stamp: ScopeStamp,
  change: (rows: Scheduled[]) => Scheduled[],
): void {
  const queryKey = scheduledKey(stamp);
  client.setQueryData<Scheduled[] | null>(
    queryKey,
    (rows) => rows && change(rows),
  );
  void client.invalidateQueries({ queryKey });
}

export function attachScheduledRefresh(
  client: QueryClient,
  stamp: ScopeStamp,
  gateway: Pick<Gateway, "onAccount" | "onReady" | "onResync">,
): () => void {
  const refresh = () =>
    void client.invalidateQueries({ queryKey: scheduledKey(stamp) });
  const offAccount = gateway.onAccount((frame) => {
    if (frame.op === "sc") refresh();
  });
  const offReady = gateway.onReady(refresh);
  const offResync = gateway.onResync(refresh);
  return () => {
    offAccount();
    offReady();
    offResync();
  };
}

/** Mounted once in the app shell. */
export function useScheduledBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(
    () =>
      userId
        ? attachScheduledRefresh(client, { userId, generation }, getGateway())
        : undefined,
    [client, userId, generation],
  );
}
