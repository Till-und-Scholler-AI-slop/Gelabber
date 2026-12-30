// The official messages in the query cache. They are read at start, again
// after every (re)connect or resync of the gateway, and on the frame `om`,
// which the account's sockets get when one arrives or another device read
// them. One that arrives is announced like a direct message.

import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useRef } from "react";

import { serverNow } from "../api/client.ts";
import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import {
  OPERATOR_PATH,
  arrivedMessage,
  getOperatorInbox,
  markOperatorMessagesRead,
  type ArrivedMessage,
  type OperatorInbox,
} from "./inbox.ts";
import { announceOperatorMessage } from "./notices.ts";

export const operatorInboxKey = (stamp: ScopeStamp) =>
  ["user", stamp.userId, stamp.generation, "operator-messages"] as const;

export function useOperatorInbox() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: operatorInboxKey({ userId, generation }),
    queryFn: ({ signal }) => getOperatorInbox(signal),
    enabled: userId.length > 0,
    // Only the gateway says it changed.
    staleTime: Infinity,
  });
}

/** How many official messages wait unread; they count as direct messages. */
export function useOperatorUnread(): number {
  return useOperatorInbox().data?.unread ?? 0;
}

/** Marks them read at once, then reads the inbox again. */
export function useMarkOperatorMessagesRead() {
  const client = useQueryClient();
  const userId = useUserId();
  const key = operatorInboxKey({ userId, generation: scopeGeneration() });
  return useMutation({
    mutationFn: markOperatorMessagesRead,
    onMutate: () =>
      client.setQueryData<OperatorInbox>(key, (inbox) =>
        inbox
          ? {
              ...inbox,
              unread: 0,
              messages: inbox.messages.map((message) => ({
                ...message,
                read: true,
              })),
            }
          : inbox,
      ),
    onSettled: () => client.invalidateQueries({ queryKey: key }),
  });
}

/**
 * Reads the inbox again whenever the gateway says it may have changed, and
 * hands a message that arrived to `arrived` once the inbox is read again.
 */
export function attachOperatorInboxRefresh(
  client: QueryClient,
  stamp: ScopeStamp,
  gateway: Pick<Gateway, "onAccount" | "onCaughtUp" | "onResync">,
  arrived: (message: ArrivedMessage, inbox: OperatorInbox | undefined) => void,
): () => void {
  const key = operatorInboxKey(stamp);
  const refresh = () => client.invalidateQueries({ queryKey: key });
  const offAccount = gateway.onAccount((frame) => {
    if (frame.op !== "om") return;
    const message = arrivedMessage(frame.m);
    void refresh().then(() => {
      if (message) arrived(message, client.getQueryData<OperatorInbox>(key));
    });
  });
  const offCaughtUp = gateway.onCaughtUp(() => void refresh());
  const offResync = gateway.onResync(() => void refresh());
  return () => {
    offAccount();
    offCaughtUp();
    offResync();
  };
}

/** Mounted once in the app shell. */
export function useOperatorInboxBridge(): void {
  const client = useQueryClient();
  const navigate = useNavigate();
  const userId = useUserId();
  const generation = scopeGeneration();
  // Asked when a message arrives: moving to another page needs no new
  // listener.
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const viewing = useRef(false);
  useLayoutEffect(() => {
    viewing.current = pathname === OPERATOR_PATH;
  }, [pathname]);
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    return attachOperatorInboxRefresh(
      client,
      stamp,
      getGateway(),
      (message, inbox) => {
        if (!stampHolds(stamp)) return;
        announceOperatorMessage(message, {
          client,
          stamp,
          instance: inbox?.instance ?? "",
          viewing: viewing.current,
          serverNow: serverNow(),
          open: () => {
            if (!stampHolds(stamp)) return;
            window.focus();
            void navigate({ to: OPERATOR_PATH });
          },
        });
      },
    );
  }, [client, userId, generation, navigate]);
}
