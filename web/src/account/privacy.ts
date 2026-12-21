// Who may send the account message requests and friend requests (GEL-320),
// and who sees its whole profile card (GEL-102). The server keeps the
// settings and applies them; a change on any of the account's devices
// arrives as the account frame `pv`, which reads them again.

import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { api } from "../api/client.ts";
import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { getGateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";

/** Who may send a friend request, from open to closed. */
export const FRIEND_REQUESTS_FROM = [
  "everyone",
  "servers",
  "code",
  "none",
] as const;
export type FriendRequestsFrom = (typeof FRIEND_REQUESTS_FROM)[number];

export type RequestPrivacy = {
  /** Members of shared servers may send a message request. */
  message_requests: boolean;
  friend_requests: FriendRequestsFrom;
  /** Only friends see the whole profile card. */
  card_friends_only: boolean;
};

/** A change: a field left out stays as the server has it. */
export type RequestPrivacyChange = Partial<RequestPrivacy>;

export const requestPrivacyKey = (stamp: ScopeStamp) =>
  ["user", stamp.userId, stamp.generation, "privacy"] as const;

const getRequestPrivacy = (signal?: AbortSignal) =>
  api<RequestPrivacy>("/privacy", { signal });

const putRequestPrivacy = (change: RequestPrivacyChange) =>
  api<RequestPrivacy>("/privacy", { method: "PUT", body: change });

export function useRequestPrivacy() {
  const userId = useUserId();
  return useQuery({
    queryKey: requestPrivacyKey({ userId, generation: scopeGeneration() }),
    queryFn: ({ signal }) => getRequestPrivacy(signal),
    enabled: userId.length > 0,
    staleTime: 60_000,
  });
}

/** Saves at once and shows the change before the server answers; a refused
 * change goes back to what was shown before, and is read again. */
export function useChangeRequestPrivacy() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: putRequestPrivacy,
    onMutate: async (change) => {
      const stamp = takeStamp();
      if (!stamp) return undefined;
      const key = requestPrivacyKey(stamp);
      await client.cancelQueries({ queryKey: key, exact: true });
      const before = client.getQueryData<RequestPrivacy>(key);
      if (before) client.setQueryData(key, { ...before, ...change });
      return { stamp, before };
    },
    onSuccess: (saved, _change, context) => {
      if (context && stampHolds(context.stamp))
        client.setQueryData(requestPrivacyKey(context.stamp), saved);
    },
    onError: (_error, _change, context) => {
      if (!context || !stampHolds(context.stamp)) return;
      const key = requestPrivacyKey(context.stamp);
      if (context.before) client.setQueryData(key, context.before);
      void client.invalidateQueries({ queryKey: key, exact: true });
    },
  });
}

/** What `pv` changes in the cache; other frames pass by. */
export function applyPrivacyFrame(
  client: QueryClient,
  stamp: ScopeStamp,
  frame: AccountFrame,
): void {
  if (frame.op === "pv")
    void client.invalidateQueries({
      queryKey: requestPrivacyKey(stamp),
      exact: true,
    });
}

/** Mounted once in the app shell. */
export function usePrivacyBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    return getGateway().onAccount((frame) =>
      applyPrivacyFrame(client, stamp, frame),
    );
  }, [client, userId, generation]);
}
