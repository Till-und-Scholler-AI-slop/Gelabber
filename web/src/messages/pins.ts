// The pinned messages of the open conversation (GEL-116). They are read when
// it opens and again whenever something could have changed them: the live
// frame `pin`, an edit or a delete of a pinned message, and a (re)connect or
// gap, which may have missed one.

import {
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { api } from "../api/client.ts";
import { wholePins } from "../api/wire.ts";
import { scopeGeneration, useUserId, type ScopeStamp } from "../auth/scope.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import type { Message } from "./types.ts";

export type Pin = { message: Message; pinned_at: string };

export type Pins = {
  /** The newest pin first. */
  pins: Pin[];
  /** Someone else pinned one since the account last opened the list. */
  unseen: boolean;
};

export const pinsKey = (stamp: ScopeStamp, channelId: string) =>
  ["user", stamp.userId, stamp.generation, "pins", channelId] as const;

const pinsPath = (channelId: string) => `/channels/${channelId}/pins`;

/** Pins the message (`on`) or takes its pin away. */
export const setPin = (channelId: string, messageId: string, on: boolean) =>
  api<null>(`${pinsPath(channelId)}/${messageId}`, {
    method: on ? "PUT" : "DELETE",
  });

export function usePins(channelId: string) {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(
    () =>
      userId
        ? attachPinsRefresh(
            client,
            { userId, generation },
            channelId,
            getGateway(),
          )
        : undefined,
    [client, userId, generation, channelId],
  );
  return useQuery({
    queryKey: pinsKey({ userId, generation }, channelId),
    queryFn: ({ signal }) =>
      api<unknown>(pinsPath(channelId), { signal }).then(wholePins),
    enabled: userId.length > 0,
    refetchOnMount: "always",
    retry: false,
  });
}

export function attachPinsRefresh(
  client: QueryClient,
  stamp: ScopeStamp,
  channelId: string,
  gateway: Pick<
    Gateway,
    "onPin" | "onEvent" | "onGap" | "onCaughtUp" | "onResync"
  >,
): () => void {
  const queryKey = pinsKey(stamp, channelId);
  const refresh = () => void client.invalidateQueries({ queryKey });
  const isPinned = (id: string | undefined) =>
    client
      .getQueryData<Pins>(queryKey)
      ?.pins.some((pin) => pin.message.id === id) ?? false;
  const off = [
    gateway.onPin((frame) => {
      if (frame.c === channelId) refresh();
    }),
    gateway.onEvent((event) => {
      if (event.c === channelId && event.t !== "c" && isPinned(event.i))
        refresh();
    }),
    gateway.onGap((gap) => {
      if (gap.c === channelId) refresh();
    }),
    gateway.onCaughtUp(refresh),
    gateway.onResync(refresh),
  ];
  return () => {
    for (const stop of off) stop();
  };
}

/** The list was opened: the dot on its icon goes, here at once. */
export function markPinsSeen(
  client: QueryClient,
  stamp: ScopeStamp,
  channelId: string,
): void {
  client.setQueryData<Pins>(
    pinsKey(stamp, channelId),
    (pins) => pins && { ...pins, unseen: false },
  );
  // Not saved, the dot only comes back.
  void api<null>(`${pinsPath(channelId)}/seen`, { method: "PUT" }).catch(
    () => {},
  );
}
