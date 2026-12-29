// The operator's notice in the query cache. It is read at start, again
// after every (re)connect or resync of the gateway, and on the frame `nt`,
// which every socket gets when an operator publishes or removes a notice.

import {
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { scopeGeneration, useUserId, type ScopeStamp } from "../auth/scope.ts";
import { getGateway } from "../ws/client.ts";
import { refreshOnFrame, type RefreshGateway } from "../ws/refreshOnFrame.ts";
import { getNotice } from "./notice.ts";

export const noticeKeys = {
  active: (userId: string, generation: number) =>
    ["user", userId, generation, "notice"] as const,
};

export function useNotice() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: noticeKeys.active(userId, generation),
    queryFn: ({ signal }) => getNotice(signal),
    enabled: userId.length > 0,
    // Only the gateway says it changed.
    staleTime: Infinity,
  });
}

/** Reads the notice again, after an operator changed it here. */
export function useNoticeRefresh(): () => void {
  const client = useQueryClient();
  const userId = useUserId();
  return () =>
    void client.invalidateQueries({
      queryKey: noticeKeys.active(userId, scopeGeneration()),
    });
}

/** Reads the notice again whenever the gateway says it may have changed. */
export function attachNoticeRefresh(
  client: QueryClient,
  stamp: ScopeStamp,
  gateway: RefreshGateway,
): () => void {
  const queryKey = noticeKeys.active(stamp.userId, stamp.generation);
  return refreshOnFrame(client, queryKey, "nt", gateway);
}

/** Mounted once in the app shell. */
export function useNoticeBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    return attachNoticeRefresh(client, { userId, generation }, getGateway());
  }, [client, userId, generation]);
}
